use rusqlite::{Connection, OptionalExtension};
use serde::de::DeserializeOwned;

use super::codec::{decode_json, encode_json};
use super::error::{DbError, DbResult};
use super::models::{EmbeddingModel, IdentitySettings};
use crate::retention::MAX_AUDIO_RETENTION_DAYS;

const ACTIVE_MODEL_KEY: &str = "active_model";
const AUDIO_RETENTION_DAYS_KEY: &str = "audio_retention_days";
const AUDIO_RETENTION_MODE_KEY: &str = "audio_retention_mode";
const ONBOARDING_COMPLETED_KEY: &str = "onboarding_completed";
const EXPORT_DIR_KEY: &str = "export_dir";
const EXPORT_AUTO_KEY: &str = "export_auto";
const EXPORT_LOCALE_KEY: &str = "export_locale";
const IMPORT_DIR_KEY: &str = "import_dir";

/// Folder export preferences stored in the key/value settings table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportSettings {
    pub directory: Option<String>,
    pub auto: bool,
    pub locale: String,
}

/// Reader and writer for the `settings` key/value table.
pub struct SettingsRepo;

impl SettingsRepo {
    /// Read and decode one JSON setting. A missing row is `None`; malformed
    /// JSON is rejected instead of being silently ignored.
    pub(crate) fn read_json<T: DeserializeOwned>(
        conn: &Connection,
        key: &str,
    ) -> DbResult<Option<T>> {
        read_setting(conn, key)
    }

    /// Write one JSON setting. Keys follow the same length limit as the schema.
    pub(crate) fn write_json<T: serde::Serialize + ?Sized>(
        conn: &Connection,
        key: &str,
        value: &T,
    ) -> DbResult<()> {
        if key.is_empty() || key.len() > 64 {
            return Err(DbError::invalid("setting key must be 1-64 characters long"));
        }
        write_setting(conn, key, value)
    }

    /// Whether the first-run onboarding was completed. A missing key means
    /// `false`.
    pub fn onboarding_completed(conn: &Connection) -> DbResult<bool> {
        Ok(read_setting(conn, ONBOARDING_COMPLETED_KEY)?.unwrap_or(false))
    }

    pub fn set_onboarding_completed(conn: &Connection, completed: bool) -> DbResult<()> {
        write_setting(conn, ONBOARDING_COMPLETED_KEY, &completed)
    }

    /// Incoming-recordings folder. A missing or blank value means `None`.
    pub fn import_dir(conn: &Connection) -> DbResult<Option<String>> {
        let directory = read_setting::<Option<String>>(conn, IMPORT_DIR_KEY)?.flatten();
        Ok(directory
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()))
    }

    /// Persist the incoming-recordings folder; blank values clear it.
    pub fn set_import_dir(conn: &Connection, directory: Option<&str>) -> DbResult<()> {
        let directory = directory
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        write_setting(conn, IMPORT_DIR_KEY, &directory)
    }

    /// Folder export preferences. Missing keys fall back to no folder,
    /// automatic export off and English notes; malformed values are rejected.
    pub fn export_settings(conn: &Connection) -> DbResult<ExportSettings> {
        let directory = read_setting::<Option<String>>(conn, EXPORT_DIR_KEY)?.flatten();
        let auto = read_setting(conn, EXPORT_AUTO_KEY)?.unwrap_or(false);
        let locale = read_setting(conn, EXPORT_LOCALE_KEY)?.unwrap_or_else(|| "en".to_string());
        if !matches!(locale.as_str(), "ru" | "en") {
            return Err(DbError::invalid("invalid export locale"));
        }
        Ok(ExportSettings {
            directory,
            auto,
            locale,
        })
    }

    /// Validate and persist folder export preferences in one transaction.
    pub fn set_export_settings(conn: &mut Connection, settings: &ExportSettings) -> DbResult<()> {
        if !matches!(settings.locale.as_str(), "ru" | "en") {
            return Err(DbError::invalid("invalid export locale"));
        }
        let directory = settings
            .directory
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        if settings.auto && directory.is_none() {
            return Err(DbError::invalid("export auto requires a directory"));
        }
        let tx = conn.transaction()?;
        write_setting(&tx, EXPORT_DIR_KEY, &directory)?;
        write_setting(
            &tx,
            EXPORT_AUTO_KEY,
            &(settings.auto && directory.is_some()),
        )?;
        write_setting(&tx, EXPORT_LOCALE_KEY, &settings.locale)?;
        tx.commit()?;
        Ok(())
    }

    /// Read identity thresholds. Missing keys fall back to the documented
    /// defaults; malformed values are rejected instead of silently ignored.
    pub fn identity_settings(conn: &Connection) -> DbResult<IdentitySettings> {
        let defaults = IdentitySettings::default();
        let settings = IdentitySettings {
            score_auto: read_setting(conn, "score_auto")?.unwrap_or(defaults.score_auto),
            margin_auto: read_setting(conn, "margin_auto")?.unwrap_or(defaults.margin_auto),
            score_review: read_setting(conn, "score_review")?.unwrap_or(defaults.score_review),
            min_speech_auto_ms: read_setting(conn, "min_speech_auto_ms")?
                .unwrap_or(defaults.min_speech_auto_ms),
            min_speech_profile_ms: read_setting(conn, "min_speech_profile_ms")?
                .unwrap_or(defaults.min_speech_profile_ms),
            min_speech_match_ms: read_setting(conn, "min_speech_match_ms")?
                .unwrap_or(defaults.min_speech_match_ms),
            quality_profile_min: read_setting(conn, "quality_profile_min")?
                .unwrap_or(defaults.quality_profile_min),
            quality_auto_min: read_setting(conn, "quality_auto_min")?
                .unwrap_or(defaults.quality_auto_min),
            max_profiles_per_person: read_setting(conn, "max_profiles_per_person")?
                .unwrap_or(defaults.max_profiles_per_person),
            top_candidates: read_setting(conn, "top_candidates")?
                .unwrap_or(defaults.top_candidates),
        };
        settings.validate()?;
        Ok(settings)
    }

    /// Validate and persist all identity thresholds in one transaction.
    pub fn set_identity_settings(
        conn: &mut Connection,
        settings: &IdentitySettings,
    ) -> DbResult<()> {
        settings.validate()?;
        let tx = conn.transaction()?;
        write_setting(&tx, "score_auto", &settings.score_auto)?;
        write_setting(&tx, "margin_auto", &settings.margin_auto)?;
        write_setting(&tx, "score_review", &settings.score_review)?;
        write_setting(&tx, "min_speech_auto_ms", &settings.min_speech_auto_ms)?;
        write_setting(
            &tx,
            "min_speech_profile_ms",
            &settings.min_speech_profile_ms,
        )?;
        write_setting(&tx, "min_speech_match_ms", &settings.min_speech_match_ms)?;
        write_setting(&tx, "quality_profile_min", &settings.quality_profile_min)?;
        write_setting(&tx, "quality_auto_min", &settings.quality_auto_min)?;
        write_setting(
            &tx,
            "max_profiles_per_person",
            &settings.max_profiles_per_person,
        )?;
        write_setting(&tx, "top_candidates", &settings.top_candidates)?;
        tx.commit()?;
        Ok(())
    }

    /// Audio retention in days; a missing key means the caller applies the
    /// documented default (7). Malformed JSON is rejected.
    pub fn audio_retention_days(conn: &Connection) -> DbResult<Option<u32>> {
        read_setting(conn, AUDIO_RETENTION_DAYS_KEY)
    }

    /// Stored retention mode. A missing row is `None`; a malformed or
    /// non-string value is returned as an empty string so callers treat it as
    /// the safe `keep` instead of falling back to a legacy day count.
    pub fn retention_mode(conn: &Connection) -> DbResult<Option<String>> {
        let value: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = ?1",
                [AUDIO_RETENTION_MODE_KEY],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value.map(|json| decode_json::<String>(&json).unwrap_or_default()))
    }

    /// Persist a validated retention mode.
    pub fn set_retention_mode(conn: &Connection, mode: &str) -> DbResult<()> {
        if !matches!(mode, "keep" | "after_processing" | "days") {
            return Err(DbError::invalid("unknown audio retention mode"));
        }
        write_setting(conn, AUDIO_RETENTION_MODE_KEY, mode)
    }

    /// Validate and persist `audio_retention_days`. `0` disables automatic
    /// deletion by retention.
    pub fn set_audio_retention_days(conn: &Connection, days: u32) -> DbResult<()> {
        if days > MAX_AUDIO_RETENTION_DAYS {
            return Err(DbError::invalid(
                "audio_retention_days must be between 0 and 3650",
            ));
        }
        write_setting(conn, AUDIO_RETENTION_DAYS_KEY, &days)
    }

    /// Active embedding model, or `None` until the model layer is integrated.
    pub fn active_model(conn: &Connection) -> DbResult<Option<EmbeddingModel>> {
        let Some(value) = read_setting::<serde_json::Value>(conn, ACTIVE_MODEL_KEY)? else {
            return Ok(None);
        };
        if value.is_null() {
            return Ok(None);
        }
        let model: EmbeddingModel = serde_json::from_value(value)?;
        validate_model(&model)?;
        Ok(Some(model))
    }

    pub fn set_active_model(conn: &mut Connection, model: Option<&EmbeddingModel>) -> DbResult<()> {
        let tx = conn.transaction()?;
        Self::set_active_model_in(&tx, model)?;
        tx.commit()?;
        Ok(())
    }

    /// Write `active_model` inside a caller-owned transaction.
    pub fn set_active_model_in(conn: &Connection, model: Option<&EmbeddingModel>) -> DbResult<()> {
        match model {
            Some(model) => {
                validate_model(model)?;
                write_setting(conn, ACTIVE_MODEL_KEY, model)?;
            }
            None => {
                conn.execute(
                    "INSERT INTO settings (key, value_json) VALUES (?1, 'null')
                     ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
                    [ACTIVE_MODEL_KEY],
                )?;
            }
        }
        Ok(())
    }
}

fn validate_model(model: &EmbeddingModel) -> DbResult<()> {
    if model.model.trim().is_empty() || model.version.trim().is_empty() {
        return Err(DbError::invalid("embedding model and version are required"));
    }
    if !(1..=4096).contains(&model.dim) {
        return Err(DbError::invalid(
            "embedding model dimension must be between 1 and 4096",
        ));
    }
    Ok(())
}

fn read_setting<T: DeserializeOwned>(conn: &Connection, key: &str) -> DbResult<Option<T>> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value_json FROM settings WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()?;
    value
        .map(|json| decode_json(&json))
        .transpose()
        .map_err(|error| DbError::invalid(format!("invalid setting '{key}': {error}")))
}

fn write_setting<T: serde::Serialize + ?Sized>(
    conn: &Connection,
    key: &str,
    value: &T,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO settings (key, value_json) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
        rusqlite::params![key, encode_json(value)?],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_model_is_validated() {
        assert!(
            validate_model(&EmbeddingModel {
                model: "synthetic".to_string(),
                version: "1".to_string(),
                dim: 256,
            })
            .is_ok()
        );
        assert!(
            validate_model(&EmbeddingModel {
                model: String::new(),
                version: "1".to_string(),
                dim: 256,
            })
            .is_err()
        );
        assert!(
            validate_model(&EmbeddingModel {
                model: "synthetic".to_string(),
                version: "1".to_string(),
                dim: 0,
            })
            .is_err()
        );
    }

    #[test]
    fn import_dir_round_trips_and_blank_clears() {
        let db = crate::db::Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            assert_eq!(SettingsRepo::import_dir(conn)?, None);
            SettingsRepo::set_import_dir(conn, Some(" /synthetic/incoming "))?;
            assert_eq!(
                SettingsRepo::import_dir(conn)?,
                Some("/synthetic/incoming".to_string())
            );
            SettingsRepo::set_import_dir(conn, Some("   "))?;
            assert_eq!(SettingsRepo::import_dir(conn)?, None);
            SettingsRepo::set_import_dir(conn, Some("/synthetic/again"))?;
            SettingsRepo::set_import_dir(conn, None)?;
            assert_eq!(SettingsRepo::import_dir(conn)?, None);
            conn.execute(
                "INSERT INTO settings (key, value_json) VALUES ('import_dir', '42')
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
                [],
            )?;
            assert!(SettingsRepo::import_dir(conn).is_err());
            Ok(())
        })
        .expect("import dir");
    }
}
