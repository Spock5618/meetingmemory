use std::fs;

use rusqlite::Connection;
use serde_json::Value;
use tempfile::TempDir;

use crate::db::Database;
use crate::db::jobs::{JobsRepo, NewJob};
use crate::db::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker, SpeakerLinkUpdate};
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{
    Candidate, EmbeddingModel, JobStatus, LinkSource, MeetingStatus, ProfileStatus, SpeakerStatus,
    TimeRange, Word,
};
use crate::db::name_visibility::NameVisibilityRepo;
use crate::db::people::{NewPerson, PeopleRepo};
use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
use crate::db::segments::{NewSegment, SegmentsRepo};
use crate::db::settings::SettingsRepo;

use super::markdown::{collapse_whitespace, escape_markdown, render_markdown, render_timestamp};
use super::transcript::{
    AsrInfo, DiarizationInfo, EmbeddingInfo, Generator, MeetingExport, SegmentExport,
    SegmentSpeakerExport, SegmentStatus, SpeakerExport, TranscriptExport, WordExport,
};
use super::{ExportError, ExportLocale, build_export, write_export};

const AT: &str = "2026-12-05T00:00:00Z";
const EXPORTED_AT: &str = "2026-12-06T12:00:00Z";
const MEETING: &str = "meeting_01";
const MODEL: &str = "synthetic-embedding";
const VERSION: &str = "1";

fn meeting(status: MeetingStatus) -> NewMeeting {
    NewMeeting {
        id: MEETING.to_string(),
        title: Some("  Synthetic sync  ".to_string()),
        started_at: AT.to_string(),
        duration_ms: 60_000,
        status,
        language: Some("en".to_string()),
        asr_provider: None,
        asr_model: None,
        audio_path: None,
        audio_delete_after: None,
    }
}

fn person(name: &str) -> NewPerson {
    NewPerson {
        display_name: Some(name.to_string()),
        aliases: Vec::new(),
        notes: None,
        color: None,
        created_at: AT.to_string(),
    }
}

fn profile(person_id: &str) -> NewVoiceProfile {
    NewVoiceProfile {
        person_id: person_id.to_string(),
        embedding: vec![1.0, 0.0],
        model: MODEL.to_string(),
        model_version: VERSION.to_string(),
        source_meeting_id: Some(MEETING.to_string()),
        speech_ms: 30_000,
        samples: 3,
        quality: 0.9,
        status: ProfileStatus::Active,
        created_at: AT.to_string(),
        rejected_at: None,
    }
}

fn new_cluster(label: &str, start_ms: i64, end_ms: i64) -> NewMeetingSpeaker {
    NewMeetingSpeaker {
        meeting_id: MEETING.to_string(),
        local_label: label.to_string(),
        turns: vec![TimeRange { start_ms, end_ms }],
        speech_ms: end_ms - start_ms,
        samples: 2,
        embedding: vec![1.0, 0.0],
        model: MODEL.to_string(),
        model_version: VERSION.to_string(),
        quality: 0.9,
        created_at: AT.to_string(),
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
    }
}

fn add_cluster(conn: &Connection, label: &str, start_ms: i64, end_ms: i64) -> String {
    MeetingSpeakersRepo::create_in(conn, &new_cluster(label, start_ms, end_ms))
        .expect("cluster")
        .id
}

#[allow(clippy::too_many_arguments)]
fn link(
    conn: &Connection,
    id: &str,
    status: SpeakerStatus,
    person_id: Option<&str>,
    profile_id: Option<&str>,
    confidence: Option<f64>,
    candidates: Vec<Candidate>,
    link_source: Option<LinkSource>,
) {
    MeetingSpeakersRepo::update_link_in(
        conn,
        id,
        &SpeakerLinkUpdate {
            profile_id: profile_id.map(str::to_string),
            person_id: person_id.map(str::to_string),
            confidence,
            runner_up: None,
            margin: None,
            candidates,
            status,
            link_source,
            updated_at: AT.to_string(),
        },
        None,
    )
    .expect("link update");
}

struct Fixture {
    db: Database,
    person_a: String,
    profile_a: String,
}

fn fixture(status: MeetingStatus) -> Fixture {
    let db = Database::open_in_memory().expect("db");
    let (person_a, profile_a) = db
        .with_conn(|conn| {
            MeetingsRepo::create(conn, &meeting(status))?;
            let person_a = PeopleRepo::create(conn, &person("Person A"))?;
            let profile_a = VoiceProfilesRepo::create(conn, &profile(&person_a.id))?;
            Ok((person_a.id, profile_a.id))
        })
        .expect("fixture");
    Fixture {
        db,
        person_a,
        profile_a,
    }
}

fn ready_fixture() -> Fixture {
    let fixture = fixture(MeetingStatus::Ready);
    fixture
        .db
        .with_conn(|conn| {
            MeetingsRepo::update_asr_metadata(
                conn,
                MEETING,
                "synthetic-asr",
                "synthetic-model",
                Some("en"),
            )?;
            MeetingsRepo::update_diarization_metadata(
                conn,
                MEETING,
                "synthetic-segmentation",
                "2",
            )?;

            let auto = add_cluster(conn, "SPK_00", 0, 5_000);
            link(
                conn,
                &auto,
                SpeakerStatus::Auto,
                Some(&fixture.person_a),
                Some(&fixture.profile_a),
                Some(0.97),
                Vec::new(),
                Some(LinkSource::Auto),
            );

            let review = add_cluster(conn, "SPK_01", 5_000, 9_000);
            link(
                conn,
                &review,
                SpeakerStatus::NeedsReview,
                None,
                None,
                Some(0.41),
                vec![Candidate {
                    person_id: fixture.person_a.clone(),
                    profile_id: fixture.profile_a.clone(),
                    score: 0.41,
                }],
                None,
            );

            let unknown = add_cluster(conn, "SPK_02", 9_000, 12_000);
            link(
                conn,
                &unknown,
                SpeakerStatus::Unknown,
                None,
                None,
                None,
                Vec::new(),
                None,
            );

            let rejected = add_cluster(conn, "SPK_03", 12_000, 15_000);
            link(
                conn,
                &rejected,
                SpeakerStatus::Rejected,
                None,
                None,
                None,
                Vec::new(),
                Some(LinkSource::User),
            );

            // Superseded history must not appear in the export.
            let retired = add_cluster(conn, "SPK_04", 15_000, 18_000);
            MeetingSpeakersRepo::set_superseded(
                conn,
                &retired,
                std::slice::from_ref(&auto),
                AT,
                &crate::db::models::SpeakerLinkEventDraft {
                    at: AT.to_string(),
                    action: crate::db::models::HistoryAction::MergeClusters,
                    actor: crate::db::models::HistoryActor::User,
                    meeting_speaker_id: Some(retired.clone()),
                    person_id: None,
                    payload: serde_json::json!({}),
                },
            )?;
            Ok(())
        })
        .expect("ready fixture");

    fixture
        .db
        .with_conn(|conn| {
            SegmentsRepo::replace_for_meeting(
                conn,
                MEETING,
                &[
                    NewSegment {
                        start_ms: 0,
                        end_ms: 5_000,
                        local_label: "SPK_00".to_string(),
                        text: "Synthetic first line.".to_string(),
                        words: vec![
                            Word {
                                text: "Synthetic".to_string(),
                                start_ms: 0,
                                end_ms: 900,
                                confidence: Some(0.98),
                                speakers: Vec::new(),
                            },
                            Word {
                                text: "first".to_string(),
                                start_ms: 900,
                                end_ms: 1_500,
                                confidence: None,
                                speakers: Vec::new(),
                            },
                        ],
                        speakers: Vec::new(),
                    },
                    NewSegment {
                        start_ms: 5_000,
                        end_ms: 9_000,
                        local_label: "SPK_01".to_string(),
                        text: "Synthetic second line.".to_string(),
                        words: Vec::new(),
                        speakers: Vec::new(),
                    },
                    NewSegment {
                        start_ms: 9_000,
                        end_ms: 12_000,
                        local_label: "SPK_02".to_string(),
                        text: "Synthetic third line.".to_string(),
                        words: Vec::new(),
                        speakers: Vec::new(),
                    },
                    NewSegment {
                        start_ms: 12_000,
                        end_ms: 15_000,
                        local_label: "SPK_03".to_string(),
                        text: "Synthetic fourth line.".to_string(),
                        words: Vec::new(),
                        speakers: Vec::new(),
                    },
                ],
            )
        })
        .expect("segments");
    fixture
}

fn export(fixture: &Fixture) -> TranscriptExport {
    build_export(&fixture.db, MEETING, EXPORTED_AT).expect("build export")
}

fn as_value(transcript: &TranscriptExport) -> Value {
    serde_json::to_value(transcript).expect("json")
}

#[test]
fn json_matches_the_v2_shape_and_has_no_extra_fields() {
    let fixture = ready_fixture();
    let transcript = export(&fixture);
    let value = as_value(&transcript);

    assert_eq!(value["version"], 2);
    assert_eq!(value["exported_at"], EXPORTED_AT);
    let object = value.as_object().expect("object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(
        keys,
        vec![
            "exported_at",
            "generator",
            "meeting",
            "segments",
            "speakers",
            "version"
        ]
    );

    let generator = &value["generator"];
    assert_eq!(generator["app"], "MeetingMemory");
    assert_eq!(generator["app_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(generator["asr"]["provider"], "synthetic-asr");
    assert_eq!(generator["asr"]["model"], "synthetic-model");
    assert!(generator["asr"]["version"].is_null());
    assert_eq!(generator["diarization"]["model"], "synthetic-segmentation");
    assert_eq!(generator["diarization"]["version"], "2");
    assert_eq!(generator["embedding"]["model"], MODEL);
    assert_eq!(generator["embedding"]["version"], VERSION);
    assert_eq!(generator["embedding"]["dim"], 2);

    assert_eq!(value["meeting"]["id"], MEETING);
    assert_eq!(value["meeting"]["title"], "Synthetic sync");
    assert_eq!(value["meeting"]["date"], "2026-12-05");
    assert_eq!(value["meeting"]["started_at"], AT);
    assert_eq!(value["meeting"]["duration_ms"], 60_000);
    assert_eq!(value["meeting"]["language"], "en");

    let speakers = value["speakers"].as_array().expect("speakers");
    assert_eq!(speakers.len(), 4, "superseded must be excluded");
    assert_eq!(speakers[0]["status"], "auto");
    assert_eq!(speakers[0]["id"], fixture.person_a);
    assert_eq!(speakers[0]["name"], "Person A");
    assert_eq!(speakers[0]["profile_id"], fixture.profile_a);
    assert_eq!(speakers[0]["confidence"], 0.97);
    assert!(speakers[0]["suggested_id"].is_null());

    assert_eq!(speakers[1]["status"], "needs_review");
    assert!(speakers[1]["id"].is_null());
    assert!(speakers[1]["profile_id"].is_null());
    assert_eq!(speakers[1]["suggested_id"], fixture.person_a);
    assert_eq!(speakers[1]["confidence"], 0.41);

    assert_eq!(speakers[2]["status"], "unknown");
    assert!(speakers[2]["id"].is_null());
    assert!(speakers[2]["confidence"].is_null());

    assert_eq!(speakers[3]["status"], "rejected");
    assert!(speakers[3]["id"].is_null());
    assert!(speakers[3]["suggested_id"].is_null());

    let segments = value["segments"].as_array().expect("segments");
    assert_eq!(segments.len(), 4);
    assert_eq!(segments[0]["speakers"][0]["person_id"], fixture.person_a);
    assert_eq!(segments[0]["speakers"][0]["similarity"], 0.97);
    assert_eq!(segments[0]["status"], "ok");
    assert_eq!(segments[0]["overlap"], false);
    assert_eq!(segments[0]["words"][0]["text"], "Synthetic");
    assert_eq!(segments[0]["words"][0]["confidence"], 0.98);
    assert!(segments[0]["words"][1]["confidence"].is_null());
    assert_eq!(segments[1]["speakers"][0]["person_id"], fixture.person_a);
    assert_eq!(segments[1]["speakers"][0]["suggested"], true);
    assert_eq!(segments[1]["speakers"][0]["below_threshold"], true);
    assert_eq!(segments[1]["status"], "unknown_speaker");
    assert_eq!(segments[1]["words"], serde_json::json!([]));
}

#[test]
fn hidden_name_exports_null_and_markdown_uses_the_stable_id() {
    let fixture = ready_fixture();
    fixture
        .db
        .with_conn(|conn| NameVisibilityRepo::hide_in_all_meetings(conn, &fixture.person_a, AT))
        .expect("hide name");

    let transcript = export(&fixture);
    let value = as_value(&transcript);
    assert_eq!(value["speakers"][0]["id"], fixture.person_a);
    assert!(value["speakers"][0]["name"].is_null());

    let markdown = render_markdown(&transcript, ExportLocale::En);
    assert!(markdown.contains(&format!("`{}`", fixture.person_a)));
    assert!(!markdown.contains("Person A"));
}

#[test]
fn generator_falls_back_to_the_active_model_without_clusters() {
    let fixture = fixture(MeetingStatus::Ready);
    let model = EmbeddingModel {
        model: MODEL.to_string(),
        version: VERSION.to_string(),
        dim: 2,
    };
    fixture
        .db
        .with_conn(|conn| SettingsRepo::set_active_model(conn, Some(&model)))
        .expect("active model");
    let transcript = export(&fixture);
    assert!(transcript.generator.asr.is_none());
    assert!(transcript.generator.diarization.is_none());
    assert_eq!(transcript.generator.embedding.model, MODEL);
    assert!(transcript.speakers.is_empty());
    assert!(transcript.segments.is_empty());
}

#[test]
fn generator_requires_an_embedding_model() {
    let fixture = fixture(MeetingStatus::Ready);
    let error = build_export(&fixture.db, MEETING, EXPORTED_AT).expect_err("must fail");
    assert!(matches!(error, ExportError::Inconsistent(_)));
}

#[test]
fn mixed_embedding_models_are_rejected() {
    let fixture = ready_fixture();
    fixture
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE meeting_speakers SET model = 'other-model' WHERE local_label = 'SPK_02'",
                [],
            )?;
            Ok(())
        })
        .expect("mutate");
    let error = build_export(&fixture.db, MEETING, EXPORTED_AT).expect_err("must fail");
    assert!(matches!(error, ExportError::Inconsistent(_)));
}

#[test]
fn active_job_blocks_export_before_the_status_gate() {
    let fixture = ready_fixture();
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
            )?;
            Ok(())
        })
        .expect("job");
    let error = build_export(&fixture.db, MEETING, EXPORTED_AT).expect_err("must fail");
    assert!(matches!(error, ExportError::MeetingBusy));
}

#[test]
fn only_ready_meetings_export() {
    for status in [
        MeetingStatus::Imported,
        MeetingStatus::Processing,
        MeetingStatus::Failed,
    ] {
        let db = Database::open_in_memory().expect("db");
        db.with_conn(|conn| MeetingsRepo::create(conn, &meeting(status)))
            .expect("meeting");
        let error = build_export(&db, MEETING, EXPORTED_AT).expect_err("must fail");
        assert!(matches!(error, ExportError::MeetingNotReady), "{status:?}");
    }

    let db = Database::open_in_memory().expect("db");
    let error = build_export(&db, MEETING, EXPORTED_AT).expect_err("must fail");
    assert!(matches!(error, ExportError::MeetingNotFound));
}

#[test]
fn exported_at_is_used_verbatim_and_must_be_canonical() {
    let fixture = ready_fixture();
    let first = build_export(&fixture.db, MEETING, EXPORTED_AT).expect("first");
    let second = build_export(&fixture.db, MEETING, EXPORTED_AT).expect("second");
    assert_eq!(first.exported_at, EXPORTED_AT);
    assert_eq!(first, second);
    assert_eq!(
        serde_json::to_string(&first).unwrap(),
        serde_json::to_string(&second).unwrap()
    );

    let error = build_export(&fixture.db, MEETING, "2026-12-06 12:00:00").expect_err("bad time");
    assert!(matches!(error, ExportError::Inconsistent(_)));
}

#[test]
fn dangling_segment_label_is_rejected() {
    let fixture = ready_fixture();
    fixture
        .db
        .with_conn(|conn| {
            SegmentsRepo::insert_in(
                conn,
                MEETING,
                &NewSegment {
                    start_ms: 20_000,
                    end_ms: 21_000,
                    local_label: "SPK_99".to_string(),
                    text: "Synthetic dangling line.".to_string(),
                    words: Vec::new(),
                    speakers: Vec::new(),
                },
            )
        })
        .expect("segment");
    let error = build_export(&fixture.db, MEETING, EXPORTED_AT).expect_err("must fail");
    assert!(matches!(error, ExportError::Inconsistent(_)));
}

#[test]
fn word_outside_the_segment_is_rejected() {
    let fixture = ready_fixture();
    fixture
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE segments SET words_json = ?
                 WHERE local_label = 'SPK_01'",
                [serde_json::json!([
                    { "text": "Outside", "start_ms": 0, "end_ms": 600, "confidence": 0.9 }
                ])
                .to_string()],
            )?;
            Ok(())
        })
        .expect("mutate");
    let error = build_export(&fixture.db, MEETING, EXPORTED_AT).expect_err("must fail");
    assert!(matches!(error, ExportError::Inconsistent(_)));
}

#[test]
fn auto_cluster_without_profile_or_confidence_is_rejected() {
    let fixture = ready_fixture();
    fixture
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE meeting_speakers SET confidence = NULL WHERE local_label = 'SPK_00'",
                [],
            )?;
            Ok(())
        })
        .expect("mutate");
    let error = build_export(&fixture.db, MEETING, EXPORTED_AT).expect_err("must fail");
    assert!(matches!(error, ExportError::Inconsistent(_)));
}

#[test]
fn deleted_person_makes_the_export_inconsistent() {
    let fixture = ready_fixture();
    fixture
        .db
        .with_conn(|conn| PeopleRepo::soft_delete(conn, &fixture.person_a, AT))
        .expect("delete");
    let error = build_export(&fixture.db, MEETING, EXPORTED_AT).expect_err("must fail");
    assert!(matches!(error, ExportError::Inconsistent(_)));
}

#[test]
fn write_export_creates_both_named_files_and_overwrites() {
    let fixture = ready_fixture();
    let transcript = export(&fixture);
    let directory = TempDir::new().expect("tempdir");

    let files =
        write_export(directory.path(), MEETING, &transcript, ExportLocale::Ru).expect("write");
    assert_eq!(files.json_file, "meeting_01.transcript.json");
    assert_eq!(files.markdown_file, "meeting_01.transcript.md");

    let json_text = fs::read_to_string(directory.path().join(&files.json_file)).expect("json");
    let parsed: Value = serde_json::from_str(&json_text).expect("parse");
    assert_eq!(parsed["version"], 2);
    assert!(json_text.ends_with('\n'));
    assert!(!json_text.contains("audio_path"));
    assert!(!json_text.contains("words_json"));
    assert!(!json_text.contains("turns"));

    let markdown =
        fs::read_to_string(directory.path().join(&files.markdown_file)).expect("markdown");
    assert!(markdown.starts_with("# Synthetic sync\n"));
    assert!(markdown.contains("[00:00:00] Person A · сходство 0.97"));
    assert!(markdown.contains("Synthetic first line."));
    assert!(markdown.ends_with('\n'));
    assert!(!markdown.contains(EXPORTED_AT));

    let again =
        write_export(directory.path(), MEETING, &transcript, ExportLocale::En).expect("overwrite");
    assert_eq!(again.json_file, files.json_file);
    let markdown =
        fs::read_to_string(directory.path().join(&again.markdown_file)).expect("markdown");
    assert!(markdown.contains("## Speakers"));
    assert!(
        !directory
            .path()
            .join("meeting_01.transcript.json.part")
            .exists()
    );
    assert!(
        !directory
            .path()
            .join("meeting_01.transcript.md.part")
            .exists()
    );
}

#[test]
fn write_export_rejects_missing_and_non_directory_paths() {
    let fixture = ready_fixture();
    let transcript = export(&fixture);
    let directory = TempDir::new().expect("tempdir");
    let file = directory.path().join("plain.txt");
    fs::write(&file, b"synthetic").expect("file");

    for path in [directory.path().join("missing"), file.clone()] {
        let error =
            write_export(&path, MEETING, &transcript, ExportLocale::Ru).expect_err("must fail");
        assert!(matches!(error, ExportError::InvalidDirectory));
    }
}

#[test]
fn write_export_rejects_a_directory_or_symlink_at_the_target() {
    let fixture = ready_fixture();
    let transcript = export(&fixture);
    let directory = TempDir::new().expect("tempdir");
    let target = directory.path().join("meeting_01.transcript.json");
    fs::create_dir(&target).expect("target dir");

    let error = write_export(directory.path(), MEETING, &transcript, ExportLocale::Ru)
        .expect_err("directory target");
    assert!(matches!(error, ExportError::InvalidDirectory));
    fs::remove_dir(&target).expect("remove target dir");

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let outside = directory.path().join("outside.txt");
        fs::write(&outside, b"synthetic").expect("outside");
        symlink(&outside, &target).expect("symlink");
        let error = write_export(directory.path(), MEETING, &transcript, ExportLocale::Ru)
            .expect_err("symlink target");
        assert!(matches!(error, ExportError::InvalidDirectory));
    }
}

#[cfg(unix)]
#[test]
fn write_failure_does_not_leave_part_files() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = ready_fixture();
    let transcript = export(&fixture);
    let directory = TempDir::new().expect("tempdir");
    let mut permissions = fs::metadata(directory.path())
        .expect("metadata")
        .permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(directory.path(), permissions).expect("read-only");

    let result = write_export(directory.path(), MEETING, &transcript, ExportLocale::Ru);
    assert!(matches!(result, Err(ExportError::WriteFailed)));

    let mut permissions = fs::metadata(directory.path())
        .expect("metadata")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(directory.path(), permissions).expect("writable");
    assert!(
        !directory
            .path()
            .join("meeting_01.transcript.json.part")
            .exists()
    );
    assert!(
        !directory
            .path()
            .join("meeting_01.transcript.md.part")
            .exists()
    );
}

fn sample_transcript() -> TranscriptExport {
    TranscriptExport {
        version: 2,
        exported_at: EXPORTED_AT.to_string(),
        generator: Generator {
            app: "MeetingMemory".to_string(),
            app_version: "0.1.0".to_string(),
            asr: Some(AsrInfo {
                provider: "p".to_string(),
                model: "m".to_string(),
                version: None,
            }),
            diarization: Some(DiarizationInfo {
                model: "d".to_string(),
                version: Some("1".to_string()),
            }),
            embedding: EmbeddingInfo {
                model: MODEL.to_string(),
                version: VERSION.to_string(),
                dim: 2,
            },
        },
        meeting: MeetingExport {
            id: MEETING.to_string(),
            title: Some("Synthetic *sync*".to_string()),
            date: Some("2026-12-05".to_string()),
            started_at: Some(AT.to_string()),
            duration_ms: 60_000,
            language: Some("en".to_string()),
        },
        speakers: vec![
            SpeakerExport {
                local_label: "SPK_00".to_string(),
                id: Some("spk_0001".to_string()),
                name: Some("Person A".to_string()),
                status: SpeakerStatus::Auto,
                speech_ms: 1_000,
                confidence: Some(0.9),
                suggested_id: None,
                profile_id: Some("vp_0001".to_string()),
            },
            SpeakerExport {
                local_label: "SPK_01".to_string(),
                id: None,
                name: None,
                status: SpeakerStatus::Unknown,
                speech_ms: 1_000,
                confidence: None,
                suggested_id: None,
                profile_id: None,
            },
        ],
        segments: vec![
            SegmentExport {
                start_ms: 0,
                end_ms: 1_000,
                text: "Line with *stars* and _underscores_ and [brackets].".to_string(),
                speakers: vec![SegmentSpeakerExport {
                    person_id: Some("spk_0001".to_string()),
                    name: Some("Person A".to_string()),
                    similarity: Some(0.9),
                    suggested: false,
                    below_threshold: false,
                }],
                overlap: false,
                status: SegmentStatus::Ok,
                words: vec![WordExport {
                    text: "Line".to_string(),
                    start_ms: 0,
                    end_ms: 300,
                    confidence: Some(0.9),
                }],
            },
            SegmentExport {
                start_ms: 1_000,
                end_ms: 2_000,
                text: "Multi\nline\ttext\u{0} here.".to_string(),
                speakers: vec![SegmentSpeakerExport {
                    person_id: None,
                    name: None,
                    similarity: None,
                    suggested: false,
                    below_threshold: false,
                }],
                overlap: false,
                status: SegmentStatus::UnknownSpeaker,
                words: Vec::new(),
            },
        ],
    }
}

#[test]
fn markdown_is_localized_escaped_and_deterministic() {
    let transcript = sample_transcript();
    let ru = render_markdown(&transcript, ExportLocale::Ru);
    let en = render_markdown(&transcript, ExportLocale::En);

    assert!(ru.contains("# Synthetic \\*sync\\*"));
    assert!(ru.contains("- **Встреча:** `meeting_01`"));
    assert!(ru.contains("## Спикеры"));
    assert!(ru.contains("## Транскрипт"));
    assert!(ru.contains("[00:00:00] Person A · сходство 0.90"));
    assert!(ru.contains("Line with \\*stars\\*"));
    assert!(ru.contains("[00:00:01] Не определён"));
    assert!(ru.contains("Multi line text here."));

    assert!(en.contains("## Speakers"));
    assert!(en.contains("Unidentified speaker"));
    assert!(en.contains("- `SPK_00` — Person A (`spk_0001`)"));
    assert!(!en.contains(EXPORTED_AT));
    assert!(!en.contains("MeetingMemory"));
    assert!(!en.contains("  "));
    assert!(en.ends_with('\n'));
    assert!(!en.ends_with("\n\n"));

    assert_eq!(en, render_markdown(&transcript, ExportLocale::En));
    assert_eq!(ru, render_markdown(&transcript, ExportLocale::Ru));
    assert_ne!(ru, en);
}

#[test]
fn markdown_handles_null_title_empty_text_and_long_timestamps() {
    let mut transcript = sample_transcript();
    transcript.meeting.title = None;
    transcript.meeting.date = None;
    transcript.meeting.language = None;
    transcript.segments = vec![
        SegmentExport {
            start_ms: 360_000_000,
            end_ms: 360_001_000,
            text: String::new(),
            speakers: vec![SegmentSpeakerExport {
                person_id: None,
                name: None,
                similarity: None,
                suggested: false,
                below_threshold: false,
            }],
            overlap: false,
            status: SegmentStatus::Unintelligible,
            words: Vec::new(),
        },
        SegmentExport {
            start_ms: 0,
            end_ms: 1_000,
            text: "   ".to_string(),
            speakers: vec![SegmentSpeakerExport {
                person_id: None,
                name: None,
                similarity: None,
                suggested: false,
                below_threshold: false,
            }],
            overlap: false,
            status: SegmentStatus::Unintelligible,
            words: Vec::new(),
        },
    ];
    let markdown = render_markdown(&transcript, ExportLocale::En);
    assert!(markdown.starts_with("# Untitled\n"));
    assert!(markdown.contains("- **Date:** —"));
    assert!(markdown.contains("- **Language:** —"));
    assert!(markdown.contains("[100:00:00] Unintelligible"));
    assert!(markdown.contains("[00:00:00] Unintelligible"));
    assert!(markdown.ends_with('\n'));
    assert!(!markdown.ends_with("\n\n"));
}

#[test]
fn markdown_helpers_are_stable() {
    assert_eq!(render_timestamp(0), "00:00:00");
    assert_eq!(render_timestamp(3_599_000), "00:59:59");
    assert_eq!(render_timestamp(360_000_000), "100:00:00");
    assert_eq!(render_timestamp(-5), "00:00:00");
    assert_eq!(collapse_whitespace(" a\n\tb\u{0}c "), "a b c");
    assert_eq!(collapse_whitespace("   "), "");
    assert_eq!(
        escape_markdown("a*b_c[d]`e`\\f#g|h<i>"),
        "a\\*b\\_c\\[d\\]\\`e\\`\\\\f\\#g\\|h\\<i\\>"
    );
}

#[test]
fn debug_output_omits_transcript_text_and_names() {
    let transcript = sample_transcript();
    let debug = format!("{transcript:?}");
    assert!(debug.contains("TranscriptExport"));
    assert!(debug.contains("segments: 2"));
    assert!(!debug.contains("Line with"));
    assert!(!debug.contains("Person A"));
    assert!(!debug.contains("Multi"));

    let speaker_debug = format!("{:?}", transcript.speakers[0]);
    assert!(!speaker_debug.contains("Person A"));
    let segment_debug = format!("{:?}", transcript.segments[0]);
    assert!(!segment_debug.contains("Line with"));
    assert!(!segment_debug.contains("stars"));
}

#[test]
fn write_export_does_not_modify_the_database() {
    let fixture = ready_fixture();
    let before = fixture
        .db
        .with_conn(|conn| {
            let meeting = MeetingsRepo::get(conn, MEETING)?.expect("meeting");
            let clusters = MeetingSpeakersRepo::list_by_meeting(conn, MEETING)?;
            let segments = SegmentsRepo::list_by_meeting(conn, MEETING)?;
            Ok((meeting, clusters, segments))
        })
        .expect("snapshot");
    let transcript = export(&fixture);
    let directory = TempDir::new().expect("tempdir");
    write_export(directory.path(), MEETING, &transcript, ExportLocale::Ru).expect("write");
    let after = fixture
        .db
        .with_conn(|conn| {
            let meeting = MeetingsRepo::get(conn, MEETING)?.expect("meeting");
            let clusters = MeetingSpeakersRepo::list_by_meeting(conn, MEETING)?;
            let segments = SegmentsRepo::list_by_meeting(conn, MEETING)?;
            Ok((meeting, clusters, segments))
        })
        .expect("snapshot");
    assert_eq!(before, after);
}

#[test]
fn missing_target_directory_keeps_established_behaviour() {
    let fixture = ready_fixture();
    let transcript = export(&fixture);
    // A path whose parent is a regular file cannot be a directory.
    let directory = TempDir::new().expect("tempdir");
    let file = directory.path().join("file");
    fs::write(&file, b"x").expect("file");
    let nested = file.join("nested");
    let error =
        write_export(&nested, MEETING, &transcript, ExportLocale::Ru).expect_err("must fail");
    assert!(matches!(error, ExportError::InvalidDirectory));
}

#[test]
fn readable_file_stem_sanitizes_and_limits_the_title() {
    assert_eq!(
        super::readable_file_stem(
            MEETING,
            Some("2026-12-05T09:30:00Z"),
            Some("  A/B:C*?\\  \"draft\"  ")
        )
        .expect("stem"),
        "2026-12-05 09-30 — A B C draft — meeting_01"
    );
    assert_eq!(
        super::readable_file_stem(MEETING, Some(AT), Some("   ")).expect("stem"),
        "2026-12-05 00-00 — Meeting — meeting_01"
    );
    assert_eq!(
        super::readable_file_stem(MEETING, None, None).expect("stem"),
        "Undated — Meeting — meeting_01"
    );
    let long_title = "x".repeat(200);
    let stem = super::readable_file_stem(MEETING, Some(AT), Some(&long_title)).expect("stem");
    let title_part = stem
        .strip_prefix("2026-12-05 00-00 — ")
        .and_then(|value| value.strip_suffix(" — meeting_01"))
        .expect("title part");
    assert_eq!(title_part.chars().count(), 80);
    assert!(stem.ends_with(&format!(" — {MEETING}")));
    assert!(super::readable_file_stem("bad id", Some(AT), None).is_err());
}

#[test]
fn write_named_pair_writes_readable_files_and_rejects_unsafe_stems() {
    let fixture = ready_fixture();
    let transcript = export(&fixture);
    let directory = TempDir::new().expect("tempdir");
    let files = super::write_named_pair(
        directory.path(),
        "2026-12-05 00-00 — Synthetic sync — meeting_01",
        &transcript,
        ExportLocale::Ru,
    )
    .expect("write");
    assert_eq!(
        files.json_file,
        "2026-12-05 00-00 — Synthetic sync — meeting_01.json"
    );
    assert_eq!(
        files.markdown_file,
        "2026-12-05 00-00 — Synthetic sync — meeting_01.md"
    );
    for unsafe_stem in ["", ".", "..", "../escape", "a/b", "a\\b", "a\0b"] {
        let error =
            super::write_named_pair(directory.path(), unsafe_stem, &transcript, ExportLocale::Ru)
                .expect_err("unsafe stem");
        assert!(matches!(error, ExportError::InvalidDirectory));
    }
}
