//! Speech-duration gate applied between diarization and registration.
//!
//! The diarizer intentionally over-clusters. Clusters shorter than
//! `min_speech_match_ms` cannot be matched to a person, so exposing each of
//! them as a separate speaker only makes the review screen unusable. The gate
//! folds those clusters into `SPK_UNKNOWN` before anything is written to
//! `meeting_speakers`; the diarization algorithm and its thresholds are not
//! touched.

use std::collections::HashMap;

use super::cluster::{UNKNOWN_LABEL, merge_ranges};
use super::{Cluster, Diarization};

/// Fold clusters shorter than `min_speech_ms` into `SPK_UNKNOWN`.
///
/// * kept clusters are renumbered `SPK_00`, `SPK_01`, … in their original
///   order and their turns are relabelled accordingly;
/// * turns of folded clusters are relabelled `SPK_UNKNOWN` and appended to the
///   unknown cluster (overlapping ranges are merged);
/// * `speech_ms` and `samples` are summed, so the reported speech total is the
///   sum of the folded clusters; when their ranges overlap, this sum can
///   exceed the merged turn coverage (coverage itself is unchanged);
/// * `SPK_UNKNOWN` stays last and remains a single meeting-local label.
///
/// The function is a no-op for a non-positive threshold. It never changes the
/// embedding model, cluster threshold or any public data type.
pub fn apply_speech_gate(mut diarization: Diarization, min_speech_ms: i64) -> Diarization {
    if min_speech_ms <= 0 || diarization.clusters.is_empty() {
        return diarization;
    }

    let clusters = std::mem::take(&mut diarization.clusters);
    let mut kept: Vec<Cluster> = Vec::with_capacity(clusters.len());
    let mut unknown: Option<Cluster> = None;
    let mut folded_turns = Vec::new();
    let mut folded_speech_ms = 0_i64;
    let mut folded_samples = 0_i64;

    for cluster in clusters {
        if cluster.local_label == UNKNOWN_LABEL {
            unknown = Some(cluster);
        } else if cluster.speech_ms < min_speech_ms {
            folded_speech_ms += cluster.speech_ms;
            folded_samples += cluster.samples;
            folded_turns.extend(cluster.turns);
        } else {
            kept.push(cluster);
        }
    }

    let mut remap: HashMap<String, String> = HashMap::with_capacity(kept.len());
    for (index, cluster) in kept.iter_mut().enumerate() {
        let label = format!("SPK_{index:02}");
        remap.insert(cluster.local_label.clone(), label.clone());
        cluster.local_label = label;
    }
    for turn in &mut diarization.turns {
        turn.local_label = remap
            .get(&turn.local_label)
            .cloned()
            .unwrap_or_else(|| UNKNOWN_LABEL.to_string());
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
        });
        entry.speech_ms += folded_speech_ms;
        entry.samples += folded_samples;
        if !folded_turns.is_empty() {
            let mut ranges = std::mem::take(&mut entry.turns);
            ranges.extend(folded_turns);
            entry.turns = merge_ranges(ranges);
        }
        kept.push(entry);
    }

    diarization.clusters = kept;
    diarization.stats.clusters = diarization.clusters.len();
    diarization
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::models::TimeRange;
    use crate::diarize::{DiarizationModel, DiarizationStats, Turn};

    fn range(start_ms: i64, end_ms: i64) -> TimeRange {
        TimeRange { start_ms, end_ms }
    }

    fn cluster(label: &str, speech_ms: i64, start_ms: i64, end_ms: i64) -> Cluster {
        Cluster {
            local_label: label.to_string(),
            turns: vec![range(start_ms, end_ms)],
            speech_ms,
            embedding: vec![1.0, 0.0],
            dim: 2,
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

    #[test]
    fn folds_short_clusters_and_keeps_totals() {
        let input = diarization(
            vec![
                cluster("SPK_00", 20_000, 0, 20_000),
                cluster("SPK_01", 9_999, 20_000, 29_999),
                cluster("SPK_02", 10_000, 30_000, 40_000),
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
    fn cluster_one_millisecond_short_is_folded_and_renumbers_the_rest() {
        let gated = apply_speech_gate(
            diarization(
                vec![
                    cluster("SPK_00", 20_000, 0, 20_000),
                    cluster("SPK_01", 9_999, 20_000, 29_999),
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
                    cluster("SPK_00", 5_000, 0, 5_000),
                    cluster("SPK_01", 20_000, 5_000, 25_000),
                    cluster("SPK_02", 20_000, 25_000, 45_000),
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
                    cluster("SPK_00", 10_000, 0, 10_000),
                    cluster("SPK_01", 10_000, 5_000, 15_000),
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
