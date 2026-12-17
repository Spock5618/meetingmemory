-- Watched incoming recordings folder (UX-015).
--
-- Fingerprint is a SHA-256 of file content (whole file up to 2 MiB, otherwise
-- size + first 1 MiB + last 1 MiB), so renaming a file does not re-offer it.
-- Status is never reset by re-scan; deleting a meeting keeps the row and
-- clears meeting_id.

CREATE TABLE watched_files (
    fingerprint   TEXT PRIMARY KEY,
    file_name     TEXT NOT NULL,
    path          TEXT NOT NULL,
    size_bytes    INTEGER NOT NULL,
    modified_at   TEXT NOT NULL,
    status        TEXT NOT NULL CHECK (status IN ('new', 'imported', 'ignored')),
    meeting_id    TEXT REFERENCES meetings(id) ON DELETE SET NULL,
    first_seen_at TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE INDEX watched_files_status_idx ON watched_files (status);
