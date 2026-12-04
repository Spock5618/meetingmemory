"""Evaluate diarization and speaker identity on the short fixtures.

Runs against `spike/out/fixtures/<stack>/fix-*.onnx.json` (or any stack that
emits turns + cluster embeddings) and the reference-cut fixtures in `data/`.

What it measures:
  1. diarization quality vs the reference turns cut from the long recording;
  2. cross-fixture stability: gallery from fix-a vs probes from fix-b;
  3. false matches: probes of a person who is not in the gallery (fix-new,
     and the out-of-gallery speaker in fix-b);
  4. a threshold/margin sweep over cluster-level matching.

Outputs `spike/out/fixtures/metrics.json` (git-ignored) and a printed table.
"""

from __future__ import annotations

import argparse
import glob
import json
import os
from collections import defaultdict

import numpy as np
from sklearn.preprocessing import normalize

from evaluate import (  # reuse the proven spike helpers
    cluster_stats,
    control_segments,
    der_and_accuracy,
    speaker_at,
    stack_embeddings,
)

GALLERY_MEETING = "fix-a"
PROBE_MEETINGS = ["fix-b", "fix-new"]
MAIN_CLUSTER_S = 30.0


# ---------------------------------------------------------------- loading
def load_fixture_refs(data_dir: str) -> dict:
    manifest = json.load(open(os.path.join(data_dir, "ref", "fixtures.json")))
    names = manifest.get("gallery", [])
    refs = {}
    for name in manifest["fixtures"]:
        diar = json.load(open(os.path.join(data_dir, "ref", f"{name}.diarization.json")))
        speakers = json.load(open(os.path.join(data_dir, "ref", f"{name}.speakers.json")))
        mapping = {x["speaker"]: x["name"] for x in speakers["speakers"]}
        refs[name] = {
            "turns": diar["turns"],
            "names": mapping,
            "duration_s": manifest["fixtures"][name]["duration_s"],
            "info": manifest["fixtures"][name],
        }
    return refs, names


def load_stack(path: str, meetings: list[str]) -> dict:
    out = {}
    for m in meetings:
        files = glob.glob(os.path.join(path, f"{m}*.json"))
        for f in sorted(files):
            data = json.load(open(f))
            if isinstance(data, dict) and data.get("turns"):
                out[m] = data
                break
    return out


def main_clusters(item: dict, ref: dict) -> list[dict]:
    stats = cluster_stats(item, ref)
    embs = stack_embeddings(item)
    rows = []
    for label, st in stats.items():
        if not st["main"] or embs.get(label) is None:
            continue
        row = dict(st)
        row["label"] = label
        row["emb"] = embs[label]
        rows.append(row)
    return rows


def person_centroids(clusters: list[dict]) -> dict[str, np.ndarray]:
    by_person: dict[str, list[dict]] = defaultdict(list)
    for c in clusters:
        by_person[c["person"]].append(c)
    out = {}
    for person, rows in by_person.items():
        w = np.asarray([r["duration_s"] for r in rows], dtype=np.float32)
        e = np.asarray([r["emb"] for r in rows], dtype=np.float32)
        out[person] = normalize((e * w[:, None]).sum(axis=0)[None])[0]
    return out


# ---------------------------------------------------------------- diarization
def diarization_report(stack: dict, refs: dict) -> dict:
    out = {}
    for m, item in stack.items():
        ref = refs[m]
        ref_turns = [
            {"start": t["start"], "end": t["end"],
             "speaker": ref["names"].get(t["speaker"], t["speaker"])}
            for t in ref["turns"]
        ]
        rep = der_and_accuracy(ref_turns, item["turns"], item["duration_s"], 0.02)
        stats = cluster_stats(item, ref)
        person_of = {lab: s["person"] for lab, s in stats.items()}
        ctrl = control_segments(ref_turns, n=8)
        rows, correct = [], 0
        for c in ctrl:
            hyp = speaker_at(item["turns"], (c["start"] + c["end"]) / 2)
            mapped = person_of.get(hyp) if hyp is not None else None
            ok = mapped == c["speaker"]
            correct += int(ok)
            rows.append({"start": round(c["start"], 2), "end": round(c["end"], 2),
                         "ref": c["speaker"], "hyp": hyp, "hyp_mapped": mapped, "correct": ok})
        rep.update({
            "control_accuracy": correct / max(1, len(ctrl)),
            "control_n": len(ctrl),
            "control_rows": rows,
            "n_hyp_clusters": len(stats),
            "n_main_clusters": sum(1 for s in stats.values() if s["main"]),
            "rtf": item.get("rtf"),
            "purity_mean_main": float(np.mean([s["purity"] for s in stats.values() if s["main"]]))
            if any(s["main"] for s in stats.values()) else None,
        })
        out[m] = rep
    return out


# ---------------------------------------------------------------- identity
def identity_report(stack: dict, refs: dict, gallery_people: list[str]) -> dict:
    gallery_clusters = main_clusters(stack[GALLERY_MEETING], refs[GALLERY_MEETING])
    gallery = person_centroids(gallery_clusters)

    probes = []
    for m in PROBE_MEETINGS:
        if m not in stack:
            continue
        for c in main_clusters(stack[m], refs[m]):
            best_person, best = None, -2.0
            for person, cen in gallery.items():
                s = float(c["emb"] @ cen)
                if s > best:
                    best, best_person = s, person
            runner = max((float(c["emb"] @ cen) for p, cen in gallery.items()
                          if p != best_person), default=None)
            probes.append({
                "meeting": m,
                "label": c["label"],
                "person": c["person"],
                "duration_s": round(c["duration_s"], 1),
                "purity": round(c["purity"], 3),
                "in_gallery": c["person"] in gallery,
                "best": best_person,
                "score": round(best, 4),
                "runner_up": round(runner, 4) if runner is not None else None,
                "margin": round(best - runner, 4) if runner is not None else None,
            })

    def decide(row: dict, threshold: float, margin: float) -> str:
        if row["score"] < threshold:
            return "new"
        if row["margin"] is not None and row["margin"] < margin:
            return "review"
        return "match"

    def score_at(threshold: float, margin: float) -> dict:
        rows = []
        for r in probes:
            decision = decide(r, threshold, margin)
            if r["in_gallery"]:
                correct = decision == "match" and r["best"] == r["person"]
                false_match = decision == "match" and r["best"] != r["person"]
                split = decision != "match"
            else:
                correct = None
                false_match = decision == "match"
                split = None
            rows.append({**r, "decision": decision, "correct": correct,
                         "false_match": false_match, "split": split})
        known = [r for r in rows if r["in_gallery"]]
        unknown = [r for r in rows if not r["in_gallery"]]
        return {
            "threshold": threshold,
            "margin": margin,
            "rows": rows,
            "stability": float(np.mean([r["correct"] for r in known])) if known else None,
            "splits": int(sum(1 for r in known if r["split"])),
            "wrong_matches": int(sum(1 for r in known if r["false_match"])),
            "unknown_accepted": int(sum(1 for r in unknown if r["false_match"])),
            "unknown_n": len(unknown),
            "review": int(sum(1 for r in rows if r["decision"] == "review")),
            "n_known": len(known),
        }

    grid = []
    for threshold in np.round(np.arange(0.60, 0.901, 0.02), 2):
        for margin in (0.0, 0.05, 0.10, 0.15):
            grid.append(score_at(float(threshold), float(margin)))

    default = score_at(0.80, 0.10)
    return {
        "gallery_persons": sorted(gallery),
        "gallery_clusters": [
            {"label": c["label"], "person": c["person"],
             "duration_s": round(c["duration_s"], 1), "purity": round(c["purity"], 3)}
            for c in gallery_clusters
        ],
        "probes": probes,
        "at_0.80_0.10": default,
        "sweep": grid,
    }


def print_report(report: dict) -> None:
    print("\n== diarization (fixtures)")
    print(f"{'fixture':10} {'dur':>6} {'DER':>6} {'acc':>6} {'ctrl':>6} {'main':>5} {'RTF':>6}")
    for m, r in report["diarization"].items():
        print(f"{m:10} {r['duration_s']:6.0f} {r['der']:6.3f} {r['accuracy']:6.3f} "
              f"{r['control_accuracy']:6.2f} {r['n_main_clusters']:5} {r['rtf']:6.3f}")

    ident = report["identity"]
    print("\n== probes vs gallery (fix-a): threshold 0.80, margin 0.10")
    print(f"{'probe':28} {'person':20} {'in':>3} {'score':>6} {'margin':>6} {'decision':>8}")
    for r in ident["at_0.80_0.10"]["rows"]:
        mark = "yes" if r["in_gallery"] else "NO"
        print(f"{r['meeting'] + ':' + r['label']:28} {r['person'][:20]:20} {mark:>3} "
              f"{r['score']:6.3f} {r['margin'] if r['margin'] is not None else float('nan'):6.3f} "
              f"{r['decision']:>8}")

    print("\n== threshold sweep (only rows with 0 wrong matches and 0 unknown accepted)")
    print(f"{'thr':>5} {'margin':>6} {'stab':>5} {'splits':>6} {'wrong':>5} {'unk_acc':>7} {'review':>6}")
    for r in ident["sweep"]:
        if r["wrong_matches"] or r["unknown_accepted"]:
            continue
        print(f"{r['threshold']:5.2f} {r['margin']:6.2f} {r['stability']:5.2f} "
              f"{r['splits']:6} {r['wrong_matches']:5} {r['unknown_accepted']:7} {r['review']:6}")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", default="data")
    ap.add_argument("--out", default="spike/out/fixtures")
    ap.add_argument("--stack", default=None, help="stack subdirectory, e.g. onnx-wespeaker")
    args = ap.parse_args()

    refs, gallery_people = load_fixture_refs(args.data)
    meetings = list(refs)
    stack_dirs = sorted(glob.glob(os.path.join(args.out, "*")))
    stack_dirs = [d for d in stack_dirs if os.path.isdir(d)]
    if args.stack:
        stack_dirs = [os.path.join(args.out, args.stack)]

    report = {"fixtures": refs_public(refs), "stacks": {}}
    for d in stack_dirs:
        stack = load_stack(d, meetings)
        if len(stack) < 2:
            continue
        name = os.path.basename(d)
        rep = {"diarization": diarization_report(stack, refs)}
        rep["identity"] = identity_report(stack, refs, gallery_people)
        report["stacks"][name] = rep
        print(f"\n### stack: {name}")
        print_report(rep)

    os.makedirs(args.out, exist_ok=True)
    with open(os.path.join(args.out, "metrics.json"), "w") as f:
        json.dump(report, f, ensure_ascii=False, indent=1)
    print("\nwrote", os.path.join(args.out, "metrics.json"))


def refs_public(refs: dict) -> dict:
    return {
        m: {
            "duration_s": r["duration_s"],
            "speech_s": r["info"]["speech_s"],
            "role": r["info"]["role"],
        }
        for m, r in refs.items()
    }


if __name__ == "__main__":
    main()
