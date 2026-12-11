use serde_json::json;

use crate::db::Database;
use crate::db::settings::SettingsRepo;

use super::asr::{KEY_BASE_URL, KEY_MODEL};
use super::input::{AsrSettingsInput, IdentitySettingsInput};
use super::secret::{
    ASR_API_KEY_ACCOUNT, MemorySecretStore, SECRET_SERVICE, SecretStore, SecretStoreError,
};
use super::{
    AppSettings, AsrMode, EnvSettings, SettingsError, SettingsSource, load_asr, save_asr,
    save_identity, save_retention, set_consent,
};

fn local_input(key: Option<&str>) -> AsrSettingsInput {
    AsrSettingsInput {
        provider: "openai-compatible".to_string(),
        base_url: Some("http://127.0.0.1:8000/v1".to_string()),
        model: Some("whisper-1".to_string()),
        language: Some("en".to_string()),
        api_key: key.map(str::to_string),
        clear_api_key: false,
        consent: false,
    }
}

struct FailingStore;

impl SecretStore for FailingStore {
    fn get(&self, _: &str, _: &str) -> Result<Option<String>, SecretStoreError> {
        Err(SecretStoreError)
    }
    fn set(&self, _: &str, _: &str, _: &str) -> Result<(), SecretStoreError> {
        Err(SecretStoreError)
    }
    fn delete(&self, _: &str, _: &str) -> Result<(), SecretStoreError> {
        Err(SecretStoreError)
    }
}

#[test]
fn empty_database_uses_documented_defaults() {
    let db = Database::open_in_memory().expect("open");
    let secrets = MemorySecretStore::new();
    let env = EnvSettings::default();
    let settings = AppSettings::load(&db, &secrets, &env).expect("load");
    assert!(!settings.onboarding_completed);
    assert_eq!(settings.retention.audio_retention_days, 7);
    assert_eq!(
        settings.retention.mode,
        crate::retention::RetentionMode::Keep
    );
    assert_eq!(
        settings.identity,
        crate::db::models::IdentitySettings::default()
    );
    assert!(settings.active_model.is_none());
    assert_eq!(settings.asr.mode(), AsrMode::Local);
    assert_eq!(settings.asr.local_model_id(), Some("whisper-small"));
    assert!(!settings.asr.api_key_set);
    assert_eq!(
        settings.asr_source(&db).expect("source"),
        SettingsSource::None
    );
}

#[test]
fn database_wins_over_environment() {
    let db = Database::open_in_memory().expect("open");
    db.with_conn(|conn| {
        SettingsRepo::write_json(conn, KEY_BASE_URL, "https://db.example.test/v1")?;
        SettingsRepo::write_json(conn, KEY_MODEL, "db-model")?;
        Ok(())
    })
    .expect("write");

    let env = EnvSettings::from_pairs([
        (crate::asr::ENV_URL, "http://127.0.0.1:9000/v1"),
        (crate::asr::ENV_MODEL, "env-model"),
    ]);
    let settings = AppSettings::load(&db, &MemorySecretStore::new(), &env).expect("load");
    assert_eq!(
        settings.asr.base_url.as_deref(),
        Some("https://db.example.test/v1")
    );
    assert_eq!(settings.asr.model.as_deref(), Some("db-model"));
    assert_eq!(settings.asr.provider, "openai-compatible");
    assert_eq!(settings.asr.mode(), AsrMode::Remote);
    assert_eq!(
        settings.asr_source(&db).expect("source"),
        SettingsSource::Database
    );
}

#[test]
fn environment_is_a_fallback_and_can_provide_the_key() {
    let db = Database::open_in_memory().expect("open");
    let env = EnvSettings::from_pairs([
        (crate::asr::ENV_URL, "http://127.0.0.1:9000/v1"),
        (crate::asr::ENV_MODEL, "env-model"),
        (crate::asr::ENV_API_KEY, "env-key"),
    ]);
    let settings = AppSettings::load(&db, &MemorySecretStore::new(), &env).expect("load");
    assert_eq!(settings.asr.mode(), AsrMode::Local);
    assert!(settings.asr.api_key_set);
    assert_eq!(
        settings.asr_source(&db).expect("source"),
        SettingsSource::Environment
    );
}

#[test]
fn saving_asr_stores_values_and_key_separately() {
    let db = Database::open_in_memory().expect("open");
    let secrets = MemorySecretStore::new();
    let env = EnvSettings::default();

    let (saved, client, _) = save_asr(
        &db,
        &secrets,
        &env,
        local_input(Some("secret")),
        std::path::Path::new("."),
    )
    .expect("save");
    assert!(client.is_some());
    assert!(saved.api_key_set);
    assert!(!saved.consent_required());
    assert_eq!(
        secrets
            .get(SECRET_SERVICE, ASR_API_KEY_ACCOUNT)
            .expect("get"),
        Some("secret".to_string())
    );

    let loaded = load_asr(&db, &secrets, &env).expect("load");
    assert_eq!(loaded.base_url.as_deref(), Some("http://127.0.0.1:8000/v1"));
    assert!(loaded.api_key_set);

    // The key is never stored in SQLite.
    let text = db
        .with_conn(|conn| {
            let mut statement = conn.prepare("SELECT key || value_json FROM settings")?;
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            let mut text = String::new();
            for row in rows {
                text.push_str(&row?);
            }
            Ok(text)
        })
        .expect("read settings");
    assert!(!text.contains("secret"));
}

#[test]
fn clearing_the_key_keeps_the_endpoint() {
    let db = Database::open_in_memory().expect("open");
    let secrets = MemorySecretStore::new();
    let env = EnvSettings::default();
    let _ = save_asr(
        &db,
        &secrets,
        &env,
        local_input(Some("secret")),
        std::path::Path::new("."),
    )
    .expect("save");
    super::clear_api_key(&db, &secrets, &env).expect("clear");
    let loaded = load_asr(&db, &secrets, &env).expect("load");
    assert!(!loaded.api_key_set);
    assert!(loaded.base_url.is_some());
    assert_eq!(
        secrets
            .get(SECRET_SERVICE, ASR_API_KEY_ACCOUNT)
            .expect("get"),
        None
    );
}

#[test]
fn remote_consent_is_stored_and_can_be_revoked() {
    let db = Database::open_in_memory().expect("open");
    let secrets = MemorySecretStore::new();
    let env = EnvSettings::default();
    let mut input = local_input(None);
    input.base_url = Some("https://asr.example.test/v1".to_string());
    input.consent = true;
    let (saved, _, _) =
        save_asr(&db, &secrets, &env, input, std::path::Path::new(".")).expect("save");
    assert_eq!(saved.mode(), AsrMode::Remote);
    assert!(!saved.consent_required());

    let revoked =
        set_consent(&db, &secrets, &env, false, std::path::Path::new(".")).expect("revoke");
    assert!(revoked.consent_required());
}

#[test]
fn invalid_configuration_is_rejected_before_writing() {
    let db = Database::open_in_memory().expect("open");
    let secrets = MemorySecretStore::new();
    let env = EnvSettings::default();
    let mut input = local_input(None);
    input.base_url = Some("http://remote.example.test/v1".to_string());
    assert!(matches!(
        save_asr(&db, &secrets, &env, input, std::path::Path::new(".")),
        Err(SettingsError::InvalidAsrUrl)
    ));
    assert!(
        db.with_conn(|conn| SettingsRepo::read_json::<Option<String>>(conn, KEY_BASE_URL))
            .expect("read")
            .flatten()
            .is_none()
    );
}

#[test]
fn secret_store_failure_is_reported_without_sqlite_fallback() {
    let db = Database::open_in_memory().expect("open");
    let env = EnvSettings::default();
    let result = save_asr(
        &db,
        &FailingStore,
        &env,
        local_input(Some("secret")),
        std::path::Path::new("."),
    );
    assert!(matches!(result, Err(SettingsError::SecretStoreUnavailable)));
    assert!(
        db.with_conn(|conn| SettingsRepo::read_json::<Option<String>>(conn, KEY_BASE_URL))
            .expect("read")
            .flatten()
            .is_none()
    );
}

#[test]
fn retention_and_identity_are_validated() {
    let db = Database::open_in_memory().expect("open");
    assert_eq!(
        save_retention(&db, crate::retention::RetentionMode::Keep, 7)
            .expect("retention")
            .mode,
        crate::retention::RetentionMode::Keep
    );
    assert!(save_retention(&db, crate::retention::RetentionMode::Days, 0).is_err());
    assert!(save_retention(&db, crate::retention::RetentionMode::Days, 3651).is_err());

    let input = IdentitySettingsInput {
        score_auto: 0.80,
        margin_auto: 0.10,
        score_review: 0.70,
        min_speech_auto_ms: 120_000,
        min_speech_profile_ms: 30_000,
        min_speech_match_ms: 10_000,
        quality_profile_min: 0.55,
        quality_auto_min: 0.60,
        max_profiles_per_person: 8,
        top_candidates: 3,
    };
    assert!(save_identity(&db, input.clone()).is_ok());
    let invalid = IdentitySettingsInput {
        score_review: 0.90,
        ..input
    };
    assert!(matches!(
        save_identity(&db, invalid),
        Err(SettingsError::InvalidIdentitySettings)
    ));
}

#[test]
fn onboarding_flag_round_trips() {
    let db = Database::open_in_memory().expect("open");
    assert!(!super::complete_onboarding(&db, true).is_err());
    assert!(
        db.with_conn(|conn| SettingsRepo::onboarding_completed(conn))
            .expect("read")
    );
}

#[test]
fn local_whisper_settings_require_an_installed_model_and_engine() {
    let temp = tempfile::tempdir().expect("temp");
    let db = Database::open_in_memory().expect("open");
    let secrets = MemorySecretStore::new();
    let definition = crate::asr::catalog::find("whisper-tiny").expect("tiny");
    let model = crate::asr::catalog::model_path(temp.path(), &definition.id).expect("path");
    std::fs::create_dir_all(model.parent().expect("parent")).expect("dir");
    let file = std::fs::File::create(&model).expect("model");
    file.set_len(definition.size).expect("size");
    drop(file);
    crate::asr::catalog::write_marker(temp.path(), definition).expect("marker");
    let engine = temp.path().join("meetingmemory-whisper");
    std::fs::write(&engine, b"engine").expect("engine");
    let env = EnvSettings::from_pairs([(
        crate::asr::ENV_WHISPER,
        engine.to_str().expect("engine path"),
    )]);
    let input = AsrSettingsInput {
        provider: "local-whisper".to_string(),
        base_url: Some("https://ignored.example.test/v1".to_string()),
        model: Some("whisper-tiny".to_string()),
        language: Some("ru".to_string()),
        api_key: None,
        clear_api_key: false,
        consent: false,
    };
    let (saved, remote, local) = save_asr(&db, &secrets, &env, input, temp.path()).expect("save");
    assert!(remote.is_none());
    assert!(local.expect("local client").is_some());
    assert!(saved.is_local_whisper());
    assert_eq!(saved.mode(), AsrMode::Local);
    assert_eq!(saved.local_model_id(), Some("whisper-tiny"));
    assert!(saved.base_url.is_none());
}

#[test]
fn asr_input_default_provider_follows_the_presence_of_a_base_url() {
    let db = Database::open_in_memory().expect("open");
    let secrets = MemorySecretStore::new();
    let env = EnvSettings::default();
    let input: AsrSettingsInput = serde_json::from_value(json!({
        "baseUrl": "https://asr.example.test/v1",
        "model": "whisper-1"
    }))
    .expect("deserialize");
    let (saved, client, local) =
        save_asr(&db, &secrets, &env, input, std::path::Path::new(".")).expect("save");
    assert_eq!(saved.provider, "openai-compatible");
    assert_eq!(
        saved.base_url.as_deref(),
        Some("https://asr.example.test/v1")
    );
    assert!(client.is_some());
    assert!(local.expect("local result").is_none());
}
