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
                    asr_model, audio_path, audio_delete_after
             FROM meetings ORDER BY started_at DESC, id ASC",
        )?;
        let rows = statement.query_map([], meeting_from_row)?;
        let mut meetings = Vec::new();
        for row in rows {
            meetings.push(row?);
        }
        Ok(meetings)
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
                    asr_model, audio_path, audio_delete_after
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
    })
}
