"""Run pyannote.audio `speaker-diarization-community-1` on one recording (CPU)."""

from __future__ import annotations

import argparse
import json
import os
import time

import numpy as np
import torch
from pyannote.audio import Pipeline

from lib.audio import read_wav

MODEL = "pyannote/speaker-diarization-community-1"


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--audio", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--threads", type=int, default=4)
    ap.add_argument("--device", default="cpu")
    args = ap.parse_args()

    torch.set_num_threads(args.threads)
    os.makedirs(args.out, exist_ok=True)

    wav, sr = read_wav(args.audio)
    duration = len(wav) / sr

    t0 = time.time()
    pipe = Pipeline.from_pretrained(MODEL, token=True)
    pipe.to(torch.device(args.device))
    load_s = time.time() - t0

    audio = {"waveform": torch.from_numpy(wav)[None], "sample_rate": sr}
    t0 = time.time()
    out = pipe(audio)
    infer_s = time.time() - t0

    ann = out.speaker_diarization
    labels = list(ann.labels())
    turns = [
        {"start": float(s.start), "end": float(s.end), "speaker": str(lab)}
        for s, _, lab in ann.itertracks(yield_label=True)
    ]
    excl = [
        {"start": float(s.start), "end": float(s.end), "speaker": str(lab)}
        for s, _, lab in out.exclusive_speaker_diarization.itertracks(yield_label=True)
    ]

    emb_path = os.path.join(args.out, os.path.basename(args.audio) + ".pyannote.embeddings.npy")
    if out.speaker_embeddings is not None:
        np.save(emb_path, np.asarray(out.speaker_embeddings, dtype=np.float32))
    else:
        emb_path = None

    result = {
        "stack": "pyannote",
        "model": MODEL,
        "audio": os.path.abspath(args.audio),
        "duration_s": duration,
        "audio_h": duration / 3600,
        "speakers": labels,
        "num_speakers": len(labels),
        "turns": turns,
        "exclusive_turns": excl,
        "embeddings_path": emb_path,
        "load_s": load_s,
        "inference_s": infer_s,
        "rtf": infer_s / duration,
        "threads": args.threads,
        "device": args.device,
        "torch": torch.__version__,
    }
    with open(os.path.join(args.out, os.path.basename(args.audio) + ".pyannote.json"), "w") as f:
        json.dump(result, f, ensure_ascii=False, indent=1)
    print(json.dumps({k: result[k] for k in ("num_speakers", "inference_s", "rtf")}, indent=1))


if __name__ == "__main__":
    main()
