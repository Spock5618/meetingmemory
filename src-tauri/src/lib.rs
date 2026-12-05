pub mod align;
pub mod asr;
pub mod audio;
pub mod db;
pub mod diarize;
pub mod identity;
pub mod queue;
pub mod retention;

use tauri::Manager;

use crate::asr::{AsrClient, AsrConfig};
use crate::audio::AudioImporter;
use crate::db::Database;
use crate::diarize::{DiarizeConfig, Diarizer};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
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
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running MeetingMemory");
}
