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
pub mod worker;

use tauri::Manager;

use crate::asr::{AsrClient, AsrConfig};
use crate::audio::AudioImporter;
use crate::db::Database;
use crate::diarize::{DiarizeConfig, Diarizer};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let database = Database::open(data_dir.join("meetingmemory.sqlite3"))?;
            let audio = AudioImporter::new(data_dir);
            let now = queue::now_rfc3339();
            queue::recover_interrupted(&database, &now, queue::RetryPolicy::default())?;
            if let Err(error) = retention::cleanup(&database, &audio.audio_dir(), &now) {
                eprintln!("audio retention cleanup skipped: {error}");
            }
            app.manage(database);
            app.manage(audio);
            let asr = AsrConfig::from_env()?.map(AsrClient::new).transpose()?;
            app.manage(asr);
            let diarizer = DiarizeConfig::from_env()?.map(Diarizer::new).transpose()?;
            app.manage(diarizer);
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
            commands::list_people,
            commands::get_person,
            commands::update_person,
            commands::merge_people,
            commands::delete_person,
            commands::add_speaker_profile,
            commands::export_meeting,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MeetingMemory");
}
