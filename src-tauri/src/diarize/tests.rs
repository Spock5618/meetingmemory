use super::cluster::cluster_spans;
use super::config::ENV_THREADS;
use super::segment::{Segmenter, collect_activity, extract_segments};
use super::wav::WavAudio;
use super::*;

struct FakeSegmenter {
    frames: usize,
    class: u8,
}

impl Segmenter for FakeSegmenter {
    fn classes(&mut self, _window: &[f32]) -> DiarizeResult<Vec<u8>> {
        Ok(vec![self.class; self.frames])
    }
}

struct MeanEmbedder;

impl embed::Embedder for MeanEmbedder {
    fn embed(&mut self, samples: &[f32]) -> DiarizeResult<Vec<f32>> {
        if samples.is_empty() {
            return Ok(vec![0.0, 1.0]);
        }
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        if mean > 0.01 {
            Ok(vec![1.0, 0.0])
        } else if mean < -0.01 {
            Ok(vec![0.0, 1.0])
        } else {
            Ok(vec![std::f32::consts::FRAC_1_SQRT_2; 2])
        }
    }

    fn dim(&self) -> usize {
        2
    }
}

fn silent(ms: i64) -> WavAudio {
    WavAudio {
        samples: vec![0; wav::ms_to_samples(ms)],
        sample_rate: SAMPLE_RATE,
    }
}

fn amplitude_audio(positive_ms: i64, negative_ms: i64) -> WavAudio {
    let mut samples = Vec::new();
    samples.extend(std::iter::repeat_n(
        16_384_i16,
        wav::ms_to_samples(positive_ms),
    ));
    samples.extend(std::iter::repeat_n(
        -16_384_i16,
        wav::ms_to_samples(negative_ms),
    ));
    WavAudio {
        samples,
        sample_rate: SAMPLE_RATE,
    }
}

fn span(start_ms: i64, end_ms: i64, track: usize, mixed: bool) -> segment::SegmentSpan {
    segment::SegmentSpan {
        start_ms,
        end_ms,
        track,
        mixed,
        overlap: 0.0,
    }
}

#[test]
fn config_from_lookup_requires_both_models() {
    let none = DiarizeConfig::from_lookup(|_| None).expect("no configuration");
    assert!(none.is_none());

    let error = DiarizeConfig::from_lookup(|name| {
        (name == ENV_SEGMENTATION_MODEL).then(|| "seg.onnx".to_string())
    })
    .expect_err("partial configuration");
    assert!(error.to_string().contains(ENV_EMBEDDING_MODEL));
}

#[test]
fn config_from_lookup_reads_threads() {
    let config = DiarizeConfig::from_lookup(|name| match name {
        ENV_SEGMENTATION_MODEL => Some("seg.onnx".to_string()),
        ENV_EMBEDDING_MODEL => Some("emb.onnx".to_string()),
        ENV_THREADS => Some("2".to_string()),
        _ => None,
    })
    .expect("configuration")
    .expect("some configuration");
    assert_eq!(config.threads, 2);
}

#[test]
fn config_rejects_invalid_thresholds() {
    let mut config = DiarizeConfig::new("seg.onnx", "emb.onnx");
    config.activity_threshold = 1.5;
    assert!(config.validate().is_err());

    config.activity_threshold = 0.5;
    config.threads = 0;
    assert!(config.validate().is_err());
}

#[test]
fn config_debug_does_not_leak_paths() {
    let config = DiarizeConfig::new("private/models/seg.onnx", "private/models/emb.onnx");
    let debug = format!("{config:?}");
    assert!(debug.contains("seg.onnx"));
    assert!(!debug.contains("private/models"));
}

#[test]
fn missing_model_is_reported_without_a_path() {
    let directory = tempfile::tempdir().expect("tempdir");
    let config = DiarizeConfig::new(
        directory.path().join("missing-seg.onnx"),
        directory.path().join("missing-emb.onnx"),
    );
    let error = Diarizer::new(config).expect_err("missing model");
    let message = error.to_string();
    assert!(message.contains("not found"));
    assert!(!message.contains(directory.path().to_string_lossy().as_ref()));
}

#[test]
fn activity_and_turns_follow_the_voting_grid() {
    let mut segmenter = FakeSegmenter {
        frames: 100,
        class: 1,
    };
    let audio = silent(1_500);
    let activity = collect_activity(&mut segmenter, &audio, 1_000, 500, 10).expect("activity");
    assert!(activity.n_bins() >= 150);
    assert!((activity.value(0, 1) - 1.0).abs() < 1e-6);
    assert!(activity.value(1, 1).abs() < 1e-6);

    let spans = extract_segments(&activity, 10, 0.5, 500, 300, 0.2);
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].track, 0);
    assert!(spans[0].start_ms <= 20);
    assert!(spans[0].end_ms >= 1_490);
    assert!(spans[0].duration_ms() >= 1_450);
}

#[test]
fn clustering_builds_deterministic_labels_and_an_unknown_bucket() {
    let audio = amplitude_audio(4_000, 4_000);
    let spans = vec![
        span(0, 2_000, 0, false),
        span(2_000, 4_000, 0, false),
        span(4_000, 6_000, 1, false),
        span(6_000, 8_000, 1, false),
        span(7_800, 8_000, 0, true),
    ];
    let config = DiarizeConfig::new("seg.onnx", "emb.onnx");
    let mut embedder = MeanEmbedder;
    let (turns, clusters) =
        cluster_spans(&spans, &audio, &mut embedder, &config).expect("clusters");

    let labels: Vec<&str> = clusters
        .iter()
        .map(|cluster| cluster.local_label.as_str())
        .collect();
    assert_eq!(labels, vec!["SPK_00", "SPK_01", "SPK_UNKNOWN"]);
    assert_eq!(clusters[0].speech_ms, 4_000);
    assert_eq!(clusters[1].speech_ms, 4_000);
    assert!(clusters[0].quality > 0.99);
    assert_eq!(clusters[2].quality, 0.0);
    assert_eq!(clusters[0].samples, 2);
    assert_eq!(clusters[1].samples, 2);
    assert_eq!(clusters[2].samples, 0);
    assert_eq!(turns.len(), 5);
    assert_eq!(turns[4].local_label, "SPK_UNKNOWN");
}

#[test]
fn short_spans_fall_back_to_the_nearest_centroid() {
    let audio = amplitude_audio(8_000, 0);
    let mut adjusted = audio;
    adjusted
        .samples
        .extend(std::iter::repeat_n(16_384_i16, wav::ms_to_samples(500)));
    let spans = vec![span(0, 4_000, 0, false), span(8_000, 8_500, 0, false)];
    let config = DiarizeConfig::new("seg.onnx", "emb.onnx");
    let mut embedder = MeanEmbedder;
    let (turns, clusters) =
        cluster_spans(&spans, &adjusted, &mut embedder, &config).expect("clusters");
    assert_eq!(clusters.len(), 1);
    assert_eq!(turns[1].local_label, "SPK_00");
}

#[test]
fn cluster_debug_redacts_embeddings() {
    let cluster = Cluster {
        local_label: "SPK_00".to_string(),
        turns: vec![crate::db::models::TimeRange {
            start_ms: 0,
            end_ms: 1_000,
        }],
        speech_ms: 1_000,
        embedding: vec![0.123_456, 0.654_321],
        dim: 2,
        quality: 0.9,
        samples: 3,
    };
    let debug = format!("{cluster:?}");
    assert!(debug.contains("redacted"));
    assert!(!debug.contains("0.123456"));
}

#[test]
#[ignore = "requires ORT_DYLIB_PATH, local models and MEETINGMEMORY_DIARIZATION_WAV"]
fn real_models_smoke() {
    let config = DiarizeConfig::from_env()
        .expect("configuration")
        .expect("MEETINGMEMORY_DIARIZATION_* variables must be set");
    let wav = std::env::var("MEETINGMEMORY_DIARIZATION_WAV")
        .expect("MEETINGMEMORY_DIARIZATION_WAV must be set");

    let diarizer = Diarizer::new(config).expect("diarizer");
    let result = diarizer
        .diarize(std::path::Path::new(&wav))
        .expect("diarize");

    println!(
        "duration_ms={} turns={} clusters={} dim={} segmentation_ms={} clustering_ms={} total_ms={}",
        result.duration_ms,
        result.turns.len(),
        result.clusters.len(),
        result.model.dim,
        result.stats.segmentation_ms,
        result.stats.clustering_ms,
        result.stats.total_ms
    );
    for cluster in &result.clusters {
        println!(
            "{} speech_ms={} quality={:.3}",
            cluster.local_label, cluster.speech_ms, cluster.quality
        );
    }

    if let Ok(output) = std::env::var("MEETINGMEMORY_DIARIZATION_OUT") {
        let document = serde_json::json!({
            "duration_ms": result.duration_ms,
            "turns": result.turns.iter().map(|turn| serde_json::json!({
                "start_ms": turn.start_ms,
                "end_ms": turn.end_ms,
                "local_label": turn.local_label,
            })).collect::<Vec<_>>(),
            "clusters": result.clusters.iter().map(|cluster| serde_json::json!({
                "local_label": cluster.local_label,
                "turns": cluster.turns,
                "speech_ms": cluster.speech_ms,
                "quality": cluster.quality,
                "dim": cluster.dim,
            })).collect::<Vec<_>>(),
        });
        std::fs::write(output, serde_json::to_vec_pretty(&document).expect("json"))
            .expect("write diarization output");
    }

    assert!(!result.turns.is_empty());
    assert!(!result.clusters.is_empty());
    assert!(result.model.dim > 0);
}

#[test]
fn turn_windows_cover_the_turn_without_overlap() {
    use crate::db::models::TimeRange;

    let short = super::turn_windows(
        &TimeRange {
            start_ms: 0,
            end_ms: 500,
        },
        1_000,
        300,
    )
    .expect("short turn");
    assert_eq!(short.len(), 1);

    let exact = super::turn_windows(
        &TimeRange {
            start_ms: 0,
            end_ms: 1_000,
        },
        1_000,
        300,
    )
    .expect("exact turn");
    assert_eq!(
        exact,
        vec![TimeRange {
            start_ms: 0,
            end_ms: 1_000
        }]
    );

    let long = super::turn_windows(
        &TimeRange {
            start_ms: 2_000,
            end_ms: 23_000,
        },
        10_000,
        1_000,
    )
    .expect("long turn");
    assert_eq!(long.len(), 3);
    assert_eq!(long[0].start_ms, 2_000);
    assert_eq!(long[2].end_ms, 23_000);
    for window in &long {
        assert!(window.end_ms - window.start_ms >= 1_000);
        assert!(window.end_ms - window.start_ms <= 10_000);
    }
    for pair in long.windows(2) {
        assert_eq!(pair[0].end_ms, pair[1].start_ms);
    }
}

#[test]
fn turn_windows_reject_invalid_inputs() {
    use crate::db::models::TimeRange;

    assert!(
        super::turn_windows(
            &TimeRange {
                start_ms: 0,
                end_ms: 0,
            },
            1_000,
            100,
        )
        .is_err()
    );
    assert!(
        super::turn_windows(
            &TimeRange {
                start_ms: -1,
                end_ms: 1_000,
            },
            1_000,
            100,
        )
        .is_err()
    );
    assert!(
        super::turn_windows(
            &TimeRange {
                start_ms: 0,
                end_ms: 1_000,
            },
            0,
            100,
        )
        .is_err()
    );
    assert!(
        super::turn_windows(
            &TimeRange {
                start_ms: 0,
                end_ms: 11_000,
            },
            10_000,
            6_000,
        )
        .is_err()
    );
}

#[test]
fn range_embedding_is_normalized_and_quality_is_mean_cosine() {
    use crate::db::models::TimeRange;

    let audio = amplitude_audio(1_000, 1_000);
    let windows = [
        TimeRange {
            start_ms: 0,
            end_ms: 1_000,
        },
        TimeRange {
            start_ms: 1_000,
            end_ms: 2_000,
        },
    ];
    let mut embedder = MeanEmbedder;
    let result = super::range_embedding(&mut embedder, &audio, &windows).expect("range");
    assert_eq!(result.dim, 2);
    assert_eq!(result.samples, 2);
    let norm = result
        .embedding
        .iter()
        .map(|value| f64::from(*value) * f64::from(*value))
        .sum::<f64>()
        .sqrt();
    assert!((norm - 1.0).abs() < 1e-6);
    assert!((result.quality - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-5);
}

#[test]
fn range_embedding_rejects_windows_outside_the_audio_and_empty_ranges() {
    use crate::db::models::TimeRange;

    let audio = silent(1_000);
    let mut embedder = MeanEmbedder;
    assert!(
        super::range_embedding(
            &mut embedder,
            &audio,
            &[TimeRange {
                start_ms: 900,
                end_ms: 1_500,
            }],
        )
        .is_err()
    );
    assert!(super::range_embedding(&mut embedder, &audio, &[]).is_err());
}
