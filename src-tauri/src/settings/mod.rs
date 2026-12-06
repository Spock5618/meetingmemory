//! Application settings: SQLite-backed values, keychain-backed secrets, a
//! fixed model catalog and validated save operations.
//!
//! This module is independent of Tauri. The command layer loads the safe DTO
//! and applies the result to the managed runtime.

pub mod asr;
pub mod error;
pub mod input;
pub mod models;
pub mod models_download;
pub mod secret;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use crate::asr::{AsrClient, ENV_API_KEY, LocalAsrClient, LocalAsrError};
use crate::db::Database;
use crate::db::models::{EmbeddingModel, IdentitySettings};
use crate::db::settings::SettingsRepo;
use crate::retention::{DEFAULT_AUDIO_RETENTION_DAYS, MAX_AUDIO_RETENTION_DAYS, RetentionSettings};

pub use asr::{AsrMode, AsrSettings, SettingsSource};
pub use error::{SettingsError, SettingsResult};
pub use input::{AsrSettingsInput, IdentitySettingsInput};
pub use models::{ModelDefinition, ModelOption, ModelResolution};
pub use models_download::{DownloadEvent, DownloadRegistry, ModelDownloadError};
/// Persisted settings plus the built remote/local clients. A local build
/// error is returned instead of failing the save.
pub type SavedAsrSettings = (
    AsrSettings,
    Option<AsrClient>,
    Result<Option<LocalAsrClient>, LocalAsrError>,
);

pub use secret::{
    ASR_API_KEY_ACCOUNT, KeyringSecretStore, MemorySecretStore, SECRET_SERVICE, SecretStore,
    SecretStoreError,
};

/// Read-only environment lookup with trimming and empty-value filtering.
#[derive(Debug, Clone, Default)]
pub struct EnvSettings {
    values: BTreeMap<String, String>,
}

impl EnvSettings {
    pub fn from_process() -> Self {
        let mut values = BTreeMap::new();
        for name in [
            ENV_API_KEY,
            crate::asr::ENV_URL,
            crate::asr::ENV_MODEL,
            crate::asr::ENV_LANGUAGE,
            crate::asr::ENV_PROVIDER,
            crate::asr::ENV_WHISPER,
            crate::asr::local::ENV_THREADS,
            crate::diarize::ENV_SEGMENTATION_MODEL,
            crate::diarize::ENV_EMBEDDING_MODEL,
            crate::diarize::ENV_THREADS,
            crate::audio::ENV_FFMPEG,
            crate::audio::ENV_FFPROBE,
        ] {
            if let Ok(value) = std::env::var(name) {
                values.insert(name.to_string(), value);
            }
        }
        Self { values }
    }

    pub fn from_pairs<I, K, V>(pairs: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        Self {
            values: pairs
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect(),
        }
    }

    pub fn get(&self, name: &str) -> Option<String> {
        self.values
            .get(name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    }
}

/// Full settings snapshot used to build the runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct AppSettings {
    pub onboarding_completed: bool,
    pub asr: AsrSettings,
    pub retention_days: u32,
    pub identity: IdentitySettings,
    pub active_model: Option<EmbeddingModel>,
}

impl AppSettings {
    /// Safe defaults used only if the settings table itself cannot be read.
    pub fn fallback() -> Self {
        Self {
            onboarding_completed: false,
            asr: AsrSettings {
                provider: asr::DEFAULT_PROVIDER.to_string(),
                model: Some(crate::asr::catalog::DEFAULT_MODEL_ID.to_string()),
                ..AsrSettings::default()
            },
            retention_days: DEFAULT_AUDIO_RETENTION_DAYS,
            identity: IdentitySettings::default(),
            active_model: None,
        }
    }

    /// Load every setting. Missing keys use documented defaults; a keychain
    /// failure degrades to "no stored key" instead of failing startup.
    pub fn load(
        db: &Database,
        secrets: &dyn SecretStore,
        env: &EnvSettings,
    ) -> SettingsResult<Self> {
        let key = secrets
            .get(SECRET_SERVICE, ASR_API_KEY_ACCOUNT)
            .ok()
            .flatten();
        let asr = db.with_conn(|conn| AsrSettings::load(conn, env, key.is_some()))?;
        let onboarding_completed = db.with_conn(|conn| SettingsRepo::onboarding_completed(conn))?;
        let retention_days = db
            .with_conn(|conn| SettingsRepo::audio_retention_days(conn))?
            .unwrap_or(DEFAULT_AUDIO_RETENTION_DAYS);
        let identity = db.with_conn(|conn| SettingsRepo::identity_settings(conn))?;
        let active_model = db.with_conn(|conn| SettingsRepo::active_model(conn))?;
        Ok(Self {
            onboarding_completed,
            asr,
            retention_days,
            identity,
            active_model,
        })
    }

    pub fn asr_source(&self, db: &Database) -> SettingsResult<SettingsSource> {
        Ok(db.with_conn(|conn| self.asr.source(conn))?)
    }

    pub fn retention_settings(&self) -> RetentionSettings {
        RetentionSettings {
            audio_retention_days: self.retention_days,
        }
    }
}

/// Persist ASR settings, update the keychain and build the new client.
///
/// The client is built before SQLite is touched, so a validation or keychain
/// failure leaves both the stored settings and the running runtime unchanged.
/// The caller is responsible for swapping the runtime client afterwards.
pub fn save_asr(
    db: &Database,
    secrets: &dyn SecretStore,
    env: &EnvSettings,
    input: AsrSettingsInput,
    app_data: &std::path::Path,
) -> SettingsResult<SavedAsrSettings> {
    let provider = {
        let provider = input.provider.trim();
        if provider.is_empty() {
            if input
                .base_url
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty())
            {
                "openai-compatible".to_string()
            } else {
                crate::asr::LOCAL_PROVIDER.to_string()
            }
        } else {
            provider.to_string()
        }
    };
    let local_provider = provider == crate::asr::LOCAL_PROVIDER;
    let base_url = if local_provider {
        None
    } else {
        normalize_optional(input.base_url)
    };
    let model = if local_provider || base_url.is_some() {
        normalize_optional(input.model)
    } else {
        None
    };
    let language = input
        .language
        .and_then(|value| asr::normalize_language(&value));

    let mut candidate = AsrSettings {
        provider,
        base_url,
        model,
        language,
        consent: input.consent,
        api_key_set: false,
    };
    candidate.validate()?;

    if input.clear_api_key {
        secrets
            .delete(SECRET_SERVICE, ASR_API_KEY_ACCOUNT)
            .map_err(|_| SettingsError::SecretStoreUnavailable)?;
    }
    if let Some(key) = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if key.len() > 4096 {
            return Err(SettingsError::InvalidAsrModel);
        }
        secrets
            .set(SECRET_SERVICE, ASR_API_KEY_ACCOUNT, key)
            .map_err(|_| SettingsError::SecretStoreUnavailable)?;
    }

    let key = effective_key(secrets, env);
    candidate.api_key_set = key.is_some();

    let client = if candidate.is_local_whisper() {
        None
    } else {
        match (&candidate.base_url, &candidate.model) {
            (Some(_), Some(_)) => Some(
                candidate
                    .build_client(key.as_deref())
                    .map_err(|_| SettingsError::AsrBuildFailed)?,
            ),
            _ => None,
        }
    };

    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        SettingsRepo::write_json(&tx, asr::KEY_PROVIDER, &candidate.provider)?;
        SettingsRepo::write_json(&tx, asr::KEY_BASE_URL, &candidate.base_url)?;
        SettingsRepo::write_json(&tx, asr::KEY_MODEL, &candidate.model)?;
        SettingsRepo::write_json(&tx, asr::KEY_LANGUAGE, &candidate.language)?;
        SettingsRepo::write_json(&tx, asr::KEY_CONSENT, &candidate.consent)?;
        tx.commit()?;
        Ok(())
    })?;

    let local_client = if candidate.is_local_whisper() {
        // Persisting provider/model must not fail just because the engine or
        // model file is missing. The typed local error is returned for the
        // runtime status instead.
        candidate.build_local_client(env, app_data)
    } else {
        Ok(None)
    };

    Ok((candidate, client, local_client))
}

/// Persist the consent flag without changing the endpoint. The caller cancels
/// active jobs when consent is revoked.
pub fn set_consent(
    db: &Database,
    secrets: &dyn SecretStore,
    env: &EnvSettings,
    consent: bool,
    app_data: &std::path::Path,
) -> SettingsResult<AsrSettings> {
    let current = load_asr(db, secrets, env)?;
    let (settings, _, _) = save_asr(
        db,
        secrets,
        env,
        AsrSettingsInput {
            provider: current.provider,
            base_url: current.base_url,
            model: current.model,
            language: current.language,
            api_key: None,
            clear_api_key: false,
            consent,
        },
        app_data,
    )?;
    Ok(settings)
}

/// Forget the selected local model without changing the provider or language.
pub fn clear_asr_model(db: &Database) -> SettingsResult<()> {
    db.with_conn(|conn| SettingsRepo::write_json(conn, asr::KEY_MODEL, &Option::<String>::None))?;
    Ok(())
}

pub fn clear_api_key(
    db: &Database,
    secrets: &dyn SecretStore,
    env: &EnvSettings,
) -> SettingsResult<AsrSettings> {
    secrets
        .delete(SECRET_SERVICE, ASR_API_KEY_ACCOUNT)
        .map_err(|_| SettingsError::SecretStoreUnavailable)?;
    load_asr(db, secrets, env)
}

pub fn load_asr(
    db: &Database,
    secrets: &dyn SecretStore,
    env: &EnvSettings,
) -> SettingsResult<AsrSettings> {
    let key = effective_key(secrets, env);
    Ok(db.with_conn(|conn| AsrSettings::load(conn, env, key.is_some()))?)
}

/// Rebuild the ASR client from stored settings and the effective key.
pub fn build_current_asr(
    db: &Database,
    secrets: &dyn SecretStore,
    env: &EnvSettings,
    app_data: &std::path::Path,
) -> SettingsResult<(Option<AsrClient>, Option<LocalAsrClient>)> {
    let asr = load_asr(db, secrets, env)?;
    if !asr.is_configured() {
        return Ok((None, None));
    }
    let local = asr
        .build_local_client(env, app_data)
        .map_err(|error| match error {
            LocalAsrError::EngineMissing => SettingsError::AsrEngineMissing,
            LocalAsrError::ModelMissing => SettingsError::AsrModelMissing,
            LocalAsrError::ModelCorrupt => SettingsError::AsrModelCorrupt,
            _ => SettingsError::AsrBuildFailed,
        })?;
    if asr.is_local_whisper() {
        return Ok((None, local));
    }
    let key = effective_key(secrets, env);
    let client = asr
        .build_client(key.as_deref())
        .map(Some)
        .map_err(|_| SettingsError::AsrBuildFailed)?;
    Ok((client, None))
}

/// Save the retention default. Saving never deletes audio.
pub fn save_retention(db: &Database, days: u32) -> SettingsResult<u32> {
    if days > MAX_AUDIO_RETENTION_DAYS {
        return Err(SettingsError::InvalidRetention);
    }
    db.with_conn(|conn| SettingsRepo::set_audio_retention_days(conn, days))?;
    Ok(days)
}

pub fn save_identity(
    db: &Database,
    input: IdentitySettingsInput,
) -> SettingsResult<IdentitySettings> {
    let settings: IdentitySettings = input.into();
    settings
        .validate()
        .map_err(|_| SettingsError::InvalidIdentitySettings)?;
    db.with_conn(|conn| SettingsRepo::set_identity_settings(conn, &settings))?;
    Ok(settings)
}

pub fn complete_onboarding(db: &Database, completed: bool) -> SettingsResult<bool> {
    db.with_conn(|conn| SettingsRepo::set_onboarding_completed(conn, completed))?;
    Ok(completed)
}

pub fn load_retention(db: &Database) -> SettingsResult<RetentionSettings> {
    let days = db
        .with_conn(|conn| SettingsRepo::audio_retention_days(conn))?
        .unwrap_or(DEFAULT_AUDIO_RETENTION_DAYS);
    let settings = RetentionSettings {
        audio_retention_days: days,
    };
    settings
        .validate()
        .map_err(|_| SettingsError::InvalidRetention)?;
    Ok(settings)
}

pub(crate) fn effective_key(secrets: &dyn SecretStore, env: &EnvSettings) -> Option<String> {
    secrets
        .get(SECRET_SERVICE, ASR_API_KEY_ACCOUNT)
        .ok()
        .flatten()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| env.get(ENV_API_KEY))
}

fn normalize_optional(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
