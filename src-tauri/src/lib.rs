pub mod align;
pub mod asr;
pub mod audio;
pub mod commands;
pub mod db;
pub mod diarize;
pub mod export;
pub mod identity;
pub mod queue;
pub mod retention;
pub mod runtime;
pub mod settings;
pub mod voices;
pub mod watch;
pub mod worker;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::Manager;

use crate::audio::AudioImporter;
use crate::db::Database;
use crate::runtime::Runtime;
use crate::settings::models_download::DownloadRegistry;
use crate::settings::{
    AppSettings, EnvSettings, KeyringSecretStore, ModelResolution, SecretStore, models,
};

/// Filesystem locations needed by settings and model resolution. Paths never
/// leave Rust through a DTO.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub app_data: PathBuf,
    pub resource: Option<PathBuf>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let resource_dir = app.path().resource_dir().ok();
            let paths = AppPaths {
                app_data: data_dir.clone(),
                resource: resource_dir,
            };

            // Must happen before any ONNX session or worker thread starts.
            runtime::configure_ort_dylib(paths.resource.as_deref());

            let database = Database::open(data_dir.join("meetingmemory.sqlite3"))?;
            let audio = AudioImporter::new(data_dir);
            let now = queue::now_rfc3339();
            queue::recover_interrupted(&database, &now, queue::RetryPolicy::default())?;
            if let Err(error) = retention::cleanup(&database, &audio.audio_dir(), &now) {
                eprintln!("audio retention cleanup skipped: {error}");
            }

            let secret_store: Arc<dyn SecretStore> = Arc::new(KeyringSecretStore::new());
            let env = EnvSettings::from_process();
            let settings = AppSettings::load(&database, secret_store.as_ref(), &env)
                .unwrap_or_else(|error| {
                    // Invalid values are already handled inside the settings
                    // layer; this is a last-resort guard so a malformed row
                    // cannot prevent the app from opening.
                    eprintln!("settings unavailable: {error}");
                    AppSettings::fallback()
                });
            let models: ModelResolution = models::resolve(
                settings.active_model.as_ref(),
                &env,
                &paths.app_data,
                paths.resource.as_deref(),
            );
            let runtime = Runtime::build(
                &settings,
                &models,
                secret_store.as_ref(),
                &env,
                &paths.app_data,
            );

            app.manage(database);
            app.manage(audio);
            app.manage(paths);
            app.manage(secret_store);
            app.manage(runtime);
            app.manage(Arc::new(DownloadRegistry::default()));
            app.manage(watch::ScanGate::new());
            let worker = worker::Worker::spawn(app.handle().clone())?;
            app.manage(worker);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_meetings,
            commands::get_meeting,
            commands::import_meeting,
            commands::start_meeting,
            commands::cancel_meeting,
            commands::reprocess_meeting,
            commands::delete_meeting,
            commands::get_meeting_deletion_info,
            commands::meeting_audio_source,
            commands::assign_speaker,
            commands::create_speaker_person,
            commands::rename_speaker_person,
            commands::mark_speaker_unknown,
            commands::merge_speakers,
            commands::split_speaker,
            commands::unmatch_speaker,
            commands::search_people,
            commands::runtime_status,
            commands::get_settings,
            commands::probe_asr_models,
            commands::save_asr_settings,
            commands::clear_asr_api_key,
            commands::save_audio_retention,
            commands::preview_retention_change,
            commands::apply_retention_to_existing,
            commands::save_export_settings,
            commands::save_import_folder,
            commands::scan_import_folder,
            commands::import_from_watch,
            commands::ignore_watched_file,
            commands::save_identity_settings,
            commands::set_onboarding_completed,
            commands::get_model_migration_preview,
            commands::migrate_embedding_model,
            commands::download_model,
            commands::cancel_model_download,
            commands::download_asr_model,
            commands::cancel_asr_model_download,
            commands::delete_asr_model,
            commands::list_people,
            commands::get_person,
            commands::list_voice_examples,
            commands::ensure_voice_examples,
            commands::voice_example_source,
            commands::update_person,
            commands::merge_people,
            commands::delete_person,
            commands::add_speaker_profile,
            commands::export_meeting,
            commands::export_all_ready,
            commands::retry_auto_export,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MeetingMemory");
}
