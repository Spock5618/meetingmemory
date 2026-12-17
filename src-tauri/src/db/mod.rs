pub mod codec;
pub mod error;
pub mod history;
pub mod ids;
pub mod jobs;
pub mod meeting_speakers;
pub mod meetings;
pub mod migrations;
pub mod models;
pub mod name_visibility;
pub mod people;
pub mod profiles;
pub mod segments;
pub mod settings;
pub mod watched_files;

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::Connection;

pub use error::{DbError, DbResult};

use self::migrations::schema_version;

/// One SQLite connection guarded by a process-local mutex.
///
/// v1 only reads and writes from Rust. A pool can replace this later if a
/// parallel job runner needs it.
pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    /// Open (and create if needed) a file database, configure pragmas, and apply
    /// pending migrations. The parent directory is created when missing.
    pub fn open(path: impl AsRef<Path>) -> DbResult<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path)?;
        configure(&conn)?;
        migrations::apply(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Open an in-memory database with the complete schema (used by tests).
    pub fn open_in_memory() -> DbResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        configure(&conn)?;
        migrations::apply(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Run a closure with exclusive access to the connection.
    pub fn with_conn<T>(&self, f: impl FnOnce(&mut Connection) -> DbResult<T>) -> DbResult<T> {
        let mut guard = self.lock()?;
        f(&mut guard)
    }

    pub fn schema_version(&self) -> DbResult<u32> {
        let guard = self.lock()?;
        schema_version(&guard)
    }

    fn lock(&self) -> DbResult<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| DbError::LockPoisoned)
    }
}

fn configure(conn: &Connection) -> DbResult<()> {
    conn.pragma_update(None, "foreign_keys", true)?;
    let _: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    conn.busy_timeout(Duration::from_millis(5_000))?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::history::HistoryRepo;
    use super::jobs::{JobUpdate, JobsRepo, NewJob};
    use super::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker, SpeakerLinkUpdate};
    use super::meetings::{MeetingsRepo, NewMeeting};
    use super::models::{
        Candidate, HistoryAction, HistoryActor, JobStatus, LinkSource, MeetingStatus,
        ProfileStatus, SpeakerLinkEventDraft, SpeakerStatus, TimeRange, Word,
    };
    use super::people::{NewPerson, PeopleRepo};
    use super::profiles::{NewVoiceProfile, VoiceProfilesRepo};
    use super::segments::{NewSegment, SegmentsRepo};
    use super::settings::SettingsRepo;
    use super::*;

    const AT: &str = "2026-12-04T00:00:00Z";
    const MODEL: &str = "synthetic-model";
    const VERSION: &str = "1";

    fn meeting() -> NewMeeting {
        NewMeeting {
            id: "meeting_01".to_string(),
            title: Some("Synthetic sync".to_string()),
            started_at: AT.to_string(),
            duration_ms: 60_000,
            status: MeetingStatus::Imported,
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
            model: MODEL.to_string(),
            model_version: VERSION.to_string(),
            quality: 0.9,
            created_at: AT.to_string(),
            exclusive_turns: Vec::new(),
            active_turns: Vec::new(),
        }
    }

    fn event(action: HistoryAction, meeting_speaker_id: &str) -> SpeakerLinkEventDraft {
        SpeakerLinkEventDraft {
            at: AT.to_string(),
            action,
            actor: HistoryActor::User,
            meeting_speaker_id: Some(meeting_speaker_id.to_string()),
            person_id: None,
            payload: json!({ "source": "synthetic" }),
        }
    }

    fn setup_graph(db: &Database) -> (String, String, String) {
        db.with_conn(|conn| {
            MeetingsRepo::create(conn, &meeting())?;
            let person = PeopleRepo::create(conn, &person("Person A"))?;
            let profile = VoiceProfilesRepo::create(conn, &profile(&person.id))?;
            let cluster = MeetingSpeakersRepo::create(conn, &cluster())?;
            Ok((person.id, profile.id, cluster.id))
        })
        .expect("setup graph")
    }

    #[test]
    fn schema_has_all_tables_and_version() {
        let db = Database::open_in_memory().expect("open");
        assert_eq!(db.schema_version().expect("version"), 7);
        db.with_conn(|conn| {
            let foreign_keys: i64 = conn.query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
            assert_eq!(foreign_keys, 1);

            let mut statement =
                conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?;
            let names: Vec<String> = statement
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for expected in [
                "id_sequences",
                "jobs",
                "meeting_person_name_hidden",
                "meeting_speakers",
                "meetings",
                "people",
                "segments",
                "settings",
                "speaker_link_history",
                "voice_profiles",
            ] {
                assert!(
                    names.iter().any(|name| name == expected),
                    "missing table {expected}"
                );
            }
            Ok(())
        })
        .expect("schema");
    }

    #[test]
    fn foreign_keys_are_enforced() {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            let error = VoiceProfilesRepo::create(conn, &profile("spk_9999"))
                .expect_err("unknown person must fail");
            assert!(matches!(error, DbError::Sqlite(_)));
            Ok(())
        })
        .expect("fk");
    }

    #[test]
    fn ids_are_monotonic_and_not_reused() {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            let first = PeopleRepo::create(conn, &person("Person A"))?;
            let second = PeopleRepo::create(conn, &person("Person B"))?;
            assert_eq!(first.id, "spk_0001");
            assert_eq!(second.id, "spk_0002");

            MeetingsRepo::create(conn, &meeting())?;
            let profile = VoiceProfilesRepo::create(conn, &profile(&second.id))?;
            let cluster = MeetingSpeakersRepo::create(conn, &cluster())?;
            assert_eq!(profile.id, "vp_0001");
            assert_eq!(cluster.id, "ms_0001");
            Ok(())
        })
        .expect("ids");
    }

    #[test]
    fn people_and_profile_lifecycle() {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            MeetingsRepo::create(conn, &meeting())?;
            let person_a = PeopleRepo::create(conn, &person("Person A"))?;
            let updated = PeopleRepo::update(
                conn,
                &person_a.id,
                Some("Person A"),
                &["Person A".to_string(), "A. B.".to_string()],
                Some("Synthetic note"),
                Some("#112233"),
            )?;
            assert_eq!(updated.aliases.len(), 2);

            let profile = VoiceProfilesRepo::create(conn, &profile(&person_a.id))?;
            let active = VoiceProfilesRepo::list_active_by_model(conn, MODEL, VERSION, 2)?;
            assert_eq!(active.len(), 1);
            assert_eq!(active[0].id, profile.id);

            VoiceProfilesRepo::set_status(conn, &profile.id, ProfileStatus::Stale, None)?;
            let active = VoiceProfilesRepo::list_active_by_model(conn, MODEL, VERSION, 2)?;
            assert!(active.is_empty());

            VoiceProfilesRepo::set_status(conn, &profile.id, ProfileStatus::Rejected, Some(AT))?;
            let stored = VoiceProfilesRepo::get(conn, &profile.id)?.expect("profile");
            assert_eq!(stored.status, ProfileStatus::Rejected);
            assert_eq!(stored.rejected_at.as_deref(), Some(AT));

            let target = PeopleRepo::create(conn, &person("Person B"))?;
            PeopleRepo::set_merged_into(conn, &person_a.id, &target.id)?;
            let stored = PeopleRepo::get(conn, &person_a.id)?.expect("person");
            assert_eq!(stored.merged_into.as_deref(), Some(target.id.as_str()));

            PeopleRepo::soft_delete(conn, &person_a.id, AT)?;
            let stored = PeopleRepo::get(conn, &person_a.id)?.expect("person");
            assert!(stored.display_name.is_none());
            assert!(stored.aliases.is_empty());
            assert_eq!(stored.deleted_at.as_deref(), Some(AT));
            Ok(())
        })
        .expect("people");
    }

    #[test]
    fn link_update_and_history_share_a_transaction() {
        let db = Database::open_in_memory().expect("open");
        let (person_id, profile_id, cluster_id) = setup_graph(&db);
        db.with_conn(|conn| {
            let update = SpeakerLinkUpdate {
                profile_id: Some(profile_id.clone()),
                person_id: Some(person_id.clone()),
                confidence: Some(0.9),
                runner_up: None,
                margin: None,
                candidates: vec![Candidate {
                    person_id: person_id.clone(),
                    profile_id: profile_id.clone(),
                    score: 0.9,
                }],
                status: SpeakerStatus::Auto,
                link_source: Some(LinkSource::Auto),
                updated_at: AT.to_string(),
            };
            HistoryRepo::append(
                conn,
                &SpeakerLinkEventDraft {
                    at: AT.to_string(),
                    action: HistoryAction::Match,
                    actor: HistoryActor::Auto,
                    meeting_speaker_id: Some(cluster_id.clone()),
                    person_id: Some(person_id.clone()),
                    payload: json!({ "score": 0.9 }),
                },
            )?;
            let before = HistoryRepo::count(conn)?;

            MeetingSpeakersRepo::update_link(
                conn,
                &cluster_id,
                &update,
                &event(HistoryAction::Match, &cluster_id),
            )?;
            let stored = MeetingSpeakersRepo::get(conn, &cluster_id)?.expect("cluster");
            assert_eq!(stored.status, SpeakerStatus::Auto);
            assert_eq!(stored.person_id.as_deref(), Some(person_id.as_str()));
            assert_eq!(stored.confidence, Some(0.9));
            assert_eq!(HistoryRepo::count(conn)?, before + 1);

            let mut broken = update;
            broken.person_id = Some("spk_9999".to_string());
            let error = MeetingSpeakersRepo::update_link(
                conn,
                &cluster_id,
                &broken,
                &event(HistoryAction::Match, &cluster_id),
            )
            .expect_err("FK must fail");
            assert!(matches!(error, DbError::Sqlite(_)));
            assert_eq!(HistoryRepo::count(conn)?, before + 1);

            MeetingSpeakersRepo::set_superseded(
                conn,
                &cluster_id,
                &["ms_0002".to_string()],
                AT,
                &event(HistoryAction::MergeClusters, &cluster_id),
            )?;
            let stored = MeetingSpeakersRepo::get(conn, &cluster_id)?.expect("cluster");
            assert_eq!(stored.status, SpeakerStatus::Superseded);
            assert_eq!(stored.superseded_by, vec!["ms_0002".to_string()]);
            assert!(stored.person_id.is_none());
            assert_eq!(HistoryRepo::count(conn)?, before + 2);
            Ok(())
        })
        .expect("link");
    }

    #[test]
    fn history_cannot_be_updated_or_deleted() {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            let event = HistoryRepo::append(conn, &event(HistoryAction::Rename, "ms_0001"))?;
            let update = conn.execute(
                "UPDATE speaker_link_history SET action = 'unmatch' WHERE id = ?1",
                [event.id],
            );
            assert!(update.is_err());
            let delete = conn.execute("DELETE FROM speaker_link_history WHERE id = ?1", [event.id]);
            assert!(delete.is_err());
            Ok(())
        })
        .expect("history");
    }

    #[test]
    fn settings_defaults_and_validation() {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            let defaults = SettingsRepo::identity_settings(conn)?;
            assert_eq!(defaults, super::models::IdentitySettings::default());
            assert!(SettingsRepo::active_model(conn)?.is_none());

            let mut changed = defaults;
            changed.score_auto = 0.85;
            SettingsRepo::set_identity_settings(conn, &changed)?;
            assert_eq!(SettingsRepo::identity_settings(conn)?.score_auto, 0.85);

            let mut invalid = changed;
            invalid.score_review = invalid.score_auto;
            assert!(SettingsRepo::set_identity_settings(conn, &invalid).is_err());

            let model = super::models::EmbeddingModel {
                model: MODEL.to_string(),
                version: VERSION.to_string(),
                dim: 2,
            };
            SettingsRepo::set_active_model(conn, Some(&model))?;
            assert_eq!(SettingsRepo::active_model(conn)?.as_ref(), Some(&model));
            SettingsRepo::set_active_model(conn, None)?;
            assert!(SettingsRepo::active_model(conn)?.is_none());
            Ok(())
        })
        .expect("settings");
    }

    #[test]
    fn meetings_segments_jobs_cascade() {
        let db = Database::open_in_memory().expect("open");
        let (_, _, _) = setup_graph(&db);
        db.with_conn(|conn| {
            SegmentsRepo::replace_for_meeting(
                conn,
                "meeting_01",
                &[NewSegment {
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
                }],
            )?;
            assert_eq!(SegmentsRepo::list_by_meeting(conn, "meeting_01")?.len(), 1);

            let job = JobsRepo::create(
                conn,
                &NewJob {
                    meeting_id: Some("meeting_01".to_string()),
                    job_type: "transcribe".to_string(),
                    status: JobStatus::Pending,
                    progress: 0.0,
                    error: None,
                    attempts: 0,
                    next_retry_at: None,
                    created_at: AT.to_string(),
                },
            )?;
            assert_eq!(JobsRepo::list_ready(conn, AT, 10)?.len(), 1);
            assert_eq!(JobsRepo::get(conn, job.id)?.expect("job").id, job.id);

            let updated = JobsRepo::update(
                conn,
                job.id,
                &JobUpdate {
                    status: JobStatus::Running,
                    progress: 0.5,
                    error: None,
                    attempts: 1,
                    next_retry_at: None,
                    updated_at: AT.to_string(),
                },
            )?;
            assert_eq!(updated.status, JobStatus::Running);
            assert_eq!(updated.progress, 0.5);

            MeetingsRepo::update_status(conn, "meeting_01", MeetingStatus::Ready)?;
            MeetingsRepo::update_audio_delete_after(conn, "meeting_01", Some(AT))?;
            let stored = MeetingsRepo::get(conn, "meeting_01")?.expect("meeting");
            assert_eq!(stored.status, MeetingStatus::Ready);
            assert_eq!(stored.audio_delete_after.as_deref(), Some(AT));

            MeetingsRepo::update_diarization_metadata(conn, "meeting_01", "synthetic-seg", "2")?;
            let stored = MeetingsRepo::get(conn, "meeting_01")?.expect("meeting");
            assert_eq!(stored.diarization_model.as_deref(), Some("synthetic-seg"));
            assert_eq!(stored.diarization_version.as_deref(), Some("2"));
            assert!(
                MeetingsRepo::update_diarization_metadata(conn, "meeting_01", "", "2").is_err()
            );
            let listed = MeetingsRepo::list(conn)?;
            assert_eq!(
                listed[0].diarization_model.as_deref(),
                Some("synthetic-seg")
            );

            conn.execute("DELETE FROM meetings WHERE id = 'meeting_01'", [])?;
            assert!(SegmentsRepo::list_by_meeting(conn, "meeting_01")?.is_empty());
            assert!(JobsRepo::list_by_meeting(conn, "meeting_01")?.is_empty());
            assert!(MeetingSpeakersRepo::list_by_meeting(conn, "meeting_01")?.is_empty());
            Ok(())
        })
        .expect("cascade");
    }

    #[test]
    fn create_in_uses_the_callers_transaction() {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            MeetingsRepo::create(conn, &meeting())?;
            let tx = conn.transaction()?;
            let person = PeopleRepo::create_in(&tx, &person("Person A"))?;
            let profile = VoiceProfilesRepo::create_in(&tx, &profile(&person.id))?;
            assert_eq!(person.id, "spk_0001");
            assert_eq!(profile.id, "vp_0001");
            tx.rollback()?;

            assert!(PeopleRepo::list(conn, true)?.is_empty());
            assert!(VoiceProfilesRepo::list_all(conn)?.is_empty());
            assert!(VoiceProfilesRepo::get(conn, &profile.id)?.is_none());
            Ok(())
        })
        .expect("create_in");
    }

    #[test]
    fn list_all_includes_stale_and_rejected_profiles() {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            MeetingsRepo::create(conn, &meeting())?;
            let owner = PeopleRepo::create(conn, &person("Person A"))?;
            let active = VoiceProfilesRepo::create(conn, &profile(&owner.id))?;
            let stale = VoiceProfilesRepo::create(conn, &profile(&owner.id))?;
            let rejected = VoiceProfilesRepo::create(conn, &profile(&owner.id))?;
            VoiceProfilesRepo::set_status(conn, &stale.id, ProfileStatus::Stale, None)?;
            VoiceProfilesRepo::set_status(conn, &rejected.id, ProfileStatus::Rejected, Some(AT))?;

            let all = VoiceProfilesRepo::list_all(conn)?;
            let ids: Vec<&str> = all.iter().map(|entry| entry.id.as_str()).collect();
            assert_eq!(ids, vec!["vp_0001", "vp_0002", "vp_0003"]);
            assert_eq!(all[0].status, ProfileStatus::Active);
            assert_eq!(all[1].status, ProfileStatus::Stale);
            assert_eq!(all[2].status, ProfileStatus::Rejected);
            assert_eq!(
                VoiceProfilesRepo::list_active_by_model(conn, MODEL, VERSION, 2)?.len(),
                1
            );
            assert_eq!(active.status, ProfileStatus::Active);
            Ok(())
        })
        .expect("list_all");
    }

    #[test]
    fn has_clusters_reflects_registration() {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            MeetingsRepo::create(conn, &meeting())?;
            assert!(!MeetingSpeakersRepo::has_clusters(conn, "meeting_01")?);
            MeetingSpeakersRepo::create(conn, &cluster())?;
            assert!(MeetingSpeakersRepo::has_clusters(conn, "meeting_01")?);
            assert!(!MeetingSpeakersRepo::has_clusters(conn, "meeting_02")?);
            Ok(())
        })
        .expect("has_clusters");
    }

    #[test]
    fn redacted_debug_does_not_print_embeddings() {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            MeetingsRepo::create(conn, &meeting())?;
            let owner = PeopleRepo::create(conn, &person("Person A"))?;
            let profile = VoiceProfilesRepo::create(conn, &profile(&owner.id))?;
            let cluster = MeetingSpeakersRepo::create(conn, &cluster())?;

            let profile_debug = format!("{profile:?}");
            let cluster_debug = format!("{cluster:?}");
            for debug in [profile_debug, cluster_debug] {
                assert!(debug.contains("[redacted; dim=2]"));
                assert!(!debug.contains("1.0"));
                assert!(!debug.contains("0.0"));
            }
            Ok(())
        })
        .expect("redacted debug");
    }

    #[test]
    fn file_database_survives_reopen() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("meetingmemory.sqlite3");
        {
            let db = Database::open(&path).expect("open");
            db.with_conn(|conn| {
                PeopleRepo::create(conn, &person("Person A"))?;
                Ok(())
            })
            .expect("create");
        }
        {
            let db = Database::open(&path).expect("reopen");
            assert_eq!(db.schema_version().expect("version"), 7);
            db.with_conn(|conn| {
                let people = PeopleRepo::list(conn, false)?;
                assert_eq!(people.len(), 1);
                let next = PeopleRepo::create(conn, &person("Person B"))?;
                assert_eq!(next.id, "spk_0002");
                Ok(())
            })
            .expect("reopen data");
        }
    }
}
