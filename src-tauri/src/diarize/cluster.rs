use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use crate::db::models::TimeRange;

use super::config::DiarizeConfig;
use super::embed::Embedder;
use super::error::{DiarizeError, DiarizeResult};
use super::segment::SegmentSpan;
use super::wav::{WavAudio, center_crop, ms_to_samples};
use super::{Cluster, Turn};

pub const UNKNOWN_LABEL: &str = "SPK_UNKNOWN";
const UNKNOWN_CLUSTER: usize = usize::MAX;
const MIN_FALLBACK_MS: i64 = 400;

/// Cluster exclusive segments and assign the remaining spans to the nearest
/// centroid. Returns the meeting turns and clusters; no IDs are allocated.
pub fn cluster_spans(
    spans: &[SegmentSpan],
    audio: &WavAudio,
    embedder: &mut dyn Embedder,
    config: &DiarizeConfig,
) -> DiarizeResult<(Vec<Turn>, Vec<Cluster>)> {
    let dim = embedder.dim();
    let mut embeddings: Vec<Vec<f32>> = Vec::new();
    let mut weights: Vec<f64> = Vec::new();
    let mut owners: Vec<usize> = Vec::new();

    for (index, span) in spans.iter().enumerate() {
        if span.mixed || span.duration_ms() < config.min_embed_ms {
            continue;
        }
        let Some(samples) = span_samples(audio, span) else {
            continue;
        };
        let crop = center_crop(samples, config.embed_window_ms);
        let embedding = embedder.embed(&crop)?;
        if embedding.len() != dim {
            return Err(DiarizeError::ModelMismatch(format!(
                "the embedding model returned {} values, expected {}",
                embedding.len(),
                dim
            )));
        }
        embeddings.push(embedding);
        weights.push(span.duration_ms() as f64);
        owners.push(index);
    }

    let labels = agglomerative(&embeddings, config.cluster_threshold);
    let mut assigned: Vec<usize> = vec![UNKNOWN_CLUSTER; spans.len()];
    for (owner, label) in owners.iter().zip(labels.iter()) {
        assigned[*owner] = *label;
    }

    let mut centroids = BTreeMap::new();
    for label in 0..labels.iter().copied().max().map_or(0, |max| max + 1) {
        let members: Vec<usize> = labels
            .iter()
            .enumerate()
            .filter_map(|(index, value)| (*value == label).then_some(index))
            .collect();
        if members.is_empty() {
            continue;
        }
        let member_embeddings: Vec<Vec<f32>> = members
            .iter()
            .map(|index| embeddings[*index].clone())
            .collect();
        let member_weights: Vec<f64> = members.iter().map(|index| weights[*index]).collect();
        centroids.insert(label, weighted_mean(&member_embeddings, &member_weights));
    }

    let mut unknown: Vec<(Vec<f32>, f64)> = Vec::new();
    for (index, span) in spans.iter().enumerate() {
        if assigned[index] != UNKNOWN_CLUSTER {
            continue;
        }
        if centroids.is_empty() || span.duration_ms() < MIN_FALLBACK_MS {
            continue;
        }
        let Some(samples) = span_samples(audio, span) else {
            continue;
        };
        let crop = center_crop(samples, config.assign_window_ms);
        let embedding = embedder.embed(&crop)?;
        if embedding.len() != dim {
            return Err(DiarizeError::ModelMismatch(format!(
                "the embedding model returned {} values, expected {}",
                embedding.len(),
                dim
            )));
        }

        let mut best_label = None;
        let mut best_score = f32::NEG_INFINITY;
        for (label, centroid) in &centroids {
            let score = cosine(&embedding, centroid);
            if score > best_score {
                best_score = score;
                best_label = Some(*label);
            }
        }

        if let Some(label) = best_label
            && best_score >= config.assign_threshold
        {
            assigned[index] = label;
            continue;
        }
        unknown.push((embedding, span.duration_ms() as f64));
    }

    let mut qualities: HashMap<usize, f64> = HashMap::new();
    for (index, label) in labels.iter().enumerate() {
        let Some(centroid) = centroids.get(label) else {
            continue;
        };
        let score = cosine(&embeddings[index], centroid) as f64;
        let entry = qualities.entry(*label).or_insert(0.0);
        *entry += score;
    }
    let counts = labels.iter().fold(HashMap::new(), |mut acc, label| {
        *acc.entry(*label).or_insert(0_usize) += 1;
        acc
    });
    for (label, count) in &counts {
        if let Some(total) = qualities.get_mut(label) {
            *total /= *count as f64;
        }
    }

    let unknown_centroid = if unknown.is_empty() {
        vec![0.0; dim]
    } else {
        let unknown_embeddings: Vec<Vec<f32>> = unknown
            .iter()
            .map(|(embedding, _)| embedding.clone())
            .collect();
        let unknown_weights: Vec<f64> = unknown.iter().map(|(_, weight)| *weight).collect();
        weighted_mean(&unknown_embeddings, &unknown_weights)
    };

    let mut turns_by_label: BTreeMap<usize, Vec<TimeRange>> = BTreeMap::new();
    for (index, label) in assigned.iter().enumerate() {
        let span = &spans[index];
        turns_by_label.entry(*label).or_default().push(TimeRange {
            start_ms: span.start_ms,
            end_ms: span.end_ms,
        });
    }

    struct Entry {
        raw_label: usize,
        turns: Vec<TimeRange>,
        speech_ms: i64,
        embedding: Vec<f32>,
        quality: f64,
        samples: i64,
    }

    let mut known_entries: Vec<Entry> = Vec::new();
    let mut unknown_entry: Option<Entry> = None;
    for (label, ranges) in &turns_by_label {
        let turns = merge_ranges(ranges.clone());
        if turns.is_empty() {
            continue;
        }
        let speech_ms = turns
            .iter()
            .map(|range| range.end_ms - range.start_ms)
            .sum();
        let (embedding, quality, samples) = if *label == UNKNOWN_CLUSTER {
            (unknown_centroid.clone(), 0.0, unknown.len() as i64)
        } else {
            (
                centroids
                    .get(label)
                    .cloned()
                    .unwrap_or_else(|| vec![0.0; dim]),
                qualities.get(label).copied().unwrap_or(0.0),
                counts.get(label).copied().unwrap_or(0) as i64,
            )
        };
        let entry = Entry {
            raw_label: *label,
            turns,
            speech_ms,
            embedding,
            quality,
            samples,
        };
        if *label == UNKNOWN_CLUSTER {
            unknown_entry = Some(entry);
        } else {
            known_entries.push(entry);
        }
    }

    // Deterministic labels: known clusters by their first turn, unknown last.
    known_entries.sort_by(|left, right| {
        left.turns[0]
            .start_ms
            .cmp(&right.turns[0].start_ms)
            .then(left.speech_ms.cmp(&right.speech_ms))
            .then(left.raw_label.cmp(&right.raw_label))
    });

    let mut label_of_raw: HashMap<usize, String> = HashMap::new();
    let mut clusters: Vec<Cluster> = Vec::with_capacity(known_entries.len() + 1);
    for (index, entry) in known_entries.into_iter().enumerate() {
        let local_label = format!("SPK_{index:02}");
        label_of_raw.insert(entry.raw_label, local_label.clone());
        clusters.push(Cluster {
            local_label,
            turns: entry.turns,
            exclusive_turns: Vec::new(),
            active_turns: Vec::new(),
            speech_ms: entry.speech_ms,
            embedding: entry.embedding,
            dim,
            quality: entry.quality,
            samples: entry.samples,
        });
    }
    if let Some(entry) = unknown_entry {
        clusters.push(Cluster {
            local_label: UNKNOWN_LABEL.to_string(),
            turns: entry.turns,
            exclusive_turns: Vec::new(),
            active_turns: Vec::new(),
            speech_ms: entry.speech_ms,
            embedding: entry.embedding,
            dim,
            quality: 0.0,
            samples: entry.samples,
        });
    }

    let mut turns: Vec<Turn> = spans
        .iter()
        .enumerate()
        .map(|(index, span)| Turn {
            start_ms: span.start_ms,
            end_ms: span.end_ms,
            local_label: match assigned[index] {
                UNKNOWN_CLUSTER => UNKNOWN_LABEL.to_string(),
                label => label_of_raw
                    .get(&label)
                    .cloned()
                    .unwrap_or_else(|| UNKNOWN_LABEL.to_string()),
            },
        })
        .collect();
    turns.sort_by(|left, right| {
        left.start_ms
            .cmp(&right.start_ms)
            .then(left.end_ms.cmp(&right.end_ms))
            .then(left.local_label.cmp(&right.local_label))
    });

    mark_short_windows(&mut clusters, audio, embedder, config)?;

    Ok((turns, clusters))
}

/// Fill `exclusive_turns` and `active_turns` from short windows (UX-003).
///
/// Each window is embedded once and compared with every known centroid. The
/// best centroid marks the window as active; a close runner-up above the same
/// score threshold marks both clusters as active, which is how overlap is
/// detected. Only a confident lead makes the window exclusive to one cluster.
/// `SPK_UNKNOWN` has no centroid and therefore no short-window attribution.
pub(crate) fn mark_short_windows(
    clusters: &mut [Cluster],
    audio: &WavAudio,
    embedder: &mut dyn Embedder,
    config: &DiarizeConfig,
) -> DiarizeResult<()> {
    let known: Vec<(usize, Vec<f32>)> = clusters
        .iter()
        .enumerate()
        .filter(|(_, cluster)| {
            cluster.local_label != UNKNOWN_LABEL
                && !cluster.embedding.is_empty()
                && cluster.embedding.iter().any(|value| *value != 0.0)
        })
        .map(|(index, cluster)| (index, cluster.embedding.clone()))
        .collect();
    if known.is_empty() {
        return Ok(());
    }

    let mut windows: Vec<TimeRange> = Vec::new();
    for cluster in clusters.iter().filter(|cluster| {
        cluster.local_label != UNKNOWN_LABEL
            && !cluster.embedding.is_empty()
            && cluster.embedding.iter().any(|value| *value != 0.0)
    }) {
        windows.extend(short_windows(&cluster.turns, config));
    }
    windows.sort_by_key(|window| (window.start_ms, window.end_ms));
    windows.dedup();

    let mut exclusive: BTreeMap<usize, Vec<TimeRange>> = BTreeMap::new();
    let mut active: BTreeMap<usize, Vec<TimeRange>> = BTreeMap::new();

    for window in windows {
        let start = ms_to_samples(window.start_ms);
        let end = ms_to_samples(window.end_ms);
        if end <= start || end > audio.samples.len() {
            continue;
        }
        let samples = audio.samples_f32(start, end);
        let embedding = embedder.embed(&samples)?;

        let mut best: Option<(usize, f32)> = None;
        let mut second: Option<(usize, f32)> = None;
        for (index, centroid) in &known {
            let score = cosine(&embedding, centroid);
            match best {
                None => best = Some((*index, score)),
                Some((_, best_score)) if score > best_score => {
                    second = best;
                    best = Some((*index, score));
                }
                _ => {
                    if second.is_none_or(|(_, second_score)| score > second_score) {
                        second = Some((*index, score));
                    }
                }
            }
        }

        let Some((best_index, best_score)) = best else {
            continue;
        };
        if best_score < config.clean_min_score {
            continue;
        }
        active.entry(best_index).or_default().push(window);

        if let Some((second_index, second_score)) = second
            && second_score >= config.clean_min_score
        {
            let margin = best_score - second_score;
            if margin < config.overlap_margin {
                active.entry(second_index).or_default().push(window);
            }
            if margin >= config.clean_margin {
                exclusive.entry(best_index).or_default().push(window);
            }
        } else {
            exclusive.entry(best_index).or_default().push(window);
        }
    }

    for (index, ranges) in exclusive {
        clusters[index].exclusive_turns = merge_ranges(ranges);
    }
    for (index, ranges) in active {
        clusters[index].active_turns = merge_ranges(ranges);
    }
    Ok(())
}

fn short_windows(turns: &[TimeRange], config: &DiarizeConfig) -> Vec<TimeRange> {
    let edge = config.clean_edge_ms.max(0);
    let min_ms = config.clean_min_ms;
    let mut windows = Vec::new();
    for turn in turns {
        let start_limit = turn.start_ms.saturating_add(edge);
        let end_limit = turn.end_ms.saturating_sub(edge);
        if end_limit - start_limit < min_ms {
            continue;
        }
        let mut start = start_limit;
        loop {
            let end = (start + config.clean_window_ms).min(end_limit);
            if end - start >= min_ms {
                windows.push(TimeRange {
                    start_ms: start,
                    end_ms: end,
                });
            }
            if end >= end_limit {
                break;
            }
            start += config.clean_hop_ms;
        }
    }
    windows
}

fn span_samples<'a>(audio: &'a WavAudio, span: &SegmentSpan) -> Option<&'a [i16]> {
    let start = ms_to_samples(span.start_ms).min(audio.samples.len());
    let end = ms_to_samples(span.end_ms).min(audio.samples.len());
    (end > start).then_some(&audio.samples[start..end])
}

pub(crate) fn merge_ranges(ranges: Vec<TimeRange>) -> Vec<TimeRange> {
    let mut sorted = ranges;
    sorted.sort_by_key(|range| (range.start_ms, range.end_ms));
    let mut merged: Vec<TimeRange> = Vec::new();
    for range in sorted {
        match merged.last_mut() {
            Some(last) if range.start_ms <= last.end_ms => {
                last.end_ms = last.end_ms.max(range.end_ms);
            }
            _ => merged.push(range),
        }
    }
    merged
}

pub(crate) fn weighted_mean(embeddings: &[Vec<f32>], weights: &[f64]) -> Vec<f32> {
    let Some(first) = embeddings.first() else {
        return Vec::new();
    };
    let dim = first.len();
    let mut mean = vec![0.0_f64; dim];
    let mut total = 0.0_f64;
    for (embedding, weight) in embeddings.iter().zip(weights.iter()) {
        if embedding.len() != dim {
            continue;
        }
        total += *weight;
        for (index, value) in embedding.iter().enumerate() {
            mean[index] += f64::from(*value) * *weight;
        }
    }
    if total <= 0.0 {
        return vec![0.0; dim];
    }
    let mut mean: Vec<f32> = mean
        .into_iter()
        .map(|value| (value / total) as f32)
        .collect();
    normalize(&mut mean);
    mean
}

fn normalize(vector: &mut [f32]) {
    let norm = vector
        .iter()
        .map(|value| f64::from(*value) * f64::from(*value))
        .sum::<f64>()
        .sqrt();
    if norm < 1e-9 {
        return;
    }
    let norm = norm as f32;
    for value in vector {
        *value /= norm;
    }
}

#[cfg(test)]
fn normalize_owned(mut vector: Vec<f32>) -> Vec<f32> {
    normalize(&mut vector);
    vector
}

pub(crate) fn cosine(left: &[f32], right: &[f32]) -> f32 {
    if left.len() != right.len() || left.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0_f64;
    let mut left_norm = 0.0_f64;
    let mut right_norm = 0.0_f64;
    for (a, b) in left.iter().zip(right.iter()) {
        dot += f64::from(*a) * f64::from(*b);
        left_norm += f64::from(*a) * f64::from(*a);
        right_norm += f64::from(*b) * f64::from(*b);
    }
    let denominator = left_norm.sqrt() * right_norm.sqrt();
    if denominator < 1e-12 {
        0.0
    } else {
        (dot / denominator) as f32
    }
}

fn cosine_distance(left: &[f32], right: &[f32]) -> f32 {
    (1.0 - cosine(left, right)).clamp(0.0, 2.0)
}

#[derive(Debug)]
struct HeapItem {
    distance: f32,
    left: usize,
    right: usize,
}

impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.distance.total_cmp(&other.distance) == Ordering::Equal
            && self.left == other.left
            && self.right == other.right
    }
}

impl Eq for HeapItem {}

impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .distance
            .total_cmp(&self.distance)
            .then_with(|| other.left.cmp(&self.left))
            .then_with(|| other.right.cmp(&self.right))
    }
}

impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Agglomerative clustering with average linkage on cosine distance.
///
/// Returns one cluster label per input embedding. Distances are kept in a full
/// matrix and stale heap entries are discarded; the number of segments per
/// meeting is in the hundreds, so this stays well inside the real-time budget.
pub(crate) fn agglomerative(embeddings: &[Vec<f32>], threshold: f32) -> Vec<usize> {
    let count = embeddings.len();
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![0];
    }

    let mut distances = vec![0.0_f32; count * count];
    let mut heap = BinaryHeap::new();
    for left in 0..count {
        for right in (left + 1)..count {
            let distance = cosine_distance(&embeddings[left], &embeddings[right]);
            distances[left * count + right] = distance;
            distances[right * count + left] = distance;
            if distance <= threshold {
                heap.push(HeapItem {
                    distance,
                    left,
                    right,
                });
            }
        }
    }

    let mut active = vec![true; count];
    let mut sizes = vec![1_usize; count];
    let mut parent: Vec<usize> = (0..count).collect();

    while let Some(item) = heap.pop() {
        let (left, right) = (item.left, item.right);
        if !active[left] || !active[right] {
            continue;
        }
        let current = distances[left * count + right];
        if (item.distance - current).abs() > 1e-4 {
            continue;
        }
        if current > threshold + 1e-6 {
            break;
        }

        let keep = left.min(right);
        let drop = left.max(right);
        let keep_size = sizes[keep] as f64;
        let drop_size = sizes[drop] as f64;

        parent[drop] = keep;
        active[drop] = false;
        sizes[keep] += sizes[drop];

        for other in 0..count {
            if !active[other] || other == keep {
                continue;
            }
            let distance = (keep_size * f64::from(distances[keep * count + other])
                + drop_size * f64::from(distances[drop * count + other]))
                / (keep_size + drop_size);
            let distance = distance as f32;
            distances[keep * count + other] = distance;
            distances[other * count + keep] = distance;
            if distance <= threshold {
                heap.push(HeapItem {
                    distance,
                    left: keep,
                    right: other,
                });
            }
        }
    }

    let mut roots = BTreeMap::new();
    let mut labels = Vec::with_capacity(count);
    for index in 0..count {
        let root = find(&mut parent, index);
        let next = roots.len();
        let label = *roots.entry(root).or_insert(next);
        labels.push(label);
    }
    labels
}

fn find(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vector(values: &[f32]) -> Vec<f32> {
        normalize_owned(values.to_vec())
    }

    #[test]
    fn separates_two_well_defined_groups() {
        let embeddings = vec![
            vector(&[1.0, 0.0, 0.0]),
            vector(&[0.99, 0.05, 0.0]),
            vector(&[0.0, 1.0, 0.0]),
            vector(&[0.03, 0.99, 0.0]),
        ];
        let labels = agglomerative(&embeddings, 0.5);
        assert_eq!(labels, vec![0, 0, 1, 1]);
    }

    #[test]
    fn merges_everything_below_the_threshold() {
        let embeddings = vec![
            vector(&[1.0, 0.0]),
            vector(&[0.9, 0.1]),
            vector(&[0.8, 0.2]),
        ];
        assert_eq!(agglomerative(&embeddings, 1.0), vec![0, 0, 0]);
    }

    #[test]
    fn singleton_and_empty_inputs_are_stable() {
        assert!(agglomerative(&[], 0.5).is_empty());
        assert_eq!(agglomerative(&[vector(&[1.0, 0.0])], 0.5), vec![0]);
    }

    #[test]
    fn merges_overlapping_and_adjacent_turns() {
        let ranges = vec![
            TimeRange {
                start_ms: 0,
                end_ms: 100,
            },
            TimeRange {
                start_ms: 50,
                end_ms: 200,
            },
            TimeRange {
                start_ms: 200,
                end_ms: 250,
            },
            TimeRange {
                start_ms: 300,
                end_ms: 400,
            },
        ];
        let merged = merge_ranges(ranges);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].start_ms, 0);
        assert_eq!(merged[0].end_ms, 250);
        assert_eq!(merged[1].start_ms, 300);
    }

    #[test]
    fn weighted_mean_is_normalized() {
        let mean = weighted_mean(&[vector(&[1.0, 0.0]), vector(&[0.0, 1.0])], &[1.0, 1.0]);
        assert!((cosine(&mean, &vector(&[1.0, 1.0])) - 1.0).abs() < 1e-5);
    }
}
