use std::fs;
use std::path::Path;

use super::config::SAMPLE_RATE;
use super::error::{DiarizeError, DiarizeResult};

/// Decoded normalized audio: mono, 16-bit PCM, 16 kHz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WavAudio {
    pub samples: Vec<i16>,
    pub sample_rate: u32,
}

impl WavAudio {
    pub fn duration_ms(&self) -> i64 {
        if self.samples.is_empty() {
            return 0;
        }
        let frames = self.samples.len() as i64;
        (frames * 1_000 + i64::from(SAMPLE_RATE) / 2) / i64::from(SAMPLE_RATE)
    }

    /// Convert a sample range to `f32` in `[-1.0, 1.0)`.
    pub fn samples_f32(&self, start: usize, end: usize) -> Vec<f32> {
        let end = end.min(self.samples.len());
        self.samples[start.min(end)..end]
            .iter()
            .map(|sample| f32::from(*sample) / 32_768.0)
            .collect()
    }
}

/// Read a WAV produced by the import pipeline.
///
/// Only mono/16 kHz/16-bit integer PCM is accepted: resampling and decoding
/// belong to TASK-008, and silently accepting another format would make the
/// fbank/embedding path wrong.
pub fn read_wav(path: &Path) -> DiarizeResult<WavAudio> {
    let metadata = fs::metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            DiarizeError::FileNotFound
        } else {
            DiarizeError::Io(error)
        }
    })?;
    if !metadata.is_file() {
        return Err(DiarizeError::FileNotFile);
    }
    if metadata.len() == 0 {
        return Err(DiarizeError::FileEmpty);
    }

    let mut reader = hound::WavReader::open(path)
        .map_err(|error| DiarizeError::InvalidWav(error.to_string()))?;
    let spec = reader.spec();

    if spec.channels != 1 {
        return Err(DiarizeError::UnsupportedAudio(format!(
            "expected mono audio, got {} channels",
            spec.channels
        )));
    }
    if spec.sample_rate != SAMPLE_RATE {
        return Err(DiarizeError::UnsupportedAudio(format!(
            "expected {} Hz audio, got {} Hz",
            SAMPLE_RATE, spec.sample_rate
        )));
    }
    if spec.bits_per_sample != 16 || spec.sample_format != hound::SampleFormat::Int {
        return Err(DiarizeError::UnsupportedAudio(
            "expected 16-bit integer PCM audio".to_string(),
        ));
    }

    let samples = reader
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| DiarizeError::InvalidWav(error.to_string()))?;

    if samples.is_empty() {
        return Err(DiarizeError::FileEmpty);
    }

    Ok(WavAudio {
        samples,
        sample_rate: spec.sample_rate,
    })
}

/// A centered crop of at most `max_ms` milliseconds.
pub(crate) fn center_crop(samples: &[i16], max_ms: i64) -> Vec<f32> {
    let max = ms_to_samples(max_ms);
    if samples.len() <= max {
        return samples
            .iter()
            .map(|sample| f32::from(*sample) / 32_768.0)
            .collect();
    }
    let start = (samples.len() - max) / 2;
    samples[start..start + max]
        .iter()
        .map(|sample| f32::from(*sample) / 32_768.0)
        .collect()
}

pub(crate) fn ms_to_samples(ms: i64) -> usize {
    let samples = ms.max(0) as i128 * i128::from(SAMPLE_RATE) / 1_000;
    samples.clamp(0, usize::MAX as i128) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_rounds_to_nearest_millisecond() {
        let audio = WavAudio {
            samples: vec![0; SAMPLE_RATE as usize],
            sample_rate: SAMPLE_RATE,
        };
        assert_eq!(audio.duration_ms(), 1_000);

        let audio = WavAudio {
            samples: vec![0; 8],
            sample_rate: SAMPLE_RATE,
        };
        assert_eq!(audio.duration_ms(), 1);
    }

    #[test]
    fn center_crop_uses_the_middle_and_preserves_amplitude() {
        let samples: Vec<i16> = (0..16_000).map(|index| index as i16).collect();
        let crop = center_crop(&samples, 100);
        assert_eq!(crop.len(), 1_600);
        assert!((crop[0] - 7_200.0 / 32_768.0).abs() < f32::EPSILON);
    }

    #[test]
    fn center_crop_keeps_short_audio_intact() {
        let samples = vec![1_i16, -2, 3];
        let crop = center_crop(&samples, 1_000);
        assert_eq!(crop.len(), 3);
    }
}
