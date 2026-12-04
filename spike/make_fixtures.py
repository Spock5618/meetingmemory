"""Cut short, representative fixtures from the long spike recordings.

The original recordings are 59 and 65 minutes. Running the diarization stack on
them takes tens of minutes, which makes threshold sweeps and manual annotation
too expensive. This script picks windows that keep the same speakers (and the
same microphone difference between the two meetings), so validation can run in
seconds instead of an hour.

Fixtures:
  fix-a     meeting-a, three gallery speakers
  fix-b     meeting-b, the same three speakers (different mic/channel)
  fix-new   meeting-b, a fourth person who is intentionally *not* in the
            gallery, to measure false matches against a known gallery

Outputs (all git-ignored, under `data/`):
  data/audio/fix-*.wav
  data/ref/fix-*.diarization.json
  data/ref/fix-*.speakers.json
  data/ref/fixtures.json

The window is selected deterministically from the reference diarization: for
every candidate start (a turn start) the script measures speech per person,
requires a minimum for each target speaker, penalizes speech of other people
and keeps the best window. Audio is cut at turn boundaries.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
from collections import defaultdict

DEFAULT_DATA = "data"

# Имена заменены для публичного репозитория; локально подставьте свои из data/ref.
GALLERY = ["Person C", "Person B", "Person A"]
NEW_PERSON = "Person D"

SPECS = [
    {
        "name": "fix-a",
        "source": "meeting-a",
        "window_s": 600.0,
        "targets": GALLERY,
        "min_target_s": 80.0,
        "max_other_s": 40.0,
        "role": "gallery",
    },
    {
        "name": "fix-b",
        "source": "meeting-b",
        "window_s": 300.0,
        "targets": GALLERY,
        "min_target_s": 50.0,
        "max_other_s": 45.0,
        "role": "stability",
    },
    {
        "name": "fix-new",
        "source": "meeting-b",
        "window_s": 240.0,
        "targets": [NEW_PERSON, "Person B"],
        "min_target_s": 40.0,
        "max_other_s": None,
        "role": "new-person",
    },
]


def load_turns(data_dir: str, meeting: str) -> list[dict]:
    diar = json.load(open(os.path.join(data_dir, "ref", f"{meeting}.diarization.json")))
    speakers = json.load(open(os.path.join(data_dir, "ref", f"{meeting}.speakers.json")))
    aliases_path = os.path.join(data_dir, "ref", "aliases.json")
    aliases = json.load(open(aliases_path)) if os.path.exists(aliases_path) else {}

    names = {x["speaker"]: x["name"] for x in speakers["speakers"]}
    names.update(aliases.get(meeting, {}))
    turns = [
        {"start": float(t["start"]), "end": float(t["end"]),
         "label": t["speaker"], "person": names.get(t["speaker"], t["speaker"])}
        for t in diar["turns"]
    ]
    turns.sort(key=lambda t: t["start"])
    return turns


def speech_by_person(turns: list[dict], start: float, end: float) -> dict[str, float]:
    total: dict[str, float] = defaultdict(float)
    for t in turns:
        a, b = max(start, t["start"]), min(end, t["end"])
        if b > a:
            total[t["person"]] += b - a
    return total


def best_window(turns, window_s, targets, min_target_s, max_other_s):
    """Pick the window with the most balanced speech among the target people."""
    span_start = min(t["start"] for t in turns)
    span_end = max(t["end"] for t in turns)
    starts = sorted({round(t["start"], 3) for t in turns
                     if span_start <= t["start"] <= span_end - window_s})

    best = None
    best_relaxed = None
    for start in starts:
        end = start + window_s
        by = speech_by_person(turns, start, end)
        missing = [p for p in targets if by.get(p, 0.0) < min_target_s]
        other = sum(v for p, v in by.items() if p not in targets)
        score = min(by.get(p, 0.0) for p in targets) - 0.5 * other
        cand = (score, start, end, by, other)
        if best_relaxed is None or score > best_relaxed[0]:
            best_relaxed = cand
        if missing:
            continue
        if max_other_s is not None and other > max_other_s:
            continue
        if best is None or score > best[0]:
            best = cand

    if best is None:
        best = best_relaxed
        print("  ! constraints relaxed: no window matched all requirements")
    _, start, end, by, other = best

    # extend the end to the end of the last turn that starts inside the window
    inside = [t for t in turns if start <= t["start"] < end]
    if inside:
        end = max(end, max(t["end"] for t in inside))
    return start, end, by, other


def cut_audio(src: str, start: float, end: float, dst: str) -> None:
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-ss", f"{start:.3f}", "-to", f"{end:.3f}",
         "-i", src, "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", dst],
        check=True,
    )


def build_fixture(data_dir: str, spec: dict) -> dict:
    name, source = spec["name"], spec["source"]
    turns = load_turns(data_dir, source)
    start, end, by, other = best_window(
        turns, spec["window_s"], spec["targets"], spec["min_target_s"], spec["max_other_s"]
    )

    kept = []
    for t in turns:
        a, b = max(start, t["start"]), min(end, t["end"])
        if b - a < 0.05:
            continue
        kept.append({"start": round(a - start, 3), "end": round(b - start, 3),
                     "speaker": t["label"], "person": t["person"]})
    kept.sort(key=lambda t: t["start"])

    audio = os.path.join(data_dir, "audio", f"{name}.wav")
    cut_audio(os.path.join(data_dir, "audio", f"{source}.wav"), start, end, audio)

    diar = {
        "schema_version": 1,
        "model": "fixture-cut-from-reference",
        "source": source,
        "offset_s": round(start, 3),
        "num_speakers": len({t["person"] for t in kept}),
        "turns": [{k: v for k, v in t.items() if k != "person"} for t in kept],
    }
    labels = sorted({t["speaker"] for t in kept})
    person_of = {}
    for t in kept:
        person_of.setdefault(t["speaker"], t["person"])
    speakers = {
        "schema_version": 1,
        "model": "fixture-cut-from-reference",
        "speakers": [
            {"speaker": lab, "name": person_of[lab], "known": person_of[lab] in GALLERY}
            for lab in labels
        ],
    }
    with open(os.path.join(data_dir, "ref", f"{name}.diarization.json"), "w") as f:
        json.dump(diar, f, ensure_ascii=False, indent=1)
    with open(os.path.join(data_dir, "ref", f"{name}.speakers.json"), "w") as f:
        json.dump(speakers, f, ensure_ascii=False, indent=1)

    speech = speech_by_person(kept, 0.0, end - start)
    return {
        "name": name,
        "source": source,
        "role": spec["role"],
        "start_s": round(start, 3),
        "end_s": round(end, 3),
        "duration_s": round(end - start, 1),
        "speech_s": {p: round(v, 1) for p, v in sorted(speech.items(), key=lambda x: -x[1])},
        "targets": spec["targets"],
        "other_speech_s": round(other, 1),
        "in_gallery": {p: (p in GALLERY) for p in speech},
        "audio": os.path.relpath(audio, data_dir),
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", default=DEFAULT_DATA)
    ap.add_argument("--only", default=None, help="comma-separated fixture names")
    args = ap.parse_args()

    wanted = set(args.only.split(",")) if args.only else None
    fixtures = {}
    for spec in SPECS:
        if wanted and spec["name"] not in wanted:
            continue
        print(f"== {spec['name']} ({spec['source']})")
        info = build_fixture(args.data, spec)
        fixtures[info["name"]] = info
        print(f"  {info['start_s']:.1f}-{info['end_s']:.1f}s "
              f"({info['duration_s']:.0f}s), speech: {info['speech_s']}, "
              f"other: {info['other_speech_s']}s")

    manifest_path = os.path.join(args.data, "ref", "fixtures.json")
    manifest = {}
    if os.path.exists(manifest_path):
        manifest = json.load(open(manifest_path))
    manifest.setdefault("gallery", GALLERY)
    manifest.setdefault("fixtures", {}).update(fixtures)
    with open(manifest_path, "w") as f:
        json.dump(manifest, f, ensure_ascii=False, indent=1)
    print("wrote", manifest_path)


if __name__ == "__main__":
    main()
