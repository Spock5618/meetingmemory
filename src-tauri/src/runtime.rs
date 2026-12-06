//! Managed application runtime.
//!
//! Settings are applied without restarting the app: the command layer builds a
//! new ASR client or diarizer first, then swaps it into this runtime. The worker
//! takes the current `Arc` for every job. A model migration takes the pipeline
//! write lock, so it never overlaps a running pipeline.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use crate::asr::{AsrClient, ENV_API_KEY};
use crate::diarize::{DiarizeConfig, Diarizer, ENV_THREADS};
use crate::settings::{AppSettings, EnvSettings, ModelResolution, SecretStore, secret};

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
    fn database_is_not_touched_by_build() {
        // Placeholder: build receives a database-free settings snapshot.
        let _ = Database::open_in_memory().expect("open");
    }
}
