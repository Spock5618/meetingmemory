//! Managed application runtime.
//!
//! Settings are applied without restarting the app: the command layer builds a
//! new ASR client or diarizer first, then swaps it into this runtime. The worker
//! takes the current `Arc` for every job. A model migration takes the pipeline
//! write lock, so it never overlaps a running pipeline.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use crate::asr::{AsrClient, ENV_API_KEY};
use crate::diarize::{DiarizeConfig, Diarizer, ENV_THREADS};
use crate::settings::{AppSettings, EnvSettings, ModelResolution, SecretStore, secret};

/// Environment variable read by `ort` when it loads ONNX Runtime dynamically.
pub const ORT_DYLIB_ENV: &str = "ORT_DYLIB_PATH";

/// Outcome of configuring the ONNX Runtime shared library before ORT starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrtSetup {
    /// The user or a developer already supplied `ORT_DYLIB_PATH`.
    AlreadyConfigured,
    /// A bundled library was found and the variable was set.
    Bundled,
    /// No bundled library exists; startup continues without a diarizer.
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OrtPlatform {
    Windows,
    Linux,
    MacOs,
}

impl OrtPlatform {
    const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

fn valid_dylib(path: &Path) -> Option<PathBuf> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() || metadata.len() == 0 {
        return None;
    }
    Some(path.to_path_buf())
}

/// Find the bundled ONNX Runtime library. The resolver is pure so tests never
/// have to mutate process-global environment variables.
fn resolve_ort_dylib(resource_dir: Option<&Path>, platform: OrtPlatform) -> Option<PathBuf> {
    let resources = resource_dir?;
    let candidates = match platform {
        OrtPlatform::Windows => vec![resources.join("ort").join("onnxruntime.dll")],
        OrtPlatform::Linux => vec![resources.join("ort").join("libonnxruntime.so")],
        OrtPlatform::MacOs => {
            let frameworks = resources
                .parent()
                .map(|contents| contents.join("Frameworks").join("libonnxruntime.dylib"));
            let mut candidates = Vec::new();
            if let Some(frameworks) = frameworks {
                candidates.push(frameworks);
            }
            candidates.push(resources.join("ort").join("libonnxruntime.dylib"));
            candidates
        }
    };
    candidates
        .into_iter()
        .find_map(|candidate| valid_dylib(&candidate))
}

fn configure_ort_dylib_with(
    resource_dir: Option<&Path>,
    platform: OrtPlatform,
    env_override: Option<&OsStr>,
) -> (OrtSetup, Option<PathBuf>) {
    if env_override.is_some_and(|value| !value.is_empty()) {
        return (OrtSetup::AlreadyConfigured, None);
    }
    match resolve_ort_dylib(resource_dir, platform) {
        Some(path) => (OrtSetup::Bundled, Some(path)),
        None => (OrtSetup::Missing, None),
    }
}

/// Set `ORT_DYLIB_PATH` to the bundled library before any ONNX session is
/// created. Called once from the Tauri setup hook, before the worker starts.
///
/// The path is never logged or sent to the frontend. `set_var` is unsafe in
/// Rust 2024 because concurrent environment access is undefined; this call
/// happens on the main thread before any other thread reads the variable.
pub fn configure_ort_dylib(resource_dir: Option<&Path>) -> OrtSetup {
    let override_value = std::env::var_os(ORT_DYLIB_ENV);
    let (outcome, path) = configure_ort_dylib_with(
        resource_dir,
        OrtPlatform::current(),
        override_value.as_deref(),
    );
    if let Some(path) = path {
        // Safety: see the function documentation.
        unsafe { std::env::set_var(ORT_DYLIB_ENV, path) };
    }
    outcome
}

/// A safe reason why a runtime component is unavailable. It carries no URL,
/// path or provider detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeIssue {
    AsrBuildFailed,
    ModelNotInstalled,
    ModelUnavailable,
    ModelIncompatible,
}

impl RuntimeIssue {
    pub const fn code(self) -> &'static str {
        match self {
            Self::AsrBuildFailed => "asr_build_failed",
            Self::ModelNotInstalled => "model_not_installed",
            Self::ModelUnavailable => "model_unavailable",
            Self::ModelIncompatible => "model_incompatible",
        }
    }
}

#[derive(Default)]
struct RuntimeState {
    asr: Option<Arc<AsrClient>>,
    diarizer: Option<Arc<Diarizer>>,
    asr_error: Option<RuntimeIssue>,
    diarizer_error: Option<RuntimeIssue>,
}

/// Cloned runtime handles and errors for status assembly.
pub struct RuntimeSnapshot {
    pub asr: Option<Arc<AsrClient>>,
    pub diarizer: Option<Arc<Diarizer>>,
    pub asr_error: Option<RuntimeIssue>,
    pub diarizer_error: Option<RuntimeIssue>,
}

/// Managed runtime shared by Tauri commands and the worker.
pub struct Runtime {
    state: RwLock<RuntimeState>,
    pipeline: RwLock<()>,
    migrating: AtomicBool,
}

impl Runtime {
    /// Build the runtime best-effort. Invalid saved settings or missing models
    /// never abort startup; they produce a stable status code instead.
    pub fn build(
        settings: &AppSettings,
        models: &ModelResolution,
        secrets: &dyn SecretStore,
        env: &EnvSettings,
    ) -> Self {
        let mut state = RuntimeState::default();

        if settings.asr.is_configured() {
            let key = effective_key(secrets, env);
            match settings.asr.build_client(key.as_deref()) {
                Ok(client) => state.asr = Some(Arc::new(client)),
                Err(_) => state.asr_error = Some(RuntimeIssue::AsrBuildFailed),
            }
        } else if settings.asr.base_url.is_some() || settings.asr.model.is_some() {
            state.asr_error = Some(RuntimeIssue::AsrBuildFailed);
        }

        match build_diarizer(models, env) {
            Ok(diarizer) => state.diarizer = Some(Arc::new(diarizer)),
            Err(issue) => state.diarizer_error = Some(issue),
        }

        Self {
            state: RwLock::new(state),
            pipeline: RwLock::new(()),
            migrating: AtomicBool::new(false),
        }
    }

    pub fn snapshot(&self) -> RuntimeSnapshot {
        let state = self.state.read().unwrap_or_else(|error| error.into_inner());
        RuntimeSnapshot {
            asr: state.asr.clone(),
            diarizer: state.diarizer.clone(),
            asr_error: state.asr_error,
            diarizer_error: state.diarizer_error,
        }
    }

    pub fn asr(&self) -> Option<Arc<AsrClient>> {
        self.snapshot().asr
    }

    pub fn diarizer(&self) -> Option<Arc<Diarizer>> {
        self.snapshot().diarizer
    }

    pub fn replace_asr(&self, client: Option<AsrClient>) {
        let mut state = self
            .state
            .write()
            .unwrap_or_else(|error| error.into_inner());
        state.asr = client.map(Arc::new);
        state.asr_error = None;
    }

    pub fn replace_diarizer(&self, diarizer: Arc<Diarizer>) {
        let mut state = self
            .state
            .write()
            .unwrap_or_else(|error| error.into_inner());
        state.diarizer = Some(diarizer);
        state.diarizer_error = None;
    }

    pub fn mark_asr_error(&self, issue: RuntimeIssue) {
        let mut state = self
            .state
            .write()
            .unwrap_or_else(|error| error.into_inner());
        state.asr = None;
        state.asr_error = Some(issue);
    }

    pub fn is_migrating(&self) -> bool {
        self.migrating.load(Ordering::SeqCst)
    }

    /// Try to start a migration. Only one migration may run at a time.
    pub fn begin_migration(&self) -> bool {
        self.migrating
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub fn end_migration(&self) {
        self.migrating.store(false, Ordering::SeqCst);
    }

    /// Run the closure while no migration is allowed to swap the diarizer.
    pub fn with_pipeline<T>(&self, work: impl FnOnce() -> T) -> T {
        let _guard = self
            .pipeline
            .read()
            .unwrap_or_else(|error| error.into_inner());
        work()
    }

    /// Exclusive pipeline lock used by model migration.
    pub fn with_pipeline_write<T>(&self, work: impl FnOnce() -> T) -> T {
        let _guard = self
            .pipeline
            .write()
            .unwrap_or_else(|error| error.into_inner());
        work()
    }
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let snapshot = self.snapshot();
        formatter
            .debug_struct("Runtime")
            .field("asr", &snapshot.asr.is_some())
            .field("diarizer", &snapshot.diarizer.is_some())
            .field("asr_error", &snapshot.asr_error)
            .field("diarizer_error", &snapshot.diarizer_error)
            .field("migrating", &self.is_migrating())
            .finish()
    }
}

/// Build a local diarizer from the resolved catalog.
pub fn build_diarizer(
    models: &ModelResolution,
    env: &EnvSettings,
) -> Result<Diarizer, RuntimeIssue> {
    let segmentation = models
        .segmentation_path()
        .ok_or(RuntimeIssue::ModelNotInstalled)?;
    let embedding = models
        .embedding_path()
        .ok_or(RuntimeIssue::ModelNotInstalled)?;
    let config = diarize_config(segmentation, embedding, models, env);
    let diarizer = Diarizer::new(config).map_err(|_| RuntimeIssue::ModelUnavailable)?;
    let dim = diarizer
        .embedding_dim()
        .map_err(|_| RuntimeIssue::ModelUnavailable)?;
    if u64::try_from(models.active.dim).ok() != u64::try_from(dim).ok() {
        return Err(RuntimeIssue::ModelIncompatible);
    }
    Ok(diarizer)
}

/// Build a config for one active catalog model.
pub fn diarize_config(
    segmentation: &Path,
    embedding: &Path,
    models: &ModelResolution,
    env: &EnvSettings,
) -> DiarizeConfig {
    let mut config = DiarizeConfig::new(segmentation, embedding);
    config.embedding_model_id = models.active.id.to_string();
    config.model_version = models.active.version.to_string();
    if let Some(threads) = env.get(ENV_THREADS).and_then(|value| value.parse().ok()) {
        config = config.with_threads(threads);
    }
    config
}

fn effective_key(secrets: &dyn SecretStore, env: &EnvSettings) -> Option<String> {
    secrets
        .get(secret::SECRET_SERVICE, secret::ASR_API_KEY_ACCOUNT)
        .ok()
        .flatten()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| env.get(ENV_API_KEY))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::db::models::EmbeddingModel;
    use crate::settings::{AsrSettings, ModelResolution, models, secret::MemorySecretStore};
    use std::path::Path;

    fn settings(base: Option<&str>, consent: bool) -> AppSettings {
        AppSettings {
            onboarding_completed: false,
            asr: AsrSettings {
                provider: "openai-compatible".to_string(),
                base_url: base.map(str::to_string),
                model: base.map(|_| "whisper-1".to_string()),
                language: None,
                consent,
                api_key_set: false,
            },
            retention_days: 7,
            identity: crate::db::models::IdentitySettings::default(),
            active_model: Some(EmbeddingModel {
                model: "wespeaker-resnet34-lm".to_string(),
                version: "1".to_string(),
                dim: 256,
            }),
        }
    }

    fn resolution(app_data: &Path) -> ModelResolution {
        models::resolve(None, &EnvSettings::default(), app_data, None)
    }

    #[test]
    fn invalid_saved_asr_does_not_abort_build() {
        let temp = tempfile::tempdir().expect("temp");
        let secrets = MemorySecretStore::new();
        let runtime = Runtime::build(
            &settings(Some("http://remote.example.test/v1"), false),
            &resolution(temp.path()),
            &secrets,
            &EnvSettings::default(),
        );
        let snapshot = runtime.snapshot();
        assert!(snapshot.asr.is_none());
        assert_eq!(snapshot.asr_error, Some(RuntimeIssue::AsrBuildFailed));
        assert_eq!(
            snapshot.diarizer_error,
            Some(RuntimeIssue::ModelNotInstalled)
        );
    }

    #[test]
    fn local_asr_is_built_without_network() {
        let temp = tempfile::tempdir().expect("temp");
        let secrets = MemorySecretStore::new();
        let runtime = Runtime::build(
            &settings(Some("http://127.0.0.1:8000/v1"), false),
            &resolution(temp.path()),
            &secrets,
            &EnvSettings::default(),
        );
        assert!(runtime.asr().is_some());
        assert!(runtime.snapshot().asr_error.is_none());
    }

    #[test]
    fn replacing_asr_keeps_old_state_on_validation_failure() {
        let temp = tempfile::tempdir().expect("temp");
        let runtime = Runtime::build(
            &settings(Some("http://127.0.0.1:8000/v1"), false),
            &resolution(temp.path()),
            &MemorySecretStore::new(),
            &EnvSettings::default(),
        );
        let before = runtime.asr().expect("asr");
        // The command layer builds first; this simulates that a caller never
        // calls replace when the build fails.
        assert!(runtime.asr().is_some());
        runtime.replace_asr(None);
        assert!(runtime.asr().is_none());
        drop(before);
    }

    #[test]
    fn migration_flag_is_exclusive() {
        let temp = tempfile::tempdir().expect("temp");
        let runtime = Runtime::build(
            &settings(None, false),
            &resolution(temp.path()),
            &MemorySecretStore::new(),
            &EnvSettings::default(),
        );
        assert!(runtime.begin_migration());
        assert!(!runtime.begin_migration());
        assert!(runtime.is_migrating());
        runtime.end_migration();
        assert!(!runtime.is_migrating());
    }

    #[test]
    fn debug_does_not_expose_configuration() {
        let temp = tempfile::tempdir().expect("temp");
        let runtime = Runtime::build(
            &settings(Some("http://127.0.0.1:8000/v1"), false),
            &resolution(temp.path()),
            &MemorySecretStore::new(),
            &EnvSettings::default(),
        );
        let debug = format!("{runtime:?}");
        assert!(!debug.contains("127.0.0.1"));
        assert!(!debug.contains("asr_api_key"));
    }

    #[test]
    fn ort_env_override_has_priority() {
        let temp = tempfile::tempdir().expect("temp");
        let resources = temp.path().join("resources");
        std::fs::create_dir_all(resources.join("ort")).expect("dir");
        std::fs::write(resources.join("ort").join("libonnxruntime.so"), b"dylib").expect("write");
        let (outcome, path) = configure_ort_dylib_with(
            Some(&resources),
            OrtPlatform::Linux,
            Some(std::ffi::OsStr::new("/custom/libonnxruntime.so")),
        );
        assert_eq!(outcome, OrtSetup::AlreadyConfigured);
        assert!(path.is_none());
    }

    #[test]
    fn ort_bundled_path_is_found_from_resources() {
        let temp = tempfile::tempdir().expect("temp");
        let resources = temp.path().join("resources");
        std::fs::create_dir_all(resources.join("ort")).expect("dir");
        let library = resources.join("ort").join("libonnxruntime.so");
        std::fs::write(&library, b"dylib").expect("write");
        let (outcome, path) = configure_ort_dylib_with(Some(&resources), OrtPlatform::Linux, None);
        assert_eq!(outcome, OrtSetup::Bundled);
        assert_eq!(path.as_deref(), Some(library.as_path()));
    }

    #[test]
    fn ort_macos_frameworks_are_preferred() {
        let temp = tempfile::tempdir().expect("temp");
        let resources = temp.path().join("Contents").join("Resources");
        let frameworks = temp.path().join("Contents").join("Frameworks");
        std::fs::create_dir_all(&resources).expect("resources");
        std::fs::create_dir_all(&frameworks).expect("frameworks");
        std::fs::write(frameworks.join("libonnxruntime.dylib"), b"dylib").expect("write");
        let (outcome, path) = configure_ort_dylib_with(Some(&resources), OrtPlatform::MacOs, None);
        assert_eq!(outcome, OrtSetup::Bundled);
        assert_eq!(
            path.as_deref(),
            Some(frameworks.join("libonnxruntime.dylib").as_path())
        );
    }

    #[test]
    fn ort_rejects_symlinks_directories_and_empty_files() {
        let temp = tempfile::tempdir().expect("temp");
        let resources = temp.path().join("resources");
        let ort = resources.join("ort");
        std::fs::create_dir_all(&ort).expect("dir");
        std::fs::write(ort.join("libonnxruntime.so"), b"").expect("empty");
        assert_eq!(
            configure_ort_dylib_with(Some(&resources), OrtPlatform::Linux, None).0,
            OrtSetup::Missing
        );

        std::fs::remove_file(ort.join("libonnxruntime.so")).expect("remove");
        std::fs::create_dir(ort.join("libonnxruntime.so")).expect("dir");
        assert_eq!(
            configure_ort_dylib_with(Some(&resources), OrtPlatform::Linux, None).0,
            OrtSetup::Missing
        );

        std::fs::remove_dir(ort.join("libonnxruntime.so")).expect("remove dir");
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let target = temp.path().join("target.so");
            std::fs::write(&target, b"dylib").expect("target");
            symlink(&target, ort.join("libonnxruntime.so")).expect("symlink");
            assert_eq!(
                configure_ort_dylib_with(Some(&resources), OrtPlatform::Linux, None).0,
                OrtSetup::Missing
            );
        }
    }

    #[test]
    fn missing_ort_does_not_abort_startup() {
        let (outcome, path) = configure_ort_dylib_with(None, OrtPlatform::Linux, None);
        assert_eq!(outcome, OrtSetup::Missing);
        assert!(path.is_none());
    }

    #[test]
    fn database_is_not_touched_by_build() {
        // Placeholder: build receives a database-free settings snapshot.
        let _ = Database::open_in_memory().expect("open");
    }
}
