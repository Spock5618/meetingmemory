//! Automatic export into a user-selected folder (for example an Obsidian
//! vault). The folder comes from settings; failures are reduced to stable
//! codes and never carry absolute paths.

use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::db::Database;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::MeetingsRepo;
use crate::db::models::MeetingStatus;
use crate::db::settings::SettingsRepo;

use super::error::{ExportError, ExportResult};
use super::files::{ExportFiles, readable_file_stem, write_named_pair};
use super::{ExportLocale, build_export};

/// Tauri event emitted when automatic export fails; payload is
/// [`AutoExportFailure`] and contains no paths.
pub const AUTO_EXPORT_FAILED_EVENT: &str = "auto-export-failed";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoExportError {
    DirMissing,
    DirUnwritable,
    Failed,
}

impl AutoExportError {
    /// Stable `snake_case` code shared with the UI error catalogue.
    pub fn code(self) -> &'static str {
        match self {
            Self::DirMissing => "export_dir_missing",
            Self::DirUnwritable => "export_dir_unwritable",
            Self::Failed => "export_failed",
        }
    }
}

impl fmt::Display for AutoExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for AutoExportError {}

/// Safe event payload: meeting ID and error code only.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoExportFailure {
    pub meeting_id: String,
    pub code: String,
}

/// Resolve a selected export directory. A missing path is `DirMissing`; any
/// other problem (not a folder, permission denied) is `DirUnwritable`.
pub fn resolve_directory(path: &Path) -> Result<PathBuf, AutoExportError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(AutoExportError::DirMissing);
        }
        Err(_) => return Err(AutoExportError::DirUnwritable),
    };
    if !metadata.is_dir() {
        return Err(AutoExportError::DirUnwritable);
    }
    fs::canonicalize(path).map_err(|_| AutoExportError::DirUnwritable)
}

/// Validate that a directory exists and accepts a new file. The probe file is
/// removed immediately.
pub fn validate_writable_directory(path: &Path) -> Result<PathBuf, AutoExportError> {
    let directory = resolve_directory(path)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let probe = directory.join(format!(
        ".meetingmemory-export-probe-{}-{nanos}",
        std::process::id()
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|_| AutoExportError::DirUnwritable)?;
    let write_result = file.write_all(b"x");
    drop(file);
    let _ = fs::remove_file(&probe);
    write_result.map_err(|_| AutoExportError::DirUnwritable)?;
    Ok(directory)
}

/// Build and write one meeting's readable `.json` + `.md` pair.
pub fn export_meeting_to_directory(
    db: &Database,
    meeting_id: &str,
    directory: &Path,
    locale: ExportLocale,
    now: &str,
) -> Result<ExportFiles, AutoExportError> {
    let directory = resolve_directory(directory)?;
    let transcript = build_export(db, meeting_id, now).map_err(|_| AutoExportError::Failed)?;
    let stem = readable_file_stem(
        meeting_id,
        transcript.meeting.started_at.as_deref(),
        transcript.meeting.title.as_deref(),
    )
    .map_err(|_| AutoExportError::Failed)?;
    write_named_pair(&directory, &stem, &transcript, locale).map_err(|error| match error {
        ExportError::InvalidDirectory | ExportError::WriteFailed => AutoExportError::DirUnwritable,
        _ => AutoExportError::Failed,
    })
}

/// Export a meeting only when automatic folder export is enabled.
pub fn auto_export_if_enabled(
    db: &Database,
    meeting_id: &str,
    now: &str,
) -> Option<Result<ExportFiles, AutoExportError>> {
    let settings = match db.with_conn(|conn| SettingsRepo::export_settings(conn)) {
        Ok(settings) => settings,
        Err(_) => return Some(Err(AutoExportError::Failed)),
    };
    if !settings.auto {
        return None;
    }
    let directory = settings.directory.as_deref()?;
    Some(export_meeting_to_directory(
        db,
        meeting_id,
        Path::new(directory),
        ExportLocale::parse(&settings.locale),
        now,
    ))
}

/// Run the after-`ready` hook and return a safe failure when it did not work.
pub fn auto_export_failure_after_ready(
    db: &Database,
    meeting_id: &str,
    now: &str,
) -> Option<AutoExportFailure> {
    match auto_export_if_enabled(db, meeting_id, now)? {
        Ok(_) => None,
        Err(error) => Some(AutoExportFailure {
            meeting_id: meeting_id.to_string(),
            code: error.code().to_string(),
        }),
    }
}

/// Ready meetings where at least one of the given people appears.
pub fn ready_meeting_ids_for_people(
    db: &Database,
    person_ids: &[&str],
) -> ExportResult<Vec<String>> {
    let ids = db.with_conn(|conn| {
        let mut meeting_ids = BTreeSet::new();
        for person_id in person_ids {
            let person_id = person_id.trim();
            if person_id.is_empty() {
                continue;
            }
            for cluster in MeetingSpeakersRepo::list_by_person(conn, person_id, false)? {
                meeting_ids.insert(cluster.meeting_id);
            }
        }
        let mut ready = Vec::new();
        for meeting_id in meeting_ids {
            if let Some(meeting) = MeetingsRepo::get(conn, &meeting_id)?
                && meeting.status == MeetingStatus::Ready
            {
                ready.push(meeting_id);
            }
        }
        Ok(ready)
    })?;
    Ok(ids)
}

/// Re-export ready meetings after a rename, merge or visibility change.
pub fn reexport_if_enabled(
    db: &Database,
    meeting_ids: &[String],
    now: &str,
) -> Vec<AutoExportFailure> {
    let settings = match db.with_conn(|conn| SettingsRepo::export_settings(conn)) {
        Ok(settings) => settings,
        Err(_) => return Vec::new(),
    };
    if !settings.auto {
        return Vec::new();
    }
    let Some(directory) = settings.directory.as_deref() else {
        return Vec::new();
    };
    let directory = Path::new(directory);
    let locale = ExportLocale::parse(&settings.locale);
    let mut seen = BTreeSet::new();
    let mut failures = Vec::new();
    for meeting_id in meeting_ids {
        if !seen.insert(meeting_id.as_str()) {
            continue;
        }
        if let Err(error) = export_meeting_to_directory(db, meeting_id, directory, locale, now) {
            failures.push(AutoExportFailure {
                meeting_id: meeting_id.clone(),
                code: error.code().to_string(),
            });
        }
    }
    failures
}
