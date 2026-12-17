//! Scan of the user-selected incoming recordings folder (UX-015).
//!
//! Only the selected folder is scanned, without recursion. Files are
//! identified by a content fingerprint: SHA-256 of the whole file up to
//! 2 MiB, otherwise SHA-256 of `size + first 1 MiB + last 1 MiB`. Errors
//! never carry paths in their UI mapping.

use std::fs::{File, read_dir};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::queue::format_rfc3339_ms;

/// Media extensions accepted by the watch scan, lowercase.
pub const SUPPORTED_EXTENSIONS: &[&str] =
    &["mp3", "m4a", "wav", "ogg", "flac", "mp4", "mov", "webm"];
/// Files up to this size are hashed in full.
pub const SMALL_FILE_LIMIT_BYTES: u64 = 2 * 1024 * 1024;
/// Size of the head and tail window hashed for larger files.
pub const EDGE_WINDOW_BYTES: usize = 1024 * 1024;
/// A file must be untouched for this long before it is accepted.
pub const STABILITY_DELAY_MS: i64 = 10_000;

#[derive(Debug, Error)]
pub enum WatchError {
    #[error("watched folder is missing")]
    DirMissing,
    #[error("watched folder is unreadable")]
    DirUnreadable,
    #[error("watched file is missing")]
    FileMissing,
    #[error("watched file is not a regular file")]
    FileNotRegular,
    #[error("watched file changed and must be re-scanned")]
    FileChanged,
    #[error("watched file is outside the watched folder")]
    FileOutsideFolder,
    #[error("watched file is not new")]
    FileNotNew,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// A scanned candidate file, ready for the `watched_files` upsert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFile {
    pub fingerprint: String,
    pub file_name: String,
    pub path: String,
    pub size_bytes: i64,
    pub modified_at: String,
}

/// Process-wide gate: a scan already in progress is skipped, never stacked.
#[derive(Default)]
pub struct ScanGate {
    scanning: AtomicBool,
}

impl ScanGate {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn try_begin(&self) -> Option<ScanGuard<'_>> {
        match self
            .scanning
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => Some(ScanGuard(&self.scanning)),
            Err(_) => None,
        }
    }
}

/// Releases the scan gate on drop.
pub struct ScanGuard<'a>(&'a AtomicBool);

impl Drop for ScanGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Content fingerprint, hex lowercase: whole file up to 2 MiB (inclusive),
/// otherwise `size.to_le_bytes() + first 1 MiB + last 1 MiB`. A file that
/// changes only between the edges keeps the same fingerprint; this is a
/// documented limitation.
pub fn fingerprint(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut hasher = Sha256::new();
    if size <= SMALL_FILE_LIMIT_BYTES {
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
    } else {
        hasher.update(size.to_le_bytes());
        let mut head = vec![0_u8; EDGE_WINDOW_BYTES];
        file.read_exact(&mut head)?;
        hasher.update(&head);
        file.seek(SeekFrom::End(-(EDGE_WINDOW_BYTES as i64)))?;
        let mut tail = vec![0_u8; EDGE_WINDOW_BYTES];
        file.read_exact(&mut tail)?;
        hasher.update(&tail);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Canonicalize the configured folder and verify it is readable.
pub fn validate_directory(dir: &Path) -> Result<PathBuf, WatchError> {
    let metadata = std::fs::metadata(dir).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => WatchError::DirMissing,
        _ => WatchError::DirUnreadable,
    })?;
    if !metadata.is_dir() {
        return Err(WatchError::DirMissing);
    }
    let canonical = dir.canonicalize().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => WatchError::DirMissing,
        _ => WatchError::DirUnreadable,
    })?;
    read_dir(&canonical).map_err(|_| WatchError::DirUnreadable)?;
    Ok(canonical)
}

fn is_candidate_name(name: &str) -> bool {
    if name.starts_with('.') {
        return false;
    }
    let lower = name.to_lowercase();
    if lower.ends_with(".part") || lower.ends_with(".tmp") || lower.ends_with(".crdownload") {
        return false;
    }
    let Some((_, extension)) = lower.rsplit_once('.') else {
        return false;
    };
    SUPPORTED_EXTENSIONS.contains(&extension)
}

/// Scan the folder without recursion; per-file failures skip the file.
pub fn scan_directory(dir: &Path, now_ms: i64) -> Result<Vec<ScannedFile>, WatchError> {
    let canonical = validate_directory(dir)?;
    let mut files = Vec::new();
    for entry in read_dir(&canonical).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => WatchError::DirMissing,
        _ => WatchError::DirUnreadable,
    })? {
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !is_candidate_name(&name) {
            continue;
        }
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        let modified_ms = modified
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        if modified_ms > now_ms.saturating_sub(STABILITY_DELAY_MS) {
            continue;
        }
        let Ok(fingerprint) = fingerprint(&path) else {
            continue;
        };
        files.push(ScannedFile {
            fingerprint,
            file_name: name.into_owned(),
            path: path.to_string_lossy().into_owned(),
            size_bytes: i64::try_from(metadata.len()).unwrap_or(i64::MAX),
            modified_at: format_rfc3339_ms(modified_ms),
        });
    }
    files.sort_by(|left, right| {
        left.file_name
            .cmp(&right.file_name)
            .then_with(|| left.fingerprint.cmp(&right.fingerprint))
    });
    Ok(files)
}

/// Resolve a stored path against the folder; reject symlinks, non-regular
/// files and anything outside the folder.
pub fn resolve_watched_path(dir: &Path, stored_path: &Path) -> Result<PathBuf, WatchError> {
    let canonical_dir = dir.canonicalize().map_err(|_| WatchError::DirMissing)?;
    let metadata = std::fs::symlink_metadata(stored_path).map_err(|_| WatchError::FileMissing)?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return Err(WatchError::FileNotRegular);
    }
    let canonical = stored_path
        .canonicalize()
        .map_err(|_| WatchError::FileMissing)?;
    if !canonical.starts_with(&canonical_dir) {
        return Err(WatchError::FileOutsideFolder);
    }
    Ok(canonical)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn mtime_ms(path: &Path) -> i64 {
        std::fs::metadata(path)
            .expect("metadata")
            .modified()
            .expect("modified")
            .duration_since(UNIX_EPOCH)
            .expect("epoch")
            .as_millis() as i64
    }

    fn max_mtime_ms(paths: &[PathBuf]) -> i64 {
        paths
            .iter()
            .map(|path| mtime_ms(path))
            .max()
            .expect("mtime")
    }

    #[test]
    fn fingerprint_is_stable_across_rename_and_changes_with_content() {
        let directory = tempfile::tempdir().expect("tempdir");
        let first = directory.path().join("call.mp3");
        let second = directory.path().join("renamed.mp3");
        std::fs::write(&first, b"synthetic recording").expect("write");

        let original = fingerprint(&first).expect("fingerprint");
        std::fs::rename(&first, &second).expect("rename");
        assert_eq!(fingerprint(&second).expect("fingerprint"), original);

        std::fs::write(&second, b"synthetic recording!").expect("write");
        assert_ne!(fingerprint(&second).expect("fingerprint"), original);
    }

    #[test]
    fn large_file_fingerprint_uses_size_and_edges() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("large.wav");
        let size = 3 * 1024 * 1024;
        let mut bytes: Vec<u8> = (0..size).map(|index| (index % 251) as u8).collect();
        std::fs::write(&path, &bytes).expect("write");
        let original = fingerprint(&path).expect("fingerprint");

        // Changing only the middle keeps the edges fingerprint by design.
        bytes[size / 2] ^= 0xff;
        std::fs::write(&path, &bytes).expect("write");
        assert_eq!(fingerprint(&path).expect("fingerprint"), original);

        // The first byte is part of the hash.
        bytes[0] ^= 0xff;
        std::fs::write(&path, &bytes).expect("write");
        let head_changed = fingerprint(&path).expect("fingerprint");
        assert_ne!(head_changed, original);

        // The last byte is part of the hash.
        bytes[0] ^= 0xff;
        bytes[size - 1] ^= 0xff;
        std::fs::write(&path, &bytes).expect("write");
        assert_ne!(fingerprint(&path).expect("fingerprint"), head_changed);

        // Size is part of the hash.
        bytes.push(0);
        std::fs::write(&path, &bytes).expect("write");
        assert_ne!(fingerprint(&path).expect("fingerprint"), head_changed);
    }

    #[test]
    fn scan_filters_extensions_hidden_temporary_directories_and_symlinks() {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        let valid = [
            root.join("call.mp3"),
            root.join("CALL.M4A"),
            root.join("talk.wav"),
        ];
        for path in &valid {
            std::fs::write(path, b"synthetic").expect("write");
        }
        let skipped = [
            root.join("notes.txt"),
            root.join("noext"),
            root.join(".hidden.mp3"),
            root.join("call.mp3.part"),
            root.join("call.mp3.tmp"),
            root.join("call.mp3.crdownload"),
        ];
        for path in &skipped {
            std::fs::write(path, b"synthetic").expect("write");
        }
        std::fs::create_dir(root.join("folder.mp3")).expect("dir");
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("call.mp3"), root.join("link.mp3")).expect("symlink");

        let now_ms = max_mtime_ms(&valid) + STABILITY_DELAY_MS + 1_000;
        let scanned = scan_directory(root, now_ms).expect("scan");
        let names: Vec<&str> = scanned.iter().map(|file| file.file_name.as_str()).collect();
        assert_eq!(names, vec!["CALL.M4A", "call.mp3", "talk.wav"]);
        for file in &scanned {
            assert!(file.path.starts_with(&root.to_string_lossy().to_string()));
            assert_eq!(file.size_bytes, 9);
        }
    }

    #[test]
    fn scan_skips_files_modified_less_than_ten_seconds_ago() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("fresh.mp3");
        std::fs::write(&path, b"synthetic").expect("write");
        let modified = mtime_ms(&path);

        assert!(
            scan_directory(directory.path(), modified)
                .expect("scan")
                .is_empty()
        );
        assert!(
            scan_directory(directory.path(), modified + STABILITY_DELAY_MS - 1)
                .expect("scan")
                .is_empty()
        );
        assert_eq!(
            scan_directory(directory.path(), modified + STABILITY_DELAY_MS)
                .expect("scan")
                .len(),
            1
        );
    }

    #[test]
    fn scan_skips_subdirectories_and_missing_dirs() {
        let directory = tempfile::tempdir().expect("tempdir");
        let nested = directory.path().join("nested");
        std::fs::create_dir(&nested).expect("dir");
        std::fs::write(nested.join("inside.mp3"), b"synthetic").expect("write");
        let now_ms = mtime_ms(&nested.join("inside.mp3")) + STABILITY_DELAY_MS + 1_000;
        assert!(
            scan_directory(directory.path(), now_ms)
                .expect("scan")
                .is_empty()
        );
        assert!(matches!(
            scan_directory(&directory.path().join("missing"), now_ms),
            Err(WatchError::DirMissing)
        ));
    }

    #[test]
    fn validate_directory_rejects_missing_and_files() {
        let directory = tempfile::tempdir().expect("tempdir");
        assert!(matches!(
            validate_directory(&directory.path().join("missing")),
            Err(WatchError::DirMissing)
        ));
        let file = directory.path().join("plain.txt");
        std::fs::write(&file, b"synthetic").expect("write");
        assert!(matches!(
            validate_directory(&file),
            Err(WatchError::DirMissing)
        ));
        assert!(validate_directory(directory.path()).is_ok());
    }

    #[test]
    fn resolve_watched_path_rejects_outside_symlinks_and_missing() {
        let directory = tempfile::tempdir().expect("tempdir");
        let other = tempfile::tempdir().expect("tempdir");
        let inside = directory.path().join("call.mp3");
        std::fs::write(&inside, b"synthetic").expect("write");
        let outside = other.path().join("outside.mp3");
        std::fs::write(&outside, b"synthetic").expect("write");

        let resolved =
            resolve_watched_path(directory.path(), &inside).expect("inside file resolves");
        assert_eq!(resolved, inside.canonicalize().expect("canonical"));
        assert!(matches!(
            resolve_watched_path(directory.path(), &outside),
            Err(WatchError::FileOutsideFolder)
        ));
        assert!(matches!(
            resolve_watched_path(directory.path(), &directory.path().join("missing.mp3")),
            Err(WatchError::FileMissing)
        ));
        assert!(matches!(
            resolve_watched_path(directory.path(), directory.path()),
            Err(WatchError::FileNotRegular)
        ));
        #[cfg(unix)]
        {
            let link = directory.path().join("link.mp3");
            std::os::unix::fs::symlink(&inside, &link).expect("symlink");
            assert!(matches!(
                resolve_watched_path(directory.path(), &link),
                Err(WatchError::FileNotRegular)
            ));
        }
    }

    #[test]
    fn scan_gate_prevents_overlapping_scans() {
        let gate = ScanGate::new();
        let first = gate.try_begin().expect("first guard");
        assert!(gate.try_begin().is_none());
        drop(first);
        assert!(gate.try_begin().is_some());
    }

    #[test]
    fn supported_extensions_match_the_import_dialog() {
        assert_eq!(
            SUPPORTED_EXTENSIONS,
            &["mp3", "m4a", "wav", "ogg", "flac", "mp4", "mov", "webm"]
        );
        let _ = SystemTime::now();
    }
}
