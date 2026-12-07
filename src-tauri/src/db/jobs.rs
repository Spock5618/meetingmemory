use rusqlite::{Connection, OptionalExtension, Row};

use super::codec::row_enum;
use super::error::{DbError, DbResult};
use super::models::{Job, JobStatus};

/// Input for creating a background job.
#[derive(Debug, Clone, PartialEq)]
pub struct NewJob {
    pub meeting_id: Option<String>,
    pub job_type: String,
    pub status: JobStatus,
    pub progress: f64,
    pub error: Option<String>,
    pub attempts: i64,
    pub next_retry_at: Option<String>,
    pub created_at: String,
}

/// Full replacement of the mutable job fields.
#[derive(Debug, Clone, PartialEq)]
pub struct JobUpdate {
    pub status: JobStatus,
    pub progress: f64,
    pub error: Option<String>,
    pub attempts: i64,
    pub next_retry_at: Option<String>,
    pub updated_at: String,
}

/// Reader and writer for the `jobs` table. The worker loop is TASK-013.
pub struct JobsRepo;

impl JobsRepo {
    pub fn create(conn: &Connection, new: &NewJob) -> DbResult<Job> {
        validate_new_job(new)?;
        conn.execute(
            "INSERT INTO jobs
                (meeting_id, type, status, progress, error, attempts, next_retry_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                new.meeting_id,
                new.job_type,
                new.status.as_str(),
                new.progress,
                new.error,
                new.attempts,
                new.next_retry_at,
                new.created_at,
            ],
        )?;
        get(conn, conn.last_insert_rowid())?.ok_or_else(|| DbError::not_found("job", "new"))
    }

    pub fn get(conn: &Connection, id: i64) -> DbResult<Option<Job>> {
        get(conn, id)
    }

    pub fn list_by_meeting(conn: &Connection, meeting_id: &str) -> DbResult<Vec<Job>> {
        let mut statement = conn.prepare(
            "SELECT id, meeting_id, type, status, progress, error, attempts, next_retry_at,
                    created_at, updated_at
             FROM jobs WHERE meeting_id = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([meeting_id], job_from_row)?;
        let mut jobs = Vec::new();
        for row in rows {
            jobs.push(row?);
        }
        Ok(jobs)
    }

    pub fn list_by_status(conn: &Connection, status: JobStatus) -> DbResult<Vec<Job>> {
        let mut statement = conn.prepare(
            "SELECT id, meeting_id, type, status, progress, error, attempts, next_retry_at,
                    created_at, updated_at
             FROM jobs WHERE status = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([status.as_str()], job_from_row)?;
        let mut jobs = Vec::new();
        for row in rows {
            jobs.push(row?);
        }
        Ok(jobs)
    }

    /// Every active job: pending, running, or waiting for a retry.
    pub fn list_active(conn: &Connection) -> DbResult<Vec<Job>> {
        let mut statement = conn.prepare(
            "SELECT id, meeting_id, type, status, progress, error, attempts, next_retry_at,
                    created_at, updated_at
             FROM jobs
             WHERE status IN ('pending', 'running')
                OR (status = 'failed' AND next_retry_at IS NOT NULL)
             ORDER BY id",
        )?;
        let rows = statement.query_map([], job_from_row)?;
        let mut jobs = Vec::new();
        for row in rows {
            jobs.push(row?);
        }
        Ok(jobs)
    }

    /// Number of active jobs. Model migration and retention apply are blocked
    /// while this is non-zero.
    pub fn count_active(conn: &Connection) -> DbResult<i64> {
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM jobs
             WHERE status IN ('pending', 'running')
                OR (status = 'failed' AND next_retry_at IS NOT NULL)",
            [],
            |row| row.get(0),
        )?)
    }

    /// The active job of a meeting: pending, running, or waiting for a retry.
    pub fn active_for_meeting(conn: &Connection, meeting_id: &str) -> DbResult<Option<Job>> {
        Ok(conn
            .query_row(
                "SELECT id, meeting_id, type, status, progress, error, attempts, next_retry_at,
                        created_at, updated_at
                 FROM jobs
                 WHERE meeting_id = ?1
                   AND (
                       status IN ('pending', 'running')
                       OR (status = 'failed' AND next_retry_at IS NOT NULL)
                   )
                 ORDER BY id
                 LIMIT 1",
                [meeting_id],
                job_from_row,
            )
            .optional()?)
    }

    /// The most recently created job of a meeting, regardless of status.
    pub fn latest_for_meeting(conn: &Connection, meeting_id: &str) -> DbResult<Option<Job>> {
        Ok(conn
            .query_row(
                "SELECT id, meeting_id, type, status, progress, error, attempts, next_retry_at,
                        created_at, updated_at
                 FROM jobs WHERE meeting_id = ?1
                 ORDER BY id DESC
                 LIMIT 1",
                [meeting_id],
                job_from_row,
            )
            .optional()?)
    }

    /// Atomically take the next pending or retry-ready job and mark it running.
    ///
    /// The caller owns the surrounding connection mutex. The single UPDATE
    /// keeps two workers from claiming the same row even if a pool replaces
    /// the current mutex later.
    pub fn claim_ready(conn: &Connection, now: &str) -> DbResult<Option<Job>> {
        Ok(conn
            .query_row(
                "UPDATE jobs
                 SET status = ?1, progress = 0.0, error = NULL,
                     attempts = attempts + 1, next_retry_at = NULL, updated_at = ?2
                 WHERE id = (
                     SELECT id FROM jobs
                     WHERE status = ?3
                        OR (status = ?4 AND next_retry_at IS NOT NULL AND next_retry_at <= ?2)
                     ORDER BY id
                     LIMIT 1
                 )
                 RETURNING id, meeting_id, type, status, progress, error, attempts,
                           next_retry_at, created_at, updated_at",
                rusqlite::params![
                    JobStatus::Running.as_str(),
                    now,
                    JobStatus::Pending.as_str(),
                    JobStatus::Failed.as_str(),
                ],
                job_from_row,
            )
            .optional()?)
    }

    /// Pending jobs plus failed jobs whose retry deadline has passed.
    pub fn list_ready(conn: &Connection, now: &str, limit: i64) -> DbResult<Vec<Job>> {
        let mut statement = conn.prepare(
            "SELECT id, meeting_id, type, status, progress, error, attempts, next_retry_at,
                    created_at, updated_at
             FROM jobs
             WHERE status = 'pending'
                OR (status = 'failed' AND next_retry_at IS NOT NULL AND next_retry_at <= ?1)
             ORDER BY id
             LIMIT ?2",
        )?;
        let rows = statement.query_map(rusqlite::params![now, limit], job_from_row)?;
        let mut jobs = Vec::new();
        for row in rows {
            jobs.push(row?);
        }
        Ok(jobs)
    }

    /// Remove every job of a meeting, including done, cancelled and failed
    /// rows. Used by reprocessing and meeting deletion.
    pub fn delete_by_meeting(conn: &Connection, meeting_id: &str) -> DbResult<usize> {
        Ok(conn.execute("DELETE FROM jobs WHERE meeting_id = ?1", [meeting_id])?)
    }

    pub fn update(conn: &Connection, id: i64, update: &JobUpdate) -> DbResult<Job> {
        validate_job_update(update)?;
        let changed = conn.execute(
            "UPDATE jobs
             SET status = ?1, progress = ?2, error = ?3, attempts = ?4,
                 next_retry_at = ?5, updated_at = ?6
             WHERE id = ?7",
            rusqlite::params![
                update.status.as_str(),
                update.progress,
                update.error,
                update.attempts,
                update.next_retry_at,
                update.updated_at,
                id,
            ],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("job", id.to_string()));
        }
        get(conn, id)?.ok_or_else(|| DbError::not_found("job", id.to_string()))
    }
}

fn validate_new_job(job: &NewJob) -> DbResult<()> {
    if job.job_type.trim().is_empty() || job.job_type.len() > 64 {
        return Err(DbError::invalid("job type must be 1-64 characters long"));
    }
    if !(0.0..=1.0).contains(&job.progress) {
        return Err(DbError::invalid("job progress must be between 0.0 and 1.0"));
    }
    if job.attempts < 0 {
        return Err(DbError::invalid("job attempts must be non-negative"));
    }
    if let Some(next_retry_at) = &job.next_retry_at
        && next_retry_at.trim().is_empty()
    {
        return Err(DbError::invalid("next_retry_at must not be empty"));
    }
    if job.created_at.trim().is_empty() {
        return Err(DbError::invalid("job created_at is required"));
    }
    Ok(())
}

fn validate_job_update(update: &JobUpdate) -> DbResult<()> {
    if !(0.0..=1.0).contains(&update.progress) {
        return Err(DbError::invalid("job progress must be between 0.0 and 1.0"));
    }
    if update.attempts < 0 {
        return Err(DbError::invalid("job attempts must be non-negative"));
    }
    if update.updated_at.trim().is_empty() {
        return Err(DbError::invalid("job updated_at is required"));
    }
    Ok(())
}

fn get(conn: &Connection, id: i64) -> DbResult<Option<Job>> {
    Ok(conn
        .query_row(
            "SELECT id, meeting_id, type, status, progress, error, attempts, next_retry_at,
                    created_at, updated_at
             FROM jobs WHERE id = ?1",
            [id],
            job_from_row,
        )
        .optional()?)
}

fn job_from_row(row: &Row<'_>) -> rusqlite::Result<Job> {
    Ok(Job {
        id: row.get(0)?,
        meeting_id: row.get(1)?,
        job_type: row.get(2)?,
        status: row_enum(row, 3)?,
        progress: row.get(4)?,
        error: row.get(5)?,
        attempts: row.get(6)?,
        next_retry_at: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_input_is_validated() {
        let valid = NewJob {
            meeting_id: None,
            job_type: "transcribe".to_string(),
            status: JobStatus::Pending,
            progress: 0.0,
            error: None,
            attempts: 0,
            next_retry_at: None,
            created_at: "2026-12-04T00:00:00Z".to_string(),
        };
        assert!(validate_new_job(&valid).is_ok());

        let mut bad = valid;
        bad.progress = 1.5;
        assert!(validate_new_job(&bad).is_err());
    }
}
