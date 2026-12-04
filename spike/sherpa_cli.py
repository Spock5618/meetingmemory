"""Run the sherpa-onnx C++ CLI (production-shaped reference) and parse output."""

from __future__ import annotations

import argparse
import json
import os
import re
import resource
import subprocess
import time

BIN = "spike/bin/sherpa-onnx-v2.0.3-linux-x64-shared/bin/sherpa-onnx-offline-speaker-diarization"
LIB = "spike/bin/sherpa-onnx-v2.0.3-linux-x64-shared/lib"


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--audio", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument(
        "--segmentation",
        default="spike/models/sherpa-onnx-pyannote-segmentation-3-0/model.onnx",
    )
    ap.add_argument(
        "--embedding",
        default="spike/models/wespeaker_en_voxceleb_resnet34_LM.onnx",
    )
    ap.add_argument("--threads", type=int, default=4)
    ap.add_argument("--num-clusters", type=int, default=0)
    ap.add_argument("--threshold", type=float, default=0.5)
    ap.add_argument("--tag", default="sherpa")
    args = ap.parse_args()

    os.makedirs(args.out, exist_ok=True)
    cmd = [
        os.path.abspath(BIN),
        f"--segmentation.pyannote-model={args.segmentation}",
        f"--embedding.model={args.embedding}",
        f"--segmentation.num-threads={args.threads}",
        f"--embedding.num-threads={args.threads}",
        f"--min-duration-on=0.3",
        f"--min-duration-off=0.5",
    ]
    if args.num_clusters:
        cmd.append(f"--clustering.num-clusters={args.num_clusters}")
    else:
        cmd.append(f"--clustering.cluster-threshold={args.threshold}")
    cmd.append(args.audio)

    env = dict(os.environ)
    env["LD_LIBRARY_PATH"] = os.path.abspath(LIB)
    t0 = time.time()
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=env)
    wall = time.time() - t0
    if proc.returncode != 0:
        raise SystemExit(proc.stdout[-4000:])

    lines = proc.stdout.splitlines()
    turns = []
    for line in lines:
        m = re.match(r"^\s*([\d.]+)\s*--\s*([\d.]+)\s+(\S+)\s*$", line)
        if m:
            turns.append(
                {"start": float(m.group(1)), "end": float(m.group(2)), "speaker": m.group(3)}
            )
    rtf = None
    elapsed = None
    parsed_duration = None
    for line in lines:
        m = re.search(r"Real time factor \(RTF\):.*=\s*([\d.]+)", line)
        if m:
            rtf = float(m.group(1))
        m = re.search(r"Elapsed seconds:\s*([\d.]+)", line)
        if m:
            elapsed = float(m.group(1))
        m = re.search(r"Duration :\s*([\d.]+)", line)
        if m:
            parsed_duration = float(m.group(1))
    rss_mb = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss / 1024.0

    result = {
        "stack": "sherpa-onnx-cli",
        "embedding_model": os.path.basename(args.embedding),
        "segmentation_model": os.path.basename(args.segmentation),
        "audio": os.path.abspath(args.audio),
        "duration_s": parsed_duration,
        "turns": turns,
        "num_speakers": len({t["speaker"] for t in turns}),
        "speakers": sorted({t["speaker"] for t in turns}),
        "rtf": rtf if rtf is not None else wall / max(1.0, parsed_duration),
        "elapsed_s": elapsed,
        "wall_s": wall,
        "peak_rss_mb": rss_mb,
        "threads": args.threads,
        "num_clusters_arg": args.num_clusters,
        "threshold": args.threshold,
    }
    path = os.path.join(
        args.out, os.path.splitext(os.path.basename(args.audio))[0] + f".{args.tag}.json"
    )
    with open(path, "w") as f:
        json.dump(result, f, ensure_ascii=False, indent=1)
    print(json.dumps({k: result[k] for k in ("num_speakers", "rtf", "peak_rss_mb")}))


if __name__ == "__main__":
    main()
