use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Row};

use super::codec::{encode_embedding, row_embedding, row_enum};
use super::error::{DbError, DbResult};
use super::ids::{self, IdEntity};
use super::models::{ProfileStatus, VoiceProfile};

/// Profile counters shown in the people directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileCounts {
    pub active: i64,
    pub total: i64,
}

/// Input for creating a voice profile.
#[derive(Debug, Clone, PartialEq)]
pub struct NewVoiceProfile {
    pub person_id: String,
    pub embedding: Vec<f32>,
    pub model: String,
    pub model_version: String,
    pub source_meeting_id: Option<String>,
    pub speech_ms: i64,
    pub samples: i64,
    pub quality: f64,
    pub status: ProfileStatus,
    pub created_at: String,
    pub rejected_at: Option<String>,
}

/// Reader and writer for the `voice_profiles` table.
pub struct VoiceProfilesRepo;

impl VoiceProfilesRepo {
    pub fn create(conn: &mut Connection, new: &NewVoiceProfile) -> DbResult<VoiceProfile> {
        let tx = conn.transaction()?;
        let profile = Self::create_in(&tx, new)?;
        tx.commit()?;
        Ok(profile)
    }

    /// Insert a profile without opening a transaction.
    pub fn create_in(conn: &Connection, new: &NewVoiceProfile) -> DbResult<VoiceProfile> {
        let dim = validate_profile(new)?;
        let id = ids::allocate(conn, IdEntity::VoiceProfile)?;
        conn.execute(
            "INSERT INTO voice_profiles
                (id, person_id, embedding, dim, model, model_version, source_meeting_id,
                 speech_ms, samples, quality, status, created_at, rejected_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            rusqlite::params![
                id,
                new.person_id,
                encode_embedding(&new.embedding)?,
                dim,
                new.model,
                new.model_version,
                new.source_meeting_id,
                new.speech_ms,
                new.samples,
                new.quality,
                new.status.as_str(),
                new.created_at,
                new.rejected_at,
            ],
        )?;
        get(conn, &id)?.ok_or_else(|| DbError::not_found("voice profile", &id))
    }

    pub fn get(conn: &Connection, id: &str) -> DbResult<Option<VoiceProfile>> {
        get(conn, id)
    }

    pub fn list_by_person(conn: &Connection, person_id: &str) -> DbResult<Vec<VoiceProfile>> {
        let mut statement = conn.prepare(
            "SELECT id, person_id, embedding, dim, model, model_version, source_meeting_id,
                    speech_ms, samples, quality, status, created_at, rejected_at
             FROM voice_profiles WHERE person_id = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([person_id], profile_from_row)?;
        let mut profiles = Vec::new();
        for row in rows {
            profiles.push(row?);
        }
        Ok(profiles)
    }

    /// Every profile, including `stale` and `rejected` ones, ordered by ID.
    /// Matching needs the full registry to detect stale profiles and to keep
    /// the decision deterministic.
    pub fn list_all(conn: &Connection) -> DbResult<Vec<VoiceProfile>> {
        let mut statement = conn.prepare(
            "SELECT id, person_id, embedding, dim, model, model_version, source_meeting_id,
                    speech_ms, samples, quality, status, created_at, rejected_at
             FROM voice_profiles ORDER BY id",
        )?;
        let rows = statement.query_map([], profile_from_row)?;
        let mut profiles = Vec::new();
        for row in rows {
            profiles.push(row?);
        }
        Ok(profiles)
    }

    /// Active profiles comparable with a cluster of the same model triple.
    pub fn list_active_by_model(
        conn: &Connection,
        model: &str,
        model_version: &str,
        dim: i64,
    ) -> DbResult<Vec<VoiceProfile>> {
        let mut statement = conn.prepare(
            "SELECT id, person_id, embedding, dim, model, model_version, source_meeting_id,
                    speech_ms, samples, quality, status, created_at, rejected_at
             FROM voice_profiles
             WHERE status = 'active' AND model = ?1 AND model_version = ?2 AND dim = ?3
             ORDER BY id",
        )?;
        let rows = statement.query_map(
            rusqlite::params![model, model_version, dim],
            profile_from_row,
        )?;
        let mut profiles = Vec::new();
        for row in rows {
            profiles.push(row?);
        }
        Ok(profiles)
    }

    /// Replace a profile embedding after a model migration.
    ///
    /// The person, source meeting and creation time stay untouched. A migrated
    /// profile becomes active again and clears `rejected_at`.
    #[allow(clippy::too_many_arguments)]
    pub fn reembed(
        conn: &Connection,
        id: &str,
        embedding: &[f32],
        model: &str,
        model_version: &str,
        speech_ms: i64,
        samples: i64,
        quality: f64,
    ) -> DbResult<()> {
        let dim = i64::try_from(embedding.len())
            .map_err(|_| DbError::invalid("embedding length does not fit in i64"))?;
        if !(1..=4096).contains(&dim) {
            return Err(DbError::invalid(
                "embedding dimension must be between 1 and 4096",
            ));
        }
        if embedding.iter().any(|value| !value.is_finite()) {
            return Err(DbError::invalid(
                "embedding contains NaN or infinite values",
            ));
        }
        if model.trim().is_empty() || model_version.trim().is_empty() {
            return Err(DbError::invalid("model and model_version are required"));
        }
        if speech_ms < 0 || samples < 0 {
            return Err(DbError::invalid(
                "speech_ms and samples must be non-negative",
            ));
        }
        if !(0.0..=1.0).contains(&quality) {
            return Err(DbError::invalid("quality must be between 0.0 and 1.0"));
        }
        let changed = conn.execute(
            "UPDATE voice_profiles
             SET embedding = ?1, dim = ?2, model = ?3, model_version = ?4,
                 speech_ms = ?5, samples = ?6, quality = ?7,
                 status = 'active', rejected_at = NULL
             WHERE id = ?8",
            rusqlite::params![
                encode_embedding(embedding)?,
                dim,
                model,
                model_version,
                speech_ms,
                samples,
                quality,
                id,
            ],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("voice profile", id));
        }
        Ok(())
    }

    /// Change a profile status. Rejected profiles must carry `rejected_at`.
    pub fn set_status(
        conn: &Connection,
        id: &str,
        status: ProfileStatus,
        rejected_at: Option<&str>,
    ) -> DbResult<()> {
        validate_status(status, rejected_at)?;
        let changed = conn.execute(
            "UPDATE voice_profiles SET status = ?1, rejected_at = ?2 WHERE id = ?3",
            rusqlite::params![status.as_str(), rejected_at, id],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("voice profile", id));
        }
        Ok(())
    }

    /// Move every profile of `from` to `to`. Status and `rejected_at` are kept.
    pub fn reassign_person(conn: &Connection, from: &str, to: &str) -> DbResult<usize> {
        Ok(conn.execute(
            "UPDATE voice_profiles SET person_id = ?2 WHERE person_id = ?1",
            rusqlite::params![from, to],
        )?)
    }

    /// Distinct people whose profiles were created from one meeting.
    pub fn distinct_person_ids_by_source(
        conn: &Connection,
        meeting_id: &str,
    ) -> DbResult<Vec<String>> {
        let mut statement = conn.prepare(
            "SELECT DISTINCT person_id FROM voice_profiles
             WHERE source_meeting_id = ?1 ORDER BY person_id",
        )?;
        let rows = statement.query_map([meeting_id], |row| row.get(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
    }

    /// Whether a person has a profile sourced from a different meeting.
    pub fn has_source_outside_meeting(
        conn: &Connection,
        person_id: &str,
        meeting_id: &str,
    ) -> DbResult<bool> {
        Ok(conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM voice_profiles
                WHERE person_id = ?1
                  AND source_meeting_id IS NOT NULL
                  AND source_meeting_id <> ?2
             )",
            rusqlite::params![person_id, meeting_id],
            |row| row.get(0),
        )?)
    }

    /// Physically delete the given profiles (privacy deletion).
    pub fn delete_many(conn: &Connection, ids: &[String]) -> DbResult<usize> {
        let mut deleted = 0;
        for id in ids {
            deleted += conn.execute("DELETE FROM voice_profiles WHERE id = ?1", [id])?;
        }
        Ok(deleted)
    }

    /// Physically delete every profile of a person (privacy deletion).
    pub fn delete_by_person(conn: &Connection, person_id: &str) -> DbResult<usize> {
        Ok(conn.execute(
            "DELETE FROM voice_profiles WHERE person_id = ?1",
            [person_id],
        )?)
    }

    /// Active and total profile counts keyed by person.
    pub fn counts_by_person(conn: &Connection) -> DbResult<BTreeMap<String, ProfileCounts>> {
        let mut statement = conn.prepare(
            "SELECT person_id,
                    SUM(CASE WHEN status = 'active' THEN 1 ELSE 0 END),
                    COUNT(*)
             FROM voice_profiles
             GROUP BY person_id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                ProfileCounts {
                    active: row.get(1)?,
                    total: row.get(2)?,
                },
            ))
        })?;
        let mut counts = BTreeMap::new();
        for row in rows {
            let (person_id, counters) = row?;
            counts.insert(person_id, counters);
        }
        Ok(counts)
    }
}

fn validate_profile(new: &NewVoiceProfile) -> DbResult<i64> {
    let dim = i64::try_from(new.embedding.len())
        .map_err(|_| DbError::invalid("embedding length does not fit in i64"))?;
    if !(1..=4096).contains(&dim) {
        return Err(DbError::invalid(
            "embedding dimension must be between 1 and 4096",
        ));
    }
    if new.model.trim().is_empty() || new.model_version.trim().is_empty() {
        return Err(DbError::invalid("model and model_version are required"));
    }
    if new.speech_ms < 0 || new.samples < 0 {
        return Err(DbError::invalid(
            "speech_ms and samples must be non-negative",
        ));
    }
    if !(0.0..=1.0).contains(&new.quality) {
        return Err(DbError::invalid("quality must be between 0.0 and 1.0"));
    }
    validate_status(new.status, new.rejected_at.as_deref())?;
    Ok(dim)
}

fn validate_status(status: ProfileStatus, rejected_at: Option<&str>) -> DbResult<()> {
    match (status, rejected_at) {
        (ProfileStatus::Rejected, Some(value)) if !value.trim().is_empty() => Ok(()),
        (ProfileStatus::Rejected, _) => {
            Err(DbError::invalid("rejected profile requires rejected_at"))
        }
        (_, None) => Ok(()),
        (_, Some(_)) => Err(DbError::invalid(
            "only rejected profiles may have rejected_at",
        )),
    }
}

fn get(conn: &Connection, id: &str) -> DbResult<Option<VoiceProfile>> {
    Ok(conn
        .query_row(
            "SELECT id, person_id, embedding, dim, model, model_version, source_meeting_id,
                    speech_ms, samples, quality, status, created_at, rejected_at
             FROM voice_profiles WHERE id = ?1",
            [id],
            profile_from_row,
        )
        .optional()?)
}

fn profile_from_row(row: &Row<'_>) -> rusqlite::Result<VoiceProfile> {
    let dim: i64 = row.get(3)?;
    Ok(VoiceProfile {
        id: row.get(0)?,
        person_id: row.get(1)?,
        embedding: row_embedding(row, 2, dim)?,
        dim,
        model: row.get(4)?,
        model_version: row.get(5)?,
        source_meeting_id: row.get(6)?,
        speech_ms: row.get(7)?,
        samples: row.get(8)?,
        quality: row.get(9)?,
        status: row_enum(row, 10)?,
        created_at: row.get(11)?,
        rejected_at: row.get(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_status_is_validated() {
        assert!(validate_status(ProfileStatus::Active, None).is_ok());
        assert!(validate_status(ProfileStatus::Stale, None).is_ok());
        assert!(validate_status(ProfileStatus::Rejected, Some("2026-12-04T00:00:00Z")).is_ok());
        assert!(validate_status(ProfileStatus::Rejected, None).is_err());
        assert!(validate_status(ProfileStatus::Active, Some("2026-12-04T00:00:00Z")).is_err());
    }
}
