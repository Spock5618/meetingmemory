//! Directory validation and atomic-ish pair writing.
//!
//! Both files are prepared in memory and written to `.part` siblings first.
//! A failed export removes the temporary files and never returns an absolute
//! path to the caller.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::db::codec::validate_meeting_id;

use super::ExportLocale;
use super::error::{ExportError, ExportResult};
use super::markdown::render_markdown;
use super::transcript::TranscriptExport;

/// File names returned to the command layer. Only the names, never paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFiles {
    pub json_file: String,
    pub markdown_file: String,
}

/// Resolve a user-selected directory, rejecting missing paths and non-folders.
pub fn validate_directory(path: &Path) -> ExportResult<PathBuf> {
    let metadata = fs::metadata(path).map_err(|_| ExportError::InvalidDirectory)?;
    if !metadata.is_dir() {
        return Err(ExportError::InvalidDirectory);
    }
    fs::canonicalize(path).map_err(|_| ExportError::InvalidDirectory)
}

/// Write both export files into an already selected directory.
pub fn write_pair(
    directory: &Path,
    meeting_id: &str,
    transcript: &TranscriptExport,
    locale: ExportLocale,
) -> ExportResult<ExportFiles> {
    let directory = validate_directory(directory)?;
    let json_path = target_path(&directory, meeting_id, "json")?;
    let markdown_path = target_path(&directory, meeting_id, "md")?;
    ensure_target_is_regular_file(&json_path)?;
    ensure_target_is_regular_file(&markdown_path)?;

    let mut json = serde_json::to_vec_pretty(transcript).map_err(|_| ExportError::WriteFailed)?;
    json.push(b'\n');
    let markdown = render_markdown(transcript, locale).into_bytes();

    let json_part = part_path(&json_path);
    let markdown_part = part_path(&markdown_path);

    let result = (|| -> ExportResult<()> {
        write_part(&json_part, &json)?;
        write_part(&markdown_part, &markdown)?;
        replace(&json_part, &json_path)?;
        replace(&markdown_part, &markdown_path)?;
        Ok(())
    })();

    if let Err(error) = result {
        let _ = fs::remove_file(&json_part);
        let _ = fs::remove_file(&markdown_part);
        return Err(error);
    }

    Ok(ExportFiles {
        json_file: file_name(&json_path)?,
        markdown_file: file_name(&markdown_path)?,
    })
}

fn target_path(directory: &Path, meeting_id: &str, extension: &str) -> ExportResult<PathBuf> {
    // Re-validate even though the service already did: the file name must never
    // contain separators, even if a caller bypasses the service.
    validate_meeting_id(meeting_id).map_err(|_| ExportError::InvalidDirectory)?;
    Ok(directory.join(format!("{meeting_id}.transcript.{extension}")))
}

fn ensure_target_is_regular_file(path: &Path) -> ExportResult<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            let file_type = metadata.file_type();
            if file_type.is_symlink() || file_type.is_dir() || !file_type.is_file() {
                return Err(ExportError::InvalidDirectory);
            }
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ExportError::InvalidDirectory),
    }
}

fn part_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    path.with_file_name(name)
}

fn write_part(path: &Path, bytes: &[u8]) -> ExportResult<()> {
    let mut file = File::create(path).map_err(|_| ExportError::WriteFailed)?;
    file.write_all(bytes)
        .map_err(|_| ExportError::WriteFailed)?;
    // Durability is best effort; the rename is the important step.
    let _ = file.sync_all();
    Ok(())
}

fn replace(part: &Path, target: &Path) -> ExportResult<()> {
    #[cfg(windows)]
    {
        if target.exists() {
            fs::remove_file(target).map_err(|_| ExportError::WriteFailed)?;
        }
    }
    fs::rename(part, target).map_err(|_| ExportError::WriteFailed)
}

fn file_name(path: &Path) -> ExportResult<String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .ok_or(ExportError::WriteFailed)
}
