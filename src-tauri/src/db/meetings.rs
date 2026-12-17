use rusqlite::{Connection, OptionalExtension, Row};

use super::codec::{row_enum, validate_meeting_id};
use super::error::{DbError, DbResult};
use super::models::{Meeting, MeetingStatus};

/// Input for creating a meeting row. The meeting ID comes from the caller.
#[derive(Debug, Clone, PartialEq)]
pub struct NewMeeting {
    pub id: String,
    pub title: Option<String>,
    pub started_at: String,
    pub duration_ms: i64,
    pub status: MeetingStatus,
    pub language: Option<String>,
    pub asr_provider: Option<String>,
    pub asr_model: Option<String>,
    pub audio_path: Option<String>,
    pub audio_delete_after: Option<String>,
}

/// A meeting whose normalized audio is due for retention cleanup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioCleanupCandidate {
    pub id: String,
    pub audio_delete_after: String,
}

/// A meeting whose audio deadline can be recalculated by settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetentionTarget {
    pub id: String,
    pub audio_delete_after: Option<String>,
}

/// Reader and writer for the `meetings` table.
pub struct MeetingsRepo;

impl MeetingsRepo {
    pub fn create(conn: &Connection, new: &NewMeeting) -> DbResult<Meeting> {
        validate_meeting_id(&new.id)?;
        if new.duration_ms < 0 {
            return Err(DbError::invalid("duration_ms must be non-negative"));
        }
        if new.started_at.trim().is_empty() {
            return Err(DbError::invalid("started_at is required"));
        }
        conn.execute(
            "INSERT INTO meetings
                (id, title, started_at, duration_ms, status, language, asr_provider,
                 asr_model, audio_path, audio_delete_after)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            rusqlite::params![
                new.id,
                new.title,
                new.started_at,
                new.duration_ms,
                new.status.as_str(),
                new.language,
                new.asr_provider,
                new.asr_model,
                new.audio_path,
                new.audio_delete_after,
            ],
        )?;
        get(conn, &new.id)?.ok_or_else(|| DbError::not_found("meeting", &new.id))
    }

    pub fn get(conn: &Connection, id: &str) -> DbResult<Option<Meeting>> {
        get(conn, id)
    }

    pub fn list(conn: &Connection) -> DbResult<Vec<Meeting>> {
        let mut statement = conn.prepare(
            "SELECT id, title, started_at, duration_ms, status, language, asr_provider,
                    asr_model, audio_path, audio_delete_after, diarization_model,
                    diarization_version
             FROM meetings ORDER BY started_at DESC, id ASC",
        )?;
        let rows = statement.query_map([], meeting_from_row)?;
        let mut meetings = Vec::new();
        for row in rows {
            meetings.push(row?);
        }
        Ok(meetings)
    }

    /// IDs of ready meetings in deterministic order.
    pub fn list_ready_ids(conn: &Connection) -> DbResult<Vec<String>> {
        let mut statement =
            conn.prepare("SELECT id FROM meetings WHERE status = 'ready' ORDER BY started_at, id")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
    }

    pub fn update_status(conn: &Connection, id: &str, status: MeetingStatus) -> DbResult<()> {
        let changed = conn.execute(
            "UPDATE meetings SET status = ?1 WHERE id = ?2",
            rusqlite::params![status.as_str(), id],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("meeting", id));
        }
        Ok(())
    }

    /// Persist which diarization model produced the meeting transcript.
    pub fn update_diarization_metadata(
        conn: &Connection,
        id: &str,
        model: &str,
        version: &str,
    ) -> DbResult<()> {
        if model.trim().is_empty() || version.trim().is_empty() {
            return Err(DbError::invalid(
                "diarization model and version must not be empty",
            ));
        }
        let changed = conn.execute(
            "UPDATE meetings
             SET diarization_model = ?1, diarization_version = ?2
             WHERE id = ?3",
            rusqlite::params![model, version, id],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("meeting", id));
        }
        Ok(())
    }

    pub fn update_audio_delete_after(
        conn: &Connection,
        id: &str,
        audio_delete_after: Option<&str>,
    ) -> DbResult<()> {
        let changed = conn.execute(
            "UPDATE meetings SET audio_delete_after = ?1 WHERE id = ?2",
            rusqlite::params![audio_delete_after, id],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("meeting", id));
        }
        Ok(())
    }

    /// Clear every audio deadline, for example when switching to `keep` or
    /// `after_processing`.
    pub fn clear_all_audio_delete_after(conn: &Connection) -> DbResult<usize> {
        Ok(conn.execute(
            "UPDATE meetings SET audio_delete_after = NULL
             WHERE audio_delete_after IS NOT NULL",
            [],
        )?)
    }

    /// Clear the audio reference after retention removed the file. The
    /// `audio_delete_after` value stays as an audit trail.
    pub fn clear_audio_path(conn: &Connection, id: &str) -> DbResult<()> {
        let changed = conn.execute("UPDATE meetings SET audio_path = NULL WHERE id = ?1", [id])?;
        if changed == 0 {
            return Err(DbError::not_found("meeting", id));
        }
        Ok(())
    }

    /// Meetings whose audio deadline has passed and whose pipeline no longer
    /// needs the file. `imported`/`processing` and meetings with an active job
    /// (pending, running, or waiting for retry) are excluded.
    pub fn list_audio_cleanup_candidates(
        conn: &Connection,
        now: &str,
    ) -> DbResult<Vec<AudioCleanupCandidate>> {
        let mut statement = conn.prepare(
            "SELECT m.id, m.audio_delete_after
             FROM meetings m
             WHERE m.audio_path IS NOT NULL
               AND m.audio_delete_after IS NOT NULL
               AND m.audio_delete_after <= ?1
               AND m.status IN ('ready', 'failed')
               AND NOT EXISTS (
                   SELECT 1 FROM jobs j
                   WHERE j.meeting_id = m.id
                     AND (
                         j.status IN ('pending', 'running')
                         OR (j.status = 'failed' AND j.next_retry_at IS NOT NULL)
                     )
               )
             ORDER BY m.id",
        )?;
        let rows = statement.query_map([now], |row| {
            Ok(AudioCleanupCandidate {
                id: row.get(0)?,
                audio_delete_after: row.get(1)?,
            })
        })?;
        let mut candidates = Vec::new();
        for row in rows {
            candidates.push(row?);
        }
        Ok(candidates)
    }

    /// Meetings with retained audio that are not busy. Retention settings use
    /// this to preview and recalculate deadlines.
    pub fn list_retention_targets(conn: &Connection) -> DbResult<Vec<RetentionTarget>> {
        let mut statement = conn.prepare(
            "SELECT m.id, m.audio_delete_after
             FROM meetings m
             WHERE m.audio_path IS NOT NULL
               AND m.status IN ('imported', 'ready', 'failed')
               AND NOT EXISTS (
                   SELECT 1 FROM jobs j
                   WHERE j.meeting_id = m.id
                     AND (
                         j.status IN ('pending', 'running')
                         OR (j.status = 'failed' AND j.next_retry_at IS NOT NULL)
                     )
               )
             ORDER BY m.id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(RetentionTarget {
                id: row.get(0)?,
                audio_delete_after: row.get(1)?,
            })
        })?;
        let mut targets = Vec::new();
        for row in rows {
            targets.push(row?);
        }
        Ok(targets)
    }

    /// Meetings with retained audio that cannot be touched because a job is
    /// active.
    pub fn count_audio_with_active_job(conn: &Connection) -> DbResult<i64> {
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM meetings m
             WHERE m.audio_path IS NOT NULL
               AND EXISTS (
                   SELECT 1 FROM jobs j
                   WHERE j.meeting_id = m.id
                     AND (
                         j.status IN ('pending', 'running')
                         OR (j.status = 'failed' AND j.next_retry_at IS NOT NULL)
                     )
               )",
            [],
            |row| row.get(0),
        )?)
    }

    /// Meeting IDs and their audio references, used by the orphan scan.
    pub fn list_audio_references(conn: &Connection) -> DbResult<Vec<(String, Option<String>)>> {
        let mut statement = conn.prepare("SELECT id, audio_path FROM meetings ORDER BY id")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut references = Vec::new();
        for row in rows {
            references.push(row?);
        }
        Ok(references)
    }

    /// Remove a meeting row. `segments`, `jobs` and `meeting_speakers` are
    /// removed by foreign-key cascades; voice profiles survive with a `NULL`
    /// `source_meeting_id`.
    pub fn delete(conn: &Connection, id: &str) -> DbResult<()> {
        let changed = conn.execute("DELETE FROM meetings WHERE id = ?1", [id])?;
        if changed == 0 {
            return Err(DbError::not_found("meeting", id));
        }
        Ok(())
    }

    /// Persist which ASR provider and model produced the transcript. A `None`
    /// language keeps the existing value.
    pub fn update_asr_metadata(
        conn: &Connection,
        id: &str,
        provider: &str,
        model: &str,
        language: Option<&str>,
    ) -> DbResult<()> {
        if provider.trim().is_empty() || model.trim().is_empty() {
            return Err(DbError::invalid("ASR provider and model must not be empty"));
        }
        let changed = conn.execute(
            "UPDATE meetings
             SET asr_provider = ?1, asr_model = ?2, language = COALESCE(?3, language)
             WHERE id = ?4",
            rusqlite::params![provider, model, language, id],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("meeting", id));
        }
        Ok(())
    }
}

fn get(conn: &Connection, id: &str) -> DbResult<Option<Meeting>> {
    Ok(conn
        .query_row(
            "SELECT id, title, started_at, duration_ms, status, language, asr_provider,
                    asr_model, audio_path, audio_delete_after, diarization_model,
                    diarization_version
             FROM meetings WHERE id = ?1",
            [id],
            meeting_from_row,
        )
        .optional()?)
}

fn meeting_from_row(row: &Row<'_>) -> rusqlite::Result<Meeting> {
    Ok(Meeting {
        id: row.get(0)?,
        title: row.get(1)?,
        started_at: row.get(2)?,
        duration_ms: row.get(3)?,
        status: row_enum(row, 4)?,
        language: row.get(5)?,
        asr_provider: row.get(6)?,
        asr_model: row.get(7)?,
        audio_path: row.get(8)?,
        audio_delete_after: row.get(9)?,
        diarization_model: row.get(10)?,
        diarization_version: row.get(11)?,
    })
}
