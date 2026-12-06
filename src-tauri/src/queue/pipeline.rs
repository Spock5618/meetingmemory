//! Pipeline execution for one claimed job.
//!
//! The queue is deliberately independent of concrete ASR and ONNX clients:
//! `PipelineExecutor` supplies those two expensive stages, and the rest
//! (registration, alignment, persistence) is deterministic SQLite work. Tests
//! use a synthetic executor; the application can use `LocalPipeline`.

use std::path::Path;

use crate::align::{align_transcription, persist_alignment};
use crate::asr::{AsrClient, LocalAsrClient, Transcription};
use crate::db::Database;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::MeetingsRepo;
use crate::db::models::{Job, Meeting};
use crate::db::settings::SettingsRepo;
use crate::diarize::{Diarization, Diarizer, Turn, apply_speech_gate};
use crate::identity::{RegistrationSummary, register_diarization};

use super::error::PipelineError;
use super::{PipelineStage, stage};

/// Summary of a successful pipeline run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PipelineOutput {
    /// Number of rows written to `segments`.
    pub segments: usize,
    /// Matching summary, or `None` when the meeting already had clusters and
    /// registration was skipped to keep a retry idempotent.
    pub registration: Option<RegistrationSummary>,
}

/// The two expensive stages of the local pipeline.
pub trait PipelineExecutor {
    fn transcribe(&self, meeting: &Meeting, audio: &Path) -> Result<Transcription, PipelineError>;

    fn diarize(&self, meeting: &Meeting, audio: &Path) -> Result<Diarization, PipelineError>;
}

/// Real executor backed by the configured ASR client and local ONNX diarizer.
///
/// Both clients are optional: a missing client produces a typed pipeline
/// error, which the queue retries and eventually reports as a failed job.
pub struct LocalPipeline<'a> {
    asr: Option<&'a AsrClient>,
    local_asr: Option<&'a LocalAsrClient>,
    diarizer: Option<&'a Diarizer>,
}

impl<'a> LocalPipeline<'a> {
    pub fn new(
        asr: Option<&'a AsrClient>,
        local_asr: Option<&'a LocalAsrClient>,
        diarizer: Option<&'a Diarizer>,
    ) -> Self {
        Self {
            asr,
            local_asr,
            diarizer,
        }
    }
}

impl PipelineExecutor for LocalPipeline<'_> {
    fn transcribe(&self, meeting: &Meeting, audio: &Path) -> Result<Transcription, PipelineError> {
        if let Some(client) = self.local_asr {
            return client
                .transcribe(audio, meeting.language.as_deref())
                .map_err(PipelineError::from);
        }
        let client = self.asr.ok_or(PipelineError::AsrNotConfigured)?;
        let future = client.transcribe(audio, meeting.language.as_deref());
        // Run the request on a scoped thread so a caller that happens to be
        // inside another async runtime does not hit a nested `block_on`.
        let result = std::thread::scope(|scope| {
            scope
                .spawn(|| tauri::async_runtime::block_on(future))
                .join()
                .map_err(|_| PipelineError::Executor("ASR worker panicked".to_string()))
        })?;
        result.map_err(PipelineError::from)
    }

    fn diarize(&self, _meeting: &Meeting, audio: &Path) -> Result<Diarization, PipelineError> {
        let diarizer = self.diarizer.ok_or(PipelineError::DiarizerNotConfigured)?;
        diarizer.diarize(audio).map_err(PipelineError::from)
    }
}

pub(crate) fn execute(
    db: &Database,
    executor: &impl PipelineExecutor,
    job: &Job,
    now: &str,
) -> Result<PipelineOutput, PipelineError> {
    let meeting_id = job
        .meeting_id
        .as_deref()
        .ok_or(PipelineError::MeetingNotFound)?;

    stage(db, job.id, PipelineStage::Preparing, now)?;
    let meeting = load_meeting(db, meeting_id)?;
    let audio_path = meeting
        .audio_path
        .as_deref()
        .ok_or(PipelineError::MissingAudio)?;
    let audio = Path::new(audio_path);
    if !audio.is_file() {
        return Err(PipelineError::AudioNotFound);
    }

    stage(db, job.id, PipelineStage::Transcribing, now)?;
    let transcription = executor.transcribe(&meeting, audio)?;
    db.with_conn(|conn| {
        MeetingsRepo::update_asr_metadata(
            conn,
            meeting_id,
            &transcription.provider,
            &transcription.model,
            transcription.language.as_deref(),
        )
    })?;

    stage(db, job.id, PipelineStage::Diarizing, now)?;
    let diarization = executor.diarize(&meeting, audio)?;
    let min_speech_ms = db
        .with_conn(|conn| SettingsRepo::identity_settings(conn))?
        .min_speech_match_ms;
    let diarization = apply_speech_gate(diarization, min_speech_ms);
    db.with_conn(|conn| {
        MeetingsRepo::update_diarization_metadata(
            conn,
            meeting_id,
            &diarization.model.segmentation_model,
            &diarization.model.model_version,
        )
    })?;

    stage(db, job.id, PipelineStage::Matching, now)?;
    let already_registered =
        db.with_conn(|conn| MeetingSpeakersRepo::has_clusters(conn, meeting_id))?;
    let registration = if already_registered {
        None
    } else {
        Some(register_diarization(db, meeting_id, &diarization, now)?)
    };

    // After a crash between registration and alignment the stored clusters
    // are the source of truth. Reusing their turns keeps a retry from
    // re-matching speakers or creating dangling local labels.
    let turns = if already_registered {
        registered_turns(db, meeting_id)?
    } else {
        diarization.turns.clone()
    };

    stage(db, job.id, PipelineStage::Aligning, now)?;
    let effective = Diarization {
        turns,
        ..diarization.clone()
    };
    let alignment = align_transcription(&transcription, &effective)?;
    let segments = persist_alignment(db, meeting_id, &alignment)?;

    Ok(PipelineOutput {
        segments,
        registration,
    })
}

fn load_meeting(db: &Database, meeting_id: &str) -> Result<Meeting, PipelineError> {
    db.with_conn(|conn| MeetingsRepo::get(conn, meeting_id))?
        .ok_or(PipelineError::MeetingNotFound)
}

pub(crate) fn registered_turns(
    db: &Database,
    meeting_id: &str,
) -> Result<Vec<Turn>, PipelineError> {
    let clusters = db.with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, meeting_id))?;
    let mut turns = Vec::new();
    for cluster in clusters {
        // After a manual merge/split the old clusters stay in the table as
        // `superseded` history. A retry must reuse only live labels; otherwise
        // it would relabel words back to retired clusters.
        if cluster.status == crate::db::models::SpeakerStatus::Superseded {
            continue;
        }
        for range in cluster.turns {
            turns.push(Turn {
                start_ms: range.start_ms,
                end_ms: range.end_ms,
                local_label: cluster.local_label.clone(),
            });
        }
    }
    turns.sort_by(|left, right| {
        left.start_ms
            .cmp(&right.start_ms)
            .then(left.end_ms.cmp(&right.end_ms))
            .then(left.local_label.cmp(&right.local_label))
    });
    Ok(turns)
}
