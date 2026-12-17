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
    // Re-validate even though the service already did: the file name must never
    // contain separators, even if a caller bypasses the service.
    validate_meeting_id(meeting_id).map_err(|_| ExportError::InvalidDirectory)?;
    let stem = format!("{meeting_id}.transcript");
    write_stem(directory, &stem, transcript, locale)
}

/// Write both export files under a readable base name chosen by auto-export.
pub fn write_named_pair(
    directory: &Path,
    file_stem: &str,
    transcript: &TranscriptExport,
    locale: ExportLocale,
) -> ExportResult<ExportFiles> {
    if !is_safe_stem(file_stem) {
        return Err(ExportError::InvalidDirectory);
    }
    write_stem(directory, file_stem, transcript, locale)
}

/// Human-readable and stable file stem for automatic folder export:
/// `YYYY-MM-DD HH-MM — <title> — <meeting_id>`.
pub fn readable_file_stem(
    meeting_id: &str,
    started_at: Option<&str>,
    title: Option<&str>,
) -> ExportResult<String> {
    validate_meeting_id(meeting_id).map_err(|_| ExportError::MeetingNotFound)?;
    let date = started_at
        .filter(|value| crate::queue::time::parse_rfc3339_ms(value).is_some())
        .map(|value| format!("{} {}", &value[0..10], value[11..16].replace(':', "-")))
        .unwrap_or_else(|| "Undated".to_string());
    let title = sanitize_title(title);
    Ok(format!("{date} — {title} — {meeting_id}"))
}

fn sanitize_title(title: Option<&str>) -> String {
    let raw = title.unwrap_or("");
    let mut cleaned = String::new();
    let mut last_was_space = true;
    for ch in raw.chars() {
        let rejected =
            ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
        let next = if rejected || ch.is_whitespace() {
            ' '
        } else {
            ch
        };
        if next == ' ' {
            if !last_was_space {
                cleaned.push(' ');
                last_was_space = true;
            }
        } else {
            cleaned.push(next);
            last_was_space = false;
        }
    }
    let trim_edges = |value: &str| {
        value
            .trim_matches(|ch: char| ch == ' ' || ch == '.')
            .to_string()
    };
    let trimmed = trim_edges(&cleaned);
    if trimmed.is_empty() {
        return "Meeting".to_string();
    }
    // Keep the full stem comfortably below common 255-byte file name limits,
    // even for multi-byte titles.
    const MAX_TITLE_CHARS: usize = 80;
    const MAX_TITLE_BYTES: usize = 120;
    let mut limited = String::new();
    for ch in trimmed.chars().take(MAX_TITLE_CHARS) {
        if limited.len() + ch.len_utf8() > MAX_TITLE_BYTES {
            break;
        }
        limited.push(ch);
    }
    let trimmed = trim_edges(&limited);
    if trimmed.is_empty() {
        "Meeting".to_string()
    } else {
        trimmed
    }
}

fn is_safe_stem(stem: &str) -> bool {
    if stem.is_empty() || stem == "." || stem == ".." {
        return false;
    }
    if stem.contains(['/', '\\', '\0']) || stem.chars().any(char::is_control) {
        return false;
    }
    let mut components = Path::new(stem).components();
    matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    )
}

fn write_stem(
    directory: &Path,
    stem: &str,
    transcript: &TranscriptExport,
    locale: ExportLocale,
) -> ExportResult<ExportFiles> {
    let directory = validate_directory(directory)?;
    let json_path = directory.join(format!("{stem}.json"));
    let markdown_path = directory.join(format!("{stem}.md"));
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
