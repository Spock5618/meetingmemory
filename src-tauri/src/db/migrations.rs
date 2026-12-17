use rusqlite::Connection;
use rusqlite_migration::{M, Migrations};

use super::error::DbResult;

const INIT_SQL: &str = include_str!("../../migrations/0001_init.sql");
const SAMPLES_SQL: &str = include_str!("../../migrations/0002_speaker_samples.sql");
const PROVENANCE_SQL: &str = include_str!("../../migrations/0003_meeting_provenance.sql");
const NAME_HIDDEN_SQL: &str = include_str!("../../migrations/0004_meeting_person_name_hidden.sql");
const ATTRIBUTION_SQL: &str = include_str!("../../migrations/0005_speaker_attribution.sql");
const PROFILE_10S_SQL: &str = include_str!("../../migrations/0006_profile_speech_10s.sql");
const WATCHED_FILES_SQL: &str = include_str!("../../migrations/0007_watched_files.sql");

/// All schema migrations, embedded in the binary. Never edit an applied
/// migration; append a new one instead.
fn migrations() -> Migrations<'static> {
    Migrations::new(vec![
        M::up(INIT_SQL),
        M::up(SAMPLES_SQL),
        M::up(PROVENANCE_SQL),
        M::up(NAME_HIDDEN_SQL),
        M::up(ATTRIBUTION_SQL),
        M::up(PROFILE_10S_SQL),
        M::up(WATCHED_FILES_SQL),
    ])
}

/// Apply pending migrations. Running this repeatedly is a no-op.
pub fn apply(conn: &mut Connection) -> DbResult<()> {
    migrations().to_latest(conn)?;
    Ok(())
}

/// Current schema version stored in `PRAGMA user_version`.
pub fn schema_version(conn: &Connection) -> DbResult<u32> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_is_idempotent() {
        let mut conn = Connection::open_in_memory().expect("open");
        apply(&mut conn).expect("first apply");
        assert_eq!(schema_version(&conn).expect("version"), 7);
        apply(&mut conn).expect("second apply");
        assert_eq!(schema_version(&conn).expect("version"), 7);
    }

    #[test]
    fn upgrade_from_v1_adds_samples_with_zero_default() {
        let mut conn = Connection::open_in_memory().expect("open");
        Migrations::new(vec![M::up(INIT_SQL)])
            .to_latest(&mut conn)
            .expect("v1");
        assert_eq!(schema_version(&conn).expect("version"), 1);

        conn.execute(
            "INSERT INTO meetings (id, started_at, duration_ms, status)
             VALUES ('meeting_01', '2026-12-04T00:00:00Z', 1000, 'imported')",
            [],
        )
        .expect("meeting");
        conn.execute(
            "INSERT INTO meeting_speakers
                (id, meeting_id, local_label, turns_json, speech_ms, embedding, dim, model,
                 model_version, quality, status, created_at)
             VALUES ('ms_0001', 'meeting_01', 'SPK_00', '[{\"start_ms\":0,\"end_ms\":1000}]',
                     1000, x'0000803f00000000', 2, 'synthetic', '1', 0.9, 'unknown',
                     '2026-12-04T00:00:00Z')",
            [],
        )
        .expect("v1 cluster");

        apply(&mut conn).expect("upgrade");
        assert_eq!(schema_version(&conn).expect("version"), 7);
        let samples: i64 = conn
            .query_row(
                "SELECT samples FROM meeting_speakers WHERE id = 'ms_0001'",
                [],
                |row| row.get(0),
            )
            .expect("samples");
        assert_eq!(samples, 0);
    }

    #[test]
    fn upgrade_from_v2_adds_null_diarization_provenance() {
        let mut conn = Connection::open_in_memory().expect("open");
        Migrations::new(vec![M::up(INIT_SQL), M::up(SAMPLES_SQL)])
            .to_latest(&mut conn)
            .expect("v2");
        assert_eq!(schema_version(&conn).expect("version"), 2);

        conn.execute(
            "INSERT INTO meetings (id, started_at, duration_ms, status)
             VALUES ('meeting_01', '2026-12-04T00:00:00Z', 1000, 'ready')",
            [],
        )
        .expect("meeting");

        apply(&mut conn).expect("upgrade");
        assert_eq!(schema_version(&conn).expect("version"), 7);
        let (model, version): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT diarization_model, diarization_version
                 FROM meetings WHERE id = 'meeting_01'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("provenance");
        assert!(model.is_none());
        assert!(version.is_none());
    }

    #[test]
    fn upgrade_from_v5_lowers_the_shipped_profile_threshold() {
        let mut conn = Connection::open_in_memory().expect("open");
        Migrations::new(vec![
            M::up(INIT_SQL),
            M::up(SAMPLES_SQL),
            M::up(PROVENANCE_SQL),
            M::up(NAME_HIDDEN_SQL),
            M::up(ATTRIBUTION_SQL),
        ])
        .to_latest(&mut conn)
        .expect("v5");
        let updated = conn
            .execute(
                "UPDATE settings SET value_json = '30000' WHERE key = 'min_speech_profile_ms'",
                [],
            )
            .expect("setting");
        if updated == 0 {
            conn.execute(
                "INSERT INTO settings (key, value_json) VALUES ('min_speech_profile_ms', '30000')",
                [],
            )
            .expect("insert setting");
        }
        apply(&mut conn).expect("upgrade");
        assert_eq!(schema_version(&conn).expect("version"), 7);
        let value: String = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'min_speech_profile_ms'",
                [],
                |row| row.get(0),
            )
            .expect("value");
        assert_eq!(value, "10000");
    }

    #[test]
    fn upgrade_from_v4_adds_empty_speaker_attribution() {
        let mut conn = Connection::open_in_memory().expect("open");
        Migrations::new(vec![
            M::up(INIT_SQL),
            M::up(SAMPLES_SQL),
            M::up(PROVENANCE_SQL),
            M::up(NAME_HIDDEN_SQL),
        ])
        .to_latest(&mut conn)
        .expect("v4");
        assert_eq!(schema_version(&conn).expect("version"), 4);

        conn.execute(
            "INSERT INTO meetings (id, started_at, duration_ms, status)
             VALUES ('meeting_01', '2026-12-04T00:00:00Z', 1000, 'ready')",
            [],
        )
        .expect("meeting");
        conn.execute(
            "INSERT INTO meeting_speakers
                (id, meeting_id, local_label, turns_json, speech_ms, embedding, dim, model,
                 model_version, quality, status, created_at)
             VALUES ('ms_0001', 'meeting_01', 'SPK_00', '[{\"start_ms\":0,\"end_ms\":1000}]',
                     1000, x'0000803f00000000', 2, 'synthetic', '1', 0.9, 'unknown',
                     '2026-12-04T00:00:00Z')",
            [],
        )
        .expect("cluster");
        conn.execute(
            "INSERT INTO segments (meeting_id, start_ms, end_ms, local_label, text, words_json)
             VALUES ('meeting_01', 0, 1000, 'SPK_00', 'Synthetic', '[]')",
            [],
        )
        .expect("segment");

        apply(&mut conn).expect("upgrade");
        assert_eq!(schema_version(&conn).expect("version"), 7);
        let (exclusive, active): (String, String) = conn
            .query_row(
                "SELECT exclusive_turns_json, active_turns_json
                 FROM meeting_speakers WHERE id = 'ms_0001'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("attribution columns");
        assert_eq!(exclusive, "[]");
        assert_eq!(active, "[]");
        let speakers: String = conn
            .query_row("SELECT speakers_json FROM segments", [], |row| row.get(0))
            .expect("segment speakers");
        assert_eq!(speakers, "[]");
    }

    #[test]
    fn upgrade_from_v3_adds_empty_name_visibility_table() {
        let mut conn = Connection::open_in_memory().expect("open");
        Migrations::new(vec![
            M::up(INIT_SQL),
            M::up(SAMPLES_SQL),
            M::up(PROVENANCE_SQL),
        ])
        .to_latest(&mut conn)
        .expect("v3");
        assert_eq!(schema_version(&conn).expect("version"), 3);

        conn.execute(
            "INSERT INTO meetings (id, started_at, duration_ms, status)
             VALUES ('meeting_01', '2026-12-04T00:00:00Z', 1000, 'ready')",
            [],
        )
        .expect("meeting");
        conn.execute(
            "INSERT INTO people (id, display_name, aliases_json, created_at)
             VALUES ('spk_0001', 'Person A', '[]', '2026-12-04T00:00:00Z')",
            [],
        )
        .expect("person");
        conn.execute(
            "INSERT INTO meeting_speakers
                (id, meeting_id, local_label, turns_json, speech_ms, embedding, dim, model,
                 model_version, quality, status, created_at)
             VALUES ('ms_0001', 'meeting_01', 'SPK_00', '[{\"start_ms\":0,\"end_ms\":1000}]',
                     1000, x'0000803f00000000', 2, 'synthetic', '1', 0.9, 'unknown',
                     '2026-12-04T00:00:00Z')",
            [],
        )
        .expect("cluster");

        apply(&mut conn).expect("upgrade");
        assert_eq!(schema_version(&conn).expect("version"), 7);

        let hidden: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM meeting_person_name_hidden",
                [],
                |row| row.get(0),
            )
            .expect("visibility rows");
        assert_eq!(hidden, 0);
        let person: String = conn
            .query_row(
                "SELECT display_name FROM people WHERE id = 'spk_0001'",
                [],
                |row| row.get(0),
            )
            .expect("person");
        assert_eq!(person, "Person A");
    }
    #[test]
    fn upgrade_from_v6_creates_watched_files() {
        let mut conn = Connection::open_in_memory().expect("open");
        Migrations::new(vec![
            M::up(INIT_SQL),
            M::up(SAMPLES_SQL),
            M::up(PROVENANCE_SQL),
            M::up(NAME_HIDDEN_SQL),
            M::up(ATTRIBUTION_SQL),
            M::up(PROFILE_10S_SQL),
        ])
        .to_latest(&mut conn)
        .expect("v6");
        assert_eq!(schema_version(&conn).expect("version"), 6);

        conn.execute(
            "INSERT INTO meetings (id, started_at, duration_ms, status)
             VALUES ('meeting_01', '2026-12-04T00:00:00Z', 1000, 'ready')",
            [],
        )
        .expect("meeting");

        apply(&mut conn).expect("upgrade");
        assert_eq!(schema_version(&conn).expect("version"), 7);
        conn.execute(
            "INSERT INTO watched_files
                (fingerprint, file_name, path, size_bytes, modified_at, status,
                 meeting_id, first_seen_at, updated_at)
             VALUES ('fp_01', 'call.mp3', '/synthetic/call.mp3', 42,
                     '2026-12-04T00:00:00Z', 'imported', 'meeting_01',
                     '2026-12-04T00:00:01Z', '2026-12-04T00:00:02Z')",
            [],
        )
        .expect("watched file");
        assert!(
            conn.execute(
                "INSERT INTO watched_files
                    (fingerprint, file_name, path, size_bytes, modified_at, status,
                     first_seen_at, updated_at)
                 VALUES ('fp_02', 'bad.mp3', '/synthetic/bad.mp3', 1,
                         '2026-12-04T00:00:00Z', 'bogus',
                         '2026-12-04T00:00:01Z', '2026-12-04T00:00:02Z')",
                [],
            )
            .is_err()
        );
        conn.execute("DELETE FROM meetings WHERE id = 'meeting_01'", [])
            .expect("delete meeting");
        let meeting_id: Option<String> = conn
            .query_row(
                "SELECT meeting_id FROM watched_files WHERE fingerprint = 'fp_01'",
                [],
                |row| row.get(0),
            )
            .expect("watched row");
        assert!(meeting_id.is_none());
    }
}
