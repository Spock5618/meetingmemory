//! Manual cluster edits for one meeting: merge, split and unmatch.
//!
//! Every operation validates its inputs, reads the current registry and writes
//! clusters, transcript segments and history in one SQLite transaction.
//! Embeddings, SQL, audio paths and transcript text never leave this layer.
//!
//! Split is deliberately two-phase: [`prepare_split`] validates the meeting and
//! turn ranges without audio, the service recomputes range embeddings from the
//! WAV, and [`apply_split`] re-reads the cluster and commits all writes at once.

use std::collections::BTreeSet;

use rusqlite::Connection;
use serde_json::json;

use crate::align::reassign_segments;
use crate::db::Database;
use crate::db::codec::{validate_local_label, validate_meeting_id};
use crate::db::error::DbError;
use crate::db::history::HistoryRepo;
use crate::db::jobs::JobsRepo;
use crate::db::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker, SpeakerLinkUpdate};
use crate::db::meetings::MeetingsRepo;
use crate::db::models::{
    EmbeddingModel, HistoryAction, HistoryActor, LinkSource, MeetingSpeaker, SpeakerLinkEventDraft,
    SpeakerStatus, TimeRange,
};
use crate::db::profiles::VoiceProfilesRepo;
use crate::db::segments::SegmentsRepo;
use crate::db::settings::SettingsRepo;
use crate::diarize::{RangeEmbedding, Turn};

use super::apply::{apply_auto, apply_review, apply_unknown};
use super::error::{IdentityError, IdentityResult};
use super::matching::{MatchDecision, match_cluster};
use super::math::round6;

pub const MAX_MERGE_CLUSTERS: usize = 16;
pub const MAX_SPLIT_CLUSTERS: usize = 16;
pub const MIN_SPLIT_RANGE_MS: i64 = 1_000;

#[derive(Debug, Clone, PartialEq)]
pub struct MergeClustersOutcome {
    pub target_id: String,
    pub target_label: String,
    pub source_ids: Vec<String>,
    pub source_labels: Vec<String>,
    pub match_decision: MatchDecision,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplitPlan {
    pub meeting_id: String,
    pub source_id: String,
    pub source_label: String,
    pub source_model: String,
    pub source_model_version: String,
    pub source_dim: i64,
    pub source_turns: Vec<TimeRange>,
    pub ranges: Vec<Vec<TimeRange>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplitOutcome {
    pub source_id: String,
    pub new_ids: Vec<String>,
    pub new_labels: Vec<String>,
    pub match_decisions: Vec<MatchDecision>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnmatchOutcome {
    pub cluster_id: String,
    pub previous_person_id: String,
    pub previous_profile_id: Option<String>,
}

/// Merge 2–16 active clusters of one meeting into a new cluster.
pub fn merge_clusters(
    db: &Database,
    meeting_id: &str,
    local_labels: &[String],
    at: &str,
) -> IdentityResult<MergeClustersOutcome> {
    validate_meeting_id(meeting_id)?;
    validate_at(at)?;
    if local_labels.len() < 2 || local_labels.len() > MAX_MERGE_CLUSTERS {
        return Err(IdentityError::ClusterNotMergeable);
    }
    let mut seen = BTreeSet::new();
    for label in local_labels {
        validate_local_label(label)?;
        if !seen.insert(label.as_str()) {
            return Err(IdentityError::ClusterNotMergeable);
        }
    }

    check_meeting_editable(db, meeting_id)?;
    db.with_conn(|conn| Ok(merge_in(conn, meeting_id, local_labels, at)))?
}

/// Validate the meeting, cluster and split ranges without touching audio.
pub fn prepare_split(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    ranges: &[TimeRange],
) -> IdentityResult<SplitPlan> {
    validate_meeting_id(meeting_id)?;
    validate_local_label(local_label)?;
    if !(2..=MAX_SPLIT_CLUSTERS).contains(&ranges.len()) {
        return Err(IdentityError::InvalidSplitRanges);
    }
    check_meeting_editable(db, meeting_id)?;
    db.with_conn(|conn| Ok(prepare_split_in(conn, meeting_id, local_label, ranges)))?
}

/// Commit a prepared split with embeddings computed by the service.
pub fn apply_split(
    db: &Database,
    plan: &SplitPlan,
    embeddings: &[RangeEmbedding],
    at: &str,
) -> IdentityResult<SplitOutcome> {
    validate_at(at)?;
    validate_plan(plan, embeddings)?;
    db.with_conn(|conn| Ok(apply_split_in(conn, plan, embeddings, at)))?
}

/// Reject an existing automatic or manual match without touching people,
/// profiles or the transcript.
pub fn unmatch_cluster(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    at: &str,
) -> IdentityResult<UnmatchOutcome> {
    validate_meeting_id(meeting_id)?;
    validate_local_label(local_label)?;
    validate_at(at)?;
    check_meeting_editable(db, meeting_id)?;
    db.with_conn(|conn| Ok(unmatch_in(conn, meeting_id, local_label, at)))?
}

fn merge_in(
    conn: &mut Connection,
    meeting_id: &str,
    local_labels: &[String],
    at: &str,
) -> IdentityResult<MergeClustersOutcome> {
    let tx = conn.transaction().map_err(DbError::from)?;
    ensure_meeting_editable(&tx, meeting_id)?;

    let mut sources = Vec::with_capacity(local_labels.len());
    for label in local_labels {
        let cluster = MeetingSpeakersRepo::get_by_label(&tx, meeting_id, label)?
            .ok_or(IdentityError::ClusterNotFound)?;
        if cluster.status == SpeakerStatus::Superseded {
            return Err(IdentityError::ClusterNotMergeable);
        }
        sources.push(cluster);
    }

    let first = &sources[0];
    for source in &sources[1..] {
        if source.model != first.model
            || source.model_version != first.model_version
            || source.dim != first.dim
        {
            return Err(IdentityError::ModelMismatch);
        }
    }

    let mut turns: Vec<TimeRange> = sources
        .iter()
        .flat_map(|cluster| cluster.turns.iter().copied())
        .collect();
    turns.sort_by_key(|turn| (turn.start_ms, turn.end_ms));
    let mut exclusive_turns: Vec<TimeRange> = sources
        .iter()
        .flat_map(|cluster| cluster.exclusive_turns.iter().copied())
        .collect();
    exclusive_turns.sort_by_key(|turn| (turn.start_ms, turn.end_ms));
    let mut active_turns: Vec<TimeRange> = sources
        .iter()
        .flat_map(|cluster| cluster.active_turns.iter().copied())
        .collect();
    active_turns.sort_by_key(|turn| (turn.start_ms, turn.end_ms));
    let mut previous_end = None;
    for turn in &turns {
        if let Some(end) = previous_end
            && turn.start_ms < end
        {
            return Err(IdentityError::TurnsOverlap);
        }
        previous_end = Some(turn.end_ms);
    }

    let speech_ms = sources.iter().map(|cluster| cluster.speech_ms).sum::<i64>();
    let samples = sources.iter().map(|cluster| cluster.samples).sum::<i64>();
    let quality = sources
        .iter()
        .map(|cluster| cluster.quality)
        .fold(1.0_f64, f64::min);
    let embedding = merged_centroid(&sources)?;

    let labels = next_local_labels(&tx, meeting_id, 1)?;
    let target_label = labels
        .into_iter()
        .next()
        .ok_or(IdentityError::ClusterNotMergeable)?;
    let target = MeetingSpeakersRepo::create_in(
        &tx,
        &NewMeetingSpeaker {
            meeting_id: meeting_id.to_string(),
            local_label: target_label.clone(),
            turns: turns.clone(),
            exclusive_turns,
            active_turns,
            speech_ms,
            samples,
            embedding,
            model: first.model.clone(),
            model_version: first.model_version.clone(),
            quality,
            created_at: at.to_string(),
        },
    )?;

    SegmentsRepo::relabel_in(&tx, meeting_id, local_labels, &target_label)?;

    let source_ids: Vec<String> = sources.iter().map(|cluster| cluster.id.clone()).collect();
    for source in &sources {
        MeetingSpeakersRepo::supersede_in(&tx, &source.id, std::slice::from_ref(&target.id), at)?;
    }

    HistoryRepo::append(
        &tx,
        &SpeakerLinkEventDraft {
            at: at.to_string(),
            action: HistoryAction::MergeClusters,
            actor: HistoryActor::User,
            meeting_speaker_id: Some(target.id.clone()),
            person_id: None,
            payload: json!({
                "source_ids": source_ids,
                "target_id": target.id,
                "speech_ms": speech_ms,
                "quality": quality,
            }),
        },
    )?;

    let match_decision = rematch(&tx, &target, at)?;

    tx.commit().map_err(DbError::from)?;
    Ok(MergeClustersOutcome {
        target_id: target.id,
        target_label,
        source_ids,
        source_labels: local_labels.to_vec(),
        match_decision,
    })
}

fn merged_centroid(sources: &[MeetingSpeaker]) -> IdentityResult<Vec<f32>> {
    let dim = usize::try_from(sources[0].dim).map_err(|_| IdentityError::ModelMismatch)?;
    let mut accumulator = vec![0.0_f64; dim];
    let mut total_weight = 0.0_f64;
    for source in sources {
        if source.embedding.len() != dim {
            return Err(IdentityError::ModelMismatch);
        }
        let weight = source.speech_ms as f64;
        if weight <= 0.0 || !weight.is_finite() {
            continue;
        }
        total_weight += weight;
        for (slot, value) in accumulator.iter_mut().zip(source.embedding.iter()) {
            *slot += f64::from(*value) * weight;
        }
    }
    if total_weight <= 0.0 || !total_weight.is_finite() {
        return Err(IdentityError::ClusterNotMergeable);
    }
    let centroid: Vec<f32> = accumulator
        .into_iter()
        .map(|value| (value / total_weight) as f32)
        .collect();
    let norm = centroid
        .iter()
        .map(|value| f64::from(*value) * f64::from(*value))
        .sum::<f64>()
        .sqrt();
    if !norm.is_finite() || norm < 1e-9 {
        return Err(IdentityError::ClusterNotMergeable);
    }
    Ok(centroid
        .into_iter()
        .map(|value| (f64::from(value) / norm) as f32)
        .collect())
}

fn prepare_split_in(
    conn: &Connection,
    meeting_id: &str,
    local_label: &str,
    ranges: &[TimeRange],
) -> IdentityResult<SplitPlan> {
    let cluster = MeetingSpeakersRepo::get_by_label(conn, meeting_id, local_label)?
        .ok_or(IdentityError::ClusterNotFound)?;
    if cluster.status == SpeakerStatus::Superseded {
        return Err(IdentityError::ClusterNotMergeable);
    }

    let mut turns = cluster.turns.clone();
    turns.sort_by_key(|turn| (turn.start_ms, turn.end_ms));
    if turns.is_empty() {
        return Err(IdentityError::InvalidSplitRanges);
    }

    for range in ranges {
        if range.start_ms < 0 || range.end_ms <= range.start_ms {
            return Err(IdentityError::InvalidSplitRanges);
        }
    }
    for pair in ranges.windows(2) {
        if pair[0].end_ms != pair[1].start_ms {
            return Err(IdentityError::InvalidSplitRanges);
        }
    }
    let first = ranges.first().ok_or(IdentityError::InvalidSplitRanges)?;
    let last = ranges.last().ok_or(IdentityError::InvalidSplitRanges)?;
    if first.start_ms != turns[0].start_ms || last.end_ms != turns[turns.len() - 1].end_ms {
        return Err(IdentityError::InvalidSplitRanges);
    }

    let starts: BTreeSet<i64> = turns.iter().map(|turn| turn.start_ms).collect();
    let ends: BTreeSet<i64> = turns.iter().map(|turn| turn.end_ms).collect();
    for range in ranges {
        if !starts.contains(&range.start_ms) || !ends.contains(&range.end_ms) {
            return Err(IdentityError::InvalidSplitRanges);
        }
    }

    let mut per_range: Vec<Vec<TimeRange>> = vec![Vec::new(); ranges.len()];
    for turn in &turns {
        let matches: Vec<usize> = ranges
            .iter()
            .enumerate()
            .filter_map(|(index, range)| {
                (range.start_ms <= turn.start_ms && turn.end_ms <= range.end_ms).then_some(index)
            })
            .collect();
        if matches.len() != 1 {
            return Err(IdentityError::InvalidSplitRanges);
        }
        per_range[matches[0]].push(*turn);
    }

    for range_turns in &per_range {
        if range_turns.is_empty() {
            return Err(IdentityError::InvalidSplitRanges);
        }
        let speech_ms = range_turns
            .iter()
            .map(|turn| turn.end_ms - turn.start_ms)
            .sum::<i64>();
        if speech_ms < MIN_SPLIT_RANGE_MS {
            return Err(IdentityError::InvalidSplitRanges);
        }
    }

    Ok(SplitPlan {
        meeting_id: meeting_id.to_string(),
        source_id: cluster.id,
        source_label: cluster.local_label,
        source_model: cluster.model,
        source_model_version: cluster.model_version,
        source_dim: cluster.dim,
        source_turns: turns,
        ranges: per_range,
    })
}

fn validate_plan(plan: &SplitPlan, embeddings: &[RangeEmbedding]) -> IdentityResult<()> {
    if plan.meeting_id.trim().is_empty()
        || plan.source_id.trim().is_empty()
        || plan.source_model.trim().is_empty()
        || plan.source_model_version.trim().is_empty()
    {
        return Err(IdentityError::InvalidSplitRanges);
    }
    if plan.ranges.len() < 2 || plan.ranges.len() > MAX_SPLIT_CLUSTERS {
        return Err(IdentityError::InvalidSplitRanges);
    }
    if embeddings.len() != plan.ranges.len() {
        return Err(IdentityError::InvalidSplitRanges);
    }
    let source_dim = usize::try_from(plan.source_dim).map_err(|_| IdentityError::ModelMismatch)?;
    for embedding in embeddings {
        if embedding.dim != source_dim || embedding.embedding.len() != embedding.dim {
            return Err(IdentityError::ModelMismatch);
        }
        let norm = embedding
            .embedding
            .iter()
            .map(|value| f64::from(*value) * f64::from(*value))
            .sum::<f64>()
            .sqrt();
        if !norm.is_finite() || norm < 1e-9 {
            return Err(IdentityError::InvalidDiarization(
                "a range embedding has a zero norm".to_string(),
            ));
        }
        if !embedding.quality.is_finite() || !(0.0..=1.0).contains(&embedding.quality) {
            return Err(IdentityError::InvalidDiarization(
                "a range quality is out of range".to_string(),
            ));
        }
        if embedding.samples < 1 {
            return Err(IdentityError::InvalidDiarization(
                "a range has no embedding samples".to_string(),
            ));
        }
    }
    Ok(())
}

/// Intersect short-window attribution with the turns of one split range.
fn clip_ranges(ranges: &[TimeRange], turns: &[TimeRange]) -> Vec<TimeRange> {
    let mut clipped = Vec::new();
    for range in ranges {
        for turn in turns {
            let start = range.start_ms.max(turn.start_ms);
            let end = range.end_ms.min(turn.end_ms);
            if end > start {
                clipped.push(TimeRange {
                    start_ms: start,
                    end_ms: end,
                });
            }
        }
    }
    clipped.sort_by_key(|range| (range.start_ms, range.end_ms));
    clipped
}

fn apply_split_in(
    conn: &mut Connection,
    plan: &SplitPlan,
    embeddings: &[RangeEmbedding],
    at: &str,
) -> IdentityResult<SplitOutcome> {
    let tx = conn.transaction().map_err(DbError::from)?;
    ensure_meeting_editable(&tx, &plan.meeting_id)?;

    let source =
        MeetingSpeakersRepo::get(&tx, &plan.source_id)?.ok_or(IdentityError::ClusterNotFound)?;
    let mut source_turns = source.turns.clone();
    source_turns.sort_by_key(|turn| (turn.start_ms, turn.end_ms));
    let source_changed = source.meeting_id != plan.meeting_id
        || source.local_label != plan.source_label
        || source.status == SpeakerStatus::Superseded
        || source.model != plan.source_model
        || source.model_version != plan.source_model_version
        || source.dim != plan.source_dim
        || source_turns != plan.source_turns;
    if source_changed {
        return Err(IdentityError::SpeakerChanged);
    }

    let labels = next_local_labels(&tx, &plan.meeting_id, plan.ranges.len())?;
    let mut new_ids = Vec::with_capacity(plan.ranges.len());
    for (range, embedding) in plan.ranges.iter().zip(embeddings.iter()) {
        let speech_ms = range
            .iter()
            .map(|turn| turn.end_ms - turn.start_ms)
            .sum::<i64>();
        let created = MeetingSpeakersRepo::create_in(
            &tx,
            &NewMeetingSpeaker {
                meeting_id: plan.meeting_id.clone(),
                local_label: labels[new_ids.len()].clone(),
                turns: range.clone(),
                exclusive_turns: clip_ranges(&source.exclusive_turns, range),
                active_turns: clip_ranges(&source.active_turns, range),
                speech_ms,
                samples: embedding.samples,
                embedding: embedding.embedding.clone(),
                model: plan.source_model.clone(),
                model_version: plan.source_model_version.clone(),
                quality: embedding.quality,
                created_at: at.to_string(),
            },
        )?;
        new_ids.push(created.id);
    }

    MeetingSpeakersRepo::supersede_in(&tx, &plan.source_id, &new_ids, at)?;

    let new_turns: Vec<Turn> = plan
        .ranges
        .iter()
        .zip(labels.iter())
        .flat_map(|(range, label)| {
            range.iter().map(|turn| Turn {
                start_ms: turn.start_ms,
                end_ms: turn.end_ms,
                local_label: label.clone(),
            })
        })
        .collect();
    let source_segments: Vec<crate::db::models::Segment> =
        SegmentsRepo::list_by_meeting(&tx, &plan.meeting_id)?
            .into_iter()
            .filter(|segment| segment.local_label == plan.source_label)
            .collect();
    let rebuilt = if source_segments.is_empty() {
        Vec::new()
    } else {
        reassign_segments(&source_segments, &new_turns).map_err(|error| {
            IdentityError::invalid(format!("could not reassign transcript segments: {error}"))
        })?
    };
    SegmentsRepo::delete_by_label_in(&tx, &plan.meeting_id, &plan.source_label)?;
    for segment in &rebuilt {
        SegmentsRepo::insert_in(&tx, &plan.meeting_id, segment)?;
    }

    let history_ranges: Vec<serde_json::Value> = plan
        .ranges
        .iter()
        .filter_map(|range| {
            let first = range.first()?;
            let last = range.last()?;
            Some(json!({
                "start_ms": first.start_ms,
                "end_ms": last.end_ms,
            }))
        })
        .collect();
    HistoryRepo::append(
        &tx,
        &SpeakerLinkEventDraft {
            at: at.to_string(),
            action: HistoryAction::SplitCluster,
            actor: HistoryActor::User,
            meeting_speaker_id: Some(plan.source_id.clone()),
            person_id: None,
            payload: json!({
                "source_id": plan.source_id,
                "new_ids": new_ids,
                "ranges": history_ranges,
            }),
        },
    )?;

    let mut match_decisions = Vec::with_capacity(new_ids.len());
    for id in &new_ids {
        let cluster = MeetingSpeakersRepo::get(&tx, id)?.ok_or(IdentityError::SpeakerChanged)?;
        match_decisions.push(rematch(&tx, &cluster, at)?);
    }

    tx.commit().map_err(DbError::from)?;
    Ok(SplitOutcome {
        source_id: plan.source_id.clone(),
        new_ids,
        new_labels: labels,
        match_decisions,
    })
}

fn unmatch_in(
    conn: &mut Connection,
    meeting_id: &str,
    local_label: &str,
    at: &str,
) -> IdentityResult<UnmatchOutcome> {
    let tx = conn.transaction().map_err(DbError::from)?;
    ensure_meeting_editable(&tx, meeting_id)?;

    let cluster = MeetingSpeakersRepo::get_by_label(&tx, meeting_id, local_label)?
        .ok_or(IdentityError::ClusterNotFound)?;
    if !matches!(
        cluster.status,
        SpeakerStatus::Auto | SpeakerStatus::Confirmed | SpeakerStatus::New
    ) {
        return Err(IdentityError::SpeakerNotLinked);
    }
    let Some(previous_person_id) = cluster.person_id.clone() else {
        return Err(IdentityError::SpeakerNotLinked);
    };
    let previous_profile_id = cluster.profile_id.clone();
    let previous_confidence = cluster.confidence.map(round6);

    MeetingSpeakersRepo::update_link_in(
        &tx,
        &cluster.id,
        &SpeakerLinkUpdate {
            profile_id: None,
            person_id: None,
            confidence: None,
            runner_up: None,
            margin: None,
            candidates: Vec::new(),
            status: SpeakerStatus::Rejected,
            link_source: Some(LinkSource::User),
            updated_at: at.to_string(),
        },
        None,
    )?;

    HistoryRepo::append(
        &tx,
        &SpeakerLinkEventDraft {
            at: at.to_string(),
            action: HistoryAction::Unmatch,
            actor: HistoryActor::User,
            meeting_speaker_id: Some(cluster.id.clone()),
            person_id: Some(previous_person_id.clone()),
            payload: json!({
                "previous_person_id": previous_person_id,
                "previous_profile_id": previous_profile_id,
                "previous_confidence": previous_confidence,
                "reason": "user_rejected",
            }),
        },
    )?;

    tx.commit().map_err(DbError::from)?;
    Ok(UnmatchOutcome {
        cluster_id: cluster.id,
        previous_person_id,
        previous_profile_id,
    })
}

fn rematch(conn: &Connection, cluster: &MeetingSpeaker, at: &str) -> IdentityResult<MatchDecision> {
    let settings = SettingsRepo::identity_settings(conn)?;
    let profiles = VoiceProfilesRepo::list_all(conn)?;
    let active_model = match SettingsRepo::active_model(conn)? {
        Some(model) => model,
        None if profiles.is_empty() => EmbeddingModel {
            model: cluster.model.clone(),
            version: cluster.model_version.clone(),
            dim: cluster.dim,
        },
        None => return Err(IdentityError::ActiveModelMissing),
    };

    let result = match_cluster(cluster, &profiles, &settings, &active_model)?;
    match result.decision {
        MatchDecision::Auto => {
            apply_auto(conn, cluster, &result, at)?;
            Ok(MatchDecision::Auto)
        }
        MatchDecision::NeedsReview => {
            apply_review(conn, cluster, &result, at)?;
            Ok(MatchDecision::NeedsReview)
        }
        MatchDecision::Unknown => {
            apply_unknown(conn, cluster, at)?;
            Ok(MatchDecision::Unknown)
        }
        // A manual edit never creates people or profiles. Keep the cluster
        // reviewable instead of silently materializing a new identity.
        MatchDecision::New => {
            apply_review(conn, cluster, &result, at)?;
            Ok(MatchDecision::NeedsReview)
        }
    }
}

fn ensure_meeting_editable(conn: &Connection, meeting_id: &str) -> IdentityResult<()> {
    if MeetingsRepo::get(conn, meeting_id)?.is_none() {
        return Err(IdentityError::MeetingNotFound);
    }
    if JobsRepo::active_for_meeting(conn, meeting_id)?.is_some() {
        return Err(IdentityError::MeetingBusy);
    }
    Ok(())
}

/// Reserve the next free labels in the `SPK_{n:02}` sequence.
///
/// Every existing numeric suffix counts, including superseded labels, so an old
/// label is never reused. `SPK_UNKNOWN` does not participate in numbering.
pub(crate) fn next_local_labels(
    conn: &Connection,
    meeting_id: &str,
    count: usize,
) -> IdentityResult<Vec<String>> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let labels = MeetingSpeakersRepo::list_labels(conn, meeting_id)?;
    let mut maximum: i64 = -1;
    for label in labels {
        let Some(suffix) = label.strip_prefix("SPK_") else {
            continue;
        };
        if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        if let Ok(value) = suffix.parse::<i64>() {
            maximum = maximum.max(value);
        }
    }
    let mut next = maximum
        .checked_add(1)
        .ok_or_else(|| IdentityError::invalid("local label counter overflow"))?;
    let mut labels = Vec::with_capacity(count);
    for _ in 0..count {
        labels.push(format!("SPK_{next:02}"));
        next = next
            .checked_add(1)
            .ok_or_else(|| IdentityError::invalid("local label counter overflow"))?;
    }
    Ok(labels)
}

fn check_meeting_editable(db: &Database, meeting_id: &str) -> IdentityResult<()> {
    let (exists, busy) = db.with_conn(|conn| {
        Ok((
            MeetingsRepo::get(conn, meeting_id)?.is_some(),
            JobsRepo::active_for_meeting(conn, meeting_id)?.is_some(),
        ))
    })?;
    if !exists {
        return Err(IdentityError::MeetingNotFound);
    }
    if busy {
        return Err(IdentityError::MeetingBusy);
    }
    Ok(())
}

fn validate_at(at: &str) -> IdentityResult<()> {
    if at.trim().is_empty() {
        return Err(IdentityError::invalid("timestamp is required"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::db::models::{Candidate, LinkSource, MeetingStatus, ProfileStatus, Word};
    use crate::db::people::{NewPerson, PeopleRepo};
    use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
    use crate::db::segments::NewSegment;

    const AT: &str = "2026-12-05T00:00:00Z";
    const LATER: &str = "2026-12-05T00:01:00Z";
    const MEETING: &str = "meeting_01";
    const MODEL: &str = "synthetic-model";
    const VERSION: &str = "1";

    fn meeting() -> crate::db::meetings::NewMeeting {
        crate::db::meetings::NewMeeting {
            id: MEETING.to_string(),
            title: Some("Synthetic sync".to_string()),
            started_at: AT.to_string(),
            duration_ms: 120_000,
            status: MeetingStatus::Ready,
            language: Some("en".to_string()),
            asr_provider: None,
            asr_model: None,
            audio_path: None,
            audio_delete_after: None,
        }
    }

    fn db_with_meeting() -> Database {
        let db = Database::open_in_memory().expect("open db");
        db.with_conn(|conn| MeetingsRepo::create(conn, &meeting()))
            .expect("meeting");
        db
    }

    fn new_cluster(label: &str, turns: Vec<TimeRange>, quality: f64) -> NewMeetingSpeaker {
        let speech_ms = turns.iter().map(|turn| turn.end_ms - turn.start_ms).sum();
        NewMeetingSpeaker {
            meeting_id: MEETING.to_string(),
            local_label: label.to_string(),
            turns,
            speech_ms,
            samples: 2,
            embedding: vec![1.0, 0.0],
            model: MODEL.to_string(),
            model_version: VERSION.to_string(),
            quality,
            created_at: AT.to_string(),
            exclusive_turns: Vec::new(),
            active_turns: Vec::new(),
        }
    }

    fn range(start_ms: i64, end_ms: i64) -> TimeRange {
        TimeRange { start_ms, end_ms }
    }

    fn add_cluster(db: &Database, label: &str, turns: Vec<TimeRange>) -> MeetingSpeaker {
        db.with_conn(|conn| MeetingSpeakersRepo::create(conn, &new_cluster(label, turns, 0.9)))
            .expect("cluster")
    }

    fn add_segment(db: &Database, label: &str, start_ms: i64, end_ms: i64, words: Vec<Word>) {
        let text = if words.is_empty() {
            "Synthetic segment".to_string()
        } else {
            words
                .iter()
                .map(|word| word.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        db.with_conn(|conn| {
            SegmentsRepo::insert_in(
                conn,
                MEETING,
                &NewSegment {
                    start_ms,
                    end_ms,
                    local_label: label.to_string(),
                    text,
                    words,
                    speakers: Vec::new(),
                },
            )
        })
        .expect("segment");
    }

    fn word(text: &str, start_ms: i64, end_ms: i64) -> Word {
        Word {
            text: text.to_string(),
            start_ms,
            end_ms,
            confidence: Some(0.9),
            speakers: Vec::new(),
        }
    }

    fn add_person_and_profile(
        db: &Database,
        embedding: Vec<f32>,
        speech_ms: i64,
    ) -> (String, String) {
        db.with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let profile = VoiceProfilesRepo::create(
                conn,
                &NewVoiceProfile {
                    person_id: person.id.clone(),
                    embedding,
                    model: MODEL.to_string(),
                    model_version: VERSION.to_string(),
                    source_meeting_id: Some(MEETING.to_string()),
                    speech_ms,
                    samples: 3,
                    quality: 0.9,
                    status: ProfileStatus::Active,
                    created_at: AT.to_string(),
                    rejected_at: None,
                },
            )?;
            SettingsRepo::set_active_model_in(
                conn,
                Some(&EmbeddingModel {
                    model: MODEL.to_string(),
                    version: VERSION.to_string(),
                    dim: 2,
                }),
            )?;
            Ok((person.id, profile.id))
        })
        .expect("person and profile")
    }

    fn history(db: &Database) -> Vec<crate::db::models::SpeakerLinkEvent> {
        db.with_conn(|conn| HistoryRepo::list_recent(conn, 100))
            .expect("history")
    }

    #[test]
    fn labels_are_allocated_without_reusing_superseded_ones() {
        let db = db_with_meeting();
        db.with_conn(|conn| {
            assert_eq!(
                next_local_labels(conn, MEETING, 2).expect("empty"),
                vec!["SPK_00", "SPK_01"]
            );
            MeetingSpeakersRepo::create(conn, &new_cluster("SPK_00", vec![range(0, 1000)], 0.9))?;
            MeetingSpeakersRepo::create(
                conn,
                &new_cluster("SPK_01", vec![range(1000, 2000)], 0.9),
            )?;
            MeetingSpeakersRepo::create(
                conn,
                &new_cluster("SPK_UNKNOWN", vec![range(2000, 3000)], 0.0),
            )?;
            assert_eq!(
                next_local_labels(conn, MEETING, 3).expect("next"),
                vec!["SPK_02", "SPK_03", "SPK_04"]
            );
            let older =
                MeetingSpeakersRepo::get_by_label(conn, MEETING, "SPK_01")?.expect("cluster");
            MeetingSpeakersRepo::supersede_in(conn, &older.id, &["ms_9999".to_string()], AT)?;
            assert_eq!(
                next_local_labels(conn, MEETING, 1).expect("after supersede"),
                vec!["SPK_02"]
            );
            Ok(())
        })
        .expect("labels");
    }

    #[test]
    fn merge_combines_turns_embedding_and_transcript() {
        let db = db_with_meeting();
        let first = add_cluster(&db, "SPK_00", vec![range(0, 10_000)]);
        let second = add_cluster(&db, "SPK_01", vec![range(10_000, 20_000)]);
        add_segment(&db, "SPK_00", 0, 5_000, vec![]);
        add_segment(&db, "SPK_01", 10_000, 15_000, vec![]);

        let outcome = merge_clusters(&db, MEETING, &["SPK_00".into(), "SPK_01".into()], LATER)
            .expect("merge");
        assert_eq!(outcome.target_label, "SPK_02");
        assert_eq!(
            outcome.source_ids,
            vec![first.id.clone(), second.id.clone()]
        );

        db.with_conn(|conn| {
            let target = MeetingSpeakersRepo::get(conn, &outcome.target_id)?.expect("target");
            assert_eq!(target.turns, vec![range(0, 10_000), range(10_000, 20_000)]);
            assert_eq!(target.speech_ms, 20_000);
            assert_eq!(target.samples, 4);
            assert!((target.quality - 0.9).abs() < 1e-9);
            assert!((target.embedding[0] - 1.0).abs() < 1e-6);

            for source_id in &outcome.source_ids {
                let source = MeetingSpeakersRepo::get(conn, source_id)?.expect("source");
                assert_eq!(source.status, SpeakerStatus::Superseded);
                assert_eq!(source.superseded_by, vec![outcome.target_id.clone()]);
                assert!(source.person_id.is_none());
                assert!(source.profile_id.is_none());
                assert!(source.candidates.is_empty());
            }

            let segments = SegmentsRepo::list_by_meeting(conn, MEETING)?;
            assert!(
                segments
                    .iter()
                    .all(|segment| segment.local_label == "SPK_02")
            );
            Ok(())
        })
        .expect("stored merge");

        let merge_event = history(&db)
            .into_iter()
            .find(|event| event.action == HistoryAction::MergeClusters)
            .expect("merge history");
        assert_eq!(
            merge_event.payload,
            json!({
                "source_ids": [first.id, second.id],
                "target_id": outcome.target_id,
                "speech_ms": 20_000,
                "quality": 0.9,
            })
        );
    }

    #[test]
    fn merge_rematches_and_writes_match_history() {
        let db = db_with_meeting();
        add_cluster(&db, "SPK_00", vec![range(0, 65_000)]);
        add_cluster(&db, "SPK_01", vec![range(65_000, 130_000)]);
        let (person_id, _) = add_person_and_profile(&db, vec![1.0, 0.0], 130_000);

        let outcome = merge_clusters(&db, MEETING, &["SPK_00".into(), "SPK_01".into()], LATER)
            .expect("merge");
        assert_eq!(outcome.match_decision, MatchDecision::Auto);
        db.with_conn(|conn| {
            let target = MeetingSpeakersRepo::get(conn, &outcome.target_id)?.expect("target");
            assert_eq!(target.status, SpeakerStatus::Auto);
            assert_eq!(target.person_id.as_deref(), Some(person_id.as_str()));
            assert_eq!(target.link_source, Some(LinkSource::Auto));
            Ok(())
        })
        .expect("auto link");

        let actions: Vec<HistoryAction> =
            history(&db).into_iter().map(|event| event.action).collect();
        assert_eq!(
            actions,
            vec![HistoryAction::Match, HistoryAction::MergeClusters]
        );
    }

    #[test]
    fn merge_rejects_invalid_inputs() {
        let db = db_with_meeting();
        add_cluster(&db, "SPK_00", vec![range(0, 10_000)]);
        add_cluster(&db, "SPK_01", vec![range(10_000, 20_000)]);
        assert!(matches!(
            merge_clusters(&db, MEETING, &["SPK_00".into()], AT),
            Err(IdentityError::ClusterNotMergeable)
        ));
        assert!(matches!(
            merge_clusters(&db, MEETING, &["SPK_00".into(), "SPK_00".into()], AT),
            Err(IdentityError::ClusterNotMergeable)
        ));

        add_cluster(&db, "SPK_02", vec![range(0, 20_000)]);
        assert!(matches!(
            merge_clusters(&db, MEETING, &["SPK_00".into(), "SPK_02".into()], AT),
            Err(IdentityError::TurnsOverlap)
        ));

        db.with_conn(|conn| {
            let source = MeetingSpeakersRepo::get_by_label(conn, MEETING, "SPK_00")?.expect("c");
            MeetingSpeakersRepo::supersede_in(conn, &source.id, &["ms_9999".to_string()], AT)
        })
        .expect("supersede");
        assert!(matches!(
            merge_clusters(&db, MEETING, &["SPK_00".into(), "SPK_01".into()], AT),
            Err(IdentityError::ClusterNotMergeable)
        ));
    }

    #[test]
    fn merge_rejects_model_mismatch() {
        let db = db_with_meeting();
        add_cluster(&db, "SPK_00", vec![range(0, 10_000)]);
        db.with_conn(|conn| {
            let mut other = new_cluster("SPK_01", vec![range(10_000, 20_000)], 0.9);
            other.model_version = "2".to_string();
            MeetingSpeakersRepo::create(conn, &other)
        })
        .expect("cluster");
        assert!(matches!(
            merge_clusters(&db, MEETING, &["SPK_00".into(), "SPK_01".into()], AT),
            Err(IdentityError::ModelMismatch)
        ));
    }

    #[test]
    fn merge_is_blocked_by_an_active_job() {
        let db = db_with_meeting();
        add_cluster(&db, "SPK_00", vec![range(0, 10_000)]);
        add_cluster(&db, "SPK_01", vec![range(10_000, 20_000)]);
        db.with_conn(|conn| {
            JobsRepo::create(
                conn,
                &crate::db::jobs::NewJob {
                    meeting_id: Some(MEETING.to_string()),
                    job_type: "pipeline".to_string(),
                    status: crate::db::models::JobStatus::Running,
                    progress: 0.5,
                    error: None,
                    attempts: 1,
                    next_retry_at: None,
                    created_at: AT.to_string(),
                },
            )
        })
        .expect("job");
        assert!(matches!(
            merge_clusters(&db, MEETING, &["SPK_00".into(), "SPK_01".into()], AT),
            Err(IdentityError::MeetingBusy)
        ));
    }

    #[test]
    fn prepare_split_validates_ranges() {
        let db = db_with_meeting();
        add_cluster(&db, "SPK_00", vec![range(0, 10_000), range(10_000, 20_000)]);
        let plan = prepare_split(
            &db,
            MEETING,
            "SPK_00",
            &[range(0, 10_000), range(10_000, 20_000)],
        )
        .expect("plan");
        assert_eq!(plan.ranges.len(), 2);
        assert_eq!(plan.source_turns.len(), 2);

        assert!(matches!(
            prepare_split(&db, MEETING, "SPK_00", &[range(0, 20_000)]),
            Err(IdentityError::InvalidSplitRanges)
        ));
        assert!(matches!(
            prepare_split(
                &db,
                MEETING,
                "SPK_00",
                &[range(0, 5_000), range(10_000, 20_000)]
            ),
            Err(IdentityError::InvalidSplitRanges)
        ));
        assert!(matches!(
            prepare_split(
                &db,
                MEETING,
                "SPK_00",
                &[range(0, 9_000), range(9_000, 20_000)]
            ),
            Err(IdentityError::InvalidSplitRanges)
        ));
        assert!(matches!(
            prepare_split(&db, MEETING, "SPK_00", &[range(0, 500), range(500, 20_000)]),
            Err(IdentityError::InvalidSplitRanges)
        ));
    }

    fn plan_with_two_ranges(db: &Database) -> SplitPlan {
        prepare_split(
            db,
            MEETING,
            "SPK_00",
            &[range(0, 10_000), range(10_000, 20_000)],
        )
        .expect("plan")
    }

    fn embedding() -> RangeEmbedding {
        RangeEmbedding {
            embedding: vec![1.0, 0.0],
            dim: 2,
            quality: 0.8,
            samples: 2,
        }
    }

    #[test]
    fn split_creates_new_clusters_and_reassigns_words() {
        let db = db_with_meeting();
        let source = add_cluster(&db, "SPK_00", vec![range(0, 10_000), range(10_000, 20_000)]);
        add_cluster(&db, "SPK_01", vec![range(20_000, 30_000)]);
        add_segment(
            &db,
            "SPK_00",
            9_000,
            11_000,
            vec![word("left", 9_000, 9_800), word("right", 10_200, 11_000)],
        );
        add_segment(&db, "SPK_01", 20_000, 21_000, vec![]);

        let plan = plan_with_two_ranges(&db);
        let outcome = apply_split(&db, &plan, &[embedding(), embedding()], LATER).expect("split");
        assert_eq!(outcome.new_labels, vec!["SPK_02", "SPK_03"]);

        db.with_conn(|conn| {
            let old = MeetingSpeakersRepo::get(conn, &source.id)?.expect("source");
            assert_eq!(old.status, SpeakerStatus::Superseded);
            assert_eq!(old.superseded_by, outcome.new_ids);

            let first = MeetingSpeakersRepo::get(conn, &outcome.new_ids[0])?.expect("first");
            let second = MeetingSpeakersRepo::get(conn, &outcome.new_ids[1])?.expect("second");
            assert_eq!(first.local_label, "SPK_02");
            assert_eq!(first.turns, vec![range(0, 10_000)]);
            assert_eq!(first.speech_ms, 10_000);
            assert_eq!(second.turns, vec![range(10_000, 20_000)]);
            assert_eq!(second.speech_ms, 10_000);

            let segments = SegmentsRepo::list_by_meeting(conn, MEETING)?;
            let left = segments
                .iter()
                .find(|segment| segment.text == "left")
                .expect("left word");
            let right = segments
                .iter()
                .find(|segment| segment.text == "right")
                .expect("right word");
            assert_eq!(left.local_label, "SPK_02");
            assert_eq!(right.local_label, "SPK_03");
            assert!(
                segments
                    .iter()
                    .any(|segment| segment.local_label == "SPK_01")
            );

            let event = HistoryRepo::list_by_meeting_speaker(conn, &source.id, 10)?
                .into_iter()
                .find(|event| event.action == HistoryAction::SplitCluster)
                .expect("split history");
            assert_eq!(event.payload["source_id"], source.id);
            assert_eq!(event.payload["new_ids"], json!(outcome.new_ids));
            assert_eq!(
                event.payload["ranges"],
                json!([{"start_ms": 0, "end_ms": 10_000}, {"start_ms": 10_000, "end_ms": 20_000}])
            );
            Ok(())
        })
        .expect("split stored");
    }

    #[test]
    fn split_fallback_segment_uses_largest_overlap() {
        let db = db_with_meeting();
        add_cluster(&db, "SPK_00", vec![range(0, 10_000), range(10_000, 20_000)]);
        add_cluster(&db, "SPK_01", vec![range(20_000, 30_000)]);
        add_segment(&db, "SPK_00", 8_000, 13_000, vec![]);

        let plan = plan_with_two_ranges(&db);
        apply_split(&db, &plan, &[embedding(), embedding()], LATER).expect("split");
        db.with_conn(|conn| {
            let segments = SegmentsRepo::list_by_meeting(conn, MEETING)?;
            assert_eq!(segments.len(), 1);
            assert_eq!(segments[0].local_label, "SPK_03");
            assert_eq!(segments[0].start_ms, 8_000);
            assert_eq!(segments[0].end_ms, 13_000);
            Ok(())
        })
        .expect("fallback");
    }

    #[test]
    fn split_rejects_bad_embeddings_and_changed_cluster() {
        let db = db_with_meeting();
        add_cluster(&db, "SPK_00", vec![range(0, 10_000), range(10_000, 20_000)]);
        let plan = plan_with_two_ranges(&db);

        assert!(matches!(
            apply_split(&db, &plan, &[embedding()], LATER),
            Err(IdentityError::InvalidSplitRanges)
        ));
        let mut bad = embedding();
        bad.dim = 3;
        assert!(matches!(
            apply_split(&db, &plan, &[bad, embedding()], LATER),
            Err(IdentityError::ModelMismatch)
        ));
        let mut bad = embedding();
        bad.quality = 1.5;
        assert!(matches!(
            apply_split(&db, &plan, &[bad, embedding()], LATER),
            Err(IdentityError::InvalidDiarization(_))
        ));
        let mut bad = embedding();
        bad.samples = 0;
        assert!(matches!(
            apply_split(&db, &plan, &[bad, embedding()], LATER),
            Err(IdentityError::InvalidDiarization(_))
        ));

        let mut changed = plan.clone();
        changed.source_turns = vec![range(0, 19_999), range(19_999, 20_000)];
        assert!(matches!(
            apply_split(&db, &changed, &[embedding(), embedding()], LATER),
            Err(IdentityError::SpeakerChanged)
        ));
    }

    #[test]
    fn split_does_not_create_people_or_profiles() {
        let db = db_with_meeting();
        add_cluster(&db, "SPK_00", vec![range(0, 10_000), range(10_000, 20_000)]);
        let plan = plan_with_two_ranges(&db);
        let outcome = apply_split(&db, &plan, &[embedding(), embedding()], LATER).expect("split");
        assert!(outcome.new_ids.len() == 2);
        db.with_conn(|conn| {
            assert!(PeopleRepo::list(conn, false)?.is_empty());
            assert!(VoiceProfilesRepo::list_all(conn)?.is_empty());
            Ok(())
        })
        .expect("no people");
    }

    #[test]
    fn split_is_blocked_by_an_active_job() {
        let db = db_with_meeting();
        add_cluster(&db, "SPK_00", vec![range(0, 10_000), range(10_000, 20_000)]);
        let plan = plan_with_two_ranges(&db);
        db.with_conn(|conn| {
            JobsRepo::create(
                conn,
                &crate::db::jobs::NewJob {
                    meeting_id: Some(MEETING.to_string()),
                    job_type: "pipeline".to_string(),
                    status: crate::db::models::JobStatus::Pending,
                    progress: 0.0,
                    error: None,
                    attempts: 0,
                    next_retry_at: None,
                    created_at: AT.to_string(),
                },
            )
        })
        .expect("job");
        assert!(matches!(
            apply_split(&db, &plan, &[embedding(), embedding()], LATER),
            Err(IdentityError::MeetingBusy)
        ));
    }

    #[test]
    fn unmatch_rejects_a_linked_cluster_without_touching_people() {
        let db = db_with_meeting();
        let (person_id, profile_id) = add_person_and_profile(&db, vec![1.0, 0.0], 60_000);
        let cluster_id = db
            .with_conn(|conn| {
                let cluster = MeetingSpeakersRepo::create(
                    conn,
                    &new_cluster("SPK_00", vec![range(0, 10_000)], 0.9),
                )?;
                MeetingSpeakersRepo::update_link_in(
                    conn,
                    &cluster.id,
                    &crate::db::meeting_speakers::SpeakerLinkUpdate {
                        profile_id: Some(profile_id.clone()),
                        person_id: Some(person_id.clone()),
                        confidence: Some(0.9),
                        runner_up: Some(0.1),
                        margin: Some(0.8),
                        candidates: vec![Candidate {
                            person_id: person_id.clone(),
                            profile_id: profile_id.clone(),
                            score: 0.9,
                        }],
                        status: SpeakerStatus::Auto,
                        link_source: Some(LinkSource::Auto),
                        updated_at: AT.to_string(),
                    },
                    None,
                )?;
                Ok(cluster.id)
            })
            .expect("cluster");

        let outcome = unmatch_cluster(&db, MEETING, "SPK_00", LATER).expect("unmatch");
        assert_eq!(outcome.previous_person_id, person_id);
        assert_eq!(
            outcome.previous_profile_id.as_deref(),
            Some(profile_id.as_str())
        );

        db.with_conn(|conn| {
            let cluster = MeetingSpeakersRepo::get(conn, &cluster_id)?.expect("cluster");
            assert_eq!(cluster.status, SpeakerStatus::Rejected);
            assert_eq!(cluster.link_source, Some(LinkSource::User));
            assert!(cluster.person_id.is_none());
            assert!(cluster.profile_id.is_none());
            assert!(cluster.confidence.is_none());
            assert!(cluster.runner_up.is_none());
            assert!(cluster.margin.is_none());
            assert!(cluster.candidates.is_empty());

            assert!(PeopleRepo::get(conn, &person_id)?.is_some());
            assert!(VoiceProfilesRepo::get(conn, &profile_id)?.is_some());
            Ok(())
        })
        .expect("unmatch stored");

        let event = history(&db)
            .into_iter()
            .find(|event| event.action == HistoryAction::Unmatch)
            .expect("unmatch history");
        assert_eq!(event.person_id.as_deref(), Some(person_id.as_str()));
        assert_eq!(
            event.payload,
            json!({
                "previous_person_id": person_id,
                "previous_profile_id": profile_id,
                "previous_confidence": 0.9,
                "reason": "user_rejected",
            })
        );
    }

    #[test]
    fn repeated_unmatch_and_unlinked_clusters_are_rejected() {
        let db = db_with_meeting();
        let (person_id, profile_id) = add_person_and_profile(&db, vec![1.0, 0.0], 60_000);
        db.with_conn(|conn| {
            let cluster = MeetingSpeakersRepo::create(
                conn,
                &new_cluster("SPK_00", vec![range(0, 10_000)], 0.9),
            )?;
            MeetingSpeakersRepo::update_link_in(
                conn,
                &cluster.id,
                &crate::db::meeting_speakers::SpeakerLinkUpdate {
                    profile_id: Some(profile_id),
                    person_id: Some(person_id),
                    confidence: Some(0.9),
                    runner_up: None,
                    margin: None,
                    candidates: Vec::new(),
                    status: SpeakerStatus::Confirmed,
                    link_source: Some(LinkSource::User),
                    updated_at: AT.to_string(),
                },
                None,
            )?;
            Ok(())
        })
        .expect("linked");

        unmatch_cluster(&db, MEETING, "SPK_00", LATER).expect("first");
        assert!(matches!(
            unmatch_cluster(&db, MEETING, "SPK_00", LATER),
            Err(IdentityError::SpeakerNotLinked)
        ));

        add_cluster(&db, "SPK_01", vec![range(0, 10_000)]);
        assert!(matches!(
            unmatch_cluster(&db, MEETING, "SPK_01", LATER),
            Err(IdentityError::SpeakerNotLinked)
        ));
    }

    #[test]
    fn unmatch_does_not_change_segments() {
        let db = db_with_meeting();
        let (person_id, profile_id) = add_person_and_profile(&db, vec![1.0, 0.0], 60_000);
        db.with_conn(|conn| {
            let cluster = MeetingSpeakersRepo::create(
                conn,
                &new_cluster("SPK_00", vec![range(0, 10_000)], 0.9),
            )?;
            MeetingSpeakersRepo::update_link_in(
                conn,
                &cluster.id,
                &crate::db::meeting_speakers::SpeakerLinkUpdate {
                    profile_id: Some(profile_id),
                    person_id: Some(person_id),
                    confidence: Some(0.9),
                    runner_up: None,
                    margin: None,
                    candidates: Vec::new(),
                    status: SpeakerStatus::New,
                    link_source: Some(LinkSource::User),
                    updated_at: AT.to_string(),
                },
                None,
            )?;
            Ok(())
        })
        .expect("linked");
        add_segment(&db, "SPK_00", 0, 10_000, vec![]);

        unmatch_cluster(&db, MEETING, "SPK_00", LATER).expect("unmatch");
        db.with_conn(|conn| {
            let segments = SegmentsRepo::list_by_meeting(conn, MEETING)?;
            assert_eq!(segments.len(), 1);
            assert_eq!(segments[0].local_label, "SPK_00");
            Ok(())
        })
        .expect("segments");
    }

    #[test]
    fn unmatch_is_blocked_by_an_active_job() {
        let db = db_with_meeting();
        let (person_id, profile_id) = add_person_and_profile(&db, vec![1.0, 0.0], 60_000);
        db.with_conn(|conn| {
            let cluster = MeetingSpeakersRepo::create(
                conn,
                &new_cluster("SPK_00", vec![range(0, 10_000)], 0.9),
            )?;
            MeetingSpeakersRepo::update_link_in(
                conn,
                &cluster.id,
                &crate::db::meeting_speakers::SpeakerLinkUpdate {
                    profile_id: Some(profile_id),
                    person_id: Some(person_id),
                    confidence: Some(0.9),
                    runner_up: None,
                    margin: None,
                    candidates: Vec::new(),
                    status: SpeakerStatus::Auto,
                    link_source: Some(LinkSource::Auto),
                    updated_at: AT.to_string(),
                },
                None,
            )?;
            JobsRepo::create(
                conn,
                &crate::db::jobs::NewJob {
                    meeting_id: Some(MEETING.to_string()),
                    job_type: "pipeline".to_string(),
                    status: crate::db::models::JobStatus::Running,
                    progress: 0.5,
                    error: None,
                    attempts: 1,
                    next_retry_at: None,
                    created_at: AT.to_string(),
                },
            )?;
            Ok(())
        })
        .expect("setup");
        assert!(matches!(
            unmatch_cluster(&db, MEETING, "SPK_00", LATER),
            Err(IdentityError::MeetingBusy)
        ));
    }
}
