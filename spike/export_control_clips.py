"""Export control segments as audio clips + an annotation sheet.

The spike reference labels come from the old pipeline. Before release
decisions they must be verified by ear: this script cuts 12 unambiguous
segments per meeting into `data/control/` (git-ignored) and writes a CSV the
project owner can fill in.
"""

from __future__ import annotations

import argparse
import csv
import json
import os
import subprocess
from collections import defaultdict

from lib.metrics import control_segments

MEETINGS = ["meeting-a", "meeting-b"]


def stratified_segments(turns, per_speaker: int, max_len: float) -> list[dict]:
    """Up to `per_speaker` unambiguous clips per person, evenly spread in time."""
    candidates = control_segments(turns, n=10**9, max_len=max_len)
    by_person = defaultdict(list)
    for c in candidates:
        by_person[c["speaker"]].append(c)
    picked = []
    for segs in by_person.values():
        k = min(per_speaker, len(segs))
        if k <= 1:
            picked.extend(segs[:1])
            continue
        idx = [round(i * (len(segs) - 1) / (k - 1)) for i in range(k)]
        picked.extend(segs[i] for i in idx)
    picked.sort(key=lambda c: c["start"])
    return picked


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", default="data")
    ap.add_argument("--out", default="data/control")
    ap.add_argument("--n", type=int, default=12)
    ap.add_argument("--meetings", default=",".join(MEETINGS))
    ap.add_argument("--max-len", type=float, default=10.0)
    ap.add_argument("--per-speaker", type=int, default=0,
                    help="if >0, take up to N clips per person instead of N per meeting")
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)

    aliases_path = os.path.join(args.data, "ref", "aliases.json")
    aliases = json.load(open(aliases_path)) if os.path.exists(aliases_path) else {}
    rows = []
    for m in args.meetings.split(","):
        ref = json.load(open(os.path.join(args.data, "ref", f"{m}.diarization.json")))
        names = {s["speaker"]: s["name"] for s in json.load(open(os.path.join(args.data, "ref", f"{m}.speakers.json")))["speakers"]}
        names.update(aliases.get(m, {}))
        segs = (
            stratified_segments(ref["turns"], args.per_speaker, args.max_len)
            if args.per_speaker
            else control_segments(ref["turns"], n=args.n, max_len=args.max_len)
        )
        src = os.path.join(args.data, "audio", f"{m}.wav")
        for i, s in enumerate(segs, 1):
            clip = os.path.join(args.out, f"{m}-{i:02d}.wav")
            subprocess.run(
                ["ffmpeg", "-v", "error", "-y", "-ss", f"{s['start']:.3f}",
                 "-to", f"{s['end']:.3f}", "-i", src, "-ac", "1", "-ar", "16000", clip],
                check=True,
            )
            rows.append({
                "meeting": m,
                "clip": os.path.basename(clip),
                "start_s": round(s["start"], 2),
                "end_s": round(s["end"], 2),
                "ref_person": names.get(s["speaker"], s["speaker"]),
                "verified_person": "",
                "ok": "",
                "notes": "",
            })
    csv_path = os.path.join(args.out, "annotation.csv")
    with open(csv_path, "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)
    print(f"wrote {len(rows)} clips + {csv_path}")


if __name__ == "__main__":
    main()
