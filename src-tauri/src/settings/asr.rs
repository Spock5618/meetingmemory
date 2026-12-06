//! ASR settings, local/remote classification and consent.
//!
//! The endpoint URL is visible on the settings screen only. The API key lives
//! in the OS keychain and is represented outside the settings layer solely as
//! `api_key_set`.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::asr::{
    AsrClient, AsrConfig, AsrError, ENV_LANGUAGE, ENV_MODEL, ENV_PROVIDER, ENV_URL, LOCAL_PROVIDER,
    LocalAsrClient, LocalAsrError, catalog, is_loopback_url,
};
use crate::db::DbResult;
use crate::db::settings::SettingsRepo;

use super::EnvSettings;
use super::error::{SettingsError, SettingsResult};

pub const KEY_PROVIDER: &str = "asr_provider";
pub const KEY_BASE_URL: &str = "asr_base_url";
pub const KEY_MODEL: &str = "asr_model";
pub const KEY_LANGUAGE: &str = "asr_language";
pub const KEY_CONSENT: &str = "asr_cloud_consent";

pub const DEFAULT_PROVIDER: &str = LOCAL_PROVIDER;

const MAX_PROVIDER: usize = 64;
const MAX_URL: usize = 2048;
const MAX_MODEL: usize = 128;
const MAX_LANGUAGE: usize = 16;

/// Where the effective ASR configuration came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsSource {
    Database,
    Environment,
    None,
}

/// Whether audio stays on the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AsrMode {
    Local,
    Remote,
    NotConfigured,
}

/// Safe ASR settings snapshot. It never carries the API key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AsrSettings {
    pub provider: String,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub language: Option<String>,
    pub consent: bool,
    pub api_key_set: bool,
}

impl AsrSettings {
    pub fn is_local_whisper(&self) -> bool {
        self.provider == LOCAL_PROVIDER
    }

    pub fn local_model_id(&self) -> Option<&str> {
        self.is_local_whisper()
            .then_some(self.model.as_deref())
            .flatten()
            .filter(|value| !value.trim().is_empty())
    }

    pub fn mode(&self) -> AsrMode {
        if self.is_local_whisper() {
            return AsrMode::Local;
        }
        match self.base_url.as_deref() {
            Some(url) if is_loopback_url(url) => AsrMode::Local,
            Some(_) => AsrMode::Remote,
            None => AsrMode::NotConfigured,
        }
    }

    pub fn consent_required(&self) -> bool {
        self.mode() == AsrMode::Remote && !self.consent
    }

    pub fn is_configured(&self) -> bool {
        if self.is_local_whisper() {
            return self.local_model_id().is_some();
        }
        self.base_url.is_some() && self.model.is_some()
    }

    /// Build the local process client when the provider is `local-whisper`.
    pub fn build_local_client(
        &self,
        env: &EnvSettings,
        app_data: &std::path::Path,
    ) -> Result<Option<LocalAsrClient>, LocalAsrError> {
        if !self.is_local_whisper() {
            return Ok(None);
        }
        let Some(model_id) = self.local_model_id() else {
            return Ok(None);
        };
        LocalAsrClient::from_model(
            model_id,
            app_data,
            env.get(crate::asr::ENV_WHISPER).as_deref(),
            env.get(crate::asr::local::ENV_THREADS).as_deref(),
        )
        .map(Some)
    }

    /// Build a client from the stored settings and the effective key.
    pub fn build_client(&self, key: Option<&str>) -> Result<AsrClient, AsrError> {
        let base_url = self
            .base_url
            .as_deref()
            .ok_or_else(|| AsrError::invalid_config("ASR endpoint is missing"))?;
        let model = self
            .model
            .as_deref()
            .ok_or_else(|| AsrError::invalid_config("ASR model is missing"))?;
        let mut config = AsrConfig::new(base_url, model)?;
        config.provider = self.provider.clone();
        config.language = self.language.clone();
        config.api_key = key.map(str::to_string);
        config.validate()?;
        AsrClient::new(config)
    }

    /// Validate the editable fields. `base_url == None` means "not configured"
    /// and is valid: onboarding can be skipped or ASR can be cleared.
    pub fn validate(&self) -> SettingsResult<()> {
        if self.provider.trim().is_empty() || self.provider.len() > MAX_PROVIDER {
            return Err(SettingsError::InvalidAsrModel);
        }
        if !self
            .provider
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
        {
            return Err(SettingsError::InvalidAsrModel);
        }
        if let Some(language) = &self.language
            && !valid_language(language)
        {
            return Err(SettingsError::InvalidLanguage);
        }

        if self.is_local_whisper() {
            if let Some(model) = &self.model
                && catalog::find(model).is_none()
            {
                return Err(SettingsError::InvalidAsrModel);
            }
            return Ok(());
        }

        let Some(base_url) = &self.base_url else {
            return Ok(());
        };
        if base_url.is_empty() || base_url.len() > MAX_URL {
            return Err(SettingsError::InvalidAsrUrl);
        }
        let model = self.model.as_deref().unwrap_or("");
        if model.trim().is_empty() || model.len() > MAX_MODEL {
            return Err(SettingsError::InvalidAsrModel);
        }
        // Reuse the adapter's URL rules: https anywhere, plain http only on
        // loopback, no credentials, query or fragment.
        AsrConfig::new(base_url, model).map_err(|error| match error {
            AsrError::InvalidConfig(message) if message.contains("model") => {
                SettingsError::InvalidAsrModel
            }
            _ => SettingsError::InvalidAsrUrl,
        })?;
        Ok(())
    }

    /// Load from SQLite with an environment fallback for development and CI.
    pub(crate) fn load(
        conn: &Connection,
        env: &EnvSettings,
        stored_key_set: bool,
    ) -> DbResult<Self> {
        let db_base = read_optional(conn, KEY_BASE_URL)?;
        let db_model = read_optional(conn, KEY_MODEL)?;
        let db_provider = read_optional(conn, KEY_PROVIDER)?;
        let db_language = read_optional(conn, KEY_LANGUAGE)?;
        let db_consent = SettingsRepo::read_json::<bool>(conn, KEY_CONSENT)?.unwrap_or(false);

        let db_has_config = db_base.is_some()
            || db_model.is_some()
            || db_provider.is_some()
            || db_language.is_some();
        let env_base = env.get(ENV_URL);
        let has_base_url = db_base.is_some() || env_base.is_some();
        let env_key_present = env.get(crate::asr::ENV_API_KEY).is_some();
        let default_local_model = !db_has_config && env_base.is_none();

        let (base_url, model, provider, language) = if db_has_config {
            (db_base, db_model, db_provider, db_language)
        } else if env_base.is_some() || env.get(ENV_PROVIDER).as_deref() == Some(LOCAL_PROVIDER) {
            (
                env_base,
                env.get(ENV_MODEL),
                env.get(ENV_PROVIDER),
                env.get(ENV_LANGUAGE),
            )
        } else {
            (None, None, None, None)
        };

        let provider = provider
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| {
                if has_base_url {
                    "openai-compatible".to_string()
                } else {
                    DEFAULT_PROVIDER.to_string()
                }
            });
        let language = language.and_then(|value| normalize_language(&value));
        let base_url = base_url
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let model = model
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let model = if model.is_none() && provider == LOCAL_PROVIDER && default_local_model {
            Some(catalog::DEFAULT_MODEL_ID.to_string())
        } else {
            model
        };

        Ok(Self {
            provider,
            base_url,
            model,
            language,
            consent: db_consent,
            api_key_set: stored_key_set || env_key_present,
        })
    }

    pub(crate) fn source(&self, conn: &Connection) -> DbResult<SettingsSource> {
        if read_optional(conn, KEY_BASE_URL)?.is_some()
            || read_optional(conn, KEY_MODEL)?.is_some()
            || read_optional(conn, KEY_PROVIDER)?.is_some()
            || read_optional(conn, KEY_LANGUAGE)?.is_some()
        {
            Ok(SettingsSource::Database)
        } else if self.base_url.is_some() {
            Ok(SettingsSource::Environment)
        } else {
            Ok(SettingsSource::None)
        }
    }
}

/// Normalize a language code. Empty and `auto` mean automatic detection.
pub(crate) fn normalize_language(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("auto") {
        None
    } else {
        Some(value.to_string())
    }
}

fn valid_language(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_LANGUAGE {
        return false;
    }
    value
        .chars()
        .all(|character| character.is_ascii_alphabetic() || character == '-')
}

fn read_optional(conn: &Connection, key: &str) -> DbResult<Option<String>> {
    Ok(SettingsRepo::read_json::<Option<String>>(conn, key)?
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn settings(base: &str, model: &str) -> AsrSettings {
        AsrSettings {
            provider: "openai-compatible".to_string(),
            base_url: Some(base.to_string()),
            model: Some(model.to_string()),
            language: None,
            consent: false,
            api_key_set: false,
        }
    }

    #[test]
    fn mode_distinguishes_local_and_remote() {
        assert_eq!(
            settings("http://127.0.0.1:8000/v1", "whisper-1").mode(),
            AsrMode::Local
        );
        assert_eq!(
            settings("http://localhost:8000/v1", "whisper-1").mode(),
            AsrMode::Local
        );
        assert_eq!(
            settings("https://asr.example.test/v1", "whisper-1").mode(),
            AsrMode::Remote
        );
        assert_eq!(AsrSettings::default().mode(), AsrMode::NotConfigured);
    }

    #[test]
    fn local_whisper_provider_is_local_and_has_no_endpoint() {
        let mut local = AsrSettings {
            provider: LOCAL_PROVIDER.to_string(),
            model: Some("whisper-small".to_string()),
            ..AsrSettings::default()
        };
        assert!(local.is_local_whisper());
        assert!(local.is_configured());
        assert_eq!(local.mode(), AsrMode::Local);
        assert!(!local.consent_required());
        assert!(local.validate().is_ok());
        local.model = Some("not-a-model".to_string());
        assert!(matches!(
            local.validate(),
            Err(SettingsError::InvalidAsrModel)
        ));
    }

    #[test]
    fn remote_requires_consent() {
        let mut remote = settings("https://asr.example.test/v1", "whisper-1");
        assert!(remote.consent_required());
        remote.consent = true;
        assert!(!remote.consent_required());

        let local = settings("http://127.0.0.1:8000/v1", "whisper-1");
        assert!(!local.consent_required());
    }

    #[test]
    fn validation_follows_the_adapter_rules() {
        assert!(
            settings("https://asr.example.test/v1", "model")
                .validate()
                .is_ok()
        );
        assert!(
            settings("http://127.0.0.1:8000/v1", "model")
                .validate()
                .is_ok()
        );
        assert!(matches!(
            settings("http://asr.example.test/v1", "model").validate(),
            Err(SettingsError::InvalidAsrUrl)
        ));
        assert!(matches!(
            settings("http://127.0.0.1:8000/v1", "  ").validate(),
            Err(SettingsError::InvalidAsrModel)
        ));
        assert!(matches!(
            settings("http://user:pass@127.0.0.1/v1", "model").validate(),
            Err(SettingsError::InvalidAsrUrl)
        ));
        assert!(matches!(
            settings("http://127.0.0.1/v1?token=x", "model").validate(),
            Err(SettingsError::InvalidAsrUrl)
        ));
        let mut bad_language = settings("http://127.0.0.1:8000/v1", "model");
        bad_language.language = Some("русский".to_string());
        assert!(matches!(
            bad_language.validate(),
            Err(SettingsError::InvalidLanguage)
        ));
    }

    #[test]
    fn debug_and_errors_never_contain_the_key() {
        let mut value = settings("http://127.0.0.1:8000/v1", "model");
        value.api_key_set = true;
        let debug = format!("{value:?}");
        assert!(!debug.contains("super-secret"));
        assert!(!debug.contains("api_key:"));
    }

    #[test]
    fn environment_is_only_a_fallback() {
        let db = Database::open_in_memory().expect("open");
        let env = EnvSettings::from_pairs([
            (ENV_URL, "http://127.0.0.1:9000/v1"),
            (ENV_MODEL, "env-model"),
        ]);
        db.with_conn(|conn| {
            let loaded = AsrSettings::load(conn, &env, false)?;
            assert_eq!(loaded.base_url.as_deref(), Some("http://127.0.0.1:9000/v1"));
            assert_eq!(loaded.model.as_deref(), Some("env-model"));
            assert_eq!(loaded.source(conn)?, SettingsSource::Environment);

            SettingsRepo::write_json(conn, KEY_BASE_URL, "https://db.example.test/v1")?;
            SettingsRepo::write_json(conn, KEY_MODEL, "db-model")?;
            let loaded = AsrSettings::load(conn, &env, true)?;
            assert_eq!(
                loaded.base_url.as_deref(),
                Some("https://db.example.test/v1")
            );
            assert_eq!(loaded.model.as_deref(), Some("db-model"));
            assert!(loaded.api_key_set);
            assert_eq!(loaded.source(conn)?, SettingsSource::Database);
            Ok(())
        })
        .expect("load");
    }
}
