//! Safe file operations inside the app-data `audio/` directory.
//!
//! Deleting a meeting's audio never trusts `meetings.audio_path`: the path is
//! rebuilt from the validated meeting ID. Only regular files are removed;
//! symlinks, directories, unknown names, and nested paths are left alone.

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::db::codec::validate_meeting_id;

use super::PARTIAL_MAX_AGE_MS;
use super::error::{RetentionError, RetentionResult};

/// Outcome of removing one meeting's normalized WAV.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    Deleted,
    Missing,
    Skipped,
}

/// Remove `<audio_dir>/<meeting_id>.wav` after validating the ID and file type.
pub fn remove_audio_file(audio_dir: &Path, meeting_id: &str) -> RetentionResult<Removal> {
    if validate_meeting_id(meeting_id).is_err() {
        return Err(RetentionError::InvalidMeetingId);
    }
    let path = audio_dir.join(format!("{meeting_id}.wav"));
    if path.parent() != Some(audio_dir) {
        return Ok(Removal::Skipped);
    }
    remove_regular_file(&path)
}

fn remove_regular_file(path: &Path) -> RetentionResult<Removal> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => match fs::remove_file(path) {
            Ok(()) => Ok(Removal::Deleted),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Removal::Missing),
            Err(_) => Err(RetentionError::FileIo),
        },
        Ok(_) => Ok(Removal::Skipped),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Removal::Missing),
        Err(_) => Err(RetentionError::FileIo),
    }
}

/// Counts produced by scanning the audio directory.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileScanReport {
    pub orphans_removed: usize,
    pub partials_removed: usize,
    pub failed: usize,
}

/// Remove orphaned `<id>.wav` files and stale `<id>.wav.part` leftovers.
///
/// `referenced` maps every known meeting ID to whether `audio_path` is set.
/// Symlinks, directories, unknown names, and nested entries are ignored.
pub(crate) fn cleanup_audio_dir(
    audio_dir: &Path,
    referenced: &HashMap<String, bool>,
    now_ms: i64,
) -> FileScanReport {
    let mut report = FileScanReport::default();
    let entries = match fs::read_dir(audio_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return report,
        Err(_) => {
            report.failed += 1;
            return report;
        }
    };

    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                report.failed += 1;
                continue;
            }
        };
        let name = match entry.file_name().into_string() {
            Ok(name) => name,
            Err(_) => continue,
        };
        let metadata = match fs::symlink_metadata(entry.path()) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(_) => {
                report.failed += 1;
                continue;
            }
        };
        if !metadata.file_type().is_file() {
            continue;
        }

        if let Some(stem) = name.strip_suffix(".wav.part") {
            if validate_meeting_id(stem).is_ok() && is_expired(&metadata, now_ms) {
                match fs::remove_file(entry.path()) {
                    Ok(()) => report.partials_removed += 1,
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(_) => report.failed += 1,
                }
            }
            continue;
        }

        if let Some(stem) = name.strip_suffix(".wav")
            && validate_meeting_id(stem).is_ok()
        {
            let has_reference = referenced.get(stem).copied().unwrap_or(false);
            if !has_reference {
                match fs::remove_file(entry.path()) {
                    Ok(()) => report.orphans_removed += 1,
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(_) => report.failed += 1,
                }
            }
        }
    }

    report
}

fn is_expired(metadata: &fs::Metadata, now_ms: i64) -> bool {
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    let Ok(since_epoch) = modified.duration_since(UNIX_EPOCH) else {
        return false;
    };
    let modified_ms = i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX);
    is_expired_ms(modified_ms, now_ms)
}

pub(super) fn is_expired_ms(modified_ms: i64, now_ms: i64) -> bool {
    now_ms.saturating_sub(modified_ms) > PARTIAL_MAX_AGE_MS
}
