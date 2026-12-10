//! PCM slicing for normalized mono/16 kHz WAV. No ffmpeg, no ONNX.

use std::path::Path;

use super::error::{VoiceExamplesError, VoiceExamplesResult};

/// Sample rate of every normalized meeting WAV.
pub const NORMALIZED_SAMPLE_RATE: u32 = 16_000;

/// Copy `[start_ms, end_ms)` of a normalized WAV into `output`.
///
/// Only 16-bit integer mono WAV is accepted; everything else is reported as an
/// invalid audio source instead of being guessed.
pub fn slice_wav(
    input: &Path,
    start_ms: i64,
    end_ms: i64,
    output: &Path,
) -> VoiceExamplesResult<()> {
    if start_ms < 0 || end_ms <= start_ms {
        return Err(VoiceExamplesError::Audio(hound::Error::InvalidSampleFormat));
    }
    let mut reader = hound::WavReader::open(input)?;
    let spec = reader.spec();
    if spec.channels != 1
        || spec.sample_rate != NORMALIZED_SAMPLE_RATE
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
    {
        return Err(VoiceExamplesError::Audio(hound::Error::InvalidSampleFormat));
    }

    let start_sample = ms_to_sample(start_ms);
    let end_sample = ms_to_sample(end_ms);
    let total = reader.duration() as u64;
    let start_sample = start_sample.min(total);
    let end_sample = end_sample.min(total);
    if end_sample <= start_sample {
        return Err(VoiceExamplesError::Audio(hound::Error::InvalidSampleFormat));
    }

    let mut writer = hound::WavWriter::create(
        output,
        hound::WavSpec {
            channels: 1,
            sample_rate: NORMALIZED_SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;

    let mut written = 0_u64;
    for (index, sample) in reader.samples::<i16>().enumerate() {
        let index = index as u64;
        if index < start_sample {
            continue;
        }
        if index >= end_sample {
            break;
        }
        writer.write_sample(sample?)?;
        written += 1;
    }
    writer.finalize()?;
    if written == 0 {
        return Err(VoiceExamplesError::Audio(hound::Error::InvalidSampleFormat));
    }
    Ok(())
}

fn ms_to_sample(ms: i64) -> u64 {
    let samples = (ms.max(0) as u128) * u128::from(NORMALIZED_SAMPLE_RATE) / 1_000;
    u64::try_from(samples).unwrap_or(u64::MAX)
}
