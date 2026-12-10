//! Voice-example files: `<app-data>/voices/<person_id>/manifest.json` and
//! `<example_id>.wav`.
//!
//! A manifest is versioned JSON and never stores embeddings. The SQLite schema
//! is deliberately unchanged: examples belong to a **Человек**, survive audio
//! retention and meeting deletion, and are removed with the person.

mod create;
mod error;
mod manifest;
mod select;
mod wav;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use crate::db::codec::validate_meeting_id;

pub use create::{
    create_for_meeting, ensure_for_person, merge_people_dirs, prune_meeting_clusters,
};
pub use error::{VoiceExamplesError, VoiceExamplesResult};
pub use manifest::{MANIFEST_VERSION, VoiceExample, VoiceExampleCategory, VoiceExamplesManifest};
pub use select::{
    Candidate, best_candidates, best_candidates_with_blocks, blocked_intervals,
    category_for_quality, clean_window, clean_window_with_blocks,
};
pub use wav::slice_wav;

/// Longest stored example, in milliseconds.
pub const EXAMPLE_MAX_MS: i64 = 8_000;
/// Shortest clean continuous fragment accepted as an example.
pub const EXAMPLE_MIN_MS: i64 = 3_000;

pub const EXCELLENT_MIN_QUALITY: f64 = 0.75;
pub const GOOD_MIN_QUALITY: f64 = 0.55;

/// Validate the canonical `spk_XXXX` person ID before it becomes a directory
/// name. This is the only user/database value used in a filesystem path.
pub fn validate_person_id(person_id: &str) -> VoiceExamplesResult<()> {
    let valid = person_id.len() >= 8
        && person_id.starts_with("spk_")
        && person_id[4..].len() >= 4
        && person_id[4..].chars().all(|value| value.is_ascii_digit());
    if valid {
        Ok(())
    } else {
        Err(VoiceExamplesError::InvalidPersonId)
    }
}

pub fn voices_root(base_dir: &Path) -> PathBuf {
    base_dir.join("voices")
}

pub fn person_dir(base_dir: &Path, person_id: &str) -> VoiceExamplesResult<PathBuf> {
    validate_person_id(person_id)?;
    Ok(voices_root(base_dir).join(person_id))
}

fn manifest_path(dir: &Path) -> PathBuf {
    dir.join("manifest.json")
}

fn ensure_person_dir(dir: &Path) -> VoiceExamplesResult<()> {
    fs::create_dir_all(dir)?;
    let metadata = fs::symlink_metadata(dir)?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        return Err(VoiceExamplesError::UnsafePath);
    }
    Ok(())
}

/// `Ok(true)` when the directory exists as a real directory, `Ok(false)` when
/// it is missing, and an error for a symlink or a non-directory.
fn check_person_dir(dir: &Path) -> VoiceExamplesResult<bool> {
    match fs::symlink_metadata(dir) {
        Ok(metadata) if metadata.file_type().is_dir() && !metadata.file_type().is_symlink() => {
            Ok(true)
        }
        Ok(_) => Err(VoiceExamplesError::UnsafePath),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Read the manifest of a person. A missing manifest is an empty list.
///
/// A broken manifest is an error for callers that can repair it; UI reads map
/// it to an empty list so a corrupted file cannot break the person card.
pub fn load_manifest(
    base_dir: &Path,
    person_id: &str,
) -> VoiceExamplesResult<VoiceExamplesManifest> {
    let dir = person_dir(base_dir, person_id)?;
    if !check_person_dir(&dir)? {
        return Ok(VoiceExamplesManifest::default());
    }
    let path = manifest_path(&dir);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(VoiceExamplesManifest::default());
        }
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return Err(VoiceExamplesError::UnsafePath);
    }
    let text = fs::read_to_string(&path)?;
    let manifest: VoiceExamplesManifest =
        serde_json::from_str(&text).map_err(|_| VoiceExamplesError::InvalidManifest)?;
    if manifest.version != MANIFEST_VERSION {
        return Err(VoiceExamplesError::InvalidManifest);
    }
    let mut examples: Vec<VoiceExample> = manifest
        .examples
        .into_iter()
        .filter(|example| example.is_safe())
        .collect();
    examples.sort_by_key(|example| example.category.order());
    examples.dedup_by_key(|example| example.category);
    Ok(VoiceExamplesManifest {
        version: MANIFEST_VERSION,
        examples,
    })
}

/// Atomically write the manifest: `.part` + rename inside the person directory.
pub fn save_manifest(
    base_dir: &Path,
    person_id: &str,
    manifest: &VoiceExamplesManifest,
) -> VoiceExamplesResult<()> {
    let dir = person_dir(base_dir, person_id)?;
    ensure_person_dir(&dir)?;
    let mut examples: Vec<VoiceExample> = manifest
        .examples
        .iter()
        .filter(|example| example.is_safe())
        .cloned()
        .collect();
    examples.sort_by_key(|example| example.category.order());
    examples.dedup_by_key(|example| example.category);
    let value = VoiceExamplesManifest {
        version: MANIFEST_VERSION,
        examples,
    };
    let bytes =
        serde_json::to_vec_pretty(&value).map_err(|_| VoiceExamplesError::InvalidManifest)?;
    let temporary = dir.join("manifest.json.part");
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, manifest_path(&dir))?;
    Ok(())
}

/// Safe absolute path of an example file, or `None` when it is missing, is a
/// symlink or is not a regular file.
pub fn example_path(
    base_dir: &Path,
    person_id: &str,
    example: &VoiceExample,
) -> VoiceExamplesResult<Option<PathBuf>> {
    if !example.is_safe() {
        return Ok(None);
    }
    let dir = person_dir(base_dir, person_id)?;
    if !check_person_dir(&dir)? {
        return Ok(None);
    }
    let path = dir.join(&example.file);
    if path.parent() != Some(dir.as_path()) {
        return Ok(None);
    }
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() && !metadata.file_type().is_symlink() => {
            Ok(Some(path))
        }
        _ => Ok(None),
    }
}

/// Resolve a user-facing example ID to a playable regular file inside the
/// validated person directory. The manifest is the only source of file names.
pub fn example_source(
    base_dir: &Path,
    person_id: &str,
    example_id: &str,
) -> VoiceExamplesResult<Option<PathBuf>> {
    let manifest = load_manifest(base_dir, person_id)?;
    let Some(example) = manifest
        .examples
        .iter()
        .find(|example| example.id == example_id)
    else {
        return Ok(None);
    };
    example_path(base_dir, person_id, example)
}

/// Remove every stored example of a person. Missing directories are ignored;
/// symlinks are never followed.
pub fn remove_person_dir(base_dir: &Path, person_id: &str) -> VoiceExamplesResult<()> {
    let dir = person_dir(base_dir, person_id)?;
    match fs::symlink_metadata(&dir) {
        Ok(metadata) if metadata.file_type().is_dir() && !metadata.file_type().is_symlink() => {
            fs::remove_dir_all(&dir)?;
            Ok(())
        }
        Ok(_) => Err(VoiceExamplesError::UnsafePath),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn valid_meeting_id(meeting_id: &str) -> bool {
    validate_meeting_id(meeting_id).is_ok()
}
