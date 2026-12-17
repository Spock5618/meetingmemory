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
use std::sync::Arc;

use tauri::Manager;

use crate::AppPaths;
use crate::audio::AudioImporter;
use crate::db::Database;
use crate::queue;
use crate::retention::RetentionMode;
use crate::runtime::Runtime;
use crate::settings::models_download::{self, DownloadEvent, DownloadRegistry};
use crate::settings::{
    AsrSettingsInput, EnvSettings, ExportSettingsInput, IdentitySettingsInput, SecretStore,
};
use crate::worker::Worker;

pub use dto::{
    AddSpeakerProfileResult, AsrProbeInput, CandidateView, CleanupView, ClusterEditResult,
    DeleteMeetingResult, DeletionPersonView, ExcerptView, ExportAllResult, ExportResult,
    ExportSettingsView, ImportCandidateView, ImportFolderSettingsView, JobView,
    MeetingDeletionInfo, MeetingDetail, MeetingListItem, MeetingView, MergePeopleResult,
    ModelMigrationPreview, ModelMigrationReport, ModelOptionView, ModelsView, PersonClusterView,
    PersonDetail, PersonListItem, PersonMatchView, PersonMeetingView, PersonUpdateInput,
    PersonView, ProfileAddStatus, ProfileEligibility, ReprocessResult, RetentionApplyReport,
    RetentionPreview, RuntimeStatus, SegmentSpeakerView, SegmentStatusView, SegmentView,
    SettingsView, SpeakerView, TimeRangeInput, TurnView, VoiceExampleView, VoiceExamplesView,
    VoiceProfileView, WatchScanResult,
};
pub use error::{UiError, UiErrorCode};

fn emit_auto_export_failures(
    app: &tauri::AppHandle,
    failures: Vec<crate::export::AutoExportFailure>,
) {
    use tauri::Emitter;
    for failure in failures {
        let _ = app.emit(crate::export::AUTO_EXPORT_FAILED_EVENT, &failure);
    }
}

#[tauri::command]
pub fn list_meetings(db: tauri::State<'_, Database>) -> Result<Vec<MeetingListItem>, UiError> {
    service::list_meetings(&db)
}

/// Lazily upgrades pre-UX-003 meetings with short-window attribution before
/// returning the card. The embedding step is CPU-heavy, so it runs off the UI
/// thread; once a meeting is upgraded the check is a cheap database read.
#[tauri::command]
pub async fn get_meeting(
    app: tauri::AppHandle,
    meeting_id: String,
) -> Result<MeetingDetail, UiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let audio = app.state::<AudioImporter>();
        let runtime = app.state::<Runtime>();
        let diarizer = runtime.diarizer();
        let now = queue::now_rfc3339();
        service::ensure_attribution(&db, &audio, diarizer.as_deref(), &meeting_id, &now)?;
        service::meeting_detail(&db, &meeting_id)
    })
    .await
    .map_err(|_| UiError::internal())?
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
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
    worker: tauri::State<'_, Worker>,
) -> Result<MeetingDetail, UiError> {
    let env = EnvSettings::from_process();
    let status = service::runtime_status(&db, &runtime, secrets.inner().as_ref(), &paths, &env)?;
    let detail = service::start_meeting(&db, &meeting_id, &queue::now_rfc3339(), status)?;
    worker.notify();
    Ok(detail)
}

#[tauri::command]
pub fn cancel_meeting(
    meeting_id: String,
    db: tauri::State<'_, Database>,
    runtime: tauri::State<'_, Runtime>,
    worker: tauri::State<'_, Worker>,
) -> Result<MeetingDetail, UiError> {
    let detail = service::cancel_meeting(&db, &meeting_id, &queue::now_rfc3339())?;
    runtime.cancel_asr();
    worker.notify();
    Ok(detail)
}

/// Reset transcript state and queue the same meeting for processing again.
///
/// Moved off the UI thread: the pipeline lock is tried without waiting, but
/// the database reset and job creation should not run on the WebView thread.
#[tauri::command]
pub async fn reprocess_meeting(
    app: tauri::AppHandle,
    meeting_id: String,
) -> Result<ReprocessResult, UiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let audio = app.state::<AudioImporter>();
        let runtime = app.state::<Runtime>();
        let secrets = app.state::<Arc<dyn SecretStore>>();
        let paths = app.state::<AppPaths>();
        let worker = app.state::<Worker>();
        let env = EnvSettings::from_process();
        let status =
            service::runtime_status(&db, &runtime, secrets.inner().as_ref(), &paths, &env)?;
        let result = service::reprocess_meeting(
            &db,
            &audio,
            &runtime,
            &meeting_id,
            &queue::now_rfc3339(),
            status,
        )?;
        worker.notify();
        Ok(result)
    })
    .await
    .map_err(|_| UiError::internal())?
}

/// Delete a meeting; voice profiles and people are removed only when the flag
/// is set and the person appears exclusively in this meeting.
#[tauri::command]
pub async fn delete_meeting(
    app: tauri::AppHandle,
    meeting_id: String,
    delete_speakers: bool,
) -> Result<DeleteMeetingResult, UiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let audio = app.state::<AudioImporter>();
        let runtime = app.state::<Runtime>();
        service::delete_meeting(
            &db,
            &audio,
            &runtime,
            &meeting_id,
            delete_speakers,
            &queue::now_rfc3339(),
        )
    })
    .await
    .map_err(|_| UiError::internal())?
}

/// Profiles that the delete dialog may offer to remove.
#[tauri::command]
pub fn get_meeting_deletion_info(
    meeting_id: String,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDeletionInfo, UiError> {
    service::meeting_deletion_info(&db, &meeting_id)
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
    app: tauri::AppHandle,
    meeting_id: String,
    local_label: String,
    person_id: String,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDetail, UiError> {
    let now = queue::now_rfc3339();
    let (detail, failures) =
        service::assign_speaker_and_export(&db, &meeting_id, &local_label, &person_id, &now)?;
    emit_auto_export_failures(&app, failures);
    Ok(detail)
}

#[tauri::command]
pub fn create_speaker_person(
    app: tauri::AppHandle,
    meeting_id: String,
    local_label: String,
    name: Option<String>,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDetail, UiError> {
    let now = queue::now_rfc3339();
    let (detail, failures) = service::create_speaker_person_and_export(
        &db,
        &meeting_id,
        &local_label,
        name.as_deref(),
        &now,
    )?;
    emit_auto_export_failures(&app, failures);
    Ok(detail)
}

#[tauri::command]
pub fn rename_speaker_person(
    app: tauri::AppHandle,
    meeting_id: String,
    local_label: String,
    name: String,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDetail, UiError> {
    let now = queue::now_rfc3339();
    let (detail, failures) =
        service::rename_speaker_person_and_export(&db, &meeting_id, &local_label, &name, &now)?;
    emit_auto_export_failures(&app, failures);
    Ok(detail)
}

#[tauri::command]
pub fn mark_speaker_unknown(
    app: tauri::AppHandle,
    meeting_id: String,
    local_label: String,
    db: tauri::State<'_, Database>,
) -> Result<MeetingDetail, UiError> {
    let now = queue::now_rfc3339();
    let (detail, failures) =
        service::mark_speaker_unknown_and_export(&db, &meeting_id, &local_label, &now)?;
    emit_auto_export_failures(&app, failures);
    Ok(detail)
}

#[tauri::command]
pub fn merge_speakers(
    app: tauri::AppHandle,
    meeting_id: String,
    local_labels: Vec<String>,
    db: tauri::State<'_, Database>,
    audio: tauri::State<'_, AudioImporter>,
) -> Result<ClusterEditResult, UiError> {
    let now = queue::now_rfc3339();
    let (result, failures) =
        service::merge_speakers_and_export(&db, &audio, &meeting_id, &local_labels, &now)?;
    emit_auto_export_failures(&app, failures);
    Ok(result)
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
    let emit_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let audio = app.state::<AudioImporter>();
        let runtime = app.state::<Runtime>();
        let diarizer = runtime.diarizer();
        let now = queue::now_rfc3339();
        let (result, failures) = service::split_speaker_and_export(
            &db,
            &audio,
            diarizer.as_deref(),
            &meeting_id,
            &local_label,
            &ranges,
            &now,
        )?;
        emit_auto_export_failures(&emit_app, failures);
        Ok(result)
    })
    .await
    .map_err(|_| UiError::internal())?
}

#[tauri::command]
pub fn unmatch_speaker(
    app: tauri::AppHandle,
    meeting_id: String,
    local_label: String,
    db: tauri::State<'_, Database>,
    audio: tauri::State<'_, AudioImporter>,
) -> Result<MeetingDetail, UiError> {
    let now = queue::now_rfc3339();
    let (detail, failures) =
        service::unmatch_speaker_and_export(&db, &audio, &meeting_id, &local_label, &now)?;
    emit_auto_export_failures(&app, failures);
    Ok(detail)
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
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<RuntimeStatus, UiError> {
    service::runtime_status(
        &db,
        &runtime,
        secrets.inner().as_ref(),
        &paths,
        &EnvSettings::from_process(),
    )
}

#[tauri::command]
pub fn get_settings(
    db: tauri::State<'_, Database>,
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<SettingsView, UiError> {
    service::settings_view(
        &db,
        &runtime,
        secrets.inner().as_ref(),
        &paths,
        &EnvSettings::from_process(),
    )
}

/// Metadata-only model-list probe (`GET {base}/models`).
///
/// The input key is write-only and never saved. This command does not create a
/// job, write to SQLite or change the keychain.
#[tauri::command]
pub async fn probe_asr_models(
    input: AsrProbeInput,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
) -> Result<Vec<String>, UiError> {
    service::probe_asr_models(
        secrets.inner().as_ref(),
        &EnvSettings::from_process(),
        input,
    )
    .await
}

#[tauri::command]
pub fn save_asr_settings(
    input: AsrSettingsInput,
    db: tauri::State<'_, Database>,
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<SettingsView, UiError> {
    let env = EnvSettings::from_process();
    service::save_asr_settings(
        &db,
        &runtime,
        secrets.inner().as_ref(),
        &env,
        &paths,
        input,
        &queue::now_rfc3339(),
    )?;
    service::settings_view(&db, &runtime, secrets.inner().as_ref(), &paths, &env)
}

#[tauri::command]
pub fn clear_asr_api_key(
    db: tauri::State<'_, Database>,
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<SettingsView, UiError> {
    let env = EnvSettings::from_process();
    service::clear_asr_api_key(&db, &runtime, secrets.inner().as_ref(), &env, &paths)?;
    service::settings_view(&db, &runtime, secrets.inner().as_ref(), &paths, &env)
}

#[tauri::command]
pub fn save_audio_retention(
    mode: RetentionMode,
    days: u32,
    db: tauri::State<'_, Database>,
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<SettingsView, UiError> {
    service::save_retention_settings(&db, mode, days)?;
    service::settings_view(
        &db,
        &runtime,
        secrets.inner().as_ref(),
        &paths,
        &EnvSettings::from_process(),
    )
}

#[tauri::command]
pub fn preview_retention_change(
    days: u32,
    db: tauri::State<'_, Database>,
) -> Result<RetentionPreview, UiError> {
    service::preview_retention_change(&db, days, &queue::now_rfc3339())
}

#[tauri::command]
pub fn apply_retention_to_existing(
    days: u32,
    db: tauri::State<'_, Database>,
    audio: tauri::State<'_, AudioImporter>,
) -> Result<RetentionApplyReport, UiError> {
    service::apply_retention_to_existing(&db, &audio, days, &queue::now_rfc3339())
}

#[tauri::command]
pub fn save_identity_settings(
    input: IdentitySettingsInput,
    db: tauri::State<'_, Database>,
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<SettingsView, UiError> {
    service::save_identity_settings(&db, input)?;
    service::settings_view(
        &db,
        &runtime,
        secrets.inner().as_ref(),
        &paths,
        &EnvSettings::from_process(),
    )
}

#[tauri::command]
pub fn save_export_settings(
    input: ExportSettingsInput,
    db: tauri::State<'_, Database>,
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<SettingsView, UiError> {
    service::save_export_settings(&db, input)?;
    service::settings_view(
        &db,
        &runtime,
        secrets.inner().as_ref(),
        &paths,
        &EnvSettings::from_process(),
    )
}

/// Persist the incoming-recordings folder chosen via the dialog plugin.
#[tauri::command]
pub fn save_import_folder(
    dir: Option<String>,
    db: tauri::State<'_, Database>,
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<SettingsView, UiError> {
    service::save_import_folder(&db, dir)?;
    service::settings_view(
        &db,
        &runtime,
        secrets.inner().as_ref(),
        &paths,
        &EnvSettings::from_process(),
    )
}

/// Scan the incoming-recordings folder off the UI thread.
#[tauri::command]
pub async fn scan_import_folder(app: tauri::AppHandle) -> Result<WatchScanResult, UiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let gate = app.state::<crate::watch::ScanGate>();
        let now = queue::now_rfc3339();
        service::scan_import_folder(&db, &now, &gate)
    })
    .await
    .map_err(|_| UiError::internal())?
}

/// Import a scanned candidate and optionally start processing it.
#[tauri::command]
pub async fn import_from_watch(
    app: tauri::AppHandle,
    fingerprint: String,
    start: bool,
) -> Result<MeetingDetail, UiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let audio = app.state::<AudioImporter>();
        let runtime = app.state::<Runtime>();
        let secrets = app.state::<Arc<dyn SecretStore>>();
        let paths = app.state::<AppPaths>();
        let worker = app.state::<Worker>();
        let env = EnvSettings::from_process();
        let status =
            service::runtime_status(&db, &runtime, secrets.inner().as_ref(), &paths, &env)?;
        let detail = service::import_from_watch(
            &db,
            &audio,
            status,
            &fingerprint,
            start,
            &queue::now_rfc3339(),
        )?;
        if start {
            worker.notify();
        }
        Ok(detail)
    })
    .await
    .map_err(|_| UiError::internal())?
}

/// Hide a candidate until the user chooses; the fingerprint stays recorded.
#[tauri::command]
pub fn ignore_watched_file(
    fingerprint: String,
    db: tauri::State<'_, Database>,
) -> Result<(), UiError> {
    service::ignore_watched_file(&db, &fingerprint, &queue::now_rfc3339())
}

#[tauri::command]
pub fn set_onboarding_completed(
    completed: bool,
    db: tauri::State<'_, Database>,
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<SettingsView, UiError> {
    service::set_onboarding_completed(&db, completed)?;
    service::settings_view(
        &db,
        &runtime,
        secrets.inner().as_ref(),
        &paths,
        &EnvSettings::from_process(),
    )
}

#[tauri::command]
pub fn get_model_migration_preview(
    model_id: String,
    db: tauri::State<'_, Database>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<ModelMigrationPreview, UiError> {
    service::model_migration_preview(&db, &paths, &EnvSettings::from_process(), &model_id)
}

#[tauri::command]
pub async fn migrate_embedding_model(
    app: tauri::AppHandle,
    model_id: String,
    archive_missing_audio: bool,
) -> Result<ModelMigrationReport, UiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let runtime = app.state::<Runtime>();
        let paths = app.state::<AppPaths>();
        service::migrate_embedding_model(
            &db,
            &runtime,
            &paths,
            &EnvSettings::from_process(),
            &model_id,
            archive_missing_audio,
            &queue::now_rfc3339(),
        )
    })
    .await
    .map_err(|_| UiError::internal())?
}

#[tauri::command]
pub fn list_people(
    query: Option<String>,
    db: tauri::State<'_, Database>,
) -> Result<Vec<PersonListItem>, UiError> {
    service::list_people(&db, query.as_deref().unwrap_or(""))
}

/// Same lazy attribution upgrade as `get_meeting`, scoped to the person's
/// meetings, so clean clips and voice examples can be rebuilt.
#[tauri::command]
pub async fn get_person(app: tauri::AppHandle, person_id: String) -> Result<PersonDetail, UiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let audio = app.state::<AudioImporter>();
        let runtime = app.state::<Runtime>();
        let diarizer = runtime.diarizer();
        let now = queue::now_rfc3339();
        service::ensure_person_attribution(&db, &audio, diarizer.as_deref(), &person_id, &now)?;
        service::get_person(&db, &person_id)
    })
    .await
    .map_err(|_| UiError::internal())?
}

/// Stored voice examples of a person; does not create missing ones.
#[tauri::command]
pub fn list_voice_examples(
    person_id: String,
    db: tauri::State<'_, Database>,
    audio: tauri::State<'_, AudioImporter>,
) -> Result<VoiceExamplesView, UiError> {
    service::list_voice_examples(&db, &audio, &person_id)
}

/// Lazy backfill of missing voice-example categories from meetings that still
/// have audio. Idempotent; called when the person card opens.
#[tauri::command]
pub async fn ensure_voice_examples(
    app: tauri::AppHandle,
    person_id: String,
) -> Result<VoiceExamplesView, UiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = app.state::<Database>();
        let audio = app.state::<AudioImporter>();
        service::ensure_voice_examples(&db, &audio, &person_id, &queue::now_rfc3339())
    })
    .await
    .map_err(|_| UiError::internal())?
}

/// Playable path of one example WAV for `convertFileSrc`.
#[tauri::command]
pub fn voice_example_source(
    person_id: String,
    example_id: String,
    audio: tauri::State<'_, AudioImporter>,
) -> Result<Option<String>, UiError> {
    service::voice_example_source(&audio, &person_id, &example_id)
}

#[tauri::command]
pub fn update_person(
    app: tauri::AppHandle,
    person_id: String,
    input: PersonUpdateInput,
    db: tauri::State<'_, Database>,
) -> Result<PersonDetail, UiError> {
    let now = queue::now_rfc3339();
    let (detail, failures) = service::update_person_and_export(&db, &person_id, input, &now)?;
    emit_auto_export_failures(&app, failures);
    Ok(detail)
}

#[tauri::command]
pub fn merge_people(
    app: tauri::AppHandle,
    source_person_id: String,
    target_person_id: String,
    db: tauri::State<'_, Database>,
    audio: tauri::State<'_, AudioImporter>,
) -> Result<MergePeopleResult, UiError> {
    let now = queue::now_rfc3339();
    let (result, failures) =
        service::merge_people_and_export(&db, &audio, &source_person_id, &target_person_id, &now)?;
    emit_auto_export_failures(&app, failures);
    Ok(result)
}

#[tauri::command]
pub fn delete_person(
    app: tauri::AppHandle,
    person_id: String,
    db: tauri::State<'_, Database>,
    audio: tauri::State<'_, AudioImporter>,
) -> Result<(), UiError> {
    let now = queue::now_rfc3339();
    let failures = service::delete_person_and_export(&db, &audio, &person_id, &now)?;
    emit_auto_export_failures(&app, failures);
    Ok(())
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

/// Export every ready meeting into the chosen folder without changing the
/// saved settings.
#[tauri::command]
pub fn export_all_ready(
    directory: String,
    locale: String,
    db: tauri::State<'_, Database>,
) -> Result<ExportAllResult, UiError> {
    service::export_all_ready(&db, &directory, &locale, &queue::now_rfc3339())
}

/// Retry automatic export into the saved folder.
#[tauri::command]
pub fn retry_auto_export(
    meeting_id: String,
    db: tauri::State<'_, Database>,
) -> Result<ExportResult, UiError> {
    service::retry_auto_export(&db, &meeting_id, &queue::now_rfc3339())
}

/// Download one optional model after an explicit user action.
///
/// The frontend sends only the catalog id. Progress is delivered over a Tauri
/// channel; the URL, size and checksum stay in Rust.
#[tauri::command]
pub async fn download_model(
    app: tauri::AppHandle,
    id: String,
    on_event: tauri::ipc::Channel<DownloadEvent>,
) -> Result<(), UiError> {
    let app_data = app.state::<AppPaths>().app_data.clone();
    let registry = app.state::<Arc<DownloadRegistry>>().inner().clone();
    models_download::download(registry, &app_data, &id, move |event| {
        let _ = on_event.send(event);
    })
    .await
    .map(|_| ())
    .map_err(UiError::from_model_download)
}

/// Ask an active download to stop. Returns `false` when nothing is running.
#[tauri::command]
pub fn cancel_model_download(
    id: String,
    registry: tauri::State<'_, Arc<DownloadRegistry>>,
) -> bool {
    registry.cancel(&id)
}
/// Download one Whisper model after an explicit user action.
#[tauri::command]
pub async fn download_asr_model(
    app: tauri::AppHandle,
    id: String,
    on_event: tauri::ipc::Channel<DownloadEvent>,
) -> Result<(), UiError> {
    let app_data = app.state::<AppPaths>().app_data.clone();
    let registry = app.state::<Arc<DownloadRegistry>>().inner().clone();
    let definition = crate::asr::catalog::find(&id)
        .ok_or_else(|| UiError::new(UiErrorCode::AsrModelNotDownloadable))?;
    models_download::download_asr(registry, &app_data, definition, move |event| {
        let _ = on_event.send(event);
    })
    .await
    .map(|_| ())
    .map_err(UiError::from_asr_model_download)
}

#[tauri::command]
pub fn cancel_asr_model_download(
    id: String,
    registry: tauri::State<'_, Arc<DownloadRegistry>>,
) -> bool {
    registry.cancel(&id)
}

#[tauri::command]
pub fn delete_asr_model(
    id: String,
    db: tauri::State<'_, Database>,
    runtime: tauri::State<'_, Runtime>,
    secrets: tauri::State<'_, Arc<dyn SecretStore>>,
    paths: tauri::State<'_, AppPaths>,
) -> Result<(), UiError> {
    service::delete_asr_model(
        &db,
        &runtime,
        secrets.inner().as_ref(),
        &EnvSettings::from_process(),
        &paths,
        &id,
    )
}
