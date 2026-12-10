use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Row};

use super::codec::{
    encode_embedding, encode_json, row_embedding, row_enum, row_json, row_optional_enum,
    validate_local_label,
};
use super::error::{DbError, DbResult};
use super::history::HistoryRepo;
use super::ids::{self, IdEntity};
use super::models::{
    Candidate, LinkSource, MeetingSpeaker, SpeakerLinkEvent, SpeakerLinkEventDraft, SpeakerStatus,
    TimeRange,
};

/// Input for creating a meeting-local speaker cluster.
#[derive(Debug, Clone, PartialEq)]
pub struct NewMeetingSpeaker {
    pub meeting_id: String,
    pub local_label: String,
    pub turns: Vec<TimeRange>,
    pub exclusive_turns: Vec<TimeRange>,
    pub active_turns: Vec<TimeRange>,
    pub speech_ms: i64,
    pub samples: i64,
    pub embedding: Vec<f32>,
    pub model: String,
    pub model_version: String,
    pub quality: f64,
    pub created_at: String,
}

/// The fields a matching or user decision may change on a cluster.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeakerLinkUpdate {
    pub profile_id: Option<String>,
    pub person_id: Option<String>,
    pub confidence: Option<f64>,
    pub runner_up: Option<f64>,
    pub margin: Option<f64>,
    pub candidates: Vec<Candidate>,
    pub status: SpeakerStatus,
    pub link_source: Option<LinkSource>,
    pub updated_at: String,
}

/// Reader and writer for `meeting_speakers`.
pub struct MeetingSpeakersRepo;

impl MeetingSpeakersRepo {
    pub fn create(conn: &mut Connection, new: &NewMeetingSpeaker) -> DbResult<MeetingSpeaker> {
        let tx = conn.transaction()?;
        let cluster = Self::create_in(&tx, new)?;
        tx.commit()?;
        Ok(cluster)
    }

    /// Insert a cluster without opening a transaction.
    pub fn create_in(conn: &Connection, new: &NewMeetingSpeaker) -> DbResult<MeetingSpeaker> {
        let dim = validate_cluster(new)?;
        let id = ids::allocate(conn, IdEntity::MeetingSpeaker)?;
        conn.execute(
            "INSERT INTO meeting_speakers
                (id, meeting_id, local_label, turns_json, exclusive_turns_json, active_turns_json,
                 speech_ms, samples, embedding, dim, model, model_version, quality,
                 candidates_json, status, superseded_by_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
                     '[]', 'unknown', '[]', ?14)",
            rusqlite::params![
                id,
                new.meeting_id,
                new.local_label,
                encode_json(&new.turns)?,
                encode_json(&new.exclusive_turns)?,
                encode_json(&new.active_turns)?,
                new.speech_ms,
                new.samples,
                encode_embedding(&new.embedding)?,
                dim,
                new.model,
                new.model_version,
                new.quality,
                new.created_at,
            ],
        )?;
        get(conn, &id)?.ok_or_else(|| DbError::not_found("meeting speaker", &id))
    }

    pub fn get(conn: &Connection, id: &str) -> DbResult<Option<MeetingSpeaker>> {
        get(conn, id)
    }

    pub fn list_by_meeting(conn: &Connection, meeting_id: &str) -> DbResult<Vec<MeetingSpeaker>> {
        let mut statement = conn.prepare(
            "SELECT id, meeting_id, local_label, turns_json, exclusive_turns_json,
                    active_turns_json, speech_ms, samples, embedding, dim,
                    model, model_version, quality, profile_id, person_id, confidence, runner_up,
                    margin, candidates_json, status, link_source, superseded_by_json,
                    created_at, updated_at
             FROM meeting_speakers WHERE meeting_id = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([meeting_id], cluster_from_row)?;
        let mut clusters = Vec::new();
        for row in rows {
            clusters.push(row?);
        }
        Ok(clusters)
    }

    /// One cluster of a meeting addressed by its local label.
    pub fn get_by_label(
        conn: &Connection,
        meeting_id: &str,
        local_label: &str,
    ) -> DbResult<Option<MeetingSpeaker>> {
        Ok(conn
            .query_row(
                "SELECT id, meeting_id, local_label, turns_json, exclusive_turns_json,
                        active_turns_json, speech_ms, samples, embedding, dim,
                        model, model_version, quality, profile_id, person_id, confidence, runner_up,
                        margin, candidates_json, status, link_source, superseded_by_json,
                        created_at, updated_at
                 FROM meeting_speakers WHERE meeting_id = ?1 AND local_label = ?2",
                rusqlite::params![meeting_id, local_label],
                cluster_from_row,
            )
            .optional()?)
    }

    /// Registered local labels of a meeting, ordered for deterministic checks.
    pub fn list_labels(conn: &Connection, meeting_id: &str) -> DbResult<Vec<String>> {
        let mut statement = conn.prepare(
            "SELECT local_label FROM meeting_speakers
             WHERE meeting_id = ?1 ORDER BY local_label",
        )?;
        let rows = statement.query_map([meeting_id], |row| row.get(0))?;
        let mut labels = Vec::new();
        for row in rows {
            labels.push(row?);
        }
        Ok(labels)
    }

    /// Remove every cluster of a meeting, including `superseded` history rows.
    ///
    /// Reprocessing must clear superseded rows too: `has_clusters` counts them
    /// and would otherwise skip registration on the next run.
    pub fn delete_by_meeting(conn: &Connection, meeting_id: &str) -> DbResult<usize> {
        Ok(conn.execute(
            "DELETE FROM meeting_speakers WHERE meeting_id = ?1",
            [meeting_id],
        )?)
    }

    /// Distinct people linked to the clusters of one meeting.
    pub fn distinct_person_ids(conn: &Connection, meeting_id: &str) -> DbResult<Vec<String>> {
        let mut statement = conn.prepare(
            "SELECT DISTINCT person_id FROM meeting_speakers
             WHERE meeting_id = ?1 AND person_id IS NOT NULL ORDER BY person_id",
        )?;
        let rows = statement.query_map([meeting_id], |row| row.get(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
    }

    /// Whether a person is linked to a cluster in a different meeting.
    pub fn appears_in_other_meeting(
        conn: &Connection,
        person_id: &str,
        meeting_id: &str,
    ) -> DbResult<bool> {
        Ok(conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM meeting_speakers
                WHERE person_id = ?1 AND meeting_id <> ?2
             )",
            rusqlite::params![person_id, meeting_id],
            |row| row.get(0),
        )?)
    }

    /// Whether a voice profile is referenced by a cluster in another meeting.
    ///
    /// Deleting such a profile would violate the `meeting_speakers` check
    /// constraints for `auto` clusters, so it must be kept.
    pub fn profile_referenced_outside_meeting(
        conn: &Connection,
        profile_id: &str,
        meeting_id: &str,
    ) -> DbResult<bool> {
        Ok(conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM meeting_speakers
                WHERE profile_id = ?1 AND meeting_id <> ?2
             )",
            rusqlite::params![profile_id, meeting_id],
            |row| row.get(0),
        )?)
    }

    /// Whether a meeting already has any registered cluster.
    pub fn has_clusters(conn: &Connection, meeting_id: &str) -> DbResult<bool> {
        Ok(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM meeting_speakers WHERE meeting_id = ?1)",
            [meeting_id],
            |row| row.get(0),
        )?)
    }

    /// Clusters linked to a person. Superseded clusters are excluded unless
    /// explicitly requested; they are kept only for history and never shown.
    pub fn list_by_person(
        conn: &Connection,
        person_id: &str,
        include_superseded: bool,
    ) -> DbResult<Vec<MeetingSpeaker>> {
        let sql = if include_superseded {
            "SELECT id, meeting_id, local_label, turns_json, exclusive_turns_json,
                    active_turns_json, speech_ms, samples, embedding, dim,
                    model, model_version, quality, profile_id, person_id, confidence, runner_up,
                    margin, candidates_json, status, link_source, superseded_by_json,
                    created_at, updated_at
             FROM meeting_speakers WHERE person_id = ?1 ORDER BY meeting_id, local_label"
        } else {
            "SELECT id, meeting_id, local_label, turns_json, exclusive_turns_json,
                    active_turns_json, speech_ms, samples, embedding, dim,
                    model, model_version, quality, profile_id, person_id, confidence, runner_up,
                    margin, candidates_json, status, link_source, superseded_by_json,
                    created_at, updated_at
             FROM meeting_speakers
             WHERE person_id = ?1 AND status <> 'superseded'
             ORDER BY meeting_id, local_label"
        };
        let mut statement = conn.prepare(sql)?;
        let rows = statement.query_map([person_id], cluster_from_row)?;
        let mut clusters = Vec::new();
        for row in rows {
            clusters.push(row?);
        }
        Ok(clusters)
    }

    /// Move active clusters from one person to another. IDs, statuses,
    /// `link_source` and `profile_id` stay untouched.
    pub fn reassign_person(conn: &Connection, from: &str, to: &str, at: &str) -> DbResult<usize> {
        Ok(conn.execute(
            "UPDATE meeting_speakers
             SET person_id = ?2, updated_at = ?3
             WHERE person_id = ?1 AND status <> 'superseded'",
            rusqlite::params![from, to, at],
        )?)
    }

    /// Detach every active cluster of a person from that person and from the
    /// voice registry. Transcript segments and history stay untouched.
    pub fn depersonalize_by_person(
        conn: &Connection,
        person_id: &str,
        at: &str,
    ) -> DbResult<usize> {
        Ok(conn.execute(
            "UPDATE meeting_speakers
             SET person_id = NULL, profile_id = NULL, status = 'unknown', link_source = NULL,
                 confidence = NULL, runner_up = NULL, margin = NULL, candidates_json = '[]',
                 updated_at = ?2
             WHERE person_id = ?1 AND status <> 'superseded'",
            rusqlite::params![person_id, at],
        )?)
    }

    /// Number of distinct meetings where each person is linked to an active
    /// cluster. Superseded clusters do not count.
    pub fn meeting_counts_by_person(conn: &Connection) -> DbResult<BTreeMap<String, i64>> {
        let mut statement = conn.prepare(
            "SELECT person_id, COUNT(DISTINCT meeting_id)
             FROM meeting_speakers
             WHERE person_id IS NOT NULL AND status <> 'superseded'
             GROUP BY person_id",
        )?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))?;
        let mut counts = BTreeMap::new();
        for row in rows {
            let (person_id, count) = row?;
            counts.insert(person_id, count);
        }
        Ok(counts)
    }

    /// Update a link and append its history event in one transaction.
    pub fn update_link(
        conn: &mut Connection,
        id: &str,
        update: &SpeakerLinkUpdate,
        event: &SpeakerLinkEventDraft,
    ) -> DbResult<SpeakerLinkEvent> {
        let tx = conn.transaction()?;
        let appended = Self::update_link_in(&tx, id, update, Some(event))?
            .ok_or_else(|| DbError::invalid("link update did not produce a history event"))?;
        tx.commit()?;
        Ok(appended)
    }

    /// Update a link without opening a transaction. `event` is appended inside
    /// the caller's transaction when present; `needs_review` and `unknown`
    /// decisions intentionally write no history.
    pub fn update_link_in(
        conn: &Connection,
        id: &str,
        update: &SpeakerLinkUpdate,
        event: Option<&SpeakerLinkEventDraft>,
    ) -> DbResult<Option<SpeakerLinkEvent>> {
        validate_link_update(update)?;
        if let Some(event) = event {
            validate_event_target(event, id)?;
        }
        let changed = conn.execute(
            "UPDATE meeting_speakers
             SET profile_id = ?1, person_id = ?2, confidence = ?3, runner_up = ?4, margin = ?5,
                 candidates_json = ?6, status = ?7, link_source = ?8, updated_at = ?9
             WHERE id = ?10",
            rusqlite::params![
                update.profile_id,
                update.person_id,
                update.confidence,
                update.runner_up,
                update.margin,
                encode_json(&update.candidates)?,
                update.status.as_str(),
                update.link_source.map(LinkSource::as_str),
                update.updated_at,
                id,
            ],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("meeting speaker", id));
        }
        event
            .map(|event| HistoryRepo::append(conn, event))
            .transpose()
    }

    /// Replace short-window attribution after a lazy UX-003 backfill.
    pub fn update_attribution_in(
        conn: &Connection,
        id: &str,
        exclusive_turns: &[TimeRange],
        active_turns: &[TimeRange],
    ) -> DbResult<()> {
        for range in exclusive_turns.iter().chain(active_turns.iter()) {
            if range.start_ms < 0 || range.end_ms <= range.start_ms {
                return Err(DbError::invalid(
                    "attribution ranges must satisfy 0 <= start < end",
                ));
            }
        }
        let changed = conn.execute(
            "UPDATE meeting_speakers
             SET exclusive_turns_json = ?1, active_turns_json = ?2
             WHERE id = ?3",
            rusqlite::params![
                encode_json(exclusive_turns)?,
                encode_json(active_turns)?,
                id,
            ],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("meeting speaker", id));
        }
        Ok(())
    }

    /// Mark a cluster as a historical source of merge/split without a history
    /// event. The caller appends the structural event itself inside the same
    /// transaction. All person/profile links and scores are cleared so a
    /// superseded cluster can never be treated as an active identity.
    pub fn supersede_in(
        conn: &Connection,
        id: &str,
        superseded_by: &[String],
        at: &str,
    ) -> DbResult<()> {
        validate_superseded_by(superseded_by)?;
        if at.trim().is_empty() {
            return Err(DbError::invalid("superseded updated_at is required"));
        }
        let changed = conn.execute(
            "UPDATE meeting_speakers
             SET profile_id = NULL, person_id = NULL, confidence = NULL, runner_up = NULL,
                 margin = NULL, candidates_json = '[]', status = 'superseded',
                 link_source = NULL, superseded_by_json = ?1, updated_at = ?2
             WHERE id = ?3",
            rusqlite::params![encode_json(superseded_by)?, at, id],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("meeting speaker", id));
        }
        Ok(())
    }

    /// Replace a cluster with one or more new clusters during merge/split.
    pub fn set_superseded(
        conn: &mut Connection,
        id: &str,
        superseded_by: &[String],
        updated_at: &str,
        event: &SpeakerLinkEventDraft,
    ) -> DbResult<SpeakerLinkEvent> {
        validate_superseded_by(superseded_by)?;
        validate_event_target(event, id)?;
        let tx = conn.transaction()?;
        Self::supersede_in(&tx, id, superseded_by, updated_at)?;
        let appended = HistoryRepo::append(&tx, event)?;
        tx.commit()?;
        Ok(appended)
    }
}

fn validate_superseded_by(superseded_by: &[String]) -> DbResult<()> {
    if superseded_by.is_empty() {
        return Err(DbError::invalid(
            "superseded cluster requires at least one replacement ID",
        ));
    }
    let mut seen = BTreeMap::new();
    for id in superseded_by {
        if seen.insert(id, ()).is_some() {
            return Err(DbError::invalid(
                "superseded cluster replacement IDs must be unique",
            ));
        }
    }
    Ok(())
}

fn validate_cluster(new: &NewMeetingSpeaker) -> DbResult<i64> {
    validate_local_label(&new.local_label)?;
    if new.turns.is_empty() {
        return Err(DbError::invalid("a cluster requires at least one turn"));
    }
    let mut previous_start = -1;
    for turn in &new.turns {
        if turn.start_ms < 0 || turn.end_ms <= turn.start_ms {
            return Err(DbError::invalid(
                "turn ranges must satisfy 0 <= start < end",
            ));
        }
        if turn.start_ms < previous_start {
            return Err(DbError::invalid("turns must be sorted by start_ms"));
        }
        previous_start = turn.start_ms;
    }
    for range in new.exclusive_turns.iter().chain(new.active_turns.iter()) {
        if range.start_ms < 0 || range.end_ms <= range.start_ms {
            return Err(DbError::invalid(
                "attribution ranges must satisfy 0 <= start < end",
            ));
        }
    }
    let dim = i64::try_from(new.embedding.len())
        .map_err(|_| DbError::invalid("embedding length does not fit in i64"))?;
    if !(1..=4096).contains(&dim) {
        return Err(DbError::invalid(
            "embedding dimension must be between 1 and 4096",
        ));
    }
    if new.speech_ms < 0 {
        return Err(DbError::invalid("speech_ms must be non-negative"));
    }
    if new.samples < 0 {
        return Err(DbError::invalid("samples must be non-negative"));
    }
    if new.model.trim().is_empty() || new.model_version.trim().is_empty() {
        return Err(DbError::invalid("model and model_version are required"));
    }
    if !(0.0..=1.0).contains(&new.quality) {
        return Err(DbError::invalid("quality must be between 0.0 and 1.0"));
    }
    Ok(dim)
}

fn validate_link_update(update: &SpeakerLinkUpdate) -> DbResult<()> {
    let linked = matches!(
        update.status,
        SpeakerStatus::Auto | SpeakerStatus::Confirmed | SpeakerStatus::New
    );
    if linked && update.person_id.is_none() {
        return Err(DbError::invalid("linked cluster status requires person_id"));
    }
    if !linked && (update.person_id.is_some() || update.profile_id.is_some()) {
        return Err(DbError::invalid(
            "unlinked cluster status must not reference a person or profile",
        ));
    }
    if update.status == SpeakerStatus::Auto && update.profile_id.is_none() {
        return Err(DbError::invalid("auto cluster requires profile_id"));
    }
    let source_required = matches!(
        update.status,
        SpeakerStatus::Auto
            | SpeakerStatus::Confirmed
            | SpeakerStatus::New
            | SpeakerStatus::Rejected
    );
    if source_required != update.link_source.is_some() {
        return Err(DbError::invalid(
            "link_source does not match the cluster status",
        ));
    }
    for score in [update.confidence, update.runner_up, update.margin]
        .into_iter()
        .flatten()
    {
        if !(0.0..=1.0).contains(&score) {
            return Err(DbError::invalid("link scores must be between 0.0 and 1.0"));
        }
    }
    if update.updated_at.trim().is_empty() {
        return Err(DbError::invalid("updated_at is required"));
    }
    Ok(())
}

fn validate_event_target(event: &SpeakerLinkEventDraft, id: &str) -> DbResult<()> {
    if event.meeting_speaker_id.as_deref() != Some(id) {
        return Err(DbError::invalid(
            "history event must reference the cluster being updated",
        ));
    }
    Ok(())
}

fn get(conn: &Connection, id: &str) -> DbResult<Option<MeetingSpeaker>> {
    Ok(conn
        .query_row(
            "SELECT id, meeting_id, local_label, turns_json, exclusive_turns_json,
                    active_turns_json, speech_ms, samples, embedding, dim,
                    model, model_version, quality, profile_id, person_id, confidence, runner_up,
                    margin, candidates_json, status, link_source, superseded_by_json,
                    created_at, updated_at
             FROM meeting_speakers WHERE id = ?1",
            [id],
            cluster_from_row,
        )
        .optional()?)
}

fn cluster_from_row(row: &Row<'_>) -> rusqlite::Result<MeetingSpeaker> {
    let dim: i64 = row.get(9)?;
    Ok(MeetingSpeaker {
        id: row.get(0)?,
        meeting_id: row.get(1)?,
        local_label: row.get(2)?,
        turns: row_json(row, 3)?,
        exclusive_turns: row_json(row, 4)?,
        active_turns: row_json(row, 5)?,
        speech_ms: row.get(6)?,
        samples: row.get(7)?,
        embedding: row_embedding(row, 8, dim)?,
        dim,
        model: row.get(10)?,
        model_version: row.get(11)?,
        quality: row.get(12)?,
        profile_id: row.get(13)?,
        person_id: row.get(14)?,
        confidence: row.get(15)?,
        runner_up: row.get(16)?,
        margin: row.get(17)?,
        candidates: row_json(row, 18)?,
        status: row_enum(row, 19)?,
        link_source: row_optional_enum(row, 20)?,
        superseded_by: row_json(row, 21)?,
        created_at: row.get(22)?,
        updated_at: row.get(23)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cluster() -> NewMeetingSpeaker {
        NewMeetingSpeaker {
            meeting_id: "meeting_01".to_string(),
            local_label: "SPK_00".to_string(),
            turns: vec![TimeRange {
                start_ms: 0,
                end_ms: 1_000,
            }],
            exclusive_turns: Vec::new(),
            active_turns: Vec::new(),
            speech_ms: 1_000,
            samples: 3,
            embedding: vec![1.0, 0.0],
            model: "synthetic".to_string(),
            model_version: "1".to_string(),
            quality: 0.9,
            created_at: "2026-12-04T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn cluster_input_is_validated() {
        assert!(validate_cluster(&cluster()).is_ok());

        let mut bad = cluster();
        bad.turns.clear();
        assert!(validate_cluster(&bad).is_err());

        let mut bad = cluster();
        bad.local_label = "bad label".to_string();
        assert!(validate_cluster(&bad).is_err());

        let mut bad = cluster();
        bad.embedding.clear();
        assert!(validate_cluster(&bad).is_err());
    }

    #[test]
    fn link_update_is_validated() {
        let update = SpeakerLinkUpdate {
            profile_id: Some("vp_0001".to_string()),
            person_id: Some("spk_0001".to_string()),
            confidence: Some(0.9),
            runner_up: None,
            margin: None,
            candidates: Vec::new(),
            status: SpeakerStatus::Auto,
            link_source: Some(LinkSource::Auto),
            updated_at: "2026-12-04T00:00:00Z".to_string(),
        };
        assert!(validate_link_update(&update).is_ok());

        let mut bad = update.clone();
        bad.link_source = None;
        assert!(validate_link_update(&bad).is_err());

        let mut bad = update;
        bad.status = SpeakerStatus::NeedsReview;
        assert!(validate_link_update(&bad).is_err());
    }
}
