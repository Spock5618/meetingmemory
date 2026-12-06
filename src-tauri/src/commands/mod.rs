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
    AddSpeakerProfileResult, CandidateView, ClusterEditResult, ExcerptView, ExportResult, JobView,
    MeetingDetail, MeetingListItem, MeetingView, MergePeopleResult, PersonClusterView,
    PersonDetail, PersonListItem, PersonMatchView, PersonMeetingView, PersonUpdateInput,
    PersonView, ProfileAddStatus, ProfileEligibility, RuntimeStatus, SegmentView, SpeakerView,
    TimeRangeInput, TurnView, VoiceProfileView,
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
pub fn assign_speaker(
    meeting_id: String,
    local_label: String,
    person_id: String,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDetail, UiError> {
    service::assign_speaker(
        &db,
        &meeting_id,
        &local_label,
        &person_id,
        &queue::now_rfc3339(),
    )
}

#[tauri::command]
pub fn create_speaker_person(
    meeting_id: String,
    local_label: String,
    name: Option<String>,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDetail, UiError> {
    service::create_speaker_person(
        &db,
        &meeting_id,
        &local_label,
        name.as_deref(),
        &queue::now_rfc3339(),
    )
}

#[tauri::command]
pub fn rename_speaker_person(
    meeting_id: String,
    local_label: String,
    name: String,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDetail, UiError> {
    service::rename_speaker_person(&db, &meeting_id, &local_label, &name, &queue::now_rfc3339())
}

#[tauri::command]
pub fn mark_speaker_unknown(
    meeting_id: String,
    local_label: String,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDetail, UiError> {
    service::mark_speaker_unknown(&db, &meeting_id, &local_label, &queue::now_rfc3339())
}

#[tauri::command]
pub fn merge_speakers(
    meeting_id: String,
    local_labels: Vec<String>,
    db: tauri::State<'_, Database>,
) -> Result<ClusterEditResult, UiError> {
    service::merge_speakers(&db, &meeting_id, &local_labels, &queue::now_rfc3339())
}

/// Split recomputes range embeddings from the WAV, so it runs off the UI
/// thread. The diarizer session is already serialized by its own mutex.
#[tauri::command]
pub async fn split_speaker(
    app: tauri::AppHandle,
    meeting_id: String,
    local_label: String,
    ranges: Vec<TimeRangeInput>,
) -> Result<ClusterEditResult, UiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let audio = app.state::<AudioImporter>();
        let diarizer = app.state::<Option<Diarizer>>();
        let now = queue::now_rfc3339();
        service::split_speaker(
            &db,
            &audio,
            diarizer.as_ref(),
            &meeting_id,
            &local_label,
            &ranges,
            &now,
        )
    })
    .await
    .map_err(|_| UiError::internal())?
}

#[tauri::command]
pub fn unmatch_speaker(
    meeting_id: String,
    local_label: String,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDetail, UiError> {
    service::unmatch_speaker(&db, &meeting_id, &local_label, &queue::now_rfc3339())
}

#[tauri::command]
pub fn search_people(
    meeting_id: String,
    local_label: String,
    query: String,
    db: tauri::State<'_, Database>,
) -> Result<Vec<PersonMatchView>, UiError> {
    service::search_people(&db, &meeting_id, &local_label, &query)
}

#[tauri::command]
pub fn runtime_status(
    db: tauri::State<'_, Database>,
    asr: tauri::State<'_, Option<AsrClient>>,
    diarizer: tauri::State<'_, Option<Diarizer>>,
) -> Result<RuntimeStatus, UiError> {
    service::runtime_status(&db, asr.is_some(), diarizer.is_some())
}

#[tauri::command]
pub fn list_people(
    query: Option<String>,
    db: tauri::State<'_, Database>,
) -> Result<Vec<PersonListItem>, UiError> {
    service::list_people(&db, query.as_deref().unwrap_or(""))
}

#[tauri::command]
pub fn get_person(
    person_id: String,
    db: tauri::State<'_, Database>,
) -> Result<PersonDetail, UiError> {
    service::get_person(&db, &person_id)
}

#[tauri::command]
pub fn update_person(
    person_id: String,
    input: PersonUpdateInput,
    db: tauri::State<'_, Database>,
) -> Result<PersonDetail, UiError> {
    service::update_person(&db, &person_id, input, &queue::now_rfc3339())
}

#[tauri::command]
pub fn merge_people(
    source_person_id: String,
    target_person_id: String,
    db: tauri::State<'_, Database>,
) -> Result<MergePeopleResult, UiError> {
    service::merge_people(
        &db,
        &source_person_id,
        &target_person_id,
        &queue::now_rfc3339(),
    )
}

#[tauri::command]
pub fn delete_person(person_id: String, db: tauri::State<'_, Database>) -> Result<(), UiError> {
    service::delete_person(&db, &person_id, &queue::now_rfc3339())
}

#[tauri::command]
pub fn add_speaker_profile(
    meeting_id: String,
    local_label: String,
    db: tauri::State<'_, Database>,
) -> Result<AddSpeakerProfileResult, UiError> {
    service::add_speaker_profile(&db, &meeting_id, &local_label, &queue::now_rfc3339())
}

#[tauri::command]
pub fn export_meeting(
    meeting_id: String,
    directory: String,
    locale: String,
    db: tauri::State<'_, Database>,
) -> Result<ExportResult, UiError> {
    service::export_meeting(
        &db,
        &meeting_id,
        Path::new(&directory),
        &locale,
        &queue::now_rfc3339(),
    )
}
