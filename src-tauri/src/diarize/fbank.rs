use kaldi_fbank::online::OnlineFbank;
use kaldi_fbank::options::{FbankOptions, WindowType};

use super::config::SAMPLE_RATE;
use super::error::{DiarizeError, DiarizeResult};

pub const NUM_MEL_BINS: usize = 80;

/// Kaldi-compatible log-mel filterbank features with cepstral mean
/// normalization.
///
/// The parameters match pyannote's WeSpeaker front-end and the TASK-001 spike:
/// 80 mel bins, 25/10 ms frames, Hamming window, no dither, sniped edges,
/// power-of-two FFT. The waveform is scaled to the int16 range before fbank,
/// as in `spike/lib/embed.py`.
pub struct FbankFeatures {
    /// Row-major `[n_frames][NUM_MEL_BINS]`.
    pub values: Vec<f32>,
    pub n_frames: usize,
}

pub fn compute_fbank(samples: &[f32]) -> DiarizeResult<FbankFeatures> {
    if samples.is_empty() {
        return Err(DiarizeError::TooShort);
    }

    let scaled: Vec<f32> = samples.iter().map(|sample| sample * 32_768.0).collect();
    let mut options = FbankOptions::default();
    options.frame_opts.samp_freq = SAMPLE_RATE as f32;
    options.frame_opts.frame_length_ms = 25.0;
    options.frame_opts.frame_shift_ms = 10.0;
    options.frame_opts.dither = 0.0;
    options.frame_opts.snip_edges = true;
    options.frame_opts.round_to_power_of_two = true;
    options.frame_opts.window_type = WindowType::Hamming;
    options.mel_opts.num_bins = NUM_MEL_BINS as i32;
    options.use_energy = false;

    let mut extractor = OnlineFbank::new(options);
    extractor.accept_waveform(SAMPLE_RATE as f32, &scaled);
    extractor.input_finished();

    let n_frames = extractor.num_frames_ready() as usize;
    if n_frames == 0 {
        return Err(DiarizeError::TooShort);
    }

    let dim = extractor.dim() as usize;
    if dim != NUM_MEL_BINS {
        return Err(DiarizeError::ModelMismatch(format!(
            "fbank produced {dim} bins instead of {NUM_MEL_BINS}"
        )));
    }

    let mut values = Vec::with_capacity(n_frames * dim);
    for frame in 0..n_frames {
        values.extend_from_slice(extractor.get_frame(frame as i32));
    }

    // Cepstral mean normalization over time, per mel bin.
    let mut mean = vec![0.0_f64; dim];
    for frame in values.chunks_exact(dim) {
        for (index, value) in frame.iter().enumerate() {
            mean[index] += f64::from(*value);
        }
    }
    for value in &mut mean {
        *value /= n_frames as f64;
    }
    for frame in values.chunks_exact_mut(dim) {
        for (index, value) in frame.iter_mut().enumerate() {
            *value -= mean[index] as f32;
        }
    }

    Ok(FbankFeatures { values, n_frames })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn synthetic_signal(len: usize) -> Vec<f32> {
        (0..len)
            .map(|index| {
                let i = index as f32;
                let phase = 2.0 * std::f32::consts::PI;
                let tone = 0.5 * (phase * 440.0 * i / 16_000.0).sin()
                    + 0.25 * (phase * 1_234.0 * i / 16_000.0).sin();
                let noise = ((index as i32 * 37) % 101 - 50) as f32 / 500.0;
                tone + noise
            })
            .collect()
    }

    #[test]
    fn frame_count_matches_kaldi_framing() {
        let features = compute_fbank(&synthetic_signal(4_000)).expect("fbank");
        assert_eq!(features.n_frames, 23);
        assert_eq!(features.values.len(), 23 * NUM_MEL_BINS);
    }

    #[test]
    fn features_are_deterministic_and_mean_normalized() {
        let signal = synthetic_signal(8_000);
        let first = compute_fbank(&signal).expect("fbank");
        let second = compute_fbank(&signal).expect("fbank");
        assert_eq!(first.values, second.values);

        for bin in 0..NUM_MEL_BINS {
            let mean: f32 = (0..first.n_frames)
                .map(|frame| first.values[frame * NUM_MEL_BINS + bin])
                .sum::<f32>()
                / first.n_frames as f32;
            assert!(mean.abs() < 1e-4, "bin {bin} mean is {mean}");
        }
    }

    #[test]
    fn empty_audio_is_rejected() {
        assert!(matches!(compute_fbank(&[]), Err(DiarizeError::TooShort)));
        assert!(matches!(
            compute_fbank(&[0.0; 100]),
            Err(DiarizeError::TooShort)
        ));
    }

    #[test]
    fn matches_the_torchaudio_reference() {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("testdata/fbank_golden.json")).expect("golden json");
        let samples = golden["samples"].as_u64().expect("samples") as usize;
        let frames = golden["frames"].as_u64().expect("frames") as usize;
        let dim = golden["dim"].as_u64().expect("dim") as usize;
        let expected: Vec<f32> = golden["values"]
            .as_array()
            .expect("values")
            .iter()
            .flat_map(|row| {
                row.as_array()
                    .expect("row")
                    .iter()
                    .map(|value| value.as_f64().expect("float") as f32)
            })
            .collect();

        let signal: Vec<f32> = (0..samples)
            .map(|index| {
                let value = ((index as i64 * 7_919 + 12_345) % 20_001) - 10_000;
                value as f32 / 32_768.0
            })
            .collect();
        let features = compute_fbank(&signal).expect("fbank");

        let mut worst = 0.0_f32;
        for frame in 0..frames {
            for bin in 0..dim {
                let actual = features.values[frame * dim + bin];
                let reference = expected[frame * dim + bin];
                worst = worst.max((actual - reference).abs());
            }
        }
        assert!(worst < 1e-3, "worst fbank difference is {worst}");
    }
}
