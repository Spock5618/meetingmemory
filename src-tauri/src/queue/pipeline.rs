//! Pipeline execution for one claimed job.
//!
//! The queue is deliberately independent of concrete ASR and ONNX clients:
//! `PipelineExecutor` supplies those two expensive stages, and the rest
//! (registration, alignment, persistence) is deterministic SQLite work. Tests
//! use a synthetic executor; the application can use `LocalPipeline`.

use std::path::{Path, PathBuf};

use crate::align::{SpeakerAttribution, align_transcription_attributed, persist_alignment};
use crate::asr::{Transcriber, Transcription};
use crate::db::Database;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::MeetingsRepo;
use crate::db::models::{Job, Meeting};
use crate::db::settings::SettingsRepo;
use crate::diarize::{Diarization, Diarizer, Turn, apply_speech_gate};
use crate::identity::{RegistrationSummary, register_diarization};
use crate::voices;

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

    /// Root that holds `voices/<person_id>/`. `None` disables voice examples,
    /// as in the pipeline unit tests.
    fn voices_dir(&self) -> Option<&Path> {
        None
    }
}

/// Real executor backed by the configured ASR adapter and local ONNX diarizer.
///
/// Both stages are optional: a missing adapter produces a typed pipeline
/// error, which the queue retries and eventually reports as a failed job.
pub struct LocalPipeline<'a> {
    asr: Option<&'a dyn Transcriber>,
    diarizer: Option<&'a Diarizer>,
    voices_dir: Option<PathBuf>,
}

impl<'a> LocalPipeline<'a> {
    pub fn new(asr: Option<&'a dyn Transcriber>, diarizer: Option<&'a Diarizer>) -> Self {
        Self {
            asr,
            diarizer,
            voices_dir: None,
        }
    }

    /// Point the pipeline at the app-data `voices/` root. Examples are created
    /// after alignment and before the meeting becomes `ready`.
    pub fn with_voices_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.voices_dir = Some(dir.into());
        self
    }
}

impl PipelineExecutor for LocalPipeline<'_> {
    fn transcribe(&self, meeting: &Meeting, audio: &Path) -> Result<Transcription, PipelineError> {
        let client = self.asr.ok_or(PipelineError::AsrNotConfigured)?;
        client
            .transcribe(audio, meeting.language.as_deref())
            .map_err(PipelineError::from)
    }

    fn diarize(&self, _meeting: &Meeting, audio: &Path) -> Result<Diarization, PipelineError> {
        let diarizer = self.diarizer.ok_or(PipelineError::DiarizerNotConfigured)?;
        diarizer.diarize(audio).map_err(PipelineError::from)
    }

    fn voices_dir(&self) -> Option<&Path> {
        self.voices_dir.as_deref()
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
    let attribution = speaker_attribution(db, meeting_id)?;
    let alignment = align_transcription_attributed(&transcription, &effective, &attribution)?;
    let segments = persist_alignment(db, meeting_id, &alignment)?;

    // Best-effort: examples must exist before `ready` (and before retention may
    // remove the full audio in `after_processing`), but a slicing failure must
    // not fail the transcript.
    if let Some(voices_dir) = executor.voices_dir()
        && let Err(error) = voices::create_for_meeting(db, voices_dir, meeting_id, now, audio)
    {
        eprintln!("voice examples skipped: {}", error.code());
    }

    Ok(PipelineOutput {
        segments,
        registration,
    })
}

/// Short-window activity of every live cluster for word attribution.
///
/// Pre-UX-003 meetings have no `active_turns`; their stored turns are used so
/// alignment keeps the old monotone assignment instead of dropping words.
fn speaker_attribution(
    db: &Database,
    meeting_id: &str,
) -> Result<Vec<SpeakerAttribution>, PipelineError> {
    let clusters = db.with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, meeting_id))?;
    Ok(clusters
        .into_iter()
        .filter(|cluster| cluster.status != crate::db::models::SpeakerStatus::Superseded)
        .map(|cluster| SpeakerAttribution {
            local_label: cluster.local_label,
            similarity: cluster.confidence,
            active_turns: if cluster.active_turns.is_empty() {
                cluster.turns
            } else {
                cluster.active_turns
            },
        })
        .collect())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asr::TranscribeError;
    use crate::db::models::MeetingStatus;

    struct FakeTranscriber;

    impl Transcriber for FakeTranscriber {
        fn transcribe(
            &self,
            audio: &Path,
            language: Option<&str>,
        ) -> Result<Transcription, TranscribeError> {
            assert_eq!(audio, Path::new("audio.wav"));
            Ok(Transcription {
                text: "synthetic transcript".to_string(),
                language: language.map(str::to_string),
                duration_ms: Some(1_000),
                words: Vec::new(),
                segments: Vec::new(),
                provider: "fake".to_string(),
                model: "fake-model".to_string(),
                word_timestamps: false,
            })
        }
    }

    fn meeting() -> Meeting {
        Meeting {
            id: "mtg_synthetic".to_string(),
            title: Some("Synthetic meeting".to_string()),
            started_at: "2026-12-08T00:00:00Z".to_string(),
            duration_ms: 1_000,
            status: MeetingStatus::Imported,
            language: Some("en".to_string()),
            asr_provider: None,
            asr_model: None,
            audio_path: None,
            audio_delete_after: None,
            diarization_model: None,
            diarization_version: None,
        }
    }

    #[test]
    fn local_pipeline_transcribes_through_the_transcriber_seam() {
        let transcriber = FakeTranscriber;
        let pipeline = LocalPipeline::new(Some(&transcriber), None);

        let output = pipeline
            .transcribe(&meeting(), Path::new("audio.wav"))
            .expect("fake transcription");

        assert_eq!(output.text, "synthetic transcript");
        assert_eq!(output.provider, "fake");
        assert_eq!(output.language.as_deref(), Some("en"));
    }

    #[test]
    fn local_pipeline_reports_missing_transcriber() {
        let pipeline = LocalPipeline::new(None, None);

        let error = pipeline
            .transcribe(&meeting(), Path::new("audio.wav"))
            .expect_err("missing transcriber");

        assert!(matches!(error, PipelineError::AsrNotConfigured));
    }
}
