//! Post-processing of an over-clustered diarization result.
//!
//! The diarizer intentionally over-clusters (ADR 0001 §4). Two consequences on
//! real recordings are a long tail of 1–5 s fragments and 10–14 s fragments
//! that legally pass the speech-duration gate but still belong to one of the
//! main voices. The post-processing below fixes both without touching AHC, the
//! embedding model or the persisted schema:
//!
//! 1. main clusters (`speech_ms >= min_speech_ms`) with very similar centroids
//!    are merged while a clear margin to the next competing pair exists;
//! 2. the remaining short clusters are attached to a main cluster when their
//!    centroid is close enough and clearly closer than to every other main
//!    cluster; otherwise their turns fold into `SPK_UNKNOWN`.
//!
//! The centroid, `quality` and `dim` of a main cluster are never recomputed
//! when another cluster is merged into it or attached to it: the rule exists to
//! stop short/noisy fragments from polluting the profile centroid (ADR 0001
//! §8). Only turns, `speech_ms` and `samples` accumulate.

use std::collections::HashMap;

use super::cluster::{UNKNOWN_LABEL, cosine, merge_ranges};
use super::{Cluster, Diarization};
use crate::db::models::TimeRange;

/// Thresholds for the UX-010 post-processing.
///
/// They are plain Rust constants, not settings: no database key, DTO or UI
/// exists for them, and they are calibrated against the diagnostics fixture
/// set. The values are starting points; the AHC threshold stays at 0.5.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostProcessConfig {
    /// Minimum cosine between a short cluster centroid and a main cluster to
    /// attach the short cluster there.
    pub attach_threshold: f32,
    /// Minimum gap between the best and the second-best main cluster. Without
    /// it a fragment that is nearly equally close to two voices folds into
    /// `SPK_UNKNOWN` instead of guessing. With a single candidate the margin
    /// cannot be computed, so only the threshold decides.
    pub attach_margin: f32,
    /// Minimum cosine between two main cluster centroids to merge them.
    pub merge_threshold: f32,
    /// Minimum gap between the best merge pair and the next pair that shares
    /// one of its clusters. With a single pair only the threshold decides.
    pub merge_margin: f32,
}

impl Default for PostProcessConfig {
    fn default() -> Self {
        Self {
            attach_threshold: 0.60,
            attach_margin: 0.10,
            merge_threshold: 0.80,
            merge_margin: 0.10,
        }
    }
}

/// Aggregated effect of the post-processing, used only by the ignored
/// calibration test (`ux010_calibration`). Production callers use
/// [`apply_speech_gate`] and drop the report.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct PostProcessReport {
    /// Clusters before any post-processing.
    pub clusters_before: usize,
    /// Clusters after merging and attaching.
    pub clusters_after: usize,
    /// Non-unknown clusters below `min_speech_ms` before post-processing.
    pub short_clusters: usize,
    /// Short clusters attached to a main cluster.
    pub attached_clusters: usize,
    /// Speech duration carried by attached short clusters.
    pub attached_speech_ms: i64,
    /// Short clusters folded into `SPK_UNKNOWN`.
    pub unknown_clusters: usize,
    /// Main cluster pairs merged together.
    pub merged_pairs: usize,
    /// Cosine of every merged pair, in merge order.
    pub merged_similarities: Vec<f32>,
}

/// Fold short clusters into `SPK_UNKNOWN` and consolidate near-duplicate main
/// clusters, using the default [`PostProcessConfig`].
///
/// * main clusters are merged only when the pair similarity and the margin to
///   the next competing pair allow it; turns, `speech_ms` and `samples` are
///   summed, while the centroid, `quality` and `dim` of the larger cluster are
///   kept unchanged;
/// * short clusters are attached to the closest main cluster when the cosine
///   and the margin to the second candidate allow it; turns, `speech_ms` and
///   `samples` are moved to the target and the target centroid is not
///   recomputed;
/// * short clusters without a confident target keep their old behaviour: their
///   turns are relabelled `SPK_UNKNOWN` and appended to the unknown cluster
///   (overlapping ranges are merged), with `speech_ms` and `samples` summed;
/// * main clusters are renumbered `SPK_00`, `SPK_01`, … in deterministic order
///   (first turn start, then speech, then original label); `SPK_UNKNOWN` stays
///   last;
/// * `speech_ms` totals can exceed merged turn coverage when ranges overlap;
///   the turn list itself is never changed except for labels.
///
/// The function is a no-op for a non-positive threshold. It is idempotent: a
/// second call on its own output changes nothing.
pub fn apply_speech_gate(diarization: Diarization, min_speech_ms: i64) -> Diarization {
    apply_speech_gate_report(diarization, min_speech_ms, &PostProcessConfig::default()).0
}

/// Same as [`apply_speech_gate`], with explicit thresholds and a report.
pub(crate) fn apply_speech_gate_report(
    mut diarization: Diarization,
    min_speech_ms: i64,
    config: &PostProcessConfig,
) -> (Diarization, PostProcessReport) {
    let mut report = PostProcessReport {
        clusters_before: diarization.clusters.len(),
        clusters_after: diarization.clusters.len(),
        ..PostProcessReport::default()
    };
    if min_speech_ms <= 0 || diarization.clusters.is_empty() {
        return (diarization, report);
    }

    let clusters = std::mem::take(&mut diarization.clusters);
    let mut unknown: Option<Cluster> = None;
    let mut kept: Vec<Entry> = Vec::with_capacity(clusters.len());
    let mut short: Vec<Entry> = Vec::new();

    for cluster in clusters {
        if cluster.local_label == UNKNOWN_LABEL {
            unknown = Some(cluster);
        } else if cluster.speech_ms < min_speech_ms {
            report.short_clusters += 1;
            short.push(Entry::from(cluster));
        } else {
            kept.push(Entry::from(cluster));
        }
    }

    let mut kept = merge_similar_main(kept, config, &mut report);

    let mut folded_turns: Vec<TimeRange> = Vec::new();
    let mut folded_speech_ms = 0_i64;
    let mut folded_samples = 0_i64;
    for entry in short {
        if attach_short(&entry, &mut kept, config) {
            report.attached_clusters += 1;
            report.attached_speech_ms += entry.speech_ms;
        } else {
            report.unknown_clusters += 1;
            folded_speech_ms += entry.speech_ms;
            folded_samples += entry.samples;
            folded_turns.extend(entry.turns);
        }
    }

    // Deterministic labels: main clusters by their first turn, then by speech,
    // then by the original label. Renumbering is stable under a second call
    // because the current labels already follow this order.
    kept.sort_by(|left, right| {
        left.first_start()
            .cmp(&right.first_start())
            .then(left.speech_ms.cmp(&right.speech_ms))
            .then_with(|| left.origins[0].cmp(&right.origins[0]))
    });

    let mut remap: HashMap<String, String> = HashMap::with_capacity(kept.len());
    let mut clusters: Vec<Cluster> = Vec::with_capacity(kept.len() + 1);
    for (index, entry) in kept.into_iter().enumerate() {
        let label = format!("SPK_{index:02}");
        for origin in &entry.origins {
            remap.insert(origin.clone(), label.clone());
        }
        clusters.push(Cluster {
            local_label: label,
            turns: entry.turns,
            speech_ms: entry.speech_ms,
            embedding: entry.embedding,
            dim: entry.dim,
            quality: entry.quality,
            samples: entry.samples,
            exclusive_turns: Vec::new(),
            active_turns: Vec::new(),
        });
    }

    if unknown.is_some() || folded_speech_ms > 0 || folded_samples > 0 || !folded_turns.is_empty() {
        let dim = diarization.model.dim;
        let mut entry = unknown.unwrap_or_else(|| Cluster {
            local_label: UNKNOWN_LABEL.to_string(),
            turns: Vec::new(),
            speech_ms: 0,
            embedding: vec![0.0; dim],
            dim,
            quality: 0.0,
            samples: 0,
            exclusive_turns: Vec::new(),
            active_turns: Vec::new(),
        });
        entry.speech_ms += folded_speech_ms;
        entry.samples += folded_samples;
        if !folded_turns.is_empty() {
            let mut ranges = std::mem::take(&mut entry.turns);
            ranges.extend(folded_turns);
            entry.turns = merge_ranges(ranges);
        }
        clusters.push(entry);
    }

    for turn in &mut diarization.turns {
        turn.local_label = remap
            .get(&turn.local_label)
            .cloned()
            .unwrap_or_else(|| UNKNOWN_LABEL.to_string());
    }

    report.clusters_after = clusters.len();
    diarization.clusters = clusters;
    diarization.stats.clusters = diarization.clusters.len();
    (diarization, report)
}

/// One cluster while post-processing runs. `origins` keeps every original
/// label merged into this entry so turns can be relabelled in one pass.
struct Entry {
    origins: Vec<String>,
    turns: Vec<TimeRange>,
    speech_ms: i64,
    embedding: Vec<f32>,
    dim: usize,
    quality: f64,
    samples: i64,
}

impl Entry {
    fn from(cluster: Cluster) -> Self {
        Self {
            origins: vec![cluster.local_label],
            turns: cluster.turns,
            speech_ms: cluster.speech_ms,
            embedding: cluster.embedding,
            dim: cluster.dim,
            quality: cluster.quality,
            samples: cluster.samples,
        }
    }

    fn first_start(&self) -> i64 {
        self.turns.first().map_or(i64::MAX, |turn| turn.start_ms)
    }
}

/// A pair of main clusters and their centroid cosine.
struct Pair {
    similarity: f32,
    left: usize,
    right: usize,
}

/// Merge main clusters pairwise until no pair clears both the threshold and
/// the margin to the next competing pair.
///
/// The margin of a pair is measured against the most similar other pair that
/// shares one of its clusters; when no such pair exists the threshold alone
/// decides. That prevents a tie between two voices from being resolved
/// silently, while an unrelated high-similarity pair elsewhere does not block
/// an otherwise clear merge.
///
/// Every iteration recomputes all pairwise cosines in one pass (O(n² · dim));
/// merges are rare, so the code favours clarity over an incremental heap. On
/// real meetings n is at most a few dozen clusters (≤ ~50) and this cost is
/// negligible next to ONNX inference.
fn merge_similar_main(
    mut kept: Vec<Entry>,
    config: &PostProcessConfig,
    report: &mut PostProcessReport,
) -> Vec<Entry> {
    loop {
        let mut pairs: Vec<Pair> = Vec::new();
        for left in 0..kept.len() {
            for right in left + 1..kept.len() {
                let similarity = cosine(&kept[left].embedding, &kept[right].embedding);
                if similarity >= config.merge_threshold {
                    pairs.push(Pair {
                        similarity,
                        left,
                        right,
                    });
                }
            }
        }
        pairs.sort_by(|a, b| {
            b.similarity
                .total_cmp(&a.similarity)
                .then_with(|| a.left.cmp(&b.left))
                .then_with(|| a.right.cmp(&b.right))
        });

        let mut chosen: Option<Pair> = None;
        for pair in &pairs {
            let mut runner_up: Option<f32> = None;
            for other in &pairs {
                if (other.left, other.right) == (pair.left, pair.right) {
                    continue;
                }
                let shares_member = other.left == pair.left
                    || other.left == pair.right
                    || other.right == pair.left
                    || other.right == pair.right;
                if shares_member {
                    runner_up = Some(
                        runner_up.map_or(other.similarity, |value| value.max(other.similarity)),
                    );
                }
            }
            if let Some(runner_up) = runner_up
                && pair.similarity - runner_up < config.merge_margin
            {
                continue;
            }
            chosen = Some(Pair {
                similarity: pair.similarity,
                left: pair.left,
                right: pair.right,
            });
            break;
        }

        let Some(pair) = chosen else {
            break;
        };
        report.merged_pairs += 1;
        report.merged_similarities.push(pair.similarity);

        let Pair { left, right, .. } = pair;
        // The larger cluster lends its centroid and quality; the profile must
        // not be polluted by the smaller fragment (ADR 0001 §8).
        if kept[right].speech_ms > kept[left].speech_ms {
            kept[left].embedding = std::mem::take(&mut kept[right].embedding);
            kept[left].dim = kept[right].dim;
            kept[left].quality = kept[right].quality;
        }
        kept[left].speech_ms += kept[right].speech_ms;
        kept[left].samples += kept[right].samples;
        let mut ranges = std::mem::take(&mut kept[left].turns);
        ranges.append(&mut kept[right].turns);
        kept[left].turns = merge_ranges(ranges);
        let mut origins = std::mem::take(&mut kept[right].origins);
        kept[left].origins.append(&mut origins);
        kept.remove(right);
    }
    kept
}

/// Attach `short` to the best main cluster when the cosine and the margin
/// allow it. On success turns, `speech_ms` and `samples` move to the target;
/// the target centroid, quality and dim stay untouched.
fn attach_short(short: &Entry, kept: &mut [Entry], config: &PostProcessConfig) -> bool {
    let mut best: Option<(f32, usize)> = None;
    let mut second: Option<f32> = None;
    for (index, entry) in kept.iter().enumerate() {
        let similarity = cosine(&short.embedding, &entry.embedding);
        match best {
            None => best = Some((similarity, index)),
            Some((current, _)) if similarity > current => {
                second = Some(second.map_or(current, |value| value.max(current)));
                best = Some((similarity, index));
            }
            Some(_) => second = Some(second.map_or(similarity, |value| value.max(similarity))),
        }
    }

    let Some((score, index)) = best else {
        return false;
    };
    if score < config.attach_threshold {
        return false;
    }
    // A single candidate leaves nothing to compare against: the threshold
    // alone decides, the same rule the registry uses for a missing runner-up.
    if let Some(second) = second
        && score - second < config.attach_margin
    {
        return false;
    }

    let target = &mut kept[index];
    target.speech_ms += short.speech_ms;
    target.samples += short.samples;
    let mut ranges = std::mem::take(&mut target.turns);
    ranges.extend(short.turns.iter().copied());
    target.turns = merge_ranges(ranges);
    target.origins.extend(short.origins.iter().cloned());
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diarize::{DiarizationModel, DiarizationStats, Turn};

    fn range(start_ms: i64, end_ms: i64) -> TimeRange {
        TimeRange { start_ms, end_ms }
    }

    fn cluster(label: &str, speech_ms: i64, start_ms: i64, end_ms: i64) -> Cluster {
        cluster_with(label, speech_ms, start_ms, end_ms, vec![1.0, 0.0])
    }

    fn cluster_with(
        label: &str,
        speech_ms: i64,
        start_ms: i64,
        end_ms: i64,
        embedding: Vec<f32>,
    ) -> Cluster {
        Cluster {
            local_label: label.to_string(),
            turns: vec![range(start_ms, end_ms)],
            exclusive_turns: Vec::new(),
            active_turns: Vec::new(),
            speech_ms,
            dim: embedding.len(),
            embedding,
            quality: 0.9,
            samples: 2,
        }
    }

    fn diarization(clusters: Vec<Cluster>, turns: Vec<Turn>) -> Diarization {
        let stats = DiarizationStats {
            duration_ms: 60_000,
            segments: turns.len(),
            clusters: clusters.len(),
            segmentation_ms: 0,
            clustering_ms: 0,
            total_ms: 0,
        };
        Diarization {
            duration_ms: 60_000,
            turns,
            clusters,
            model: DiarizationModel {
                segmentation_model: "synthetic-segmentation".to_string(),
                embedding_model: "synthetic-embedding".to_string(),
                model_version: "1".to_string(),
                dim: 2,
            },
            stats,
        }
    }

    fn turn(start_ms: i64, end_ms: i64, label: &str) -> Turn {
        Turn {
            start_ms,
            end_ms,
            local_label: label.to_string(),
        }
    }

    /// A 2-D unit vector with the given cosine to `[1, 0]`, placed in the
    /// upper half-plane.
    fn at_cosine(value: f32) -> Vec<f32> {
        let sine = (1.0 - value * value).sqrt();
        vec![value, sine]
    }

    #[test]
    fn folds_short_clusters_and_keeps_totals() {
        let input = diarization(
            vec![
                cluster("SPK_00", 20_000, 0, 20_000),
                cluster_with("SPK_01", 9_999, 20_000, 29_999, at_cosine(0.707)),
                cluster_with("SPK_02", 10_000, 30_000, 40_000, vec![0.0, 1.0]),
                cluster(UNKNOWN_LABEL, 500, 40_500, 41_000),
            ],
            vec![
                turn(0, 20_000, "SPK_00"),
                turn(20_000, 29_999, "SPK_01"),
                turn(30_000, 40_000, "SPK_02"),
                turn(40_500, 41_000, UNKNOWN_LABEL),
            ],
        );
        let speech_before: i64 = input.clusters.iter().map(|cluster| cluster.speech_ms).sum();
        let samples_before: i64 = input.clusters.iter().map(|cluster| cluster.samples).sum();

        let gated = apply_speech_gate(input, 10_000);

        let labels: Vec<&str> = gated
            .clusters
            .iter()
            .map(|cluster| cluster.local_label.as_str())
            .collect();
        assert_eq!(labels, vec!["SPK_00", "SPK_01", UNKNOWN_LABEL]);
        assert_eq!(gated.stats.clusters, 3);

        let unknown = gated
            .clusters
            .last()
            .expect("unknown cluster must stay last");
        assert_eq!(unknown.local_label, UNKNOWN_LABEL);
        assert_eq!(unknown.speech_ms, 10_499);
        assert_eq!(unknown.samples, 4);
        assert_eq!(
            unknown.turns,
            vec![range(20_000, 29_999), range(40_500, 41_000)]
        );

        let speech_after: i64 = gated.clusters.iter().map(|cluster| cluster.speech_ms).sum();
        let samples_after: i64 = gated.clusters.iter().map(|cluster| cluster.samples).sum();
        assert_eq!(speech_after, speech_before);
        assert_eq!(samples_after, samples_before);

        let turns: Vec<(i64, i64, &str)> = gated
            .turns
            .iter()
            .map(|turn| (turn.start_ms, turn.end_ms, turn.local_label.as_str()))
            .collect();
        assert_eq!(
            turns,
            vec![
                (0, 20_000, "SPK_00"),
                (20_000, 29_999, UNKNOWN_LABEL),
                (30_000, 40_000, "SPK_01"),
                (40_500, 41_000, UNKNOWN_LABEL),
            ]
        );
    }

    #[test]
    fn cluster_exactly_at_the_threshold_stays_a_speaker() {
        let gated = apply_speech_gate(
            diarization(
                vec![cluster("SPK_00", 10_000, 0, 10_000)],
                vec![turn(0, 10_000, "SPK_00")],
            ),
            10_000,
        );
        assert_eq!(gated.clusters.len(), 1);
        assert_eq!(gated.clusters[0].local_label, "SPK_00");
        assert_eq!(gated.turns[0].local_label, "SPK_00");
    }

    #[test]
    fn cluster_one_millisecond_short_with_a_distant_centroid_is_folded() {
        let gated = apply_speech_gate(
            diarization(
                vec![
                    cluster("SPK_00", 20_000, 0, 20_000),
                    cluster_with("SPK_01", 9_999, 20_000, 29_999, vec![0.0, 1.0]),
                ],
                vec![turn(0, 20_000, "SPK_00"), turn(20_000, 29_999, "SPK_01")],
            ),
            10_000,
        );
        assert_eq!(gated.clusters.len(), 2);
        assert_eq!(gated.clusters[0].local_label, "SPK_00");
        assert_eq!(gated.clusters[0].turns, vec![range(0, 20_000)]);
        assert_eq!(gated.clusters[1].local_label, UNKNOWN_LABEL);
        assert_eq!(gated.clusters[1].speech_ms, 9_999);
        assert_eq!(gated.clusters[1].turns, vec![range(20_000, 29_999)]);
        assert_eq!(gated.turns[1].local_label, UNKNOWN_LABEL);
    }

    #[test]
    fn first_short_cluster_does_not_leave_a_label_gap() {
        let gated = apply_speech_gate(
            diarization(
                vec![
                    cluster_with("SPK_00", 5_000, 0, 5_000, at_cosine(0.707)),
                    cluster("SPK_01", 20_000, 5_000, 25_000),
                    cluster_with("SPK_02", 20_000, 25_000, 45_000, vec![0.0, 1.0]),
                ],
                vec![
                    turn(0, 5_000, "SPK_00"),
                    turn(5_000, 25_000, "SPK_01"),
                    turn(25_000, 45_000, "SPK_02"),
                ],
            ),
            10_000,
        );
        let labels: Vec<&str> = gated
            .clusters
            .iter()
            .map(|cluster| cluster.local_label.as_str())
            .collect();
        assert_eq!(labels, vec!["SPK_00", "SPK_01", UNKNOWN_LABEL]);
        assert_eq!(gated.clusters[0].turns, vec![range(5_000, 25_000)]);
        assert_eq!(gated.clusters[1].turns, vec![range(25_000, 45_000)]);
        assert_eq!(gated.turns[1].local_label, "SPK_00");
        assert_eq!(gated.turns[2].local_label, "SPK_01");
        assert_eq!(gated.turns[0].local_label, UNKNOWN_LABEL);
    }

    #[test]
    fn short_cluster_close_to_one_main_speaker_is_attached() {
        let input = diarization(
            vec![
                cluster("SPK_00", 20_000, 0, 20_000),
                cluster_with("SPK_01", 20_000, 20_000, 40_000, vec![0.0, 1.0]),
                cluster_with("SPK_02", 4_000, 40_000, 44_000, at_cosine(0.9)),
            ],
            vec![
                turn(0, 20_000, "SPK_00"),
                turn(20_000, 40_000, "SPK_01"),
                turn(40_000, 44_000, "SPK_02"),
            ],
        );
        let gated = apply_speech_gate(input, 10_000);

        assert_eq!(gated.clusters.len(), 2);
        assert_eq!(gated.stats.clusters, 2);
        let target = &gated.clusters[0];
        assert_eq!(target.local_label, "SPK_00");
        assert_eq!(target.speech_ms, 24_000);
        assert_eq!(target.samples, 4);
        assert_eq!(target.turns, vec![range(0, 20_000), range(40_000, 44_000)]);
        // The target centroid and quality are not recomputed.
        assert_eq!(target.embedding, vec![1.0, 0.0]);
        assert_eq!(target.quality, 0.9);
        assert_eq!(gated.turns[2].local_label, "SPK_00");
    }

    #[test]
    fn short_cluster_without_a_clear_margin_is_folded() {
        // 0.65 to A and 0.62 to B: the threshold passes, the margin (0.03)
        // does not, so guessing between two voices is not allowed.
        let angle_short = 0.65_f32.acos();
        let angle_b = angle_short + 0.62_f32.acos();
        let short_embedding = vec![angle_short.cos(), angle_short.sin()];
        let b_embedding = vec![angle_b.cos(), angle_b.sin()];
        assert!((cosine(&short_embedding, &[1.0, 0.0]) - 0.65).abs() < 1e-5);
        assert!((cosine(&short_embedding, &b_embedding) - 0.62).abs() < 1e-5);

        let gated = apply_speech_gate(
            diarization(
                vec![
                    cluster("SPK_00", 20_000, 0, 20_000),
                    cluster_with("SPK_01", 20_000, 20_000, 40_000, b_embedding),
                    cluster_with("SPK_02", 4_000, 40_000, 44_000, short_embedding),
                ],
                vec![
                    turn(0, 20_000, "SPK_00"),
                    turn(20_000, 40_000, "SPK_01"),
                    turn(40_000, 44_000, "SPK_02"),
                ],
            ),
            10_000,
        );
        assert_eq!(gated.clusters.len(), 3);
        assert_eq!(
            gated.clusters.last().expect("unknown").local_label,
            UNKNOWN_LABEL
        );
        assert_eq!(gated.turns[2].local_label, UNKNOWN_LABEL);
    }

    #[test]
    fn short_cluster_far_from_every_main_speaker_is_folded() {
        let gated = apply_speech_gate(
            diarization(
                vec![
                    cluster("SPK_00", 20_000, 0, 20_000),
                    cluster_with("SPK_01", 4_000, 20_000, 24_000, vec![-1.0, 0.0]),
                ],
                vec![turn(0, 20_000, "SPK_00"), turn(20_000, 24_000, "SPK_01")],
            ),
            10_000,
        );
        assert_eq!(gated.clusters.len(), 2);
        assert_eq!(gated.turns[1].local_label, UNKNOWN_LABEL);
    }

    #[test]
    fn single_candidate_is_decided_by_the_threshold_only() {
        let above = apply_speech_gate(
            diarization(
                vec![
                    cluster("SPK_00", 20_000, 0, 20_000),
                    cluster_with("SPK_01", 4_000, 20_000, 24_000, at_cosine(0.7)),
                ],
                vec![turn(0, 20_000, "SPK_00"), turn(20_000, 24_000, "SPK_01")],
            ),
            10_000,
        );
        assert_eq!(above.clusters.len(), 1);
        assert_eq!(above.clusters[0].speech_ms, 24_000);
        assert_eq!(above.turns[1].local_label, "SPK_00");

        let below = apply_speech_gate(
            diarization(
                vec![
                    cluster("SPK_00", 20_000, 0, 20_000),
                    cluster_with("SPK_01", 4_000, 20_000, 24_000, at_cosine(0.55)),
                ],
                vec![turn(0, 20_000, "SPK_00"), turn(20_000, 24_000, "SPK_01")],
            ),
            10_000,
        );
        assert_eq!(below.clusters.len(), 2);
        assert_eq!(below.turns[1].local_label, UNKNOWN_LABEL);
    }

    #[test]
    fn attaching_to_a_clearly_wrong_voice_is_a_known_risk() {
        // Known risk, not desired behaviour: the margin only rejects ties
        // between two similar voices. A short fragment that is clearly closer
        // to a different main cluster (0.65 vs 0.50) is attached there, so its
        // words receive that speaker's label. The target centroid and quality
        // are not recomputed, so the profile itself stays clean.
        let short_angle = 0.5_f32.acos();
        let b_angle = short_angle + 0.65_f32.acos();
        let a = vec![1.0_f32, 0.0];
        let b = vec![b_angle.cos(), b_angle.sin()];
        let short = vec![short_angle.cos(), short_angle.sin()];
        assert!((cosine(&short, &a) - 0.5).abs() < 1e-5);
        assert!((cosine(&short, &b) - 0.65).abs() < 1e-5);

        let gated = apply_speech_gate(
            diarization(
                vec![
                    cluster_with("SPK_00", 20_000, 0, 20_000, a),
                    cluster_with("SPK_01", 20_000, 20_000, 40_000, b.clone()),
                    cluster_with("SPK_02", 4_000, 40_000, 44_000, short),
                ],
                vec![
                    turn(0, 20_000, "SPK_00"),
                    turn(20_000, 40_000, "SPK_01"),
                    turn(40_000, 44_000, "SPK_02"),
                ],
            ),
            10_000,
        );
        assert_eq!(
            gated.clusters.len(),
            2,
            "the fragment joins B instead of staying a separate row"
        );
        let target = &gated.clusters[1];
        assert_eq!(target.local_label, "SPK_01");
        assert_eq!(target.speech_ms, 24_000);
        assert_eq!(target.samples, 4);
        assert_eq!(target.embedding, b, "target centroid is not recomputed");
        assert_eq!(target.quality, 0.9);
        assert_eq!(gated.turns[2].local_label, "SPK_01");
    }

    #[test]
    fn competing_merge_pairs_without_enough_margin_are_left_alone() {
        // A–B 0.90 and B–C 0.85: both pairs clear the threshold, but each has
        // a competing pair within 0.05, so neither merge is made.
        let b_angle = 0.9_f32.acos();
        let c_angle = b_angle + 0.85_f32.acos();
        let b = vec![b_angle.cos(), b_angle.sin()];
        let c = vec![c_angle.cos(), c_angle.sin()];
        assert!((cosine(&b, &[1.0, 0.0]) - 0.9).abs() < 1e-5);
        assert!((cosine(&c, &b) - 0.85).abs() < 1e-5);

        let gated = apply_speech_gate(
            diarization(
                vec![
                    cluster_with("SPK_00", 20_000, 0, 20_000, vec![1.0, 0.0]),
                    cluster_with("SPK_01", 20_000, 20_000, 40_000, b),
                    cluster_with("SPK_02", 20_000, 40_000, 60_000, c),
                ],
                vec![
                    turn(0, 20_000, "SPK_00"),
                    turn(20_000, 40_000, "SPK_01"),
                    turn(40_000, 60_000, "SPK_02"),
                ],
            ),
            10_000,
        );
        assert_eq!(gated.clusters.len(), 3, "ambiguous pairs are not merged");
        assert_eq!(gated.stats.clusters, 3);
    }

    #[test]
    fn pairwise_tie_above_the_merge_threshold_merges_nothing() {
        // Three clusters with every pairwise cosine >= 0.80. There is no
        // clear winner, and the rule is deliberately conservative: guessing
        // which pair is the duplicate is exactly what ADR 0001 §8 warns about.
        let gated = apply_speech_gate(
            {
                let mut input = diarization(
                    vec![
                        cluster_with("SPK_00", 20_000, 0, 20_000, vec![1.0, 0.0, 0.0]),
                        cluster_with(
                            "SPK_01",
                            20_000,
                            20_000,
                            40_000,
                            vec![0.9, 0.435_889_95, 0.0],
                        ),
                        cluster_with(
                            "SPK_02",
                            20_000,
                            40_000,
                            60_000,
                            vec![0.9, 0.0, 0.435_889_95],
                        ),
                    ],
                    vec![
                        turn(0, 20_000, "SPK_00"),
                        turn(20_000, 40_000, "SPK_01"),
                        turn(40_000, 60_000, "SPK_02"),
                    ],
                );
                input.model.dim = 3;
                input
            },
            10_000,
        );
        assert_eq!(gated.clusters.len(), 3, "tie is not resolved by guessing");
    }

    #[test]
    fn similar_main_clusters_are_merged() {
        let input = diarization(
            vec![
                cluster("SPK_00", 30_000, 0, 30_000),
                cluster_with("SPK_01", 10_000, 30_000, 40_000, at_cosine(0.9)),
            ],
            vec![turn(0, 30_000, "SPK_00"), turn(30_000, 40_000, "SPK_01")],
        );
        let samples_before: i64 = input.clusters.iter().map(|cluster| cluster.samples).sum();
        let gated = apply_speech_gate(input, 10_000);

        assert_eq!(gated.clusters.len(), 1);
        assert_eq!(gated.stats.clusters, 1);
        assert_eq!(gated.clusters[0].local_label, "SPK_00");
        assert_eq!(gated.clusters[0].speech_ms, 40_000);
        assert_eq!(
            gated.clusters[0].samples, samples_before,
            "samples are summed on merge"
        );
        // The larger cluster keeps its centroid and quality.
        assert_eq!(gated.clusters[0].embedding, vec![1.0, 0.0]);
        assert_eq!(gated.clusters[0].quality, 0.9);
        assert_eq!(gated.turns[1].local_label, "SPK_00");
    }

    #[test]
    fn dissimilar_main_clusters_are_not_merged() {
        let gated = apply_speech_gate(
            diarization(
                vec![
                    cluster("SPK_00", 20_000, 0, 20_000),
                    cluster_with("SPK_01", 20_000, 20_000, 40_000, at_cosine(0.7)),
                ],
                vec![turn(0, 20_000, "SPK_00"), turn(20_000, 40_000, "SPK_01")],
            ),
            10_000,
        );
        assert_eq!(gated.clusters.len(), 2);
        assert_eq!(gated.turns[1].local_label, "SPK_01");
    }

    #[test]
    fn merge_keeps_turns_and_is_idempotent() {
        let input = diarization(
            vec![
                cluster("SPK_00", 30_000, 0, 30_000),
                cluster_with("SPK_01", 12_000, 30_000, 42_000, at_cosine(0.95)),
                cluster_with("SPK_02", 4_000, 42_000, 46_000, at_cosine(0.9)),
                cluster_with("SPK_03", 4_000, 46_000, 50_000, vec![-1.0, 0.0]),
            ],
            vec![
                turn(0, 30_000, "SPK_00"),
                turn(30_000, 42_000, "SPK_01"),
                turn(42_000, 46_000, "SPK_02"),
                turn(46_000, 50_000, "SPK_03"),
            ],
        );
        let turns_before: Vec<(i64, i64)> = input
            .turns
            .iter()
            .map(|turn| (turn.start_ms, turn.end_ms))
            .collect();

        let first = apply_speech_gate(input.clone(), 10_000);
        let mut turns_after: Vec<(i64, i64)> = first
            .turns
            .iter()
            .map(|turn| (turn.start_ms, turn.end_ms))
            .collect();
        turns_after.sort_by_key(|range| *range);
        let mut expected = turns_before;
        expected.sort_by_key(|range| *range);
        assert_eq!(turns_after, expected, "no turn is lost");
        assert_eq!(first.stats.clusters, first.clusters.len());
        assert_eq!(
            first.clusters.last().expect("unknown").local_label,
            UNKNOWN_LABEL
        );

        let labels: Vec<&str> = first
            .clusters
            .iter()
            .map(|cluster| cluster.local_label.as_str())
            .collect();
        assert_eq!(labels.len(), 2, "main pair merged, one fragment folded");

        let second = apply_speech_gate(first.clone(), 10_000);
        assert_eq!(second, first, "post-processing must be idempotent");
    }

    #[test]
    fn non_positive_threshold_is_a_no_op() {
        let input = diarization(
            vec![cluster("SPK_00", 100, 0, 100)],
            vec![turn(0, 100, "SPK_00")],
        );
        let gated = apply_speech_gate(input, 0);
        assert_eq!(gated.clusters.len(), 1);
        assert_eq!(gated.clusters[0].local_label, "SPK_00");
    }

    #[test]
    fn samples_without_speech_or_turns_are_preserved() {
        let input = diarization(
            vec![Cluster {
                local_label: "SPK_00".to_string(),
                turns: Vec::new(),
                speech_ms: 0,
                embedding: vec![1.0, 0.0],
                dim: 2,
                quality: 0.9,
                samples: 5,
                exclusive_turns: Vec::new(),
                active_turns: Vec::new(),
            }],
            Vec::new(),
        );
        let gated = apply_speech_gate(input, 10_000);
        assert_eq!(gated.clusters.len(), 1);
        assert_eq!(gated.clusters[0].local_label, UNKNOWN_LABEL);
        assert_eq!(gated.clusters[0].samples, 5);
        assert_eq!(gated.clusters[0].speech_ms, 0);
        assert!(gated.clusters[0].turns.is_empty());
    }

    #[test]
    fn summed_speech_can_exceed_merged_coverage() {
        let gated = apply_speech_gate(
            diarization(
                vec![
                    cluster_with("SPK_00", 10_000, 0, 10_000, at_cosine(0.1)),
                    cluster_with("SPK_01", 10_000, 5_000, 15_000, vec![-1.0, 0.0]),
                ],
                vec![turn(0, 10_000, "SPK_00"), turn(5_000, 15_000, "SPK_01")],
            ),
            15_000,
        );
        let unknown = gated.clusters.last().expect("unknown");
        assert_eq!(unknown.speech_ms, 20_000);
        assert_eq!(unknown.turns, vec![range(0, 15_000)]);
    }
}
