use std::path::Path;
use std::sync::Mutex;

use ort::environment::Environment;
use ort::session::Session;
use ort::value::{Tensor, ValueType};

use super::config::SAMPLE_RATE;
use super::error::{DiarizeError, DiarizeResult};
use super::onnx::open_session;
use super::wav::{WavAudio, ms_to_samples};

/// Powerset classes of pyannote/segmentation-3.0: up to three local speakers
/// in one 10-second window.
pub const POWERSET: [[bool; 3]; 7] = [
    [false, false, false],
    [true, false, false],
    [false, true, false],
    [false, false, true],
    [true, true, false],
    [true, false, true],
    [false, true, true],
];

const TRACKS: usize = 3;

/// Per-window class ids from a segmentation model.
pub trait Segmenter {
    fn classes(&mut self, window: &[f32]) -> DiarizeResult<Vec<u8>>;
}

/// One speech run attributed to one local track.
#[derive(Debug, Clone, PartialEq)]
pub struct SegmentSpan {
    pub start_ms: i64,
    pub end_ms: i64,
    pub track: usize,
    pub mixed: bool,
    pub overlap: f32,
}

impl SegmentSpan {
    pub fn duration_ms(&self) -> i64 {
        self.end_ms - self.start_ms
    }
}

/// Accumulated per-track activity on the global 10 ms grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    /// `[bin][track]` active votes.
    pub votes: Vec<[f32; TRACKS]>,
    /// Number of windows that covered each bin.
    pub total: Vec<f32>,
}

impl Activity {
    pub fn n_bins(&self) -> usize {
        self.total.len()
    }

    pub fn value(&self, track: usize, bin: usize) -> f32 {
        let total = self.total[bin];
        if total > 0.0 {
            self.votes[bin][track] / total
        } else {
            0.0
        }
    }
}

/// Sliding-window segmentation over the whole recording.
pub fn collect_activity(
    segmenter: &mut dyn Segmenter,
    audio: &WavAudio,
    window_ms: i64,
    shift_ms: i64,
    frame_step_ms: i64,
) -> DiarizeResult<Activity> {
    if window_ms <= 0 || shift_ms <= 0 || frame_step_ms <= 0 {
        return Err(DiarizeError::invalid_config(
            "window, shift and frame step must be positive",
        ));
    }

    let sample_rate = audio.sample_rate;
    if sample_rate != SAMPLE_RATE {
        return Err(DiarizeError::UnsupportedAudio(format!(
            "expected {} Hz audio, got {} Hz",
            SAMPLE_RATE, sample_rate
        )));
    }

    let duration_ms = audio.duration_ms() as f64;
    let n_bins = (duration_ms / frame_step_ms as f64).ceil() as usize + 1;
    let mut activity = Activity {
        votes: vec![[0.0; TRACKS]; n_bins],
        total: vec![0.0; n_bins],
    };

    let window_samples = ms_to_samples(window_ms).max(1);
    let shift_samples = ms_to_samples(shift_ms).max(1);
    let starts = window_starts(audio.samples.len(), window_samples, shift_samples);

    for start in starts {
        let end = (start + window_samples).min(audio.samples.len());
        let mut chunk = audio.samples_f32(start, end);
        if chunk.len() < window_samples {
            chunk.resize(window_samples, 0.0);
        }

        let classes = segmenter.classes(&chunk)?;
        if classes.is_empty() {
            return Err(DiarizeError::ModelMismatch(
                "the segmentation model returned no frames".to_string(),
            ));
        }

        let n_frames = classes.len() as f64;
        let frame_duration_ms = window_ms as f64 / n_frames;
        let window_start_ms = start as f64 * 1_000.0 / f64::from(sample_rate);

        for (frame, class) in classes.iter().enumerate() {
            let class = usize::from(*class);
            if class >= POWERSET.len() {
                return Err(DiarizeError::ModelMismatch(format!(
                    "the segmentation model returned unknown class {class}"
                )));
            }
            let time_ms = window_start_ms + (frame as f64 + 0.5) * frame_duration_ms;
            let bin = (time_ms / frame_step_ms as f64).round() as i64;
            if bin < 0 || bin as usize >= n_bins {
                continue;
            }
            let bin = bin as usize;
            activity.total[bin] += 1.0;
            for (track, active) in POWERSET[class].iter().enumerate() {
                if *active {
                    activity.votes[bin][track] += 1.0;
                }
            }
        }
    }

    Ok(activity)
}

fn window_starts(len: usize, window: usize, shift: usize) -> Vec<usize> {
    let stop = len.saturating_sub(window).saturating_add(shift).max(1);
    let mut starts: Vec<usize> = (0..stop).step_by(shift).collect();
    if starts.is_empty() {
        starts.push(0);
    }
    starts
}

/// Turn masks into sorted speech spans and mark mixed segments.
pub fn extract_segments(
    activity: &Activity,
    frame_step_ms: i64,
    activity_threshold: f32,
    max_gap_ms: i64,
    min_turn_ms: i64,
    max_overlap_ratio: f32,
) -> Vec<SegmentSpan> {
    if frame_step_ms <= 0 {
        return Vec::new();
    }

    let bin_ms = frame_step_ms;
    let gap_bins = (max_gap_ms.max(0) as f64 / bin_ms as f64).round() as usize;
    let min_bins = (min_turn_ms.max(0) as f64 / bin_ms as f64).round() as usize;
    let n_bins = activity.n_bins();
    let mut spans = Vec::new();

    for track in 0..TRACKS {
        let mask: Vec<bool> = (0..n_bins)
            .map(|bin| activity.value(track, bin) > activity_threshold)
            .collect();
        let merged = merge_runs(runs(&mask), gap_bins);
        for (a, b) in merged {
            if b - a < min_bins {
                continue;
            }

            let lo = a.saturating_sub(1);
            let hi = (b + 2).min(n_bins);
            let mut overlap = 0.0_f32;
            if hi > lo {
                let mut other = vec![false; hi - lo];
                for other_track in 0..TRACKS {
                    if other_track == track {
                        continue;
                    }
                    for (offset, bin) in (lo..hi).enumerate() {
                        other[offset] |= activity.value(other_track, bin) > activity_threshold;
                    }
                }
                overlap =
                    other.iter().filter(|active| **active).count() as f32 / other.len() as f32;
            }

            spans.push(SegmentSpan {
                start_ms: a as i64 * bin_ms,
                end_ms: b as i64 * bin_ms,
                track,
                mixed: overlap > max_overlap_ratio,
                overlap,
            });
        }
    }

    spans.sort_by(|left, right| {
        left.start_ms
            .cmp(&right.start_ms)
            .then(left.end_ms.cmp(&right.end_ms))
            .then(left.track.cmp(&right.track))
    });
    spans
}

fn runs(mask: &[bool]) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut index = 0;
    while index < mask.len() {
        if !mask[index] {
            index += 1;
            continue;
        }
        let start = index;
        while index + 1 < mask.len() && mask[index + 1] {
            index += 1;
        }
        runs.push((start, index + 1));
        index += 1;
    }
    runs
}

fn merge_runs(runs: Vec<(usize, usize)>, gap_bins: usize) -> Vec<(usize, usize)> {
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in runs {
        match merged.last_mut() {
            Some(last) if start.saturating_sub(last.1) <= gap_bins => {
                last.1 = end;
            }
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// ONNX pyannote segmentation-3.0 model.
pub struct OnnxSegmenter {
    session: Mutex<Session>,
    window_samples: usize,
}

impl OnnxSegmenter {
    pub fn new(
        environment: &Environment,
        model: &Path,
        threads: usize,
        window_samples: usize,
    ) -> DiarizeResult<Self> {
        let session = open_session(environment, model, threads)?;
        if session.inputs().len() != 1 || session.outputs().len() != 1 {
            return Err(DiarizeError::ModelMismatch(
                "the segmentation model must have exactly one input and one output".to_string(),
            ));
        }
        if let ValueType::Tensor { shape, .. } = session.outputs()[0].dtype()
            && shape.len() == 3
            && shape[2] > 0
            && shape[2] as usize != POWERSET.len()
        {
            return Err(DiarizeError::ModelMismatch(format!(
                "the segmentation model returns {} classes instead of {}",
                shape[2],
                POWERSET.len()
            )));
        }

        Ok(Self {
            session: Mutex::new(session),
            window_samples,
        })
    }
}

impl Segmenter for OnnxSegmenter {
    fn classes(&mut self, window: &[f32]) -> DiarizeResult<Vec<u8>> {
        if window.len() != self.window_samples {
            return Err(DiarizeError::ModelMismatch(format!(
                "the segmentation window has {} samples instead of {}",
                window.len(),
                self.window_samples
            )));
        }

        let input = Tensor::from_array((
            [1_usize, 1, window.len()],
            window.to_vec().into_boxed_slice(),
        ))
        .map_err(|error| DiarizeError::Inference(error.to_string()))?;

        let mut session = self
            .session
            .lock()
            .map_err(|_| DiarizeError::LockPoisoned)?;
        let outputs = session
            .run(ort::inputs![input])
            .map_err(|error| DiarizeError::Inference(error.to_string()))?;
        let (_shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|error| DiarizeError::ModelMismatch(error.to_string()))?;

        if data.is_empty() || data.len() % POWERSET.len() != 0 {
            return Err(DiarizeError::ModelMismatch(format!(
                "the segmentation model returned {} values, expected a multiple of {}",
                data.len(),
                POWERSET.len()
            )));
        }

        let mut classes = Vec::with_capacity(data.len() / POWERSET.len());
        for frame in data.as_chunks::<7>().0 {
            let mut best = 0;
            let mut best_value = frame[0];
            for (index, value) in frame.iter().enumerate().skip(1) {
                if *value > best_value {
                    best = index;
                    best_value = *value;
                }
            }
            classes.push(best as u8);
        }
        Ok(classes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activity(values: &[[f32; 3]]) -> Activity {
        Activity {
            votes: values.to_vec(),
            total: vec![1.0; values.len()],
        }
    }

    #[test]
    fn powerset_matches_pyannote_classes() {
        assert_eq!(POWERSET[0], [false, false, false]);
        assert_eq!(POWERSET[6], [false, true, true]);
        assert_eq!(POWERSET[4], [true, true, false]);
    }

    #[test]
    fn runs_are_merged_and_filtered() {
        // Track 0 speaks from 0 to 2 s with a 200 ms pause and a 1 s run.
        let n = 400;
        let mut values = vec![[0.0_f32; 3]; n];
        for value in values.iter_mut().take(150) {
            value[0] = 1.0;
        }
        for value in values.iter_mut().take(170).skip(150) {
            value[0] = 1.0;
        }
        for value in values.iter_mut().take(300).skip(250) {
            value[0] = 1.0;
        }
        let spans = extract_segments(&activity(&values), 10, 0.5, 500, 300, 0.2);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].start_ms, 0);
        assert_eq!(spans[0].end_ms, 1_700);
        assert_eq!(spans[1].start_ms, 2_500);
        assert_eq!(spans[1].end_ms, 3_000);
    }

    #[test]
    fn overlapping_tracks_mark_mixed_segments() {
        let mut values = vec![[0.0_f32; 3]; 300];
        for value in values.iter_mut().take(200) {
            value[0] = 1.0;
        }
        for value in values.iter_mut().take(150).skip(50) {
            value[1] = 1.0;
        }
        let spans = extract_segments(&activity(&values), 10, 0.5, 0, 100, 0.2);
        assert_eq!(spans.len(), 2);
        assert!(spans.iter().any(|span| span.track == 0 && span.mixed));
        assert!(spans.iter().any(|span| span.track == 1 && span.mixed));
    }

    #[test]
    fn quiet_audio_produces_no_spans() {
        let values = vec![[0.0_f32; 3]; 1_000];
        assert!(extract_segments(&activity(&values), 10, 0.5, 500, 300, 0.2).is_empty());
    }

    #[test]
    fn window_starts_cover_the_recording() {
        assert_eq!(window_starts(10, 4, 2), vec![0, 2, 4, 6]);
        assert_eq!(window_starts(3, 4, 2), vec![0]);
        assert_eq!(window_starts(160_000, 160_000, 16_000), vec![0]);
    }
}
