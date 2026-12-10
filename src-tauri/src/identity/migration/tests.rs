use std::fs;
use std::path::Path;

use serde_json::json;

use crate::db::Database;
use crate::db::history::HistoryRepo;
use crate::db::jobs::{JobsRepo, NewJob};
use crate::db::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker};
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::Word;
use crate::db::models::{
    EmbeddingModel, HistoryAction, HistoryActor, JobStatus, MeetingStatus, ProfileStatus,
    SpeakerLinkEventDraft, SpeakerStatus, TimeRange,
};
use crate::db::people::{NewPerson, PeopleRepo};
use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
use crate::db::segments::{NewSegment, SegmentsRepo};
use crate::db::settings::SettingsRepo;
use crate::diarize::RangeEmbedding;

use super::{EmbeddingRecomputer, MigrationError, migrate, preview};

const AT: &str = "2026-12-05T00:00:00Z";
const MEETING: &str = "meeting_01";

struct FakeEmbedder {
    dim: usize,
}

impl EmbeddingRecomputer for FakeEmbedder {
    fn embedding_dim(&self) -> usize {
        self.dim
    }

    fn embed_ranges(
        &self,
        _wav: &Path,
        ranges: &[Vec<TimeRange>],
    ) -> Result<Vec<RangeEmbedding>, String> {
        Ok(ranges
            .iter()
            .map(|_| RangeEmbedding {
                embedding: vec![1.0, 0.0, 0.0],
                dim: self.dim,
                quality: 0.9,
                samples: 2,
            })
            .collect())
    }
}

fn old_model() -> EmbeddingModel {
    EmbeddingModel {
        model: "old-model".to_string(),
        version: "1".to_string(),
        dim: 2,
    }
}

fn target_model() -> EmbeddingModel {
    EmbeddingModel {
        model: "target-model".to_string(),
        version: "1".to_string(),
        dim: 3,
    }
}

struct Fixture {
    db: Database,
    _dir: tempfile::TempDir,
    audio: std::path::PathBuf,
    profile_id: String,
    cluster_id: String,
}

fn fixture(audio_present: bool) -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let audio = dir.path().join("meeting_01.wav");
    if audio_present {
        fs::write(&audio, b"synthetic wav").expect("audio");
    }
    let audio_path = audio.to_string_lossy().into_owned();
    let db = Database::open_in_memory().expect("db");
    let (profile_id, cluster_id) = db
        .with_conn(|conn| {
            MeetingsRepo::create(
                conn,
                &NewMeeting {
                    id: MEETING.to_string(),
                    title: Some("Synthetic sync".to_string()),
                    started_at: AT.to_string(),
                    duration_ms: 60_000,
                    status: MeetingStatus::Ready,
                    language: Some("en".to_string()),
                    asr_provider: None,
                    asr_model: None,
                    audio_path: if audio_present {
                        Some(audio_path.clone())
                    } else {
                        None
                    },
                    audio_delete_after: None,
                },
            )?;
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let profile = VoiceProfilesRepo::create(
                conn,
                &NewVoiceProfile {
                    person_id: person.id.clone(),
                    embedding: vec![1.0, 0.0],
                    model: old_model().model,
                    model_version: old_model().version,
                    source_meeting_id: Some(MEETING.to_string()),
                    speech_ms: 30_000,
                    samples: 2,
                    quality: 0.9,
                    status: ProfileStatus::Active,
                    created_at: AT.to_string(),
                    rejected_at: None,
                },
            )?;
            let cluster = MeetingSpeakersRepo::create(
                conn,
                &NewMeetingSpeaker {
                    meeting_id: MEETING.to_string(),
                    local_label: "SPK_00".to_string(),
                    turns: vec![TimeRange {
                        start_ms: 0,
                        end_ms: 30_000,
                    }],
                    speech_ms: 30_000,
                    samples: 2,
                    embedding: vec![1.0, 0.0],
                    model: old_model().model,
                    model_version: old_model().version,
                    quality: 0.9,
                    created_at: AT.to_string(),
                    exclusive_turns: Vec::new(),
                    active_turns: Vec::new(),
                },
            )?;
            HistoryRepo::append(
                conn,
                &SpeakerLinkEventDraft {
                    at: AT.to_string(),
                    action: HistoryAction::ProfileCreate,
                    actor: HistoryActor::Auto,
                    meeting_speaker_id: Some(cluster.id.clone()),
                    person_id: Some(person.id.clone()),
                    payload: json!({
                        "source": "auto",
                        "profile_id": profile.id,
                    }),
                },
            )?;
            SettingsRepo::set_active_model_in(conn, Some(&old_model()))?;
            SegmentsRepo::replace_for_meeting(
                conn,
                MEETING,
                &[NewSegment {
                    start_ms: 0,
                    end_ms: 2_000,
                    local_label: "SPK_00".to_string(),
                    text: "Synthetic text".to_string(),
                    words: vec![Word {
                        text: "Synthetic".to_string(),
                        start_ms: 0,
                        end_ms: 500,
                        confidence: None,
                        speakers: Vec::new(),
                    }],
                    speakers: Vec::new(),
                }],
            )?;
            Ok((profile.id, cluster.id))
        })
        .expect("fixture");
    Fixture {
        db,
        _dir: dir,
        audio,
        profile_id,
        cluster_id,
    }
}

#[test]
fn preview_and_migrate_reembed_from_audio() {
    let fixture = fixture(true);
    let before_segments = fixture
        .db
        .with_conn(|conn| SegmentsRepo::list_by_meeting(conn, MEETING))
        .expect("segments");
    let preview_value = preview(&fixture.db, &target_model()).expect("preview");
    assert_eq!(preview_value.from, Some(old_model()));
    assert_eq!(preview_value.stale, 1);
    assert_eq!(preview_value.reembeddable, 1);
    assert_eq!(preview_value.without_audio, 0);
    assert_eq!(preview_value.active_jobs, 0);

    let report = migrate(
        &fixture.db,
        &FakeEmbedder { dim: 3 },
        &target_model(),
        false,
        AT,
    )
    .expect("migrate");
    assert_eq!(report.reembedded, 1);
    assert_eq!(report.archived, 0);

    fixture
        .db
        .with_conn(|conn| {
            let profile = VoiceProfilesRepo::get(conn, &fixture.profile_id)?.expect("profile");
            assert_eq!(profile.status, ProfileStatus::Active);
            assert_eq!(profile.model, target_model().model);
            assert_eq!(profile.dim, target_model().dim);
            assert_eq!(profile.speech_ms, 30_000);
            assert_eq!(profile.samples, 2);
            assert_eq!(SettingsRepo::active_model(conn)?, Some(target_model()));

            let cluster = MeetingSpeakersRepo::get(conn, &fixture.cluster_id)?.expect("cluster");
            assert_eq!(cluster.status, SpeakerStatus::Unknown);
            assert_eq!(cluster.embedding, vec![1.0, 0.0]);

            let segments = SegmentsRepo::list_by_meeting(conn, MEETING)?;
            assert_eq!(segments.len(), before_segments.len());
            assert_eq!(segments[0].local_label, "SPK_00");

            let actions: Vec<HistoryAction> = HistoryRepo::list_recent(conn, 100)?
                .into_iter()
                .map(|event| event.action)
                .collect();
            assert!(actions.contains(&HistoryAction::ProfileStale));
            assert!(
                actions
                    .iter()
                    .filter(|action| **action == HistoryAction::ModelMigration)
                    .count()
                    >= 2
            );
            Ok(())
        })
        .expect("stored migration");
}

#[test]
fn repeated_migration_is_already_active() {
    let fixture = fixture(true);
    migrate(
        &fixture.db,
        &FakeEmbedder { dim: 3 },
        &target_model(),
        false,
        AT,
    )
    .expect("first");
    assert!(matches!(
        migrate(
            &fixture.db,
            &FakeEmbedder { dim: 3 },
            &target_model(),
            false,
            AT,
        ),
        Err(MigrationError::AlreadyActive)
    ));
}

#[test]
fn missing_audio_stays_stale_or_is_archived_by_flag() {
    let stale_fixture = fixture(false);
    let preview_value = preview(&stale_fixture.db, &target_model()).expect("preview");
    assert_eq!(preview_value.reembeddable, 0);
    assert_eq!(preview_value.without_audio, 1);

    let report = migrate(
        &stale_fixture.db,
        &FakeEmbedder { dim: 3 },
        &target_model(),
        false,
        AT,
    )
    .expect("migrate");
    assert_eq!(report.skipped, 1);
    assert_eq!(report.archived, 0);
    stale_fixture
        .db
        .with_conn(|conn| {
            let profile =
                VoiceProfilesRepo::get(conn, &stale_fixture.profile_id)?.expect("profile");
            assert_eq!(profile.status, ProfileStatus::Stale);
            Ok(())
        })
        .expect("stale");

    let archived_fixture = fixture(false);
    let report = migrate(
        &archived_fixture.db,
        &FakeEmbedder { dim: 3 },
        &target_model(),
        true,
        AT,
    )
    .expect("migrate with archive");
    assert_eq!(report.archived, 1);
    archived_fixture
        .db
        .with_conn(|conn| {
            let profile =
                VoiceProfilesRepo::get(conn, &archived_fixture.profile_id)?.expect("profile");
            assert_eq!(profile.status, ProfileStatus::Rejected);
            assert_eq!(profile.rejected_at.as_deref(), Some(AT));
            let actions: Vec<HistoryAction> = HistoryRepo::list_recent(conn, 100)?
                .into_iter()
                .map(|event| event.action)
                .collect();
            assert!(actions.contains(&HistoryAction::ProfileReject));
            Ok(())
        })
        .expect("archived");
}

#[test]
fn active_jobs_block_migration() {
    let fixture = fixture(true);
    fixture
        .db
        .with_conn(|conn| {
            JobsRepo::create(
                conn,
                &NewJob {
                    meeting_id: Some(MEETING.to_string()),
                    job_type: "pipeline".to_string(),
                    status: JobStatus::Pending,
                    progress: 0.0,
                    error: None,
                    attempts: 0,
                    next_retry_at: None,
                    created_at: AT.to_string(),
                },
            )
        })
        .expect("job");
    assert_eq!(
        preview(&fixture.db, &target_model())
            .expect("preview")
            .active_jobs,
        1
    );
    assert!(matches!(
        migrate(
            &fixture.db,
            &FakeEmbedder { dim: 3 },
            &target_model(),
            false,
            AT,
        ),
        Err(MigrationError::Busy)
    ));
}

#[test]
fn incompatible_dimension_is_rejected() {
    let fixture = fixture(true);
    assert!(matches!(
        migrate(
            &fixture.db,
            &FakeEmbedder { dim: 2 },
            &target_model(),
            false,
            AT,
        ),
        Err(MigrationError::Incompatible)
    ));
}

#[test]
fn superseded_cluster_is_skipped() {
    let fixture = fixture(true);
    fixture
        .db
        .with_conn(|conn| {
            MeetingSpeakersRepo::supersede_in(
                conn,
                &fixture.cluster_id,
                &["ms_9999".to_string()],
                AT,
            )
        })
        .expect("supersede");
    let report = migrate(
        &fixture.db,
        &FakeEmbedder { dim: 3 },
        &target_model(),
        true,
        AT,
    )
    .expect("migrate");
    assert_eq!(report.skipped, 1);
    assert_eq!(report.archived, 0);
}

#[test]
fn empty_registry_sets_the_active_model() {
    let db = Database::open_in_memory().expect("db");
    let report =
        migrate(&db, &FakeEmbedder { dim: 3 }, &target_model(), false, AT).expect("migrate");
    assert_eq!(report.stale, 0);
    db.with_conn(|conn| {
        assert_eq!(SettingsRepo::active_model(conn)?, Some(target_model()));
        Ok(())
    })
    .expect("active");
}

#[test]
fn audio_path_is_not_required_for_preview() {
    let fixture = fixture(true);
    assert!(fixture.audio.is_file());
    assert_eq!(
        preview(&fixture.db, &target_model())
            .expect("preview")
            .reembeddable,
        1
    );
}
