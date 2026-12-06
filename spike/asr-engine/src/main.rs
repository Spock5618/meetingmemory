//! Spike: whisper.cpp through `whisper-rs` on a synthetic 16 kHz mono WAV.
//!
//! Usage: asr-engine-probe <model.bin> <audio.wav> <language> [threads] [flags]
//!
//! Flags (all optional):
//!   --no-token-timestamps   disable token timestamps
//!   --offset-ms=N           pass `offset_ms` to whisper.cpp
//!   --no-context=0|1        override `no_context`
//!   --audio-ctx=N           override `audio_ctx`
//!   --suppress-blank=0|1    override `suppress_blank`
//!   --single-segment=0|1    override `single_segment`
//!   --temp-inc=F            override `temperature_inc`
//!   --flash-attn            enable flash attention (CLI default)
//!   --use-gpu               request the GPU backend (CLI default)
//!   --raw-ffi               bypass whisper-rs wrappers and call whisper_full directly
//!
//! The probe prints WAV diagnostics (sample count, non-silent offsets), raw
//! segment bounds and words with millisecond timestamps. No audio, model or
//! transcript is committed.

use std::ffi::CString;
use std::path::Path;
use std::time::Instant;

use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
};

#[derive(Debug)]
struct Word {
    text: String,
    start_ms: i64,
    end_ms: i64,
}

fn read_wav(path: &Path) -> Result<(hound::WavSpec, Vec<f32>), String> {
    let mut reader = hound::WavReader::open(path).map_err(|error| error.to_string())?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.sample_rate != 16_000 {
        return Err(format!(
            "expected mono 16 kHz, got {} channels at {} Hz",
            spec.channels, spec.sample_rate
        ));
    }
    let mut samples = Vec::new();
    match spec.sample_format {
        hound::SampleFormat::Int => {
            let scale = 1.0 / 32768.0;
            for sample in reader.samples::<i16>() {
                samples.push(sample.map_err(|error| error.to_string())? as f32 * scale);
            }
        }
        hound::SampleFormat::Float => {
            for sample in reader.samples::<f32>() {
                samples.push(sample.map_err(|error| error.to_string())?);
            }
        }
    }
    Ok((spec, samples))
}

fn first_above(samples: &[f32], threshold: f32) -> Option<usize> {
    samples.iter().position(|sample| sample.abs() > threshold)
}

fn last_above(samples: &[f32], threshold: f32) -> Option<usize> {
    samples.iter().rposition(|sample| sample.abs() > threshold)
}

fn ms(index: usize) -> i64 {
    index as i64 * 1000 / 16_000
}

fn collect(
    state: &WhisperState,
    token_eot: i32,
    token_timestamps: bool,
) -> Result<(String, Vec<Word>), String> {
    let mut full_text = String::new();
    let mut words: Vec<Word> = Vec::new();

    for (index, segment) in state.as_iter().enumerate() {
        let text = segment.to_str_lossy().map_err(|error| error.to_string())?;
        eprintln!(
            "segment[{index}] t0={} t1={} text={:?}",
            segment.start_timestamp(),
            segment.end_timestamp(),
            text
        );
        full_text.push_str(&text);
        if !token_timestamps {
            continue;
        }

        let mut current = String::new();
        let mut start_token: i64 = -1;
        let mut end_token: i64 = -1;
        for index in 0..segment.n_tokens() {
            let token = segment
                .get_token(index)
                .ok_or_else(|| "token index out of range".to_string())?;
            if token.token_id() >= token_eot {
                continue;
            }
            let token_text = token.to_str_lossy().map_err(|error| error.to_string())?;
            let data = token.token_data();
            let starts_word = token_text.starts_with(' ') || current.is_empty();
            if starts_word && !current.is_empty() {
                words.push(Word {
                    text: current.trim().to_string(),
                    start_ms: start_token * 10,
                    end_ms: end_token * 10,
                });
                current.clear();
                start_token = -1;
            }
            if current.is_empty() {
                start_token = data.t0;
            }
            current.push_str(&token_text);
            end_token = data.t1;
        }
        if !current.trim().is_empty() {
            words.push(Word {
                text: current.trim().to_string(),
                start_ms: start_token * 10,
                end_ms: end_token * 10,
            });
        }
    }

    Ok((full_text, words))
}

/// Direct C-API path that mirrors the CLI's parameter setup. Used to separate
/// wrapper behaviour from whisper.cpp behaviour.
fn run_raw_ffi(
    model: &Path,
    samples: &[f32],
    language: &str,
    threads: i32,
    flash_attn: bool,
    use_gpu: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let model_c = CString::new(model.to_string_lossy().as_bytes())?;
    let language_c = CString::new(language)?;
    unsafe {
        let mut cparams = whisper_rs_sys::whisper_context_default_params();
        cparams.use_gpu = use_gpu;
        cparams.flash_attn = flash_attn;
        let ctx = whisper_rs_sys::whisper_init_from_file_with_params(model_c.as_ptr(), cparams);
        if ctx.is_null() {
            return Err("whisper_init_from_file_with_params failed".into());
        }
        let mut params = whisper_rs_sys::whisper_full_default_params(
            whisper_rs_sys::whisper_sampling_strategy_WHISPER_SAMPLING_GREEDY,
        );
        params.n_threads = threads;
        params.print_progress = true;
        params.print_timestamps = true;
        params.print_special = false;
        params.print_realtime = false;
        params.translate = false;
        params.language = language_c.as_ptr();
        params.token_timestamps = true;
        params.audio_ctx = 0;
        params.no_context = true;
        params.suppress_blank = true;
        params.greedy.best_of = -1;
        let ret = whisper_rs_sys::whisper_full(ctx, params, samples.as_ptr(), samples.len() as i32);
        if ret != 0 {
            whisper_rs_sys::whisper_free(ctx);
            return Err(format!("whisper_full failed: {ret}").into());
        }
        let count = whisper_rs_sys::whisper_full_n_segments(ctx);
        println!("raw_ffi segments={count}");
        for index in 0..count {
            let t0 = whisper_rs_sys::whisper_full_get_segment_t0(ctx, index);
            let t1 = whisper_rs_sys::whisper_full_get_segment_t1(ctx, index);
            let text = whisper_rs_sys::whisper_full_get_segment_text(ctx, index);
            let text = if text.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(text)
                    .to_string_lossy()
                    .into_owned()
            };
            println!("raw_segment[{index}] t0={t0} t1={t1} text={text:?}");
        }
        whisper_rs_sys::whisper_free(ctx);
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: asr-engine-probe <model.bin> <audio.wav> <language> [threads] [flags]");
        std::process::exit(2);
    }
    let model_path = Path::new(&args[1]);
    let wav_path = Path::new(&args[2]);
    let language = &args[3];
    let threads: i32 = args
        .get(4)
        .and_then(|value| value.parse().ok())
        .unwrap_or(4);

    let mut token_timestamps = true;
    let mut offset_ms: i32 = 0;
    let mut no_context: Option<bool> = None;
    let mut audio_ctx: i32 = 0;
    let mut suppress_blank: Option<bool> = None;
    let mut single_segment: Option<bool> = None;
    let mut temperature_inc: Option<f32> = None;
    let mut flash_attn = false;
    let mut use_gpu = false;
    let mut raw_ffi = false;
    for arg in args.iter().skip(5) {
        match arg.as_str() {
            "--no-token-timestamps" => token_timestamps = false,
            _ if arg.starts_with("--offset-ms=") => {
                offset_ms = arg["--offset-ms=".len()..].parse()?;
            }
            _ if arg.starts_with("--no-context=") => {
                no_context = Some(&arg["--no-context=".len()..] == "1");
            }
            _ if arg.starts_with("--audio-ctx=") => {
                audio_ctx = arg["--audio-ctx=".len()..].parse()?;
            }
            _ if arg.starts_with("--suppress-blank=") => {
                suppress_blank = Some(&arg["--suppress-blank=".len()..] == "1");
            }
            _ if arg.starts_with("--single-segment=") => {
                single_segment = Some(&arg["--single-segment=".len()..] == "1");
            }
            _ if arg.starts_with("--temp-inc=") => {
                temperature_inc = Some(arg["--temp-inc=".len()..].parse()?);
            }
            "--flash-attn" => flash_attn = true,
            "--use-gpu" => use_gpu = true,
            "--raw-ffi" => raw_ffi = true,
            other => {
                eprintln!("unknown flag: {other}");
                std::process::exit(2);
            }
        }
    }

    let (spec, samples) = read_wav(wav_path)?;
    let audio_ms = samples.len() as i64 * 1000 / 16_000;
    println!(
        "wav spec: channels={} rate={} bits={} format={:?}",
        spec.channels, spec.sample_rate, spec.bits_per_sample, spec.sample_format
    );
    println!("samples={} audio_ms={audio_ms}", samples.len());
    for threshold in [0.0001_f32, 0.001, 0.005, 0.01] {
        let first = first_above(&samples, threshold).map(ms);
        let last = last_above(&samples, threshold).map(ms);
        println!("threshold={threshold} first_non_silent_ms={first:?} last_non_silent_ms={last:?}");
    }
    println!(
        "peaks: min={:.6} max={:.6}",
        samples.iter().fold(f32::INFINITY, |a, &b| a.min(b)),
        samples.iter().fold(f32::NEG_INFINITY, |a, &b| a.max(b))
    );

    if raw_ffi {
        return run_raw_ffi(model_path, &samples, language, threads, flash_attn, use_gpu);
    }

    let load_started = Instant::now();
    let mut context_params = WhisperContextParameters::default();
    context_params.flash_attn(flash_attn).use_gpu(use_gpu);
    let ctx = WhisperContext::new_with_params(model_path, context_params)?;
    let load_elapsed = load_started.elapsed();

    let mut state = ctx.create_state()?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: -1 });
    params.set_language(Some(language));
    params.set_translate(false);
    params.set_n_threads(threads);
    params.set_offset_ms(offset_ms);
    params.set_token_timestamps(token_timestamps);
    params.set_print_realtime(false);
    params.set_print_progress(false);
    params.set_print_special(false);
    if let Some(value) = no_context {
        params.set_no_context(value);
    }
    if audio_ctx != 0 {
        params.set_audio_ctx(audio_ctx);
    }
    if let Some(value) = suppress_blank {
        params.set_suppress_blank(value);
    }
    if let Some(value) = single_segment {
        params.set_single_segment(value);
    }
    if let Some(value) = temperature_inc {
        params.set_temperature_inc(value);
    }

    let eot = ctx.token_eot();
    let run_started = Instant::now();
    state.full(params, &samples)?;
    let run_elapsed = run_started.elapsed();
    let (text, words) = collect(&state, eot, token_timestamps)?;

    println!("model_load_ms={}", load_elapsed.as_millis());
    println!("inference_ms={}", run_elapsed.as_millis());
    println!(
        "settings: token_timestamps={token_timestamps} offset_ms={offset_ms} threads={threads} flash_attn={flash_attn} use_gpu={use_gpu}"
    );
    println!(
        "rtf={:.4}",
        run_elapsed.as_secs_f64() / (audio_ms as f64 / 1000.0)
    );
    println!("segments={}", state.full_n_segments());
    println!("words={}", words.len());
    println!("text={}", text.trim());
    for word in words.iter().take(80) {
        println!(
            "word\t{}\t{}\t{}",
            word.start_ms,
            word.end_ms,
            word.text.replace('\n', " ")
        );
    }
    Ok(())
}
