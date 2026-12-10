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
fn short_windows_are_exclusive_to_their_own_cluster() {
    let audio = amplitude_audio(8_000, 8_000);
    let spans = vec![span(0, 8_000, 0, false), span(8_000, 16_000, 1, false)];
    let config = DiarizeConfig::new("seg.onnx", "emb.onnx");
    let mut embedder = MeanEmbedder;
    let (_, clusters) = cluster_spans(&spans, &audio, &mut embedder, &config).expect("clusters");

    let first = clusters
        .iter()
        .find(|cluster| cluster.turns[0].start_ms == 0)
        .expect("first cluster");
    let second = clusters
        .iter()
        .find(|cluster| cluster.turns[0].start_ms == 8_000)
        .expect("second cluster");
    assert!(!first.exclusive_turns.is_empty());
    assert!(!second.exclusive_turns.is_empty());
    assert!(
        first
            .exclusive_turns
            .iter()
            .all(|range| range.end_ms <= 8_000)
    );
    assert!(
        second
            .exclusive_turns
            .iter()
            .all(|range| range.start_ms >= 8_000)
    );
}

#[test]
fn short_windows_mark_overlap_for_a_mixed_window() {
    let mut samples = vec![16_384_i16; wav::ms_to_samples(4_000)];
    samples.extend(std::iter::repeat_n(0_i16, wav::ms_to_samples(4_000)));
    samples.extend(std::iter::repeat_n(-16_384_i16, wav::ms_to_samples(8_000)));
    let audio = WavAudio {
        samples,
        sample_rate: SAMPLE_RATE,
    };
    let spans = vec![span(0, 8_000, 0, false), span(8_000, 16_000, 1, false)];
    let config = DiarizeConfig::new("seg.onnx", "emb.onnx");
    let mut embedder = MeanEmbedder;
    let (_, clusters) = cluster_spans(&spans, &audio, &mut embedder, &config).expect("clusters");

    let overlap = clusters.iter().enumerate().any(|(index, left)| {
        clusters.iter().enumerate().any(|(other_index, right)| {
            index != other_index
                && left.active_turns.iter().any(|l| {
                    right
                        .active_turns
                        .iter()
                        .any(|r| l.start_ms.max(r.start_ms) < l.end_ms.min(r.end_ms))
                })
        })
    });
    assert!(overlap, "a mixed window must be active for both clusters");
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
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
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

/// UX-001 diagnostic (ignored, no product behaviour): drives segmentation,
/// embedding and clustering step by step and emits span/cluster/similarity
/// metrics as JSON. Only aggregates are printed; embeddings are not.
///
/// Environment: `ORT_DYLIB_PATH`, the two
/// `MEETINGMEMORY_DIARIZATION_*_MODEL` paths, `MEETINGMEMORY_DIARIZATION_WAV`;
/// optional `MEETINGMEMORY_DIAG_MANIFEST` (synthetic truth) and
/// `MEETINGMEMORY_DIARIZATION_OUT` (JSON destination).
#[test]
#[ignore = "UX-001 diagnostics: requires ORT_DYLIB_PATH, local models and MEETINGMEMORY_DIARIZATION_WAV"]
fn ux001_diagnostics() {
    use std::collections::{BTreeMap, HashMap};
    use std::path::Path;

    fn stats(mut values: Vec<f64>) -> serde_json::Value {
        if values.is_empty() {
            return serde_json::json!({"count": 0});
        }
        values.sort_by(f64::total_cmp);
        let pick = |q: f64| values[((values.len() - 1) as f64 * q).round() as usize];
        serde_json::json!({
            "count": values.len(),
            "min": pick(0.0),
            "p10": pick(0.1),
            "p50": pick(0.5),
            "p90": pick(0.9),
            "max": pick(1.0),
        })
    }

    let config = DiarizeConfig::from_env()
        .expect("configuration")
        .expect("MEETINGMEMORY_DIARIZATION_* variables must be set");
    let wav = std::env::var("MEETINGMEMORY_DIARIZATION_WAV")
        .expect("MEETINGMEMORY_DIARIZATION_WAV must be set");
    let path = Path::new(&wav);
    let fixture = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();

    // The ONNX Runtime environment is process-global, so build it once and
    // drive the same steps `Diarizer::diarize` drives, with the same config.
    let audio = super::wav::read_wav(path).expect("wav");
    let duration_ms = audio.duration_ms();
    let environment = super::onnx::environment().expect("ort");
    let window_samples = super::wav::ms_to_samples(config.window_ms).max(1);
    let mut segmenter = super::segment::OnnxSegmenter::new(
        &environment,
        &config.segmentation_model,
        config.threads,
        window_samples,
    )
    .expect("segmenter");
    let segmentation_started = std::time::Instant::now();
    let activity = super::segment::collect_activity(
        &mut segmenter,
        &audio,
        config.window_ms,
        config.shift_ms,
        config.frame_step_ms,
    )
    .expect("activity");
    drop(segmenter);
    let segmentation_ms = segmentation_started.elapsed().as_millis() as u64;
    let spans = super::segment::extract_segments(
        &activity,
        config.frame_step_ms,
        config.activity_threshold,
        config.max_gap_ms,
        config.min_turn_ms,
        config.max_overlap_ratio,
    );
    drop(activity);

    let mut durations: Vec<f64> = spans.iter().map(|span| span.duration_ms() as f64).collect();
    let span_stats = stats(durations.clone());
    durations.sort_by(f64::total_cmp);
    let count_shorter = |limit_ms: i64| {
        spans
            .iter()
            .filter(|span| span.duration_ms() < limit_ms)
            .count()
    };

    let mut embedder =
        super::embed::OnnxEmbedder::new(&environment, &config.embedding_model, config.threads)
            .expect("embedder");
    let dim = embedder.dim();
    let mut embeddings: Vec<Vec<f32>> = Vec::new();
    let mut embedded_spans: Vec<usize> = Vec::new();
    let mut embedding_norms: Vec<f64> = Vec::new();
    for (index, span) in spans.iter().enumerate() {
        if span.mixed || span.duration_ms() < config.min_embed_ms {
            continue;
        }
        let start = super::wav::ms_to_samples(span.start_ms).min(audio.samples.len());
        let end = super::wav::ms_to_samples(span.end_ms).min(audio.samples.len());
        if end <= start {
            continue;
        }
        let crop = super::wav::center_crop(&audio.samples[start..end], config.embed_window_ms);
        let embedding = embedder.embed(&crop).expect("embed");
        embedding_norms.push(
            embedding
                .iter()
                .map(|value| f64::from(*value) * f64::from(*value))
                .sum::<f64>()
                .sqrt(),
        );
        embeddings.push(embedding);
        embedded_spans.push(index);
    }

    let labels = super::cluster::agglomerative(&embeddings, config.cluster_threshold);
    let mut official_embedder =
        super::embed::OnnxEmbedder::new(&environment, &config.embedding_model, config.threads)
            .expect("embedder");
    let clustering_started = std::time::Instant::now();
    let (turns, clusters) =
        super::cluster::cluster_spans(&spans, &audio, &mut official_embedder, &config)
            .expect("clusters");
    let clustering_ms = clustering_started.elapsed().as_millis() as u64;

    fn coverage(turns: &[Turn]) -> i64 {
        let mut ranges: Vec<(i64, i64)> = turns
            .iter()
            .map(|turn| (turn.start_ms, turn.end_ms))
            .collect();
        ranges.sort_by_key(|range| *range);
        let mut total = 0_i64;
        let mut current: Option<(i64, i64)> = None;
        for (start, end) in ranges {
            match current {
                Some((lo, hi)) if start <= hi => current = Some((lo, hi.max(end))),
                Some((lo, hi)) => {
                    total += hi - lo;
                    current = Some((start, end));
                }
                None => current = Some((start, end)),
            }
        }
        if let Some((lo, hi)) = current {
            total += hi - lo;
        }
        total
    }

    let speech_before: i64 = clusters.iter().map(|cluster| cluster.speech_ms).sum();
    let gated = super::apply_speech_gate(
        super::Diarization {
            duration_ms,
            turns: turns.clone(),
            clusters: clusters.clone(),
            model: super::DiarizationModel {
                segmentation_model: config.segmentation_model_id.clone(),
                embedding_model: config.embedding_model_id.clone(),
                model_version: config.model_version.clone(),
                dim,
            },
            stats: super::DiarizationStats {
                duration_ms,
                segments: spans.len(),
                clusters: clusters.len(),
                segmentation_ms,
                clustering_ms,
                total_ms: 0,
            },
        },
        10_000,
    );
    let speech_after: i64 = gated.clusters.iter().map(|cluster| cluster.speech_ms).sum();
    let gated_rows: Vec<serde_json::Value> = gated
        .clusters
        .iter()
        .map(|cluster| {
            serde_json::json!({
                "label": cluster.local_label,
                "speech_ms": cluster.speech_ms,
                "samples": cluster.samples,
                "turns": cluster.turns.len(),
            })
        })
        .collect();

    let mut by_label: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (position, label) in labels.iter().enumerate() {
        by_label.entry(*label).or_default().push(position);
    }

    // What a different AHC threshold would do on the same embeddings.
    let mut sweep = serde_json::Map::new();
    for threshold in [0.4_f32, 0.5, 0.6, 0.7, 0.8] {
        let labels = super::cluster::agglomerative(&embeddings, threshold);
        let mut speech: BTreeMap<usize, i64> = BTreeMap::new();
        for (position, label) in labels.iter().enumerate() {
            *speech.entry(*label).or_insert(0) += spans[embedded_spans[position]].duration_ms();
        }
        let at_least = |limit: i64| speech.values().filter(|value| **value >= limit).count();
        sweep.insert(
            format!("{threshold:.1}"),
            serde_json::json!({
                "clusters": speech.len(),
                "ge_10s": at_least(10_000),
                "ge_30s": at_least(30_000),
            }),
        );
    }

    let mut within: Vec<f64> = Vec::new();
    let mut consensus_gap: Vec<f64> = Vec::new();
    let mut centroids: Vec<Vec<f32>> = Vec::new();
    for members in by_label.values() {
        let member_embeddings: Vec<Vec<f32>> = members
            .iter()
            .map(|position| embeddings[*position].clone())
            .collect();
        let member_weights: Vec<f64> = members
            .iter()
            .map(|position| spans[embedded_spans[*position]].duration_ms() as f64)
            .collect();
        let centroid = super::cluster::weighted_mean(&member_embeddings, &member_weights);
        for (offset, left) in members.iter().enumerate() {
            for right in &members[offset + 1..] {
                within.push(f64::from(super::cluster::cosine(
                    &embeddings[*left],
                    &embeddings[*right],
                )));
                consensus_gap.push(f64::from(super::cluster::cosine(
                    &embeddings[*left],
                    &centroid,
                )));
            }
        }
        centroids.push(centroid);
    }
    let mut between: Vec<f64> = Vec::new();
    for left in 0..centroids.len() {
        for right in left + 1..centroids.len() {
            between.push(f64::from(super::cluster::cosine(
                &centroids[left],
                &centroids[right],
            )));
        }
    }

    // Ground truth from the synthetic manifest: which TTS voice each span
    // belongs to. Used only to split the pairwise distribution into
    // same-voice and different-voice pairs and to label cluster purity.
    let mut truth: Vec<(i64, i64, String)> = Vec::new();
    let mut same_voice: Vec<f64> = Vec::new();
    let mut different_voice: Vec<f64> = Vec::new();
    let fixture_key = fixture.strip_suffix(".wav").unwrap_or(&fixture);
    if let Ok(manifest_path) = std::env::var("MEETINGMEMORY_DIAG_MANIFEST")
        && let Ok(text) = std::fs::read_to_string(manifest_path)
        && let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(entry) = manifest
            .get("fixtures")
            .and_then(|fixtures| fixtures.get(fixture_key))
        && let Some(turns) = entry.get("turns").and_then(|turns| turns.as_array())
    {
        truth = turns
            .iter()
            .filter_map(|turn| {
                Some((
                    turn.get("start_ms")?.as_i64()?,
                    turn.get("end_ms")?.as_i64()?,
                    turn.get("voice")?.as_str()?.to_string(),
                ))
            })
            .collect();
        let voice_of: Vec<Option<String>> = embedded_spans
            .iter()
            .map(|index| {
                let span = &spans[*index];
                let mut best: Option<(i64, String)> = None;
                for (start, end, voice) in &truth {
                    let overlap = (*end).min(span.end_ms) - (*start).max(span.start_ms);
                    if overlap > 0 && best.as_ref().is_none_or(|(value, _)| overlap > *value) {
                        best = Some((overlap, voice.clone()));
                    }
                }
                best.map(|(_, voice)| voice)
            })
            .collect();
        for left in 0..embeddings.len() {
            for right in left + 1..embeddings.len() {
                let Some(left_voice) = &voice_of[left] else {
                    continue;
                };
                let Some(right_voice) = &voice_of[right] else {
                    continue;
                };
                let score = f64::from(super::cluster::cosine(
                    &embeddings[left],
                    &embeddings[right],
                ));
                if left_voice == right_voice {
                    same_voice.push(score);
                } else {
                    different_voice.push(score);
                }
            }
        }
    }

    let mut cluster_rows = Vec::new();
    let mut singleton_clusters = 0_usize;
    let mut short_clusters = 0_usize;
    let mut tiny_clusters = 0_usize;
    let mut main_clusters = 0_usize;
    let mut cluster_norms: HashMap<String, f64> = HashMap::new();
    for cluster in &clusters {
        if cluster.samples == 1 {
            singleton_clusters += 1;
        }
        if cluster.speech_ms < 10_000 {
            tiny_clusters += 1;
        }
        if cluster.speech_ms < 30_000 {
            short_clusters += 1;
        } else {
            main_clusters += 1;
        }
        let norm = cluster
            .embedding
            .iter()
            .map(|value| f64::from(*value) * f64::from(*value))
            .sum::<f64>()
            .sqrt();
        cluster_norms.insert(cluster.local_label.clone(), norm);
        let mut per_voice: BTreeMap<&str, i64> = BTreeMap::new();
        let mut total_ms = 0_i64;
        for range in &cluster.turns {
            total_ms += range.end_ms - range.start_ms;
            for (start, end, voice) in &truth {
                let overlap = (*end).min(range.end_ms) - (*start).max(range.start_ms);
                if overlap > 0 {
                    *per_voice.entry(voice.as_str()).or_insert(0) += overlap;
                }
            }
        }
        let dominant = per_voice
            .iter()
            .max_by_key(|(_, milliseconds)| **milliseconds)
            .map(|(voice, milliseconds)| {
                (
                    (*voice).to_string(),
                    if total_ms > 0 {
                        *milliseconds as f64 / total_ms as f64
                    } else {
                        0.0
                    },
                )
            });
        cluster_rows.push(serde_json::json!({
            "label": cluster.local_label,
            "speech_ms": cluster.speech_ms,
            "samples": cluster.samples,
            "quality": cluster.quality,
            "dim": cluster.dim,
            "norm": norm,
            "turns": cluster.turns.len(),
            "first_turn_ms": cluster.turns.first().map(|turn| turn.start_ms),
            "dominant_voice": dominant.as_ref().map(|(voice, _)| voice.clone()),
            "voice_purity": dominant.as_ref().map(|(_, purity)| *purity),
        }));
    }

    let report = serde_json::json!({
        "fixture": fixture,
        "duration_ms": duration_ms,
        "dim": dim,
        "embedder_dim": dim,
        "official": {
            "segments": spans.len(),
            "clusters": clusters.len(),
            "turns": turns.len(),
            "segmentation_ms": segmentation_ms,
            "clustering_ms": clustering_ms,
        },
        "spans": {
            "count": spans.len(),
            "duration_ms": span_stats,
            "lt_300ms": count_shorter(300),
            "lt_500ms": count_shorter(500),
            "lt_800ms": count_shorter(800),
            "lt_1000ms": count_shorter(1_000),
            "mixed": spans.iter().filter(|span| span.mixed).count(),
            "overlap_gt_zero": spans.iter().filter(|span| span.overlap > 0.0).count(),
            "embedded": embeddings.len(),
            "fallback_candidates": spans
                .iter()
                .filter(|span| span.duration_ms() >= 400 && (span.mixed || span.duration_ms() < config.min_embed_ms))
                .count(),
        },
        "clusters": cluster_rows,
        "cluster_stats": {
            "total": clusters.len(),
            "singletons": singleton_clusters,
            "speech_lt_10s": tiny_clusters,
            "speech_lt_30s": short_clusters,
            "speech_ge_30s": main_clusters,
            "ahc_raw_clusters": by_label.len(),
        },
        "gated": {
            "min_speech_ms": 10_000,
            "clusters": gated.clusters.len(),
            "ui_rows": gated.clusters.len(),
            "speech_ms_before": speech_before,
            "speech_ms_after": speech_after,
            "turns_before": turns.len(),
            "turns_after": gated.turns.len(),
            "coverage_ms_before": coverage(&turns),
            "coverage_ms_after": coverage(&gated.turns),
            "rows": gated_rows,
        },
        "threshold_sweep": sweep,
        "similarity": {
            "within_cluster_pairs": stats(within),
            "segment_to_centroid": stats(consensus_gap),
            "between_centroids": stats(between),
            "same_voice_pairs": stats(same_voice),
            "different_voice_pairs": stats(different_voice),
        },
        "embedding_norms": stats(embedding_norms),
        "cluster_norms": cluster_norms,
        "thresholds": {
            "cluster_threshold": config.cluster_threshold,
            "min_embed_ms": config.min_embed_ms,
            "min_turn_ms": config.min_turn_ms,
            "max_overlap_ratio": config.max_overlap_ratio,
            "assign_threshold": config.assign_threshold,
            "activity_threshold": config.activity_threshold,
        },
    });

    let document = serde_json::to_string_pretty(&report).expect("json");
    if let Ok(output) = std::env::var("MEETINGMEMORY_DIARIZATION_OUT") {
        std::fs::write(output, document.as_bytes()).expect("write diagnostics");
    }
    println!("{document}");

    assert!(dim > 0);
}

/// UX-010 calibration (ignored, no product behaviour): runs the real ONNX
/// diarizer, applies the speech gate with the default post-processing
/// thresholds and emits aggregate counters only — no paths, file names, text
/// or embeddings.
///
/// Environment: `ORT_DYLIB_PATH`, the two
/// `MEETINGMEMORY_DIARIZATION_*_MODEL` paths, `MEETINGMEMORY_DIARIZATION_WAV`;
/// optional `MEETINGMEMORY_DIARIZATION_OUT` (JSON destination).
#[test]
#[ignore = "UX-010 calibration: requires ORT_DYLIB_PATH, local models and MEETINGMEMORY_DIARIZATION_WAV"]
fn ux010_calibration() {
    use std::path::Path;

    fn coverage(turns: &[Turn]) -> i64 {
        let mut ranges: Vec<(i64, i64)> = turns
            .iter()
            .map(|turn| (turn.start_ms, turn.end_ms))
            .collect();
        ranges.sort_by_key(|range| *range);
        let mut total = 0_i64;
        let mut current: Option<(i64, i64)> = None;
        for (start, end) in ranges {
            match current {
                Some((lo, hi)) if start <= hi => current = Some((lo, hi.max(end))),
                Some((lo, hi)) => {
                    total += hi - lo;
                    current = Some((start, end));
                }
                None => current = Some((start, end)),
            }
        }
        if let Some((lo, hi)) = current {
            total += hi - lo;
        }
        total
    }

    fn rounded(value: f32) -> f64 {
        (f64::from(value) * 10_000.0).round() / 10_000.0
    }

    let config = DiarizeConfig::from_env()
        .expect("configuration")
        .expect("MEETINGMEMORY_DIARIZATION_* variables must be set");
    let wav = std::env::var("MEETINGMEMORY_DIARIZATION_WAV")
        .expect("MEETINGMEMORY_DIARIZATION_WAV must be set");
    let min_speech_ms = crate::db::models::IdentitySettings::default().min_speech_match_ms;

    let diarizer = Diarizer::new(config).expect("diarizer");
    let result = diarizer.diarize(Path::new(&wav)).expect("diarize");

    let short_before = result
        .clusters
        .iter()
        .filter(|cluster| cluster.local_label != UNKNOWN_LABEL && cluster.speech_ms < min_speech_ms)
        .count();
    let main_before = result
        .clusters
        .iter()
        .filter(|cluster| {
            cluster.local_label != UNKNOWN_LABEL && cluster.speech_ms >= min_speech_ms
        })
        .count();
    let speech_before: i64 = result
        .clusters
        .iter()
        .map(|cluster| cluster.speech_ms)
        .sum();
    let coverage_before = coverage(&result.turns);
    let turns_before = result.turns.len();
    let duration_ms = result.duration_ms;
    let dim = result.model.dim;

    let (gated, report) = super::gate::apply_speech_gate_report(
        result,
        min_speech_ms,
        &super::gate::PostProcessConfig::default(),
    );
    let again = super::apply_speech_gate(gated.clone(), min_speech_ms);
    let idempotent = again == gated;

    let speech_after: i64 = gated.clusters.iter().map(|cluster| cluster.speech_ms).sum();
    let coverage_after = coverage(&gated.turns);
    let rows: Vec<serde_json::Value> = gated
        .clusters
        .iter()
        .map(|cluster| {
            serde_json::json!({
                "label": cluster.local_label,
                "speech_ms": cluster.speech_ms,
                "samples": cluster.samples,
                "turns": cluster.turns.len(),
            })
        })
        .collect();

    // Pairwise similarity of the surviving main clusters: aggregates only
    // (canonical local labels and cosines, no embeddings).
    let main: Vec<&Cluster> = gated
        .clusters
        .iter()
        .filter(|cluster| cluster.local_label != UNKNOWN_LABEL)
        .collect();
    let mut main_pairs = Vec::new();
    for left in 0..main.len() {
        for right in left + 1..main.len() {
            main_pairs.push(serde_json::json!({
                "left": main[left].local_label,
                "right": main[right].local_label,
                "cosine": rounded(super::cluster::cosine(
                    &main[left].embedding,
                    &main[right].embedding,
                )),
            }));
        }
    }

    let document = serde_json::json!({
        "duration_ms": duration_ms,
        "dim": dim,
        "min_speech_ms": min_speech_ms,
        "before": {
            "clusters": report.clusters_before,
            "main_clusters": main_before,
            "short_clusters": short_before,
            "turns": turns_before,
            "coverage_ms": coverage_before,
            "speech_ms": speech_before,
        },
        "after": {
            "clusters": gated.clusters.len(),
            "ui_rows": gated.clusters.len(),
            "turns": gated.turns.len(),
            "coverage_ms": coverage_after,
            "speech_ms": speech_after,
            "attached_clusters": report.attached_clusters,
            "attached_speech_ms": report.attached_speech_ms,
            "unknown_clusters": report.unknown_clusters,
            "merged_pairs": report.merged_pairs,
            "merged_similarities": report.merged_similarities.iter().copied().map(rounded).collect::<Vec<_>>(),
        },
        "idempotent": idempotent,
        "clusters": rows,
        "main_pairs": main_pairs,
        "stats_clusters": gated.stats.clusters,
        "timing": {
            "segmentation_ms": gated.stats.segmentation_ms,
            "clustering_ms": gated.stats.clustering_ms,
            "total_ms": gated.stats.total_ms,
        },
    });

    let text = serde_json::to_string_pretty(&document).expect("json");
    if let Ok(output) = std::env::var("MEETINGMEMORY_DIARIZATION_OUT") {
        std::fs::write(output, text.as_bytes()).expect("write calibration output");
    }
    println!("{text}");

    assert!(idempotent, "post-processing must be idempotent");
    assert_eq!(gated.stats.clusters, gated.clusters.len());
    assert_eq!(
        coverage_before, coverage_after,
        "turn coverage must not change"
    );
    assert_eq!(turns_before, gated.turns.len(), "no turn is lost");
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
