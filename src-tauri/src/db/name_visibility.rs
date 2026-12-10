//! Per-meeting visibility of a person's directory name.
//!
//! A row in `meeting_person_name_hidden` means "show the stable `spk_XXXX` in
//! this meeting instead of the person's current name". The decision is stored
//! per meeting x person, so merging or splitting clusters and reprocessing a
//! meeting never lose it.

use std::collections::BTreeSet;

use rusqlite::Connection;

use super::error::DbResult;

/// Reader and writer for `meeting_person_name_hidden`.
pub struct NameVisibilityRepo;

impl NameVisibilityRepo {
    /// Hide the person's name in every meeting where they are currently linked.
    ///
    /// Meetings that already hide the name stay untouched. Returns the number
    /// of newly hidden meetings.
    pub fn hide_in_all_meetings(conn: &Connection, person_id: &str, at: &str) -> DbResult<usize> {
        Ok(conn.execute(
            "INSERT OR IGNORE INTO meeting_person_name_hidden (meeting_id, person_id, hidden_at)
             SELECT DISTINCT meeting_id, ?1, ?2
             FROM meeting_speakers
             WHERE person_id = ?1 AND status <> 'superseded'",
            rusqlite::params![person_id, at],
        )?)
    }

    /// Show the person's name in every meeting. Returns the number of rows
    /// removed.
    pub fn show_in_all_meetings(conn: &Connection, person_id: &str) -> DbResult<usize> {
        Ok(conn.execute(
            "DELETE FROM meeting_person_name_hidden WHERE person_id = ?1",
            [person_id],
        )?)
    }

    pub fn is_hidden(conn: &Connection, meeting_id: &str, person_id: &str) -> DbResult<bool> {
        Ok(conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM meeting_person_name_hidden
                WHERE meeting_id = ?1 AND person_id = ?2
             )",
            rusqlite::params![meeting_id, person_id],
            |row| row.get(0),
        )?)
    }

    /// Meetings where the name is hidden, ordered for deterministic output.
    pub fn hidden_meeting_ids(conn: &Connection, person_id: &str) -> DbResult<Vec<String>> {
        let mut statement = conn.prepare(
            "SELECT meeting_id FROM meeting_person_name_hidden
             WHERE person_id = ?1 ORDER BY meeting_id",
        )?;
        let rows = statement.query_map([person_id], |row| row.get(0))?;
        let mut meetings = Vec::new();
        for row in rows {
            meetings.push(row?);
        }
        Ok(meetings)
    }

    pub fn count(conn: &Connection, person_id: &str) -> DbResult<i64> {
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM meeting_person_name_hidden WHERE person_id = ?1",
            [person_id],
            |row| row.get(0),
        )?)
    }

    /// People whose names are hidden in one meeting.
    pub fn hidden_person_ids_for_meeting(
        conn: &Connection,
        meeting_id: &str,
    ) -> DbResult<BTreeSet<String>> {
        let mut statement =
            conn.prepare("SELECT person_id FROM meeting_person_name_hidden WHERE meeting_id = ?1")?;
        let rows = statement.query_map([meeting_id], |row| row.get(0))?;
        let mut people = BTreeSet::new();
        for row in rows {
            people.insert(row?);
        }
        Ok(people)
    }

    /// Move the visibility decisions from a merged person to its target.
    ///
    /// A meeting that hides both names stays hidden: the target row wins and
    /// the source row is dropped.
    pub fn move_person(conn: &Connection, from: &str, to: &str) -> DbResult<usize> {
        conn.execute(
            "INSERT OR IGNORE INTO meeting_person_name_hidden (meeting_id, person_id, hidden_at)
             SELECT meeting_id, ?2, hidden_at
             FROM meeting_person_name_hidden WHERE person_id = ?1",
            rusqlite::params![from, to],
        )?;
        Ok(conn.execute(
            "DELETE FROM meeting_person_name_hidden WHERE person_id = ?1",
            [from],
        )?)
    }

    /// Remove every decision of a deleted person. Meeting deletion relies on
    /// the foreign key cascade.
    pub fn delete_by_person(conn: &Connection, person_id: &str) -> DbResult<usize> {
        Self::show_in_all_meetings(conn, person_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker};
    use crate::db::meetings::{MeetingsRepo, NewMeeting};
    use crate::db::models::{MeetingStatus, TimeRange};
    use crate::db::people::{NewPerson, PeopleRepo};

    const AT: &str = "2026-12-05T00:00:00Z";
    const MEETING_A: &str = "meeting_01";
    const MEETING_B: &str = "meeting_02";

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().expect("open");
        conn.pragma_update(None, "foreign_keys", true)
            .expect("foreign keys");
        crate::db::migrations::apply(&mut conn).expect("migrate");
        conn
    }

    fn add_meeting(conn: &mut Connection, id: &str, started_at: &str) {
        MeetingsRepo::create(
            conn,
            &NewMeeting {
                id: id.to_string(),
                title: Some(format!("Synthetic {id}")),
                started_at: started_at.to_string(),
                duration_ms: 60_000,
                status: MeetingStatus::Ready,
                language: Some("en".to_string()),
                asr_provider: None,
                asr_model: None,
                audio_path: None,
                audio_delete_after: None,
            },
        )
        .expect("meeting");
    }

    fn add_person(conn: &mut Connection) -> String {
        PeopleRepo::create(
            conn,
            &NewPerson {
                display_name: Some("Person A".to_string()),
                aliases: Vec::new(),
                notes: None,
                color: None,
                created_at: AT.to_string(),
            },
        )
        .expect("person")
        .id
    }

    fn add_cluster(conn: &mut Connection, meeting_id: &str, label: &str, person_id: &str) {
        let cluster = MeetingSpeakersRepo::create(
            conn,
            &NewMeetingSpeaker {
                meeting_id: meeting_id.to_string(),
                local_label: label.to_string(),
                turns: vec![TimeRange {
                    start_ms: 0,
                    end_ms: 1_000,
                }],
                speech_ms: 1_000,
                samples: 1,
                embedding: vec![1.0, 0.0],
                model: "synthetic".to_string(),
                model_version: "1".to_string(),
                quality: 0.9,
                created_at: AT.to_string(),
                exclusive_turns: Vec::new(),
                active_turns: Vec::new(),
            },
        )
        .expect("cluster");
        MeetingSpeakersRepo::update_link_in(
            conn,
            &cluster.id,
            &crate::db::meeting_speakers::SpeakerLinkUpdate {
                profile_id: None,
                person_id: Some(person_id.to_string()),
                confidence: None,
                runner_up: None,
                margin: None,
                candidates: Vec::new(),
                status: crate::db::models::SpeakerStatus::Confirmed,
                link_source: Some(crate::db::models::LinkSource::User),
                updated_at: AT.to_string(),
            },
            None,
        )
        .expect("link");
    }

    #[test]
    fn hide_show_and_count_per_meeting() {
        let mut conn = database();
        add_meeting(&mut conn, MEETING_A, "2026-12-05T10:00:00Z");
        add_meeting(&mut conn, MEETING_B, "2026-12-05T09:00:00Z");
        let person = add_person(&mut conn);
        add_cluster(&mut conn, MEETING_A, "SPK_00", &person);
        add_cluster(&mut conn, MEETING_B, "SPK_00", &person);

        assert_eq!(
            NameVisibilityRepo::hide_in_all_meetings(&conn, &person, AT).expect("hide"),
            2
        );
        assert!(NameVisibilityRepo::is_hidden(&conn, MEETING_A, &person).expect("hidden"));
        assert_eq!(NameVisibilityRepo::count(&conn, &person).expect("count"), 2);
        assert_eq!(
            NameVisibilityRepo::hidden_meeting_ids(&conn, &person).expect("ids"),
            vec![MEETING_A.to_string(), MEETING_B.to_string()]
        );
        assert_eq!(
            NameVisibilityRepo::hidden_person_ids_for_meeting(&conn, MEETING_A)
                .expect("people")
                .len(),
            1
        );

        // Hiding twice is idempotent.
        assert_eq!(
            NameVisibilityRepo::hide_in_all_meetings(&conn, &person, AT).expect("again"),
            0
        );

        assert_eq!(
            NameVisibilityRepo::show_in_all_meetings(&conn, &person).expect("show"),
            2
        );
        assert!(!NameVisibilityRepo::is_hidden(&conn, MEETING_A, &person).expect("shown"));
    }

    #[test]
    fn merge_moves_decisions_and_keeps_conflicts_hidden() {
        let mut conn = database();
        add_meeting(&mut conn, MEETING_A, "2026-12-05T10:00:00Z");
        add_meeting(&mut conn, MEETING_B, "2026-12-05T09:00:00Z");
        let source = add_person(&mut conn);
        let target = add_person(&mut conn);
        add_cluster(&mut conn, MEETING_A, "SPK_00", &source);
        add_cluster(&mut conn, MEETING_B, "SPK_00", &source);
        add_cluster(&mut conn, MEETING_B, "SPK_01", &target);

        NameVisibilityRepo::hide_in_all_meetings(&conn, &source, AT).expect("hide source");
        NameVisibilityRepo::hide_in_all_meetings(&conn, &target, AT).expect("hide target");

        NameVisibilityRepo::move_person(&conn, &source, &target).expect("move");

        assert_eq!(
            NameVisibilityRepo::count(&conn, &source).expect("source"),
            0
        );
        assert_eq!(
            NameVisibilityRepo::count(&conn, &target).expect("target"),
            2
        );
        assert!(NameVisibilityRepo::is_hidden(&conn, MEETING_A, &target).expect("moved"));
        assert!(NameVisibilityRepo::is_hidden(&conn, MEETING_B, &target).expect("conflict"));
    }

    #[test]
    fn deleting_a_meeting_cascades() {
        let mut conn = database();
        add_meeting(&mut conn, MEETING_A, "2026-12-05T10:00:00Z");
        let person = add_person(&mut conn);
        add_cluster(&mut conn, MEETING_A, "SPK_00", &person);
        NameVisibilityRepo::hide_in_all_meetings(&conn, &person, AT).expect("hide");

        conn.execute("DELETE FROM meetings WHERE id = ?1", [MEETING_A])
            .expect("delete meeting");
        assert_eq!(NameVisibilityRepo::count(&conn, &person).expect("count"), 0);
    }
}
