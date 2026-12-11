use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::db::Database;
use crate::db::jobs::{JobsRepo, NewJob};
use crate::db::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker};
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{JobStatus, MeetingStatus, ProfileStatus, TimeRange, Word};
use crate::db::people::{NewPerson, PeopleRepo};
use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
use crate::db::segments::{NewSegment, SegmentsRepo};
use crate::db::settings::SettingsRepo;
use crate::queue::now_rfc3339;

use super::*;

const AT: &str = "2026-12-05T00:00:00Z";
const PAST: &str = "2026-12-04T00:00:00Z";
const FUTURE: &str = "2027-01-01T00:00:00Z";

fn meeting(
    id: &str,
    status: MeetingStatus,
    audio_path: Option<&str>,
    audio_delete_after: Option<&str>,
) -> NewMeeting {
    NewMeeting {
        id: id.to_string(),
        title: Some("Synthetic sync".to_string()),
        started_at: AT.to_string(),
        duration_ms: 60_000,
        status,
        language: Some("en".to_string()),
        asr_provider: None,
        asr_model: None,
        audio_path: audio_path.map(str::to_string),
        audio_delete_after: audio_delete_after.map(str::to_string),
    }
}

fn write_file(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, b"synthetic").expect("write file");
}

fn audio_file(audio_dir: &Path, id: &str) -> std::path::PathBuf {
    audio_dir.join(format!("{id}.wav"))
}

fn use_days(db: &Database, days: u32) {
    save(db, RetentionMode::Days, days).expect("save days mode");
}

fn job(
    meeting_id: &str,
    status: JobStatus,
    next_retry_at: Option<&str>,
    created_at: &str,
) -> NewJob {
    NewJob {
        meeting_id: Some(meeting_id.to_string()),
        job_type: "pipeline".to_string(),
        status,
        progress: 0.0,
        error: None,
        attempts: 0,
        next_retry_at: next_retry_at.map(str::to_string),
        created_at: created_at.to_string(),
    }
}

fn person() -> NewPerson {
    NewPerson {
        display_name: Some("Person A".to_string()),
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
        model: "synthetic-model".to_string(),
        model_version: "1".to_string(),
        source_meeting_id: Some("meeting_01".to_string()),
        speech_ms: 60_000,
        samples: 4,
        quality: 0.9,
        status: ProfileStatus::Active,
        created_at: AT.to_string(),
        rejected_at: None,
    }
}

fn cluster() -> NewMeetingSpeaker {
    NewMeetingSpeaker {
        meeting_id: "meeting_01".to_string(),
        local_label: "SPK_00".to_string(),
        turns: vec![TimeRange {
            start_ms: 0,
            end_ms: 10_000,
        }],
        speech_ms: 10_000,
        samples: 4,
        embedding: vec![1.0, 0.0],
        model: "synthetic-model".to_string(),
        model_version: "1".to_string(),
        quality: 0.9,
        created_at: AT.to_string(),
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
    }
}

fn segment() -> NewSegment {
    NewSegment {
        start_ms: 0,
        end_ms: 1_000,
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
    }
}

#[test]
fn settings_default_round_trip_and_bounds() {
    let db = Database::open_in_memory().expect("open");
    db.with_conn(|conn| {
        assert_eq!(SettingsRepo::audio_retention_days(conn)?, None);
        assert_eq!(
            RetentionSettings::load(conn)?,
            RetentionSettings {
                mode: RetentionMode::Keep,
                audio_retention_days: DEFAULT_AUDIO_RETENTION_DAYS,
            }
        );

        SettingsRepo::set_audio_retention_days(conn, 0)?;
        assert_eq!(SettingsRepo::audio_retention_days(conn)?, Some(0));
        SettingsRepo::set_audio_retention_days(conn, MAX_AUDIO_RETENTION_DAYS)?;
        assert_eq!(
            SettingsRepo::audio_retention_days(conn)?,
            Some(MAX_AUDIO_RETENTION_DAYS)
        );
        assert!(
            SettingsRepo::set_audio_retention_days(conn, MAX_AUDIO_RETENTION_DAYS + 1).is_err()
        );
        Ok(())
    })
    .expect("settings");
}

#[test]
fn malformed_retention_settings_are_rejected() {
    let db = Database::open_in_memory().expect("open");
    for value in ["-1", "1.5", "\"7\"", "null"] {
        db.with_conn(|conn| {
            conn.execute(
                "DELETE FROM settings WHERE key = 'audio_retention_days'",
                [],
            )?;
            conn.execute(
                "INSERT INTO settings (key, value_json) VALUES ('audio_retention_days', ?1)",
                [value],
            )?;
            assert!(
                SettingsRepo::audio_retention_days(conn).is_err(),
                "accepted {value}"
            );
            Ok(())
        })
        .expect("malformed setting");
    }
}

#[test]
fn deadline_for_uses_canonical_utc() {
    assert_eq!(
        deadline_for("2026-12-05T20:30:45Z", RetentionMode::Days, 1)
            .expect("one day")
            .as_deref(),
        Some("2026-12-06T20:30:45Z")
    );
    assert_eq!(
        deadline_for("2026-12-05T00:00:00Z", RetentionMode::Days, 7)
            .expect("week")
            .as_deref(),
        Some("2026-12-12T00:00:00Z")
    );
    assert_eq!(
        deadline_for("2026-12-05T00:00:00Z", RetentionMode::Days, 30)
            .expect("month")
            .as_deref(),
        Some("2027-01-04T00:00:00Z")
    );
    assert_eq!(
        deadline_for("2024-02-28T12:00:00Z", RetentionMode::Days, 1)
            .expect("leap")
            .as_deref(),
        Some("2024-02-29T12:00:00Z")
    );
    assert_eq!(
        deadline_for("2024-02-29T00:00:00Z", RetentionMode::Days, 1)
            .expect("leap end")
            .as_deref(),
        Some("2024-03-01T00:00:00Z")
    );
    assert_eq!(
        deadline_for("2026-12-31T23:59:59Z", RetentionMode::Days, 1)
            .expect("year")
            .as_deref(),
        Some("2027-01-01T23:59:59Z")
    );
    assert_eq!(
        deadline_for("2026-12-05T00:00:00Z", RetentionMode::Keep, 7).expect("keep"),
        None
    );
    assert_eq!(
        deadline_for("2026-12-05T00:00:00Z", RetentionMode::AfterProcessing, 7)
            .expect("after processing"),
        None
    );
    assert!(matches!(
        deadline_for("2026-12-05T00:00:00Z", RetentionMode::Days, 0),
        Err(RetentionError::InvalidRetentionDays(0))
    ));
    assert!(matches!(
        deadline_for(
            "2026-12-05T00:00:00Z",
            RetentionMode::Days,
            MAX_AUDIO_RETENTION_DAYS + 1
        ),
        Err(RetentionError::InvalidRetentionDays(_))
    ));
    assert!(matches!(
        deadline_for("2026-02-30T00:00:00Z", RetentionMode::Days, 7),
        Err(RetentionError::InvalidTimestamp)
    ));
}

#[test]
fn expired_audio_is_deleted_without_touching_identity_data() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let db = Database::open_in_memory().expect("open");
    use_days(&db, 7);
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_01",
                MeetingStatus::Ready,
                Some("audio/meeting_01.wav"),
                Some(PAST),
            ),
        )?;
        let owner = PeopleRepo::create(conn, &person())?;
        VoiceProfilesRepo::create(conn, &profile(&owner.id))?;
        MeetingSpeakersRepo::create(conn, &cluster())?;
        SegmentsRepo::replace_for_meeting(conn, "meeting_01", &[segment()])?;
        JobsRepo::create(conn, &job("meeting_01", JobStatus::Done, None, AT))?;
        Ok(())
    })
    .expect("seed");

    let path = audio_file(&audio_dir, "meeting_01");
    write_file(&path);

    let report = cleanup(&db, &audio_dir, AT).expect("cleanup");
    assert_eq!(
        report,
        CleanupReport {
            due: 1,
            deleted: 1,
            ..CleanupReport::default()
        }
    );
    assert!(!path.exists());

    db.with_conn(|conn| {
        let stored = MeetingsRepo::get(conn, "meeting_01")?.expect("meeting");
        assert!(stored.audio_path.is_none());
        assert_eq!(stored.audio_delete_after.as_deref(), Some(PAST));
        assert_eq!(SegmentsRepo::list_by_meeting(conn, "meeting_01")?.len(), 1);
        assert_eq!(
            MeetingSpeakersRepo::list_by_meeting(conn, "meeting_01")?.len(),
            1
        );
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 1);
        assert_eq!(PeopleRepo::list(conn, true)?.len(), 1);
        assert_eq!(JobsRepo::list_by_meeting(conn, "meeting_01")?.len(), 1);
        Ok(())
    })
    .expect("preserved");
}

#[test]
fn cleanup_skips_meetings_that_still_need_audio() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let db = Database::open_in_memory().expect("open");
    use_days(&db, 7);
    let cases = [
        ("meeting_future", MeetingStatus::Ready, Some(FUTURE)),
        ("meeting_imported", MeetingStatus::Imported, Some(PAST)),
        ("meeting_processing", MeetingStatus::Processing, Some(PAST)),
        ("meeting_no_deadline", MeetingStatus::Ready, None),
        ("meeting_pending", MeetingStatus::Ready, Some(PAST)),
        ("meeting_running", MeetingStatus::Ready, Some(PAST)),
        ("meeting_retry", MeetingStatus::Ready, Some(PAST)),
        ("meeting_failed_retry", MeetingStatus::Failed, Some(PAST)),
        ("meeting_failed", MeetingStatus::Failed, Some(PAST)),
        ("meeting_due", MeetingStatus::Ready, Some(PAST)),
    ];
    db.with_conn(|conn| {
        for (id, status, deadline) in cases {
            MeetingsRepo::create(
                conn,
                &meeting(id, status, Some(&format!("audio/{id}.wav")), deadline),
            )?;
            write_file(&audio_file(&audio_dir, id));
        }
        JobsRepo::create(conn, &job("meeting_pending", JobStatus::Pending, None, AT))?;
        JobsRepo::create(conn, &job("meeting_running", JobStatus::Running, None, AT))?;
        JobsRepo::create(
            conn,
            &job("meeting_retry", JobStatus::Failed, Some(FUTURE), AT),
        )?;
        JobsRepo::create(
            conn,
            &job("meeting_failed_retry", JobStatus::Failed, Some(FUTURE), AT),
        )?;
        Ok(())
    })
    .expect("seed");

    let report = cleanup(&db, &audio_dir, AT).expect("cleanup");
    assert_eq!(report.due, 2);
    assert_eq!(report.deleted, 2);

    for (id, _, _) in cases {
        let exists = audio_file(&audio_dir, id).exists();
        let expected = matches!(id, "meeting_due" | "meeting_failed");
        assert_eq!(exists, !expected, "{id}");
    }
}

#[test]
fn missing_files_clear_the_reference_and_invalid_deadlines_do_not_delete() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let db = Database::open_in_memory().expect("open");
    use_days(&db, 7);
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_missing",
                MeetingStatus::Ready,
                Some("audio/meeting_missing.wav"),
                Some(PAST),
            ),
        )?;
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_invalid",
                MeetingStatus::Ready,
                Some("audio/meeting_invalid.wav"),
                Some("2026-02-30T00:00:00Z"),
            ),
        )?;
        Ok(())
    })
    .expect("seed");
    write_file(&audio_file(&audio_dir, "meeting_invalid"));

    let report = cleanup(&db, &audio_dir, AT).expect("cleanup");
    assert_eq!(report.due, 2);
    assert_eq!(report.missing, 1);
    assert_eq!(report.skipped, 1);
    assert_eq!(report.deleted, 0);
    assert!(audio_file(&audio_dir, "meeting_invalid").exists());

    db.with_conn(|conn| {
        assert!(
            MeetingsRepo::get(conn, "meeting_missing")?
                .expect("meeting")
                .audio_path
                .is_none()
        );
        assert!(
            MeetingsRepo::get(conn, "meeting_invalid")?
                .expect("meeting")
                .audio_path
                .is_some()
        );
        Ok(())
    })
    .expect("references");
}

#[test]
fn cleanup_is_idempotent() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let db = Database::open_in_memory().expect("open");
    use_days(&db, 7);
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_01",
                MeetingStatus::Ready,
                Some("audio/meeting_01.wav"),
                Some(PAST),
            ),
        )?;
        Ok(())
    })
    .expect("seed");
    write_file(&audio_file(&audio_dir, "meeting_01"));

    let first = cleanup(&db, &audio_dir, AT).expect("first");
    assert_eq!(first.deleted, 1);
    let second = cleanup(&db, &audio_dir, AT).expect("second");
    assert_eq!(second, CleanupReport::default());
}

#[test]
fn zero_days_disables_purging_but_still_removes_orphans() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let db = Database::open_in_memory().expect("open");
    db.with_conn(|conn| {
        SettingsRepo::set_audio_retention_days(conn, 0)?;
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_01",
                MeetingStatus::Ready,
                Some("audio/meeting_01.wav"),
                Some(PAST),
            ),
        )?;
        Ok(())
    })
    .expect("seed");
    write_file(&audio_file(&audio_dir, "meeting_01"));
    write_file(&audio_file(&audio_dir, "meeting_orphan"));

    let report = cleanup(&db, &audio_dir, AT).expect("cleanup");
    assert_eq!(report.due, 0);
    assert_eq!(report.deleted, 0);
    assert_eq!(report.orphans_removed, 1);
    assert!(audio_file(&audio_dir, "meeting_01").exists());
    assert!(!audio_file(&audio_dir, "meeting_orphan").exists());
}

#[test]
fn external_audio_path_is_never_deleted() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let outside = directory.path().join("outside.wav");
    write_file(&outside);
    let db = Database::open_in_memory().expect("open");
    use_days(&db, 7);
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_01",
                MeetingStatus::Ready,
                outside.to_str(),
                Some(PAST),
            ),
        )?;
        Ok(())
    })
    .expect("seed");

    let report = cleanup(&db, &audio_dir, AT).expect("cleanup");
    assert_eq!(report.missing, 1);
    assert!(outside.exists());
    db.with_conn(|conn| {
        assert!(
            MeetingsRepo::get(conn, "meeting_01")?
                .expect("meeting")
                .audio_path
                .is_none()
        );
        Ok(())
    })
    .expect("reference");
}

#[test]
fn symlinks_and_directories_are_skipped() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    fs::create_dir_all(&audio_dir).expect("audio dir");
    let outside = directory.path().join("outside.wav");
    write_file(&outside);
    let db = Database::open_in_memory().expect("open");
    use_days(&db, 7);
    db.with_conn(|conn| {
        for id in ["meeting_link", "meeting_dir"] {
            MeetingsRepo::create(
                conn,
                &meeting(
                    id,
                    MeetingStatus::Ready,
                    Some(&format!("audio/{id}.wav")),
                    Some(PAST),
                ),
            )?;
        }
        Ok(())
    })
    .expect("seed");
    fs::create_dir(audio_dir.join("meeting_dir.wav")).expect("directory");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, audio_dir.join("meeting_link.wav")).expect("symlink");

    let report = cleanup(&db, &audio_dir, AT).expect("cleanup");
    #[cfg(unix)]
    assert_eq!(report.skipped, 2);
    #[cfg(not(unix))]
    assert_eq!(report.skipped, 1);
    assert!(outside.exists());
    assert!(audio_dir.join("meeting_dir.wav").is_dir());
    #[cfg(unix)]
    assert!(
        fs::symlink_metadata(audio_dir.join("meeting_link.wav"))
            .expect("link")
            .file_type()
            .is_symlink()
    );
}

#[test]
fn unknown_and_nested_entries_are_left_alone() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    write_file(&audio_dir.join("notes.txt"));
    write_file(&audio_dir.join("bad name.wav"));
    write_file(&audio_dir.join("nested").join("meeting_02.wav"));

    let db = Database::open_in_memory().expect("open");
    let report = cleanup(&db, &audio_dir, AT).expect("cleanup");
    assert_eq!(report.orphans_removed, 0);
    assert!(audio_dir.join("notes.txt").exists());
    assert!(audio_dir.join("bad name.wav").exists());
    assert!(audio_dir.join("nested").join("meeting_02.wav").exists());
}

#[test]
fn orphan_scan_removes_unreferenced_wavs_only() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let db = Database::open_in_memory().expect("open");
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_kept",
                MeetingStatus::Ready,
                Some("audio/meeting_kept.wav"),
                Some(FUTURE),
            ),
        )?;
        MeetingsRepo::create(
            conn,
            &meeting("meeting_null", MeetingStatus::Imported, None, None),
        )?;
        Ok(())
    })
    .expect("seed");
    write_file(&audio_file(&audio_dir, "meeting_kept"));
    write_file(&audio_file(&audio_dir, "meeting_null"));
    write_file(&audio_file(&audio_dir, "meeting_orphan"));

    let report = cleanup(&db, &audio_dir, AT).expect("cleanup");
    assert_eq!(report.orphans_removed, 2);
    assert!(audio_file(&audio_dir, "meeting_kept").exists());
    assert!(!audio_file(&audio_dir, "meeting_null").exists());
    assert!(!audio_file(&audio_dir, "meeting_orphan").exists());
}

#[test]
fn stale_partials_are_removed_and_fresh_ones_are_kept() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let partial = audio_dir.join("meeting_01.wav.part");
    write_file(&partial);
    let db = Database::open_in_memory().expect("open");

    let fresh = cleanup(&db, &audio_dir, &now_rfc3339()).expect("fresh cleanup");
    assert_eq!(fresh.partials_removed, 0);
    assert!(partial.exists());

    let stale = cleanup(&db, &audio_dir, "2030-01-01T00:00:00Z").expect("stale cleanup");
    assert_eq!(stale.partials_removed, 1);
    assert!(!partial.exists());
}

#[test]
fn invalid_partial_names_are_ignored() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let invalid = audio_dir.join("bad name.wav.part");
    write_file(&invalid);
    let db = Database::open_in_memory().expect("open");

    let report = cleanup(&db, &audio_dir, "2030-01-01T00:00:00Z").expect("cleanup");
    assert_eq!(report.partials_removed, 0);
    assert!(invalid.exists());
}

#[test]
fn errors_and_debug_do_not_leak_paths() {
    let sample = "/tmp/private/meeting.wav";
    for error in [
        RetentionError::InvalidTimestamp,
        RetentionError::InvalidRetentionDays(MAX_AUDIO_RETENTION_DAYS + 1),
        RetentionError::InvalidMeetingId,
        RetentionError::FileIo,
    ] {
        let display = format!("{error}");
        let debug = format!("{error:?}");
        assert!(!display.contains(sample));
        assert!(!debug.contains(sample));
        assert!(!display.contains("private"));
        assert!(!debug.contains("private"));
    }
}

#[test]
fn partial_age_uses_the_supplied_clock() {
    let modified_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_millis() as i64;
    assert!(!files::is_expired_ms(
        modified_ms,
        modified_ms + PARTIAL_MAX_AGE_MS
    ));
    assert!(files::is_expired_ms(
        modified_ms,
        modified_ms + PARTIAL_MAX_AGE_MS + 1
    ));
}

#[test]
fn preview_and_apply_recalculate_deadlines_and_cleanup_once() {
    let db = Database::open_in_memory().expect("open");
    let dir = tempfile::tempdir().expect("tempdir");
    let audio_dir = dir.path().join("audio");
    db.with_conn(|conn| {
        SettingsRepo::set_audio_retention_days(conn, 7)?;
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_01",
                MeetingStatus::Ready,
                Some("kept"),
                Some("2026-12-12T00:00:00Z"),
            ),
        )?;
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_02",
                MeetingStatus::Ready,
                Some("busy"),
                Some("2026-12-12T00:00:00Z"),
            ),
        )?;
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_03",
                MeetingStatus::Ready,
                Some("expired"),
                Some("2026-12-06T00:00:00Z"),
            ),
        )?;
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_04",
                MeetingStatus::Imported,
                Some("disabled"),
                Some("2026-12-12T00:00:00Z"),
            ),
        )?;
        JobsRepo::create(conn, &job("meeting_02", JobStatus::Pending, None, AT))?;
        Ok(())
    })
    .expect("setup");

    for id in ["meeting_01", "meeting_02", "meeting_03", "meeting_04"] {
        write_file(&audio_file(&audio_dir, id));
    }

    let preview = preview(&db, 3, AT).expect("preview");
    assert_eq!(preview.affected, 3);
    assert_eq!(preview.expired, 1);
    assert_eq!(preview.skipped_busy, 1);

    let report = apply_to_existing(&db, &audio_dir, 3, AT).expect("apply");
    assert_eq!(report.updated, 3);
    assert_eq!(report.expired, 1);
    assert_eq!(report.skipped_busy, 1);
    assert_eq!(report.cleanup.deleted, 1);

    db.with_conn(|conn| {
        let kept = MeetingsRepo::get(conn, "meeting_01")?.expect("meeting");
        assert_eq!(
            kept.audio_delete_after.as_deref(),
            Some("2026-12-08T00:00:00Z")
        );
        let busy = MeetingsRepo::get(conn, "meeting_02")?.expect("meeting");
        assert_eq!(
            busy.audio_delete_after.as_deref(),
            Some("2026-12-12T00:00:00Z")
        );
        let recurring = MeetingsRepo::get(conn, "meeting_04")?.expect("meeting");
        assert_eq!(
            recurring.audio_delete_after.as_deref(),
            Some("2026-12-08T00:00:00Z")
        );
        let expired = MeetingsRepo::get(conn, "meeting_03")?.expect("meeting");
        assert!(expired.audio_path.is_none());
        Ok(())
    })
    .expect("deadlines");
    assert!(!audio_file(&audio_dir, "meeting_03").exists());
    assert!(audio_file(&audio_dir, "meeting_01").exists());
    assert!(audio_file(&audio_dir, "meeting_02").exists());
    assert!(audio_file(&audio_dir, "meeting_04").exists());
}

#[test]
fn apply_with_zero_days_only_clears_deadlines() {
    let db = Database::open_in_memory().expect("open");
    let dir = tempfile::tempdir().expect("tempdir");
    let audio_dir = dir.path().join("audio");
    db.with_conn(|conn| {
        SettingsRepo::set_audio_retention_days(conn, 7)?;
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_01",
                MeetingStatus::Ready,
                Some("kept"),
                Some("2026-12-12T00:00:00Z"),
            ),
        )?;
        Ok(())
    })
    .expect("setup");
    write_file(&audio_file(&audio_dir, "meeting_01"));

    let report = apply_to_existing(&db, &audio_dir, 0, AT).expect("apply");
    assert_eq!(report.updated, 1);
    assert_eq!(report.expired, 0);
    assert_eq!(report.cleanup.deleted, 0);
    db.with_conn(|conn| {
        let meeting = MeetingsRepo::get(conn, "meeting_01")?.expect("meeting");
        assert!(meeting.audio_delete_after.is_none());
        assert!(meeting.audio_path.is_some());
        Ok(())
    })
    .expect("deadline");
    assert!(audio_file(&audio_dir, "meeting_01").exists());
}

#[test]
fn load_reads_modes_and_legacy_values_safely() {
    let db = Database::open_in_memory().expect("open");
    db.with_conn(|conn| {
        assert_eq!(
            RetentionSettings::load(conn)?,
            RetentionSettings {
                mode: RetentionMode::Keep,
                audio_retention_days: DEFAULT_AUDIO_RETENTION_DAYS,
            }
        );

        SettingsRepo::set_audio_retention_days(conn, 7)?;
        assert_eq!(
            RetentionSettings::load(conn)?.mode,
            RetentionMode::Days,
            "legacy 7 days means days"
        );

        SettingsRepo::set_retention_mode(conn, "keep")?;
        assert_eq!(RetentionSettings::load(conn)?.mode, RetentionMode::Keep);

        conn.execute("DELETE FROM settings WHERE key = 'audio_retention_mode'", [])?;
        SettingsRepo::set_audio_retention_days(conn, 0)?;
        assert_eq!(
            RetentionSettings::load(conn)?.mode,
            RetentionMode::Keep,
            "legacy zero means keep"
        );

        conn.execute(
            "INSERT INTO settings (key, value_json) VALUES ('audio_retention_mode', '\"unknown-mode\"')
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            [],
        )?;
        assert_eq!(
            RetentionSettings::load(conn)?.mode,
            RetentionMode::Keep,
            "unknown mode means keep"
        );

        conn.execute(
            "INSERT INTO settings (key, value_json) VALUES ('audio_retention_mode', '7')
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            [],
        )?;
        assert_eq!(
            RetentionSettings::load(conn)?.mode,
            RetentionMode::Keep,
            "a non-string mode is broken and means keep"
        );

        conn.execute("DELETE FROM settings WHERE key = 'audio_retention_days'", [])?;
        SettingsRepo::set_retention_mode(conn, "days")?;
        assert_eq!(
            RetentionSettings::load(conn)?.audio_retention_days,
            DEFAULT_AUDIO_RETENTION_DAYS,
            "days without a stored count uses the historical default"
        );

        SettingsRepo::set_audio_retention_days(conn, 0)?;
        assert!(matches!(
            RetentionSettings::load(conn)?.validate(),
            Err(RetentionError::InvalidRetentionDays(0))
        ));

        conn.execute(
            "INSERT INTO settings (key, value_json) VALUES ('audio_retention_days', '3651')
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            [],
        )?;
        assert!(matches!(
            RetentionSettings::load(conn)?.validate(),
            Err(RetentionError::InvalidRetentionDays(_))
        ));
        Ok(())
    })
    .expect("modes");
}

#[test]
fn malformed_day_json_in_days_mode_is_an_error() {
    let db = Database::open_in_memory().expect("open");
    db.with_conn(|conn| {
        SettingsRepo::set_retention_mode(conn, "days")?;
        conn.execute(
            "INSERT INTO settings (key, value_json) VALUES ('audio_retention_days', '\"broken\"')
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            [],
        )?;
        assert!(RetentionSettings::load(conn).is_err());
        Ok(())
    })
    .expect("malformed day json");
}

#[test]
fn save_clears_deadlines_only_outside_days_mode() {
    let db = Database::open_in_memory().expect("open");
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_01",
                MeetingStatus::Ready,
                Some("audio/meeting_01.wav"),
                Some(FUTURE),
            ),
        )?;
        Ok(())
    })
    .expect("seed");

    save(&db, RetentionMode::Keep, 7).expect("save keep");
    db.with_conn(|conn| {
        assert!(
            MeetingsRepo::get(conn, "meeting_01")?
                .expect("meeting")
                .audio_delete_after
                .is_none()
        );
        MeetingsRepo::update_audio_delete_after(conn, "meeting_01", Some(FUTURE))?;
        Ok(())
    })
    .expect("keep");

    save(&db, RetentionMode::AfterProcessing, 7).expect("save after");
    db.with_conn(|conn| {
        assert!(
            MeetingsRepo::get(conn, "meeting_01")?
                .expect("meeting")
                .audio_delete_after
                .is_none()
        );
        MeetingsRepo::update_audio_delete_after(conn, "meeting_01", Some(FUTURE))?;
        Ok(())
    })
    .expect("after");

    save(&db, RetentionMode::Days, 3).expect("save days");
    db.with_conn(|conn| {
        assert_eq!(
            MeetingsRepo::get(conn, "meeting_01")?
                .expect("meeting")
                .audio_delete_after
                .as_deref(),
            Some(FUTURE),
            "saving days does not recalculate existing deadlines"
        );
        Ok(())
    })
    .expect("days");

    assert!(save(&db, RetentionMode::Days, 0).is_err());
    assert!(save(&db, RetentionMode::Days, MAX_AUDIO_RETENTION_DAYS + 1).is_err());
}

#[test]
fn keep_and_after_processing_never_delete_by_date_but_remove_orphans() {
    for mode in [RetentionMode::Keep, RetentionMode::AfterProcessing] {
        let directory = tempfile::tempdir().expect("tempdir");
        let audio_dir = directory.path().join("audio");
        let db = Database::open_in_memory().expect("open");
        save(&db, mode, 7).expect("save");
        db.with_conn(|conn| {
            MeetingsRepo::create(
                conn,
                &meeting(
                    "meeting_01",
                    MeetingStatus::Ready,
                    Some("audio/meeting_01.wav"),
                    Some(PAST),
                ),
            )?;
            Ok(())
        })
        .expect("seed");
        write_file(&audio_file(&audio_dir, "meeting_01"));
        write_file(&audio_file(&audio_dir, "meeting_orphan"));

        let report = cleanup(&db, &audio_dir, AT).expect("cleanup");
        assert_eq!(report.due, 0, "{mode:?}");
        assert_eq!(report.deleted, 0, "{mode:?}");
        assert_eq!(report.orphans_removed, 1, "{mode:?}");
        assert!(audio_file(&audio_dir, "meeting_01").exists(), "{mode:?}");
    }
}

#[test]
fn after_processing_removes_audio_only_after_success_and_reads_mode_then() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let db = Database::open_in_memory().expect("open");
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &meeting(
                "meeting_01",
                MeetingStatus::Ready,
                Some("audio/meeting_01.wav"),
                None,
            ),
        )?;
        let owner = PeopleRepo::create(conn, &person())?;
        VoiceProfilesRepo::create(conn, &profile(&owner.id))?;
        SegmentsRepo::replace_for_meeting(conn, "meeting_01", &[segment()])?;
        Ok(())
    })
    .expect("seed");
    let path = audio_file(&audio_dir, "meeting_01");
    write_file(&path);

    save(&db, RetentionMode::AfterProcessing, 7).expect("save after");
    assert!(
        remove_audio_after_success(&db, &audio_dir, "meeting_01").expect("remove"),
        "successful run removes audio"
    );
    assert!(!path.exists());
    db.with_conn(|conn| {
        let stored = MeetingsRepo::get(conn, "meeting_01")?.expect("meeting");
        assert!(stored.audio_path.is_none());
        assert_eq!(stored.audio_delete_after, None);
        assert_eq!(SegmentsRepo::list_by_meeting(conn, "meeting_01")?.len(), 1);
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 1);
        assert_eq!(PeopleRepo::list(conn, true)?.len(), 1);
        Ok(())
    })
    .expect("preserved");

    // A reprocess that succeeds again removes the recreated audio again.
    write_file(&path);
    assert!(remove_audio_after_success(&db, &audio_dir, "meeting_01").expect("remove again"));
    assert!(!path.exists());

    // Switching to keep before completion cancels the removal.
    write_file(&path);
    save(&db, RetentionMode::Keep, 7).expect("save keep");
    assert!(!remove_audio_after_success(&db, &audio_dir, "meeting_01").expect("cancelled"));
    assert!(path.exists());

    // A missing file is treated as already removed and clears the reference.
    fs::remove_file(&path).expect("remove file");
    save(&db, RetentionMode::AfterProcessing, 7).expect("save after again");
    assert!(remove_audio_after_success(&db, &audio_dir, "meeting_01").expect("missing"));
    db.with_conn(|conn| {
        assert!(
            MeetingsRepo::get(conn, "meeting_01")?
                .expect("meeting")
                .audio_path
                .is_none()
        );
        Ok(())
    })
    .expect("reference");
}

#[test]
fn retention_never_touches_voice_examples() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    let voices_dir = directory.path().join("voices").join("person_a");
    let example = voices_dir.join("example_01.wav");
    write_file(&example);
    let db = Database::open_in_memory().expect("open");
    save(&db, RetentionMode::Days, 1).expect("save days");

    let report = cleanup(&db, &audio_dir, "2030-01-01T00:00:00Z").expect("cleanup");
    assert_eq!(report.deleted, 0);
    assert!(example.exists(), "voices/ is outside retention");
}
