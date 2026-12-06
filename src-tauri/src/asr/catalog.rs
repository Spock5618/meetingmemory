//! Fixed catalog of downloadable Whisper models and the bundled engine.
//!
//! The catalog is parsed from the embedded runtime manifest. URLs, file names
//! and SHA-256 digests stay in Rust; only safe metadata reaches the WebView.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

use serde::Deserialize;
use sha2::{Digest, Sha256};

const MANIFEST: &str = include_str!("../../../packaging/runtime-assets.json");

/// Provider id stored in `settings.asr_provider` for the local engine.
pub const LOCAL_PROVIDER: &str = "local-whisper";

/// Recommended model on first launch.
pub const DEFAULT_MODEL_ID: &str = "whisper-small";

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrModelDefinition {
    pub id: String,
    pub label: String,
    pub file_name: String,
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub license: String,
    pub languages: Vec<String>,
    pub ram_mb: u32,
    pub speed_rtf: f64,
    pub bundled: bool,
    pub downloadable: bool,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WhisperEngine {
    version: String,
    license: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    whisper: WhisperEngine,
    asr_models: Vec<AsrModelDefinition>,
}

struct Catalog {
    engine_version: String,
    engine_license: String,
    models: Vec<AsrModelDefinition>,
}

static CATALOG: OnceLock<Catalog> = OnceLock::new();

fn catalog() -> &'static Catalog {
    CATALOG.get_or_init(|| {
        let manifest: Manifest =
            serde_json::from_str(MANIFEST).expect("runtime-assets.json must be valid");
        Catalog {
            engine_version: manifest.whisper.version,
            engine_license: manifest.whisper.license,
            models: manifest.asr_models,
        }
    })
}

pub fn models() -> &'static [AsrModelDefinition] {
    &catalog().models
}

pub fn find(id: &str) -> Option<&'static AsrModelDefinition> {
    catalog().models.iter().find(|model| model.id == id)
}

pub fn default_model() -> &'static AsrModelDefinition {
    find(DEFAULT_MODEL_ID).expect("default Whisper model must be in the catalog")
}

pub fn engine_version() -> &'static str {
    &catalog().engine_version
}

pub fn engine_license() -> &'static str {
    &catalog().engine_license
}

/// A model id must be a safe single path component.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

pub fn model_dir(app_data: &Path) -> PathBuf {
    app_data.join("models").join("asr")
}

/// Destination `<app_data>/models/asr/<id>.bin`, or `None` for an unsafe id.
pub fn model_path(app_data: &Path, id: &str) -> Option<PathBuf> {
    if !valid_id(id) {
        return None;
    }
    let directory = model_dir(app_data);
    let path = directory.join(format!("{id}.bin"));
    (path.parent() == Some(directory.as_path())).then_some(path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelState {
    Missing,
    Installed,
    Corrupt,
}

/// Inspect a model without following symlinks. A size mismatch means the file
/// was truncated or replaced; it is treated as corrupt, not installed.
pub fn inspect(app_data: &Path, definition: &AsrModelDefinition) -> (ModelState, Option<PathBuf>) {
    let Some(path) = model_path(app_data, &definition.id) else {
        return (ModelState::Corrupt, None);
    };
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(_) => return (ModelState::Missing, Some(path)),
    };
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return (ModelState::Corrupt, Some(path));
    }
    if metadata.len() != definition.size {
        return (ModelState::Corrupt, Some(path));
    }
    if let Some(marker) = marker_path(app_data, &definition.id)
        && fs::symlink_metadata(&marker).is_ok_and(|metadata| metadata.file_type().is_file())
        && let Ok(cached) = fs::read_to_string(&marker)
        && cached.trim() != marker_stamp(&path, definition)
    {
        return (ModelState::Corrupt, Some(path));
    }
    (ModelState::Installed, Some(path))
}

/// Marker used to cache a successful SHA-256 check next to the model.
pub fn marker_path(app_data: &Path, id: &str) -> Option<PathBuf> {
    if !valid_id(id) {
        return None;
    }
    let directory = model_dir(app_data);
    let path = directory.join(format!("{id}.verified"));
    (path.parent() == Some(directory.as_path())).then_some(path)
}

fn file_hash(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

fn marker_stamp(path: &Path, definition: &AsrModelDefinition) -> String {
    format!(
        "{}:{}:{}",
        definition.size,
        modification_stamp(path),
        definition.sha256
    )
}

/// Write the cache marker after a verified download or test fixture.
pub(crate) fn write_marker(
    app_data: &Path,
    definition: &AsrModelDefinition,
) -> std::io::Result<()> {
    let Some(path) = model_path(app_data, &definition.id) else {
        return Err(std::io::Error::other("invalid model id"));
    };
    let Some(marker) = marker_path(app_data, &definition.id) else {
        return Err(std::io::Error::other("invalid marker id"));
    };
    fs::write(marker, marker_stamp(&path, definition))
}

fn modification_stamp(path: &Path) -> u128 {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0)
}

/// Verify the model SHA-256 before activation. The result is cached in a
/// `<id>.verified` marker keyed by size, mtime and digest, so `settings_view`
/// keeps using the cheap size-only [`inspect`].
pub fn verified_path(
    app_data: &Path,
    definition: &AsrModelDefinition,
) -> (ModelState, Option<PathBuf>) {
    let (state, path) = inspect(app_data, definition);
    if state != ModelState::Installed {
        return (state, path);
    }
    let Some(path) = path else {
        return (ModelState::Corrupt, None);
    };
    let stamp = marker_stamp(&path, definition);
    if let Some(marker) = marker_path(app_data, &definition.id)
        && let Ok(cached) = fs::read_to_string(&marker)
        && cached.trim() == stamp
    {
        return (ModelState::Installed, Some(path));
    }
    match file_hash(&path) {
        Some(digest) if digest == definition.sha256 => {
            let _ = write_marker(app_data, definition);
            (ModelState::Installed, Some(path))
        }
        _ => {
            if let Some(marker) = marker_path(app_data, &definition.id)
                && fs::symlink_metadata(&marker)
                    .is_ok_and(|metadata| metadata.file_type().is_file())
            {
                let _ = fs::remove_file(marker);
            }
            (ModelState::Corrupt, Some(path))
        }
    }
}

/// One resolved model option. `path` never leaves Rust.
#[derive(Clone)]
pub struct AsrModelOption {
    pub definition: &'static AsrModelDefinition,
    pub state: ModelState,
    pub path: Option<PathBuf>,
    pub active: bool,
}

impl AsrModelOption {
    pub fn installed(&self) -> bool {
        self.state == ModelState::Installed
    }

    pub fn corrupt(&self) -> bool {
        self.state == ModelState::Corrupt
    }
}

#[derive(Clone)]
pub struct AsrModelResolution {
    pub models: Vec<AsrModelOption>,
    pub active: Option<&'static AsrModelDefinition>,
}

pub fn resolve(app_data: &Path, active_id: Option<&str>) -> AsrModelResolution {
    let active = active_id.and_then(find);
    let models = models()
        .iter()
        .map(|definition| {
            let (state, path) = inspect(app_data, definition);
            AsrModelOption {
                definition,
                state,
                path,
                active: active.is_some_and(|candidate| candidate.id == definition.id),
            }
        })
        .collect();
    AsrModelResolution { models, active }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn catalog_contains_the_six_supported_models() {
        assert_eq!(models().len(), 6);
        assert_eq!(default_model().id, "whisper-small");
        assert!(find("whisper-large-v3").is_some());
        assert!(find("unknown").is_none());
        assert!(engine_version().starts_with("1.9."));
        for model in models() {
            assert!(model.size > 0);
            assert_eq!(model.sha256.len(), 64);
            assert!(model.url.starts_with("https://"));
            assert!(valid_id(&model.id));
            assert!(!model.bundled);
        }
    }

    #[test]
    fn unsafe_ids_are_rejected() {
        let temp = TempDir::new().expect("temp");
        assert!(model_path(temp.path(), "../escape").is_none());
        assert!(model_path(temp.path(), "").is_none());
        assert!(model_path(temp.path(), "whisper-small").is_some());
    }

    #[test]
    fn state_distinguishes_missing_corrupt_and_installed() {
        let temp = TempDir::new().expect("temp");
        let definition = find("whisper-tiny").expect("tiny");
        assert_eq!(inspect(temp.path(), definition).0, ModelState::Missing);

        let path = model_path(temp.path(), &definition.id).expect("path");
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(&path, b"short").expect("write");
        assert_eq!(inspect(temp.path(), definition).0, ModelState::Corrupt);

        let file = fs::File::create(&path).expect("create");
        file.set_len(definition.size).expect("size");
        drop(file);
        assert_eq!(inspect(temp.path(), definition).0, ModelState::Installed);
    }

    #[test]
    fn stale_marker_marks_the_model_corrupt_without_hashing() {
        let temp = TempDir::new().expect("temp");
        let definition = find("whisper-tiny").expect("tiny");
        let path = model_path(temp.path(), &definition.id).expect("path");
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(&path, b"abc").expect("write");
        let marker = marker_path(temp.path(), &definition.id).expect("marker");
        fs::write(&marker, "wrong:stamp").expect("marker");
        assert_eq!(inspect(temp.path(), definition).0, ModelState::Corrupt);
    }

    #[test]
    fn activation_verifies_sha256_and_caches_the_result() {
        use sha2::{Digest, Sha256};
        let temp = TempDir::new().expect("temp");
        let mut definition = find("whisper-tiny").expect("tiny").clone();
        definition.size = 3;
        definition.sha256 = Sha256::digest(b"abc")
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let path = model_path(temp.path(), &definition.id).expect("path");
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(&path, b"abc").expect("write");

        assert_eq!(
            verified_path(temp.path(), &definition).0,
            ModelState::Installed
        );
        let marker = marker_path(temp.path(), &definition.id).expect("marker");
        assert!(marker.is_file());

        fs::remove_file(&marker).expect("remove marker");
        fs::write(&path, b"abd").expect("corrupt");
        assert_eq!(
            verified_path(temp.path(), &definition).0,
            ModelState::Corrupt
        );
        assert!(!marker.exists());
    }

    #[test]
    fn resolution_marks_the_active_model() {
        let temp = TempDir::new().expect("temp");
        let resolved = resolve(temp.path(), Some("whisper-base"));
        assert_eq!(
            resolved.active.map(|model| model.id.as_str()),
            Some("whisper-base")
        );
        assert!(resolved.models.iter().filter(|model| model.active).count() == 1);
    }
}
