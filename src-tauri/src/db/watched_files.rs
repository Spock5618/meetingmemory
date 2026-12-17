use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, Row};

use super::codec::row_enum;
use super::error::{DbError, DbResult};

const SELECTED_COLUMNS: &str = "fingerprint, file_name, path, size_bytes, modified_at,
                                status, meeting_id, first_seen_at, updated_at";

/// Lifecycle status of a watched file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchedStatus {
    New,
    Imported,
    Ignored,
}

impl WatchedStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Imported => "imported",
            Self::Ignored => "ignored",
        }
    }
}

impl TryFrom<&str> for WatchedStatus {
    type Error = DbError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "new" => Ok(Self::New),
            "imported" => Ok(Self::Imported),
            "ignored" => Ok(Self::Ignored),
            other => Err(DbError::invalid(format!("unknown watched status: {other}"))),
        }
    }
}

/// One row of `watched_files`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedFile {
    pub fingerprint: String,
    pub file_name: String,
    pub path: String,
    pub size_bytes: i64,
    pub modified_at: String,
    pub status: WatchedStatus,
    pub meeting_id: Option<String>,
    pub first_seen_at: String,
    pub updated_at: String,
}

/// Observed state of a file, produced by the watch scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedFileInput {
    pub fingerprint: String,
    pub file_name: String,
    pub path: String,
    pub size_bytes: i64,
    pub modified_at: String,
}

/// Reader and writer for `watched_files`.
pub struct WatchedFilesRepo;

impl WatchedFilesRepo {
    /// Insert or refresh an observed file. Status, meeting_id and first_seen_at
    /// of an existing row are never reset.
    pub fn upsert(conn: &Connection, file: &WatchedFileInput, now: &str) -> DbResult<()> {
        conn.execute(
            "INSERT INTO watched_files
                (fingerprint, file_name, path, size_bytes, modified_at, status,
                 first_seen_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'new', ?6, ?6)
             ON CONFLICT(fingerprint) DO UPDATE SET
                file_name = excluded.file_name,
                path = excluded.path,
                size_bytes = excluded.size_bytes,
                modified_at = excluded.modified_at,
                updated_at = excluded.updated_at",
            rusqlite::params![
                file.fingerprint,
                file.file_name,
                file.path,
                file.size_bytes,
                file.modified_at,
                now,
            ],
        )?;
        Ok(())
    }

    /// Files still waiting for a user decision, newest first.
    pub fn list_new(conn: &Connection) -> DbResult<Vec<WatchedFile>> {
        let mut statement = conn.prepare(&format!(
            "SELECT {SELECTED_COLUMNS} FROM watched_files
             WHERE status = 'new'
             ORDER BY modified_at DESC, file_name ASC, fingerprint ASC"
        ))?;
        let rows = statement.query_map([], watched_file_from_row)?;
        let mut files = Vec::new();
        for row in rows {
            files.push(row?);
        }
        Ok(files)
    }

    pub fn find_by_fingerprint(
        conn: &Connection,
        fingerprint: &str,
    ) -> DbResult<Option<WatchedFile>> {
        Ok(conn
            .query_row(
                &format!("SELECT {SELECTED_COLUMNS} FROM watched_files WHERE fingerprint = ?1"),
                [fingerprint],
                watched_file_from_row,
            )
            .optional()?)
    }

    /// Mark a file imported and remember the meeting it produced.
    pub fn mark_imported(
        conn: &Connection,
        fingerprint: &str,
        meeting_id: &str,
        now: &str,
    ) -> DbResult<bool> {
        let changed = conn.execute(
            "UPDATE watched_files
             SET status = 'imported', meeting_id = ?2, updated_at = ?3
             WHERE fingerprint = ?1",
            rusqlite::params![fingerprint, meeting_id, now],
        )?;
        Ok(changed > 0)
    }

    /// Mark a file as skipped by the user.
    pub fn mark_ignored(conn: &Connection, fingerprint: &str, now: &str) -> DbResult<bool> {
        let changed = conn.execute(
            "UPDATE watched_files SET status = 'ignored', updated_at = ?2 WHERE fingerprint = ?1",
            rusqlite::params![fingerprint, now],
        )?;
        Ok(changed > 0)
    }

    pub fn count_new(conn: &Connection) -> DbResult<i64> {
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM watched_files WHERE status = 'new'",
            [],
            |row| row.get(0),
        )?)
    }

    /// Drop pending rows for files that are no longer present in the folder.
    /// Decided rows (`imported`/`ignored`) are kept forever so a known file is
    /// never offered again. Returns the number of removed rows.
    pub fn delete_new_except(conn: &Connection, keep: &BTreeSet<String>) -> DbResult<usize> {
        let pending: Vec<String> = {
            let mut statement =
                conn.prepare("SELECT fingerprint FROM watched_files WHERE status = 'new'")?;
            let rows = statement.query_map([], |row| row.get(0))?;
            let mut values = Vec::new();
            for row in rows {
                values.push(row?);
            }
            values
        };
        let mut removed = 0;
        for fingerprint in pending {
            if !keep.contains(&fingerprint) {
                removed += conn.execute(
                    "DELETE FROM watched_files WHERE fingerprint = ?1 AND status = 'new'",
                    [&fingerprint],
                )?;
            }
        }
        Ok(removed)
    }
}

fn watched_file_from_row(row: &Row<'_>) -> rusqlite::Result<WatchedFile> {
    Ok(WatchedFile {
        fingerprint: row.get(0)?,
        file_name: row.get(1)?,
        path: row.get(2)?,
        size_bytes: row.get(3)?,
        modified_at: row.get(4)?,
        status: row_enum(row, 5)?,
        meeting_id: row.get(6)?,
        first_seen_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::db::meetings::{MeetingsRepo, NewMeeting};
    use crate::db::models::MeetingStatus;

    fn input(fingerprint: &str, name: &str, size: i64, mtime: &str) -> WatchedFileInput {
        WatchedFileInput {
            fingerprint: fingerprint.to_string(),
            file_name: name.to_string(),
            path: format!("/synthetic/{name}"),
            size_bytes: size,
            modified_at: mtime.to_string(),
        }
    }

    fn db_with_meeting() -> Database {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            MeetingsRepo::create(
                conn,
                &NewMeeting {
                    id: "meeting_01".to_string(),
                    title: Some("Synthetic sync".to_string()),
                    started_at: "2026-12-04T00:00:00Z".to_string(),
                    duration_ms: 60_000,
                    status: MeetingStatus::Imported,
                    language: Some("en".to_string()),
                    asr_provider: None,
                    asr_model: None,
                    audio_path: None,
                    audio_delete_after: None,
                },
            )?;
            Ok(())
        })
        .expect("meeting");
        db
    }

    #[test]
    fn upsert_inserts_new_then_refreshes_metadata() {
        let db = Database::open_in_memory().expect("open");
        db.with_conn(|conn| {
            WatchedFilesRepo::upsert(
                conn,
                &input("aa", "call.mp3", 10, "2026-12-04T00:00:00Z"),
                "2026-12-04T00:00:01Z",
            )?;
            let stored = WatchedFilesRepo::find_by_fingerprint(conn, "aa")?.expect("row");
            assert_eq!(stored.status, WatchedStatus::New);
            assert_eq!(stored.first_seen_at, "2026-12-04T00:00:01Z");

            WatchedFilesRepo::upsert(
                conn,
                &input("aa", "renamed.mp3", 20, "2026-12-05T00:00:00Z"),
                "2026-12-05T00:00:02Z",
            )?;
            let stored = WatchedFilesRepo::find_by_fingerprint(conn, "aa")?.expect("row");
            assert_eq!(stored.file_name, "renamed.mp3");
            assert_eq!(stored.size_bytes, 20);
            assert_eq!(stored.modified_at, "2026-12-05T00:00:00Z");
            assert_eq!(stored.status, WatchedStatus::New);
            assert_eq!(stored.first_seen_at, "2026-12-04T00:00:01Z");
            assert_eq!(stored.updated_at, "2026-12-05T00:00:02Z");
            Ok(())
        })
        .expect("upsert");
    }

    #[test]
    fn upsert_keeps_ignored_and_imported_status() {
        let db = db_with_meeting();
        db.with_conn(|conn| {
            WatchedFilesRepo::upsert(
                conn,
                &input("bb", "f.bin", 1, "2026-12-04T00:00:00Z"),
                "2026-12-04T00:00:01Z",
            )?;
            WatchedFilesRepo::mark_ignored(conn, "bb", "2026-12-04T00:00:02Z")?;
            WatchedFilesRepo::upsert(
                conn,
                &input("bb", "g.bin", 2, "2026-12-05T00:00:00Z"),
                "2026-12-05T00:00:03Z",
            )?;
            let ignored = WatchedFilesRepo::find_by_fingerprint(conn, "bb")?.expect("ignored");
            assert_eq!(ignored.status, WatchedStatus::Ignored);
            assert_eq!(ignored.file_name, "g.bin");
            assert_eq!(ignored.first_seen_at, "2026-12-04T00:00:01Z");

            WatchedFilesRepo::upsert(
                conn,
                &input("cc", "h.bin", 1, "2026-12-04T00:00:00Z"),
                "2026-12-04T00:00:01Z",
            )?;
            WatchedFilesRepo::mark_imported(conn, "cc", "meeting_01", "2026-12-04T00:00:02Z")?;
            WatchedFilesRepo::upsert(
                conn,
                &input("cc", "i.bin", 2, "2026-12-05T00:00:00Z"),
                "2026-12-05T00:00:03Z",
            )?;
            let imported = WatchedFilesRepo::find_by_fingerprint(conn, "cc")?.expect("imported");
            assert_eq!(imported.status, WatchedStatus::Imported);
            assert_eq!(imported.meeting_id.as_deref(), Some("meeting_01"));
            assert_eq!(imported.first_seen_at, "2026-12-04T00:00:01Z");

            assert!(WatchedFilesRepo::list_new(conn)?.is_empty());
            assert_eq!(WatchedFilesRepo::count_new(conn)?, 0);
            Ok(())
        })
        .expect("statuses");
    }

    #[test]
    fn list_new_is_sorted_and_marking_works() {
        let db = db_with_meeting();
        db.with_conn(|conn| {
            WatchedFilesRepo::upsert(
                conn,
                &input("f1", "b.mp3", 1, "2026-12-04T00:00:00Z"),
                "2026-12-04T00:00:01Z",
            )?;
            WatchedFilesRepo::upsert(
                conn,
                &input("f2", "a.mp3", 1, "2026-12-04T00:00:00Z"),
                "2026-12-04T00:00:01Z",
            )?;
            WatchedFilesRepo::upsert(
                conn,
                &input("f3", "c.mp3", 1, "2026-12-03T00:00:00Z"),
                "2026-12-04T00:00:01Z",
            )?;
            let listed = WatchedFilesRepo::list_new(conn)?;
            assert_eq!(
                listed
                    .iter()
                    .map(|file| file.fingerprint.as_str())
                    .collect::<Vec<_>>(),
                vec!["f2", "f1", "f3"]
            );
            assert_eq!(WatchedFilesRepo::count_new(conn)?, 3);

            assert!(WatchedFilesRepo::mark_imported(
                conn,
                "f1",
                "meeting_01",
                "2026-12-04T01:00:00Z"
            )?);
            assert!(!WatchedFilesRepo::mark_ignored(
                conn,
                "nope",
                "2026-12-04T01:00:00Z"
            )?);
            assert!(WatchedFilesRepo::mark_ignored(
                conn,
                "f2",
                "2026-12-04T01:00:00Z"
            )?);
            assert_eq!(WatchedFilesRepo::count_new(conn)?, 1);
            let stored = WatchedFilesRepo::find_by_fingerprint(conn, "f1")?.expect("row");
            assert_eq!(stored.status, WatchedStatus::Imported);
            assert_eq!(stored.meeting_id.as_deref(), Some("meeting_01"));
            Ok(())
        })
        .expect("list");
    }

    #[test]
    fn delete_new_except_drops_only_missing_pending_rows() {
        let db = db_with_meeting();
        db.with_conn(|conn| {
            for (fp, name) in [("p1", "a.mp3"), ("p2", "b.mp3"), ("p3", "c.mp3")] {
                WatchedFilesRepo::upsert(
                    conn,
                    &input(fp, name, 1, "2026-12-04T00:00:00Z"),
                    "2026-12-04T00:00:01Z",
                )?;
            }
            WatchedFilesRepo::mark_imported(conn, "p1", "meeting_01", "2026-12-04T00:00:02Z")?;
            WatchedFilesRepo::mark_ignored(conn, "p2", "2026-12-04T00:00:02Z")?;

            let keep: BTreeSet<String> = ["p1", "p3"].into_iter().map(String::from).collect();
            assert_eq!(WatchedFilesRepo::delete_new_except(conn, &keep)?, 0);

            let keep: BTreeSet<String> = std::iter::once("p2".to_string()).collect();
            assert_eq!(WatchedFilesRepo::delete_new_except(conn, &keep)?, 1);

            assert!(WatchedFilesRepo::find_by_fingerprint(conn, "p3")?.is_none());
            assert_eq!(WatchedFilesRepo::count_new(conn)?, 0);
            let imported = WatchedFilesRepo::find_by_fingerprint(conn, "p1")?.expect("imported");
            assert_eq!(imported.status, WatchedStatus::Imported);
            let ignored = WatchedFilesRepo::find_by_fingerprint(conn, "p2")?.expect("ignored");
            assert_eq!(ignored.status, WatchedStatus::Ignored);
            Ok(())
        })
        .expect("prune");
    }
}
