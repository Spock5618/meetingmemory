//! Explicit, user-initiated download of optional speaker-embedding models.
//!
//! The WebView only sends a model id. URLs, sizes and SHA-256 digests live in
//! the embedded runtime manifest and never leave Rust. Downloads are written
//! to a `.part` file, hashed incrementally, fsynced and renamed atomically.
//! Errors carry only a stable code.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

const MANIFEST: &str = include_str!("../../../packaging/runtime-assets.json");
const MAX_REDIRECTS: usize = 3;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(900);
const PROGRESS_STEP_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestModel {
    id: String,
    file_name: String,
    bundled: bool,
    downloadable: bool,
    url: String,
    file_sha256: String,
    file_size: u64,
    license_url: String,
}

#[derive(Deserialize)]
struct Manifest {
    models: Vec<ManifestModel>,
}

static MODELS: OnceLock<Vec<ManifestModel>> = OnceLock::new();

fn models() -> &'static [ManifestModel] {
    MODELS.get_or_init(|| {
        serde_json::from_str::<Manifest>(MANIFEST)
            .map(|manifest| manifest.models)
            .unwrap_or_default()
    })
}

/// Find one model in the embedded runtime manifest.
fn manifest_model(id: &str) -> Option<&'static ManifestModel> {
    models().iter().find(|model| model.id == id)
}

/// Expected download size for a model, suitable for a safe DTO.
pub fn expected_size(id: &str) -> Option<u64> {
    manifest_model(id).map(|model| model.file_size)
}

/// License URL for a model, suitable for a safe DTO.
pub fn license_url(id: &str) -> Option<&'static str> {
    manifest_model(id).map(|model| model.license_url.as_str())
}

/// Stable download errors. No variant carries a URL, path or response body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ModelDownloadError {
    #[error("the model is already installed")]
    AlreadyInstalled,
    #[error("the model cannot be downloaded")]
    NotDownloadable,
    #[error("a download is already in progress")]
    InProgress,
    #[error("the download was cancelled")]
    Cancelled,
    #[error("the downloaded model has the wrong checksum")]
    ChecksumMismatch,
    #[error("the model could not be downloaded")]
    Failed,
}

impl ModelDownloadError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::AlreadyInstalled => "model_already_installed",
            Self::NotDownloadable => "model_not_downloadable",
            Self::InProgress => "model_download_in_progress",
            Self::Cancelled => "model_download_cancelled",
            Self::ChecksumMismatch => "model_checksum_mismatch",
            Self::Failed => "model_download_failed",
        }
    }
}

/// Progress event sent over a Tauri channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum DownloadEvent {
    Started { total: u64 },
    Progress { downloaded: u64, total: u64 },
    Finished { size: u64 },
}

/// One active download per model id.
#[derive(Debug, Default)]
pub struct DownloadRegistry {
    active: Mutex<BTreeMap<String, Arc<AtomicBool>>>,
}

impl DownloadRegistry {
    pub fn begin(self: &Arc<Self>, id: &str) -> Option<DownloadGuard> {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if active.contains_key(id) {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        active.insert(id.to_string(), cancel.clone());
        Some(DownloadGuard {
            registry: Arc::clone(self),
            id: id.to_string(),
            cancel,
        })
    }

    pub fn cancel(&self, id: &str) -> bool {
        let active = self
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        match active.get(id) {
            Some(token) => {
                token.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    pub fn is_active(&self, id: &str) -> bool {
        self.active
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .contains_key(id)
    }
}

/// RAII guard that removes the active marker when a download ends.
pub struct DownloadGuard {
    registry: Arc<DownloadRegistry>,
    id: String,
    cancel: Arc<AtomicBool>,
}

impl DownloadGuard {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        let mut active = self
            .registry
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        active.remove(&self.id);
    }
}

fn safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

fn models_dir(app_data: &Path) -> PathBuf {
    app_data.join("models")
}

/// Resolve a model destination and reject paths outside `<app_data>/models`.
fn model_path(app_data: &Path, model: &ManifestModel) -> Option<PathBuf> {
    if !safe_file_name(&model.file_name) {
        return None;
    }
    let directory = models_dir(app_data);
    let path = directory.join(&model.file_name);
    (path.parent() == Some(directory.as_path())).then_some(path)
}

fn inspect_regular(path: &Path) -> Option<u64> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() || metadata.len() == 0 {
        return None;
    }
    Some(metadata.len())
}

/// Purely resolve whether the model already exists in app data.
fn installed_in_app_data(app_data: &Path, model: &ManifestModel) -> bool {
    model_path(app_data, model).is_some_and(|path| inspect_regular(&path).is_some())
}

fn validate_url(url: &str) -> Result<reqwest::Url, ModelDownloadError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| ModelDownloadError::Failed)?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err(ModelDownloadError::Failed);
    }
    Ok(parsed)
}

fn sha_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn remove_part(part: &Path) {
    if let Ok(metadata) = fs::symlink_metadata(part)
        && metadata.file_type().is_file()
    {
        let _ = fs::remove_file(part);
    }
}

/// Verify a completed `.part` file and rename it into place without
/// overwriting an existing valid model.
pub fn finalize_download(
    part: &Path,
    destination: &Path,
    expected_sha256: &str,
    expected_size: u64,
) -> Result<u64, ModelDownloadError> {
    let metadata = fs::symlink_metadata(part).map_err(|_| ModelDownloadError::Failed)?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        remove_part(part);
        return Err(ModelDownloadError::Failed);
    }
    let bytes = fs::read(part).map_err(|_| {
        remove_part(part);
        ModelDownloadError::Failed
    })?;
    if bytes.len() as u64 != expected_size || sha_hex(&bytes) != expected_sha256 {
        remove_part(part);
        return Err(ModelDownloadError::ChecksumMismatch);
    }
    if fs::symlink_metadata(destination).is_ok() {
        remove_part(part);
        return Err(ModelDownloadError::AlreadyInstalled);
    }
    if fs::rename(part, destination).is_err() {
        remove_part(part);
        return Err(ModelDownloadError::Failed);
    }
    Ok(expected_size)
}

fn open_part(part: &Path) -> Result<File, ModelDownloadError> {
    if let Ok(metadata) = fs::symlink_metadata(part) {
        if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
            return Err(ModelDownloadError::Failed);
        }
        fs::remove_file(part).map_err(|_| ModelDownloadError::Failed)?;
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(part)
        .map_err(|_| ModelDownloadError::Failed)
}

/// Download one optional model. The callback receives progress events; it is
/// called on the async task and must not block.
pub async fn download<F>(
    registry: Arc<DownloadRegistry>,
    app_data: &Path,
    id: &str,
    on_event: F,
) -> Result<u64, ModelDownloadError>
where
    F: Fn(DownloadEvent) + Send + Sync,
{
    let model = manifest_model(id).ok_or(ModelDownloadError::NotDownloadable)?;
    if model.bundled || installed_in_app_data(app_data, model) {
        return Err(ModelDownloadError::AlreadyInstalled);
    }
    if !model.downloadable {
        return Err(ModelDownloadError::NotDownloadable);
    }
    let url = validate_url(&model.url)?;
    let destination = model_path(app_data, model).ok_or(ModelDownloadError::Failed)?;
    if fs::symlink_metadata(&destination).is_ok() {
        return Err(ModelDownloadError::AlreadyInstalled);
    }
    let guard = registry.begin(id).ok_or(ModelDownloadError::InProgress)?;

    let directory = models_dir(app_data);
    fs::create_dir_all(&directory).map_err(|_| ModelDownloadError::Failed)?;
    let part = destination.with_extension(format!(
        "{}.part",
        destination
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("part")
    ));

    let result = download_inner(&url, model, &part, &destination, &guard, &on_event).await;
    if result.is_err() {
        remove_part(&part);
    }
    result
}

async fn download_inner<F>(
    url: &reqwest::Url,
    model: &'static ManifestModel,
    part: &Path,
    destination: &Path,
    guard: &DownloadGuard,
    on_event: &F,
) -> Result<u64, ModelDownloadError>
where
    F: Fn(DownloadEvent) + Send + Sync,
{
    // `reqwest` is built with `rustls-no-provider`; reuse the same ring
    // provider installation as the ASR client.
    crate::asr::install_crypto_provider();
    let redirect = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            attempt.stop()
        } else if attempt.url().scheme() == "https" {
            attempt.follow()
        } else {
            attempt.error("insecure redirect")
        }
    });
    let client = reqwest::Client::builder()
        .redirect(redirect)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|_| ModelDownloadError::Failed)?;
    let mut response = client
        .get(url.clone())
        .send()
        .await
        .map_err(|_| ModelDownloadError::Failed)?;
    if !response.status().is_success() {
        return Err(ModelDownloadError::Failed);
    }
    if let Some(length) = response.content_length()
        && length > model.file_size
    {
        return Err(ModelDownloadError::ChecksumMismatch);
    }

    let file = open_part(part)?;
    let mut writer = BufWriter::new(file);
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut reported: u64 = 0;
    on_event(DownloadEvent::Started {
        total: model.file_size,
    });

    loop {
        if guard.cancelled() {
            return Err(ModelDownloadError::Cancelled);
        }
        let chunk = match response.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(_) => return Err(ModelDownloadError::Failed),
        };
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > model.file_size {
            return Err(ModelDownloadError::ChecksumMismatch);
        }
        hasher.update(&chunk);
        writer
            .write_all(&chunk)
            .map_err(|_| ModelDownloadError::Failed)?;
        if downloaded == model.file_size || downloaded - reported >= PROGRESS_STEP_BYTES {
            reported = downloaded;
            on_event(DownloadEvent::Progress {
                downloaded,
                total: model.file_size,
            });
        }
    }

    writer.flush().map_err(|_| ModelDownloadError::Failed)?;
    let file = writer
        .into_inner()
        .map_err(|_| ModelDownloadError::Failed)?;
    file.sync_all().map_err(|_| ModelDownloadError::Failed)?;
    drop(file);

    let digest: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if downloaded != model.file_size || digest != model.file_sha256 {
        return Err(ModelDownloadError::ChecksumMismatch);
    }
    if guard.cancelled() {
        return Err(ModelDownloadError::Cancelled);
    }

    let size = finalize_download(part, destination, &model.file_sha256, model.file_size)?;
    on_event(DownloadEvent::Finished { size });
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn model(id: &str) -> &'static ManifestModel {
        manifest_model(id).expect("model")
    }

    #[test]
    fn manifest_contains_bundled_and_downloadable_models() {
        let segmentation = model("pyannote-segmentation-3.0");
        assert!(segmentation.bundled);
        assert!(!segmentation.downloadable);
        assert_eq!(segmentation.file_name, "pyannote-segmentation-3.0.onnx");

        let campplus = model("campplus-en-voxceleb");
        assert!(!campplus.bundled);
        assert!(campplus.downloadable);
        assert_eq!(expected_size(&campplus.id), Some(campplus.file_size));
        assert!(license_url(&campplus.id).unwrap().starts_with("https://"));
        assert!(manifest_model("unknown").is_none());
    }

    #[test]
    fn optional_model_has_a_pinned_https_url() {
        let campplus = model("campplus-en-voxceleb");
        let url = validate_url(&campplus.url).expect("url");
        assert_eq!(url.scheme(), "https");
        assert!(validate_url("http://example.test/model.onnx").is_err());
        assert!(validate_url("https://user:pass@example.test/model.onnx").is_err());
    }

    #[test]
    fn existing_models_are_not_overwritten() {
        let temp = TempDir::new().expect("temp");
        let app_data = temp.path();
        let campplus = model("campplus-en-voxceleb");
        let destination = model_path(app_data, campplus).expect("path");
        fs::create_dir_all(destination.parent().expect("parent")).expect("dir");
        fs::write(&destination, b"existing model").expect("write");

        assert!(installed_in_app_data(app_data, campplus));
        let part = destination.with_extension("onnx.part");
        fs::write(&part, b"new model").expect("part");
        let error = finalize_download(&part, &destination, &sha_hex(b"new model"), 9)
            .expect_err("must not overwrite");
        assert_eq!(error, ModelDownloadError::AlreadyInstalled);
        assert_eq!(fs::read(&destination).expect("read"), b"existing model");
        assert!(!part.exists());
    }

    #[test]
    fn checksum_mismatch_removes_the_partial_file() {
        let temp = TempDir::new().expect("temp");
        let part = temp.path().join("model.onnx.part");
        let destination = temp.path().join("model.onnx");
        fs::write(&part, b"wrong bytes").expect("write");
        let error =
            finalize_download(&part, &destination, &"0".repeat(64), 11).expect_err("mismatch");
        assert_eq!(error, ModelDownloadError::ChecksumMismatch);
        assert!(!part.exists());
        assert!(!destination.exists());
    }

    #[test]
    fn missing_checksums_and_sizes_are_rejected() {
        let temp = TempDir::new().expect("temp");
        let part = temp.path().join("model.onnx.part");
        let destination = temp.path().join("model.onnx");
        fs::write(&part, b"abc").expect("write");
        assert_eq!(
            finalize_download(&part, &destination, &sha_hex(b"abc"), 4).expect_err("size"),
            ModelDownloadError::ChecksumMismatch
        );
        assert!(!part.exists());
    }

    #[test]
    fn symlinks_and_directories_are_not_models() {
        let temp = TempDir::new().expect("temp");
        let app_data = temp.path();
        let campplus = model("campplus-en-voxceleb");
        let destination = model_path(app_data, campplus).expect("path");
        fs::create_dir_all(destination.parent().expect("parent")).expect("dir");
        fs::create_dir(&destination).expect("dir model");
        assert!(!installed_in_app_data(app_data, campplus));

        fs::remove_dir(&destination).expect("remove dir");
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let target = temp.path().join("target.onnx");
            fs::write(&target, b"x").expect("target");
            symlink(&target, &destination).expect("symlink");
            assert!(!installed_in_app_data(app_data, campplus));
        }
    }

    #[test]
    fn paths_stay_inside_app_data_models() {
        let temp = TempDir::new().expect("temp");
        let campplus = model("campplus-en-voxceleb");
        let path = model_path(temp.path(), campplus).expect("path");
        assert_eq!(path.parent(), Some(temp.path().join("models").as_path()));
        let mut bad = campplus.clone();
        bad.file_name = "../escape.onnx".to_string();
        assert!(model_path(temp.path(), &bad).is_none());
    }

    #[test]
    fn registry_allows_one_download_and_cancel() {
        let registry = Arc::new(DownloadRegistry::default());
        let guard = registry.begin("campplus-en-voxceleb").expect("begin");
        assert!(registry.is_active("campplus-en-voxceleb"));
        assert!(registry.begin("campplus-en-voxceleb").is_none());
        assert!(registry.cancel("campplus-en-voxceleb"));
        assert!(guard.cancelled());
        drop(guard);
        assert!(!registry.is_active("campplus-en-voxceleb"));
    }

    #[tokio::test]
    async fn unknown_and_bundled_models_are_rejected_without_network() {
        let temp = TempDir::new().expect("temp");
        let registry = Arc::new(DownloadRegistry::default());
        let error = download(Arc::clone(&registry), temp.path(), "unknown", |_| {})
            .await
            .expect_err("unknown id");
        assert_eq!(error, ModelDownloadError::NotDownloadable);

        let error = download(
            Arc::clone(&registry),
            temp.path(),
            "pyannote-segmentation-3.0",
            |_| {},
        )
        .await
        .expect_err("bundled model");
        assert_eq!(error, ModelDownloadError::AlreadyInstalled);
    }

    #[tokio::test]
    async fn a_second_download_for_the_same_id_is_rejected() {
        let temp = TempDir::new().expect("temp");
        let registry = Arc::new(DownloadRegistry::default());
        let guard = registry.begin("campplus-en-voxceleb").expect("begin");
        let error = download(
            Arc::clone(&registry),
            temp.path(),
            "campplus-en-voxceleb",
            |_| {},
        )
        .await
        .expect_err("in progress");
        assert_eq!(error, ModelDownloadError::InProgress);
        drop(guard);
    }

    #[test]
    fn errors_and_debug_do_not_expose_urls_or_paths() {
        for error in [
            ModelDownloadError::AlreadyInstalled,
            ModelDownloadError::NotDownloadable,
            ModelDownloadError::InProgress,
            ModelDownloadError::Cancelled,
            ModelDownloadError::ChecksumMismatch,
            ModelDownloadError::Failed,
        ] {
            let text = format!("{error:?} {error}");
            assert!(!text.contains("https"));
            assert!(!text.contains('/'));
            assert!(!text.contains("\\"));
            assert!(error.code().starts_with("model_"));
        }
    }
}
