"""Evaluate diarization + cross-meeting speaker identity for the spike.

Inputs (all local, never committed):
  data/audio/meeting-{a,b}.wav
  data/ref/meeting-{a,b}.{diarization,speakers}.json   (old project reference)
  data/ref/aliases.json                                (canonical person per label)
  spike/out/<stack>/meeting-*.<tag>.json               (stack outputs)
  meeting-worker/data/speakers                          (registry, read-only)

Outputs: spike/out/metrics.json (aggregates + local names; never committed).
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import re
from collections import defaultdict

import numpy as np
from sklearn.metrics import roc_auc_score, roc_curve
from sklearn.preprocessing import normalize

from lib.audio import center_crop, crop, read_wav
from lib.embed import OnnxEmbedder, mean_embedding
from lib.metrics import control_segments, der_and_accuracy, speaker_at, turns_to_labels

MEETINGS = ["meeting-a", "meeting-b"]
FRAME = 0.02
MAIN_CLUSTER_S = 30.0


# ---------------------------------------------------------------- reference
def load_ref(data_dir: str) -> dict:
    aliases_path = os.path.join(data_dir, "ref", "aliases.json")
    aliases = json.load(open(aliases_path)) if os.path.exists(aliases_path) else {}
    out = {}
    for m in MEETINGS:
        d = json.load(open(os.path.join(data_dir, "ref", f"{m}.diarization.json")))
        s = json.load(open(os.path.join(data_dir, "ref", f"{m}.speakers.json")))
        names = {x["speaker"]: x["name"] for x in s["speakers"]}
        names.update(aliases.get(m, {}))
        out[m] = {"turns": d["turns"], "names": names, "raw_names": {x["speaker"]: x["name"] for x in s["speakers"]}}
    return out


def canonical(turn: dict, ref: dict) -> str:
    return ref["names"].get(turn["speaker"], turn["speaker"])


def canonical_turns(ref: dict) -> list[dict]:
    return [
        {"start": t["start"], "end": t["end"], "speaker": canonical(t, ref)}
        for t in ref["turns"]
    ]


# ---------------------------------------------------------------- stack io
def load_stacks(root: str) -> dict:
    stacks = {}
    for d in sorted(glob.glob(os.path.join(root, "*"))):
        if not os.path.isdir(d):
            continue
        files = sorted(glob.glob(os.path.join(d, "meeting-*.json")))
        if not files:
            continue
        stack = {}
        for f in files:
            base = os.path.basename(f)
            if base.startswith("meeting-a"):
                m = "meeting-a"
            elif base.startswith("meeting-b"):
                m = "meeting-b"
            else:
                continue
            data = json.load(open(f))
            if not isinstance(data, dict) or "turns" not in data:
                continue
            stack[m] = data
        if len(stack) == 2:
            stacks[os.path.basename(d)] = stack
    return stacks


def stack_embeddings(item: dict) -> dict[str, np.ndarray]:
    out = {}
    if item.get("cluster_embeddings"):
        for c in item["cluster_embeddings"]:
            out[c["speaker"]] = normalize(np.asarray(c["embedding"], dtype=np.float32)[None])[0]
    elif item.get("embeddings_path"):
        embs = np.load(item["embeddings_path"])
        for lab, e in zip(item["speakers"], embs):
            out[lab] = normalize(np.asarray(e, dtype=np.float32)[None])[0]
    return out


def cluster_stats(item: dict, ref: dict) -> dict[str, dict]:
    """Duration, majority person and purity for each hypothesis cluster."""
    labels = sorted({t["speaker"] for t in item["turns"]})
    idx = {lab: i + 1 for i, lab in enumerate(labels)}
    ref_labels = sorted({t["speaker"] for t in ref["turns"]})
    n = int(np.ceil(item["duration_s"] / FRAME))
    hyp = turns_to_labels(item["turns"], n, FRAME, labels)
    refa = turns_to_labels(ref["turns"], n, FRAME, ref_labels)
    durs = defaultdict(float)
    for t in item["turns"]:
        durs[t["speaker"]] += t["end"] - t["start"]
    out = {}
    for lab in labels:
        mask = hyp == idx[lab]
        counts = defaultdict(int)
        for ri, r in enumerate(ref_labels):
            counts[ref["names"].get(r, r)] += int((mask & (refa == ri + 1)).sum())
        tot = sum(counts.values()) or 1
        best = max(counts, key=counts.get)
        out[lab] = {
            "duration_s": durs[lab],
            "person": best,
            "purity": counts[best] / tot,
            "main": durs[lab] >= MAIN_CLUSTER_S,
        }
    return out


def identity_groups(main: list[dict], threshold: float) -> dict:
    par = list(range(len(main)))

    def find(i):
        while par[i] != i:
            par[i] = par[par[i]]
            i = par[i]
        return i

    pairs = []
    for i in range(len(main)):
        for j in range(i + 1, len(main)):
            s = float(main[i]["emb"] @ main[j]["emb"])
            if s >= threshold:
                par[find(i)] = find(j)
            pairs.append((i, j, s))
    groups = defaultdict(list)
    for i, c in enumerate(main):
        groups[find(i)].append(i)

    persons = sorted({c["person"] for c in main})
    stable, false_merge, split = [], [], []
    for p in persons:
        groups_a = {find(i) for i, c in enumerate(main) if c["person"] == p and c["meeting"] == "meeting-a"}
        groups_b = {find(i) for i, c in enumerate(main) if c["person"] == p and c["meeting"] == "meeting-b"}
        matched = groups_a & groups_b
        if not matched:
            split.append({"person": p, "reason": "no cross-meeting match"})
            continue
        g = next(iter(matched))
        others = {main[i]["person"] for i in groups[g]} - {p}
        if others:
            false_merge.append({"person": p, "merged_with": sorted(others)})
        else:
            stable.append(p)
    return {
        "threshold": threshold,
        "n_groups": len(groups),
        "stability": len(stable) / max(1, len(persons)),
        "stable_persons": stable,
        "n_persons": len(persons),
        "false_merges": false_merge,
        "false_merge_rate": len(false_merge) / max(1, len(persons)),
        "splits": split,
        "split_rate": len(split) / max(1, len(persons)),
        "group_sizes": sorted((len(v) for v in groups.values()), reverse=True),
        "max_impostor_sim": max(
            [s for i, j, s in pairs if main[i]["person"] != main[j]["person"]], default=None
        ),
        "min_genuine_sim": min(
            [s for i, j, s in pairs if main[i]["person"] == main[j]["person"]], default=None
        ),
    }


# ---------------------------------------------------------------- embedding eval
def exclusive_segments(turns, max_len=10.0, min_len=0.8):
    turns = sorted(turns, key=lambda t: t["start"])
    ok = []
    for i, t in enumerate(turns):
        dur = t["end"] - t["start"]
        if dur < min_len:
            continue
        overlap = any(
            min(t["end"], o["end"]) - max(t["start"], o["start"]) > 0
            for j, o in enumerate(turns)
            if j != i
        )
        if overlap:
            continue
        ok.append(
            {"start": t["start"], "end": min(t["end"], t["start"] + max_len),
             "speaker": t["speaker"], "duration": min(dur, max_len)}
        )
    return ok


def pick_segments(segs, max_n=25):
    if len(segs) <= max_n:
        return segs
    idx = np.linspace(0, len(segs) - 1, max_n).round().astype(int)
    return [segs[i] for i in idx]


def ref_person_embeddings(audio, ref, embedder, max_n=25) -> dict[str, dict]:
    wav, sr = read_wav(audio)
    by_person = defaultdict(list)
    for t in exclusive_segments(ref["turns"]):
        by_person[canonical(t, ref)].append(t)
    out = {}
    for person, segs in by_person.items():
        segs = pick_segments(segs, max_n)
        embs, ws = [], []
        for s in segs:
            chunk = crop(wav, sr, s["start"], s["end"])
            embs.append(embedder(center_crop(chunk, sr, 10.0)))
            ws.append(s["duration"])
        out[person] = {
            "segments": segs,
            "embs": np.asarray(embs),
            "weights": np.asarray(ws),
            "centroid": mean_embedding(np.asarray(embs), np.asarray(ws)),
        }
    return out


def pairwise_scores(emb_by_meeting: dict[str, dict], max_impostor=3000, seed=0):
    rng = np.random.default_rng(seed)
    genuine = []
    for p in sorted(set(emb_by_meeting["meeting-a"]) & set(emb_by_meeting["meeting-b"])):
        ea = emb_by_meeting["meeting-a"][p]["embs"]
        eb = emb_by_meeting["meeting-b"][p]["embs"]
        for i in range(len(ea)):
            for j in range(len(eb)):
                genuine.append(float(ea[i] @ eb[j]))
    all_a = [(p, e) for p, d in emb_by_meeting["meeting-a"].items() for e in d["embs"]]
    all_b = [(p, e) for p, d in emb_by_meeting["meeting-b"].items() for e in d["embs"]]
    impostor = [float(ea @ eb) for pa, ea in all_a for pb, eb in all_b if pa != pb]
    if len(impostor) > max_impostor:
        idx = rng.choice(len(impostor), size=max_impostor, replace=False)
        impostor = [impostor[i] for i in idx]
    return np.asarray(genuine), np.asarray(impostor)


def eer_and_tpr(genuine: np.ndarray, impostor: np.ndarray) -> dict:
    y = np.r_[np.ones(len(genuine)), np.zeros(len(impostor))]
    s = np.r_[genuine, impostor]
    fpr, tpr, thr = roc_curve(y, s)
    auc = roc_auc_score(y, s)
    fnr = 1 - tpr
    i = int(np.nanargmin(np.abs(fnr - fpr)))
    out = {
        "auc": float(auc),
        "eer": float((fpr[i] + fnr[i]) / 2),
        "eer_threshold": float(thr[i]),
        "n_genuine": int(len(genuine)),
        "n_impostor": int(len(impostor)),
        "genuine_mean": float(genuine.mean()) if len(genuine) else None,
        "genuine_min": float(genuine.min()) if len(genuine) else None,
        "impostor_mean": float(impostor.mean()) if len(impostor) else None,
        "impostor_max": float(impostor.max()) if len(impostor) else None,
        "impostor_p95": float(np.percentile(impostor, 95)) if len(impostor) else None,
        "impostor_p99": float(np.percentile(impostor, 99)) if len(impostor) else None,
    }
    for target in (0.01, 0.05):
        ok = np.where(fpr <= target)[0]
        out[f"tpr_at_fpr_{target}"] = float(tpr[ok[-1]]) if len(ok) else None
        out[f"threshold_at_fpr_{target}"] = float(thr[ok[-1]]) if len(ok) else None
    return out


def cluster_identity_test(gallery: dict, probes: dict, threshold: float) -> dict:
    def person(key: str) -> str:
        return key.split(":", 1)[1] if ":" in key else key

    rows = []
    for p, e in probes.items():
        who = person(p)
        best_name, best = None, -2.0
        for g, eg in gallery.items():
            s = float(e @ eg)
            if s > best:
                best, best_name = s, g
        rows.append(
            {"probe": p, "best": best_name, "score": best,
             "genuine_present": who in gallery, "correct": best_name == who,
             "accepted": best >= threshold}
        )
    with_genuine = [r for r in rows if r["genuine_present"]]
    no_genuine = [r for r in rows if not r["genuine_present"]]
    return {
        "threshold": threshold,
        "top1_accuracy": float(np.mean([r["correct"] for r in with_genuine])) if with_genuine else None,
        "stability": float(np.mean([r["correct"] and r["accepted"] for r in with_genuine])) if with_genuine else None,
        "false_match_rate": float(np.mean([r["accepted"] and not r["correct"] for r in with_genuine])) if with_genuine else None,
        "unknown_accept_rate": float(np.mean([r["accepted"] for r in no_genuine])) if no_genuine else None,
        "rows": rows,
    }


def load_registry(path: str) -> dict:
    reg = json.load(open(os.path.join(path, "registry.json")))
    return {
        s["name"]: normalize(np.asarray(np.load(os.path.join(path, s["embedding"])), dtype=np.float32)[None])[0]
        for s in reg["speakers"]
    }


def bench_from_time_file(path: str) -> dict:
    if not os.path.exists(path):
        return {}
    txt = open(path).read()
    out = {}
    m = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", txt)
    if m:
        out["peak_rss_mb"] = round(int(m.group(1)) / 1024.0, 1)
    return out


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", default="data")
    ap.add_argument("--out", default="spike/out")
    ap.add_argument("--registry", default=None,
                    help="optional old-project registry dir, read-only compatibility check")
    ap.add_argument("--wespeaker", default="spike/models/wespeaker_en_voxceleb_resnet34_LM.onnx")
    ap.add_argument("--campplus", default="spike/models/3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx")
    ap.add_argument("--eres2netv2", default="spike/models/3dspeaker_speech_eres2netv2_sv_zh-cn_16k-common.onnx")
    ap.add_argument("--skip-embedding-eval", action="store_true")
    args = ap.parse_args()

    refs = load_ref(args.data)
    stacks = load_stacks(args.out)
    report: dict = {"stacks": {}, "embeddings": {}, "notes": []}

    # ---------------- diarization quality + control segments
    for stack, items in stacks.items():
        srep = {}
        for m in MEETINGS:
            item = items[m]
            if not item.get("turns"):
                continue
            ref_c = canonical_turns(refs[m])
            d = der_and_accuracy(ref_c, item["turns"], item["duration_s"], FRAME)
            stats = cluster_stats(item, refs[m])
            person_of = {lab: s["person"] for lab, s in stats.items()}
            ctrl = control_segments(ref_c, n=12)
            rows, correct = [], 0
            for c in ctrl:
                hyp = speaker_at(item["turns"], (c["start"] + c["end"]) / 2)
                mapped = person_of.get(hyp) if hyp is not None else None
                ok = mapped == c["speaker"]
                correct += int(ok)
                rows.append({"start": round(c["start"], 2), "end": round(c["end"], 2),
                             "ref": c["speaker"], "hyp": hyp, "hyp_mapped": mapped, "correct": ok})
            d["control_accuracy"] = correct / max(1, len(ctrl))
            d["control_n"] = len(ctrl)
            d["control_rows"] = rows
            d["n_hyp_clusters"] = len(stats)
            d["n_main_clusters"] = sum(1 for s in stats.values() if s["main"])
            d["person_hours"] = {
                p: round(sum(t["end"] - t["start"] for t in ref_c if t["speaker"] == p) / 3600, 2)
                for p in sorted({t["speaker"] for t in ref_c})
            }
            srep[m] = d
        report["stacks"][stack] = srep

    # ---------------- per-cluster stats + global identity (end-to-end)
    for stack, items in stacks.items():
        main = []
        per_meeting = {}
        for m in MEETINGS:
            item = items[m]
            if not item.get("turns"):
                continue
            st = cluster_stats(item, refs[m])
            embs = stack_embeddings(item)
            stats = []
            for lab, s in st.items():
                rec = dict(s)
                rec["meeting"] = m
                rec["label"] = lab
                rec["emb"] = embs.get(lab)
                stats.append(rec)
                if s["main"] and rec["emb"] is not None:
                    main.append(rec)
            per_meeting[m] = stats
        report["stacks"][stack]["clusters"] = {
            m: [{k: v for k, v in c.items() if k != "emb"} for c in stats]
            for m, stats in per_meeting.items()
        }
        if main:
            groups = {str(t): identity_groups(main, t) for t in (0.6, 0.7, 0.75, 0.8, 0.85)}
            report["stacks"][stack]["identity"] = {
                "min_cluster_s": MAIN_CLUSTER_S,
                "n_main_clusters": len(main),
                "main_by_person": {
                    p: sum(1 for c in main if c["person"] == p)
                    for p in sorted({c["person"] for c in main})
                },
                "purity_mean": float(np.mean([c["purity"] for c in main])),
                "thresholds": groups,
            }
        else:
            report["stacks"][stack]["identity"] = {"note": "no embeddings in stack output"}

    # ---------------- embedding-only identity (same reference segments)
    if not args.skip_embedding_eval:
        emb_models = {
            "wespeaker_resnet34_LM": OnnxEmbedder(args.wespeaker),
            "campplus_voxceleb": OnnxEmbedder(args.campplus),
            "eres2netv2": OnnxEmbedder(args.eres2netv2),
        }
        registry = load_registry(args.registry) if args.registry and os.path.isdir(args.registry) else None
        for name, emb in emb_models.items():
            by_meeting = {
                m: ref_person_embeddings(os.path.join(args.data, "audio", f"{m}.wav"), refs[m], emb)
                for m in MEETINGS
            }
            genuine, impostor = pairwise_scores(by_meeting)
            met = eer_and_tpr(genuine, impostor)
            gallery = {p: d["centroid"] for p, d in by_meeting["meeting-a"].items()}
            probes = {p: d["centroid"] for p, d in by_meeting["meeting-b"].items()}
            t5 = met.get("threshold_at_fpr_0.05") or met["eer_threshold"]
            t1 = met.get("threshold_at_fpr_0.01") or met["eer_threshold"]
            centroid_matrix = {
                p: {q: float(probes[p] @ gallery[q]) for q in gallery} for p in probes
            }
            reg = None
            if registry and name.startswith("wespeaker"):
                prob_all = {f"{m}:{p}": d["centroid"] for m in MEETINGS for p, d in by_meeting[m].items()}
                reg = {
                    "at_fpr5": cluster_identity_test(registry, prob_all, t5),
                    "at_fpr1": cluster_identity_test(registry, prob_all, t1),
                }
            report["embeddings"][name] = {
                "dim": int(emb.dim),
                "pair_scores": met,
                "centroid_matrix_b_vs_a": centroid_matrix,
                "cross_meeting_at_fpr5": cluster_identity_test(gallery, probes, t5),
                "cross_meeting_at_fpr1": cluster_identity_test(gallery, probes, t1),
                "registry": reg,
            }

    # ---------------- benchmarks
    benches = {}
    for f in glob.glob(os.path.join(args.out, "bench", "*.time.txt")):
        benches[os.path.basename(f).replace(".time.txt", "")] = bench_from_time_file(f)
    for stack, items in stacks.items():
        for m, item in items.items():
            key = f"{stack}-{m}"
            benches.setdefault(key, {}).update(
                {
                    "rtf": item.get("rtf"),
                    "timing": item.get("timing"),
                    "peak_rss_mb": item.get("peak_rss_mb") or benches.get(key, {}).get("peak_rss_mb"),
                }
            )
    report["benchmarks"] = benches

    os.makedirs(args.out, exist_ok=True)
    with open(os.path.join(args.out, "metrics.json"), "w") as f:
        json.dump(report, f, ensure_ascii=False, indent=1)
    print("wrote", os.path.join(args.out, "metrics.json"))


if __name__ == "__main__":
    main()
