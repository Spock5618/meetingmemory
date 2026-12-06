"""Generate synthetic multi-voice fixtures for UX-001 diagnostics.

Everything here is synthetic: TTS voices from ffmpeg's `flite` filter, varied
neutral sentences (no PII), a low white-noise floor, and controlled pauses /
overlaps. Output is written to an external temp directory and is never
committed (all *.wav are git-ignored anyway).

Usage:
    python3 spike/ux001_make_fixtures.py --out /tmp/opencode/ux001

Voices: slt (female), awb, rms, kal (male). Text differs per utterance so the
embedder does not see byte-identical audio.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import tempfile
import wave

import numpy as np

SR = 16_000
VOICES = ["slt", "awb", "rms", "kal"]

# Neutral, synthetic sentences: no names, no contact details, no real content.
SENTENCES = [
    "The quarterly planning session starts after the morning briefing.",
    "We should review the draft document before the next discussion.",
    "The timeline looks reasonable but the second milestone needs work.",
    "Please share the updated outline with the group when ready.",
    "A short break is planned between the two working sessions.",
    "The budget figures were checked against the previous report.",
    "Let us compare the two options and decide on the simpler one.",
    "The support team will prepare a summary of the open questions.",
    "We agreed to move the review to the following week.",
    "The current approach is stable enough for an initial test.",
    "One more round of feedback would help before we freeze the plan.",
    "The numbers in the appendix should match the main table.",
    "I think the second proposal is clearer than the first one.",
    "Could we keep the meeting notes short and structured?",
    "The schedule change affects only the final stage.",
    "We need a small demonstration of the updated workflow.",
]


def synth(voice: str, text: str) -> np.ndarray:
    """Render one sentence to 16 kHz mono float samples."""
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as handle:
        path = handle.name
    try:
        subprocess.run(
            [
                "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
                "-f", "lavfi", "-i", f"flite=text='{text}':voice={voice}",
                "-ar", str(SR), "-ac", "1", "-c:a", "pcm_s16le", path,
            ],
            check=True,
        )
        with wave.open(path, "rb") as source:
            frames = source.readframes(source.getnframes())
            samples = np.frombuffer(frames, dtype="<i2").astype(np.float32) / 32768.0
    finally:
        os.unlink(path)
    return trim(samples)


def trim(samples: np.ndarray, threshold: float = 0.01, pad_ms: int = 50) -> np.ndarray:
    loud = np.flatnonzero(np.abs(samples) > threshold)
    if loud.size == 0:
        return samples
    start = max(0, loud[0] - int(SR * pad_ms / 1000))
    end = min(len(samples), loud[-1] + int(SR * pad_ms / 1000))
    return samples[start:end]


def utterance(voice_index: int, sentence_index: int) -> np.ndarray:
    return synth(
        VOICES[voice_index % len(VOICES)],
        SENTENCES[sentence_index % len(SENTENCES)],
    )


def place(timeline: np.ndarray, audio: np.ndarray, at: float) -> tuple[np.ndarray, float, float]:
    start = int(at * SR)
    end = start + len(audio)
    if end > len(timeline):
        grown = np.zeros(end - len(timeline), dtype=np.float32)
        timeline = np.concatenate([timeline, grown])
    timeline[start:end] += audio
    return timeline, start / SR, end / SR


def build(script, duration_s: float, noise: float, seed: int) -> tuple[np.ndarray, list]:
    """Fill a timeline with utterances given as (voice, sentence, gap[, clip_ms])."""
    rng = np.random.default_rng(seed)
    timeline = np.zeros(int(duration_s * SR), dtype=np.float32)
    cursor = 0.4
    turns = []
    for item in script:
        voice, sentence, gap = item[0], item[1], item[2]
        clip_ms = item[3] if len(item) > 3 else None
        audio = utterance(voice, sentence)
        if clip_ms:
            audio = audio[: int(clip_ms * SR / 1000)]
        cursor += gap
        timeline, start, end = place(timeline, audio, cursor)
        turns.append((start, end, voice))
        cursor = end
    noise_floor = rng.normal(0.0, noise, size=len(timeline)).astype(np.float32)
    timeline = timeline + noise_floor
    peak = float(np.max(np.abs(timeline))) or 1.0
    timeline = timeline / peak * 0.89
    return timeline, turns


def build_varied(script, duration_s: float, noise: float, seed: int) -> tuple[np.ndarray, list]:
    """Like `build`, but each utterance gets its own room response and gain.

    Real utterances of one speaker differ in level, room colouration and
    background; this stress fixture checks how much that alone moves the
    per-utterance cosine distribution.
    """
    rng = np.random.default_rng(seed)
    timeline = np.zeros(int(duration_s * SR), dtype=np.float32)
    cursor = 0.4
    turns = []
    for item in script:
        voice, sentence, gap = item[0], item[1], item[2]
        clip_ms = item[3] if len(item) > 3 else None
        audio = utterance(voice, sentence)
        if clip_ms:
            audio = audio[: int(clip_ms * SR / 1000)]
        impulse_length = int(0.08 * SR)
        decay = np.exp(-np.arange(impulse_length) / (0.02 * SR))
        impulse = rng.normal(0.0, 1.0, impulse_length) * decay
        impulse[0] = 1.0
        audio = np.convolve(audio, impulse, mode="full")[: len(audio)]
        audio = audio * float(rng.uniform(0.55, 1.0))
        cursor += gap
        timeline, start, end = place(timeline, audio, cursor)
        turns.append((start, end, voice))
        cursor = end
    timeline = timeline + rng.normal(0.0, noise, size=len(timeline)).astype(np.float32)
    peak = float(np.max(np.abs(timeline))) or 1.0
    return timeline / peak * 0.89, turns


def write_wav(path: str, samples: np.ndarray) -> None:
    pcm = np.clip(samples * 32767.0, -32768, 32767).astype("<i2")
    with wave.open(path, "wb") as target:
        target.setnchannels(1)
        target.setsampwidth(2)
        target.setframerate(SR)
        target.writeframes(pcm.tobytes())


def round_robin(voices: int, turns: int, start_sentence: int = 0, gap_range=(0.4, 1.0)):
    rng = np.random.default_rng(7 + voices)
    script = []
    for index in range(turns):
        gap = float(rng.uniform(*gap_range))
        script.append((index % voices, start_sentence + index, gap))
    return script


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)

    fixtures = {}

    # 2 voices: 12 turns, 4-7 s each, 0.4-1.0 s pauses.
    fixtures["voices2"] = build(round_robin(2, 12), 90.0, 0.0005, 1)
    # 3 voices.
    fixtures["voices3"] = build(round_robin(3, 15), 120.0, 0.0005, 2)
    # 4 voices, normal turn length.
    fixtures["voices4"] = build(round_robin(4, 20), 160.0, 0.0005, 3)
    # 4 voices, rapid exchange: short utterances (they are naturally 2-3 s).
    fixtures["voices4_short"] = build(round_robin(4, 60), 240.0, 0.0005, 4)
    # 4 voices, noisier line (about -35 dBFS floor).
    fixtures["voices4_noisy"] = build(round_robin(4, 20), 160.0, 0.012, 5)
    # 4 voices where every utterance has its own room response and level.
    fixtures["voices4_rooms"] = build_varied(round_robin(4, 20), 160.0, 0.002, 12)
    # 4 voices, long recording with a mix of long and short turns.
    long_script = []
    for index in range(160):
        gap = 0.3 + 0.5 * ((index * 7) % 5) / 4.0
        long_script.append((index % 4, index, gap))
    fixtures["voices4_long"] = build(long_script, 900.0, 0.0005, 6)
    # 4 voices with deliberate overlaps: every third turn starts inside the
    # previous one (negative gap), so the segmenter sees two active tracks.
    overlap_script = round_robin(4, 18)
    overlap_script = [
        (voice, sentence, -1.2 if index % 3 == 2 else gap)
        for index, (voice, sentence, gap) in enumerate(overlap_script)
    ]
    fixtures["voices4_overlap"] = build(overlap_script, 160.0, 0.0005, 8)

    # Hard case: four voices, every utterance clipped to ~1.2 s (close to
    # min_embed_ms = 800 ms), short pauses and periodic overlaps.
    hard_script = []
    for index in range(150):
        gap = 0.55 + 0.05 * ((index * 3) % 7) / 6.0
        if index % 4 == 3:
            gap -= 0.5
        hard_script.append((index % 4, index, gap, 1_200))
    fixtures["voices4_hard"] = build(hard_script, 320.0, 0.004, 10)

    # Very short turns: 0.6 s each, below min_embed_ms, so they can only be
    # assigned through the 5 s fallback crop.
    tick_script = []
    for index in range(120):
        gap = 0.7 + 0.05 * (index % 5)
        tick_script.append((index % 4, index, gap, 600))
    fixtures["voices4_ticks"] = build(tick_script, 240.0, 0.004, 13)

    # Stress: 0.9 s fragments (just above min_embed_ms) of different sentences,
    # each with its own room response and level. Same voice, very different
    # phonetic content and channel.
    frag_script = []
    for index in range(120):
        gap = 0.7 + 0.05 * (index % 4)
        frag_script.append((index % 4, index, gap, 900))
    fixtures["voices4_frag"] = build_varied(frag_script, 260.0, 0.004, 14)

    # Same stress case at the scale of a long meeting (~15 min of fragments).
    frag_long_script = []
    for index in range(450):
        gap = 0.6 + 0.05 * (index % 4)
        frag_long_script.append((index % 4, index, gap, 900))
    fixtures["voices4_frag_long"] = build_varied(frag_long_script, 900.0, 0.004, 15)

    # Babble: three foreground voices plus a quiet fourth voice talking
    # continuously underneath (about -18 dB relative to the foreground).
    babble, babble_turns = build(round_robin(3, 24), 200.0, 0.0005, 11)
    background = np.zeros_like(babble)
    cursor = 0.0
    index = 0
    while cursor < len(background) / SR:
        piece = utterance(3, index)
        background, _, cursor = place(background, piece, cursor)
        cursor += 0.2
        index += 1
    background = background[: len(babble)]
    mixed = babble + 0.12 * background
    peak = float(np.max(np.abs(mixed))) or 1.0
    fixtures["voices4_babble"] = (mixed / peak * 0.89, babble_turns)

    for name, (samples, turns) in fixtures.items():
        path = os.path.join(args.out, f"{name}.wav")
        write_wav(path, samples)
        print(f"{name}: {len(samples) / SR:6.1f}s turns={len(turns)} -> {path}")

    manifest = {
        "sample_rate": SR,
        "fixtures": {
            name: {
                "file": f"{name}.wav",
                "duration_ms": int(round(len(samples) / SR * 1000)),
                "turns": [
                    {
                        "start_ms": int(round(start * 1000)),
                        "end_ms": int(round(end * 1000)),
                        "voice": VOICES[voice % len(VOICES)],
                    }
                    for start, end, voice in turns
                ],
            }
            for name, (samples, turns) in fixtures.items()
        },
    }
    with open(os.path.join(args.out, "manifest.json"), "w", encoding="utf-8") as handle:
        json.dump(manifest, handle, indent=2)
    print(f"manifest -> {os.path.join(args.out, 'manifest.json')}")

    # Silence + noise only: must not produce any speaker clusters.
    rng = np.random.default_rng(9)
    noise_only = rng.normal(0.0, 0.012, size=60 * SR).astype(np.float32)
    path = os.path.join(args.out, "noise_only.wav")
    write_wav(path, noise_only)
    print(f"noise_only: 60.0s -> {path}")

    # Tonal, music-like content: a slow chord progression, no speech.
    seconds = 60
    time = np.arange(seconds * SR) / SR
    chords = [220.0, 277.18, 329.63, 246.94]
    tones = np.zeros_like(time)
    for index, frequency in enumerate(chords):
        start = index * seconds / len(chords)
        end = start + seconds / len(chords)
        window = (time >= start) & (time < end)
        tones[window] = (
            np.sin(2 * np.pi * frequency * time[window])
            + 0.5 * np.sin(2 * np.pi * frequency * 1.5 * time[window])
        )
    envelope = 0.6 + 0.4 * np.sin(2 * np.pi * 0.5 * time)
    music_only = (0.12 * tones * envelope).astype(np.float32)
    path = os.path.join(args.out, "music_only.wav")
    write_wav(path, music_only)
    print(f"music_only: {seconds}.0s -> {path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
