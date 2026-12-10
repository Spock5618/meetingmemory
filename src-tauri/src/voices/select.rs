//! Finding clean continuous windows of a cluster and choosing candidates.

use std::collections::BTreeMap;

use crate::db::models::{MeetingSpeaker, SpeakerStatus};

use super::manifest::VoiceExampleCategory;
use super::{EXAMPLE_MAX_MS, EXAMPLE_MIN_MS, EXCELLENT_MIN_QUALITY, GOOD_MIN_QUALITY};

/// A clean fragment proposed for storage, before a file is written.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub meeting_id: String,
    pub cluster_id: String,
    pub person_id: String,
    pub profile_id: Option<String>,
    pub category: VoiceExampleCategory,
    pub quality: f64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub model: String,
    pub model_version: String,
}

impl Candidate {
    pub fn duration_ms(&self) -> i64 {
        self.end_ms - self.start_ms
    }
}

/// Category thresholds from 2026-12-09: excellent `>= 0.75`, good
/// `0.55..0.75`, poor `< 0.55`. Values outside `0.0..=1.0` are invalid.
pub fn category_for_quality(quality: f64) -> Option<VoiceExampleCategory> {
    if !quality.is_finite() || !(0.0..=1.0).contains(&quality) {
        return None;
    }
    if quality >= EXCELLENT_MIN_QUALITY {
        Some(VoiceExampleCategory::Excellent)
    } else if quality >= GOOD_MIN_QUALITY {
        Some(VoiceExampleCategory::Good)
    } else {
        Some(VoiceExampleCategory::Poor)
    }
}

/// Longest part of the target cluster's turns without any overlapping speech
/// of another live cluster. A long part is cropped to the central 8 seconds.
/// Several short turns are never joined.
pub fn clean_window(target: &MeetingSpeaker, all: &[MeetingSpeaker]) -> Option<(i64, i64)> {
    let others: Vec<(i64, i64)> = all
        .iter()
        .filter(|cluster| {
            cluster.local_label != target.local_label && cluster.status != SpeakerStatus::Superseded
        })
        .flat_map(|cluster| {
            cluster
                .turns
                .iter()
                .map(|turn| (turn.start_ms, turn.end_ms))
        })
        .collect();

    let mut best: Option<(i64, i64)> = None;
    for turn in &target.turns {
        if turn.end_ms <= turn.start_ms {
            continue;
        }
        let mut pieces = vec![(turn.start_ms, turn.end_ms)];
        for (block_start, block_end) in &others {
            pieces = subtract(pieces, *block_start, *block_end);
        }
        for (start, end) in pieces {
            if end - start < EXAMPLE_MIN_MS {
                continue;
            }
            let is_longer = best.is_none_or(|(best_start, best_end)| {
                let length = end - start;
                let best_length = best_end - best_start;
                length > best_length || (length == best_length && start < best_start)
            });
            if is_longer {
                best = Some((start, end));
            }
        }
    }

    let (start, end) = best?;
    let length = end - start;
    if length <= EXAMPLE_MAX_MS {
        Some((start, end))
    } else {
        // Crop long speech from the middle so the fragment does not start or
        // end on a cut word.
        let start_ms = start + (length - EXAMPLE_MAX_MS) / 2;
        Some((start_ms, start_ms + EXAMPLE_MAX_MS))
    }
}

fn subtract(pieces: Vec<(i64, i64)>, block_start: i64, block_end: i64) -> Vec<(i64, i64)> {
    let mut result = Vec::new();
    for (start, end) in pieces {
        if block_end <= start || block_start >= end {
            result.push((start, end));
            continue;
        }
        if block_start > start {
            result.push((start, block_start.min(end)));
        }
        if block_end < end {
            result.push((block_end.max(start), end));
        }
    }
    result
}

/// Best candidate per category among the clusters of one person.
pub fn best_candidates(clusters: &[MeetingSpeaker], all: &[MeetingSpeaker]) -> Vec<Candidate> {
    let mut by_category: BTreeMap<VoiceExampleCategory, Candidate> = BTreeMap::new();
    for cluster in clusters {
        let Some(person_id) = cluster.person_id.as_deref() else {
            continue;
        };
        let Some(category) = category_for_quality(cluster.quality) else {
            continue;
        };
        let Some((start_ms, end_ms)) = clean_window(cluster, all) else {
            continue;
        };
        let candidate = Candidate {
            meeting_id: cluster.meeting_id.clone(),
            cluster_id: cluster.id.clone(),
            person_id: person_id.to_string(),
            profile_id: cluster.profile_id.clone(),
            category,
            quality: cluster.quality,
            start_ms,
            end_ms,
            model: cluster.model.clone(),
            model_version: cluster.model_version.clone(),
        };
        by_category
            .entry(category)
            .and_modify(|current| {
                if candidate_is_better(&candidate, current) {
                    *current = candidate.clone();
                }
            })
            .or_insert(candidate);
    }
    by_category.into_values().collect()
}

/// Quality first, then duration, then a stable tie-break. Diversity by source
/// profile is applied later against the person's existing examples.
pub fn candidate_is_better(candidate: &Candidate, current: &Candidate) -> bool {
    candidate
        .quality
        .total_cmp(&current.quality)
        .then_with(|| candidate.duration_ms().cmp(&current.duration_ms()))
        .then_with(|| current.cluster_id.cmp(&candidate.cluster_id))
        .is_gt()
}
