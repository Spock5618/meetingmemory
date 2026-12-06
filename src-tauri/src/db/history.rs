use rusqlite::{Connection, OptionalExtension, Row};

use std::collections::BTreeSet;

use super::codec::{encode_json, row_enum, row_json};
use super::error::{DbError, DbResult};
use super::models::{HistoryAction, HistoryActor, SpeakerLinkEvent, SpeakerLinkEventDraft};

/// Append-only reader/writer for `speaker_link_history`.
///
/// There are deliberately no update or delete methods; SQLite triggers reject
/// both operations even if raw SQL is attempted.
/// Cluster that produced a voice profile, recovered from `profile_create`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSource {
    pub meeting_speaker_id: Option<String>,
    pub person_id: Option<String>,
}

pub struct HistoryRepo;

impl HistoryRepo {
    pub fn append(conn: &Connection, draft: &SpeakerLinkEventDraft) -> DbResult<SpeakerLinkEvent> {
        if draft.at.trim().is_empty() {
            return Err(DbError::invalid("history event requires a timestamp"));
        }
        conn.execute(
            "INSERT INTO speaker_link_history
                (at, action, actor, meeting_speaker_id, person_id, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                draft.at,
                draft.action.as_str(),
                draft.actor.as_str(),
                draft.meeting_speaker_id,
                draft.person_id,
                encode_json(&draft.payload)?,
            ],
        )?;
        Ok(SpeakerLinkEvent {
            id: conn.last_insert_rowid(),
            at: draft.at.clone(),
            action: draft.action,
            actor: draft.actor,
            meeting_speaker_id: draft.meeting_speaker_id.clone(),
            person_id: draft.person_id.clone(),
            payload: draft.payload.clone(),
        })
    }

    pub fn list_by_meeting_speaker(
        conn: &Connection,
        meeting_speaker_id: &str,
        limit: i64,
    ) -> DbResult<Vec<SpeakerLinkEvent>> {
        let mut statement = conn.prepare(
            "SELECT id, at, action, actor, meeting_speaker_id, person_id, payload_json
             FROM speaker_link_history
             WHERE meeting_speaker_id = ?1
             ORDER BY id ASC
             LIMIT ?2",
        )?;
        let rows =
            statement.query_map(rusqlite::params![meeting_speaker_id, limit], event_from_row)?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        Ok(events)
    }

    pub fn list_recent(conn: &Connection, limit: i64) -> DbResult<Vec<SpeakerLinkEvent>> {
        let mut statement = conn.prepare(
            "SELECT id, at, action, actor, meeting_speaker_id, person_id, payload_json
             FROM speaker_link_history
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], event_from_row)?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        Ok(events)
    }

    pub fn count(conn: &Connection) -> DbResult<i64> {
        Ok(
            conn.query_row("SELECT COUNT(*) FROM speaker_link_history", [], |row| {
                row.get(0)
            })?,
        )
    }

    /// Find the `profile_create` event that produced a voice profile.
    ///
    /// Model migration uses this to locate the source cluster without adding a
    /// new `voice_profiles` column.
    pub fn profile_source(conn: &Connection, profile_id: &str) -> DbResult<Option<ProfileSource>> {
        Ok(conn
            .query_row(
                "SELECT meeting_speaker_id, person_id
                 FROM speaker_link_history
                 WHERE action = 'profile_create'
                   AND json_valid(payload_json)
                   AND json_extract(payload_json, '$.profile_id') = ?1
                 ORDER BY id DESC
                 LIMIT 1",
                [profile_id],
                |row| {
                    Ok(ProfileSource {
                        meeting_speaker_id: row.get(0)?,
                        person_id: row.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    /// Clusters of one meeting that already produced a `profile_create` event.
    /// The people directory uses this to make profile creation idempotent.
    pub fn profile_created_speaker_ids(
        conn: &Connection,
        meeting_id: &str,
    ) -> DbResult<BTreeSet<String>> {
        let mut statement = conn.prepare(
            "SELECT DISTINCT h.meeting_speaker_id
             FROM speaker_link_history h
             JOIN meeting_speakers s ON s.id = h.meeting_speaker_id
             WHERE h.action = 'profile_create' AND s.meeting_id = ?1
               AND h.meeting_speaker_id IS NOT NULL",
        )?;
        let rows = statement.query_map([meeting_id], |row| row.get::<_, String>(0))?;
        let mut ids = BTreeSet::new();
        for row in rows {
            ids.insert(row?);
        }
        Ok(ids)
    }
}

fn event_from_row(row: &Row<'_>) -> rusqlite::Result<SpeakerLinkEvent> {
    Ok(SpeakerLinkEvent {
        id: row.get(0)?,
        at: row.get(1)?,
        action: row_enum::<HistoryAction>(row, 2)?,
        actor: row_enum::<HistoryActor>(row, 3)?,
        meeting_speaker_id: row.get(4)?,
        person_id: row.get(5)?,
        payload: row_json(row, 6)?,
    })
}
