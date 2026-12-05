//! Thin Tauri command layer over `service`.
//!
//! Commands extract managed state and delegate. They never contain SQL, file
//! paths in errors, embeddings, or endpoint configuration.

pub mod dto;
pub mod error;
pub mod service;

#[cfg(test)]
mod tests;

use std::path::Path;

use tauri::Manager;

use crate::asr::AsrClient;
use crate::audio::AudioImporter;
use crate::db::Database;
use crate::diarize::Diarizer;
use crate::queue;
use crate::worker::Worker;

pub use dto::{
    JobView, MeetingDetail, MeetingListItem, MeetingView, RuntimeStatus, SegmentView, SpeakerView,
};
pub use error::{UiError, UiErrorCode};

#[tauri::command]
pub fn list_meetings(db: tauri::State<'_, Database>) -> Result<Vec<MeetingListItem>, UiError> {
    service::list_meetings(&db)
}

#[tauri::command]
pub fn get_meeting(
    meeting_id: String,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDetail, UiError> {
    service::meeting_detail(&db, &meeting_id)
}

/// Import can run ffmpeg for a large file, so it is moved off the UI thread.
#[tauri::command]
pub async fn import_meeting(
    app: tauri::AppHandle,
    path: String,
) -> Result<MeetingListItem, UiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let audio = app.state::<AudioImporter>();
        let now = queue::now_rfc3339();
        service::import_meeting(&db, &audio, Path::new(&path), &now)
    })
    .await
    .map_err(|_| UiError::internal())?
}

#[tauri::command]
pub fn start_meeting(
    meeting_id: String,
    db: tauri::State<'_, Database>,
    asr: tauri::State<'_, Option<AsrClient>>,
    diarizer: tauri::State<'_, Option<Diarizer>>,
    worker: tauri::State<'_, Worker>,
) -> Result<MeetingDetail, UiError> {
    let runtime = service::runtime_status(&db, asr.is_some(), diarizer.is_some())?;
    let detail = service::start_meeting(&db, &meeting_id, &queue::now_rfc3339(), runtime)?;
    worker.notify();
    Ok(detail)
}

#[tauri::command]
pub fn cancel_meeting(
    meeting_id: String,
    db: tauri::State<'_, Database>,
    worker: tauri::State<'_, Worker>,
) -> Result<MeetingDetail, UiError> {
    let detail = service::cancel_meeting(&db, &meeting_id, &queue::now_rfc3339())?;
    worker.notify();
    Ok(detail)
}

#[tauri::command]
pub fn meeting_audio_source(
    meeting_id: String,
    db: tauri::State<'_, Database>,
    audio: tauri::State<'_, AudioImporter>,
) -> Result<Option<String>, UiError> {
    service::audio_source(&db, &audio, &meeting_id)
}

#[tauri::command]
pub fn runtime_status(
    db: tauri::State<'_, Database>,
    asr: tauri::State<'_, Option<AsrClient>>,
    diarizer: tauri::State<'_, Option<Diarizer>>,
) -> Result<RuntimeStatus, UiError> {
    service::runtime_status(&db, asr.is_some(), diarizer.is_some())
}
