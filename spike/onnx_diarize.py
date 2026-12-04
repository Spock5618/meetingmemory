"""ONNX speaker diarization pipeline (no Python at runtime in production).

Same model family as sherpa-onnx:
  segmentation: pyannote/segmentation-3.0 exported to ONNX (10 s windows,
                1 s shift, 7-class powerset of up to 3 local speakers)
  embeddings:   WeSpeaker ResNet34-LM or 3D-Speaker CAM++ (ONNX)
  clustering:   agglomerative, cosine, average linkage

This script is a reference implementation of what the Rust side would do.
It also emits per-cluster embeddings used by the identity evaluation.
"""

from __future__ import annotations

import argparse
import json
import os
import time

import numpy as np
import onnxruntime as ort
from sklearn.cluster import AgglomerativeClustering

from lib.audio import center_crop, crop, read_wav
from lib.embed import OnnxEmbedder, mean_embedding

WINDOW = 10.0
SHIFT = 1.0
FRAME_STEP = 0.01  # global activity grid, 10 ms

# powerset of 3 local speakers: (), (0), (1), (2), (0,1), (0,2), (1,2)
POWERSET = [(), (0,), (1,), (2,), (0, 1), (0, 2), (1, 2)]


def seg_session(path: str, threads: int) -> ort.InferenceSession:
    so = ort.SessionOptions()
    so.intra_op_num_threads = threads
    so.inter_op_num_threads = 1
    so.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
    return ort.InferenceSession(path, sess_options=so, providers=["CPUExecutionProvider"])


def activity_arrays(wav: np.ndarray, sr: int, sess: ort.InferenceSession, duration: float):
    n_bins = int(np.ceil(duration / FRAME_STEP)) + 1
    votes = np.zeros((3, n_bins), dtype=np.float32)
    total = np.zeros(n_bins, dtype=np.float32)
    win = int(WINDOW * sr)
    shift = int(SHIFT * sr)
    starts = list(range(0, max(1, len(wav) - win + shift), shift))
    if starts[-1] + win < len(wav):
        starts.append(len(wav) - win)
    seg_time = 0.0
    t_all = time.time()
    for s in starts:
        chunk = wav[s : s + win]
        if len(chunk) < win:
            chunk = np.pad(chunk, (0, win - len(chunk)))
        t0 = time.time()
        logits = sess.run(["y"], {"x": chunk[None, None, :].astype(np.float32)})[0][0]
        seg_time += time.time() - t0
        n_frames = logits.shape[0]
        frame_dur = WINDOW / n_frames
        cls = logits.argmax(axis=1)
        times = (s / sr) + (np.arange(n_frames) + 0.5) * frame_dur
        bins = np.round(times / FRAME_STEP).astype(np.int64)
        bins = bins[(bins >= 0) & (bins < n_bins)]
        cls = cls[: len(bins)]
        np.add.at(total, bins, 1.0)
        for si in range(3):
            active = np.array([si in POWERSET[c] for c in cls], dtype=np.float32)
            np.add.at(votes[si], bins, active)
    act = np.where(total[None, :] > 0, votes / np.maximum(total[None, :], 1), 0.0)
    return act, votes, total, seg_time, time.time() - t_all


def mask_to_runs(mask: np.ndarray, min_gap: float, min_len: float) -> list[tuple[int, int]]:
    runs = []
    i, n = 0, len(mask)
    while i < n:
        if not mask[i]:
            i += 1
            continue
        j = i
        while j + 1 < n and mask[j + 1]:
            j += 1
        runs.append((i, j + 1))
        i = j + 1
    gap_bins = int(round(min_gap / FRAME_STEP))
    merged: list[tuple[int, int]] = []
    for a, b in runs:
        if merged and a - merged[-1][1] <= gap_bins:
            merged[-1] = (merged[-1][0], b)
        else:
            merged.append((a, b))
    min_bins = int(round(min_len / FRAME_STEP))
    return [(a, b) for a, b in merged if b - a >= min_bins]


def diarize(args) -> dict:
    wav, sr = read_wav(args.audio)
    duration = len(wav) / sr
    os.makedirs(args.out, exist_ok=True)

    t0 = time.time()
    seg = seg_session(args.segmentation, args.threads)
    embedder = OnnxEmbedder(args.embedding, threads=args.threads)
    model_load_s = time.time() - t0

    seg_path = os.path.join(
        args.out, os.path.splitext(os.path.basename(args.audio))[0] + ".segments.json"
    )
    if args.reuse_segments and os.path.exists(args.reuse_segments):
        segs = json.load(open(args.reuse_segments))
        seg_time = act_time = 0.0
    else:
        act, votes, total, seg_time, act_time = activity_arrays(wav, sr, seg, duration)
        all_activity = (votes.sum(axis=0) / np.maximum(total, 1)) > 0.0

        segs = []
        for si in range(3):
            thr = 0.5
            for a, b in mask_to_runs(act[si] > thr, args.min_gap, args.min_on):
                start, end = a * FRAME_STEP, b * FRAME_STEP
                lo, hi = max(0, a - 1), min(len(all_activity), b + 2)
                other = np.zeros(hi - lo, dtype=np.float32)
                for sj in range(3):
                    if sj != si:
                        other = np.maximum(other, act[sj, lo:hi] > thr)
                overlap = float(other.mean()) if len(other) else 0.0
                segs.append(
                    {
                        "start": start,
                        "end": end,
                        "track": si,
                        "duration": end - start,
                        "mixed": overlap > args.max_overlap,
                        "overlap": overlap,
                    }
                )
        segs.sort(key=lambda s: s["start"])
        with open(seg_path, "w") as f:
            json.dump(segs, f)

    # embed representative (exclusive) segments
    emb_t0 = time.time()
    emb_list, emb_seg_idx, emb_weights = [], [], []
    for i, s in enumerate(segs):
        if s["mixed"]:
            continue
        if s["duration"] < args.min_embed:
            continue
        chunk = crop(wav, sr, s["start"], s["end"])
        if args.embed_chunk and s["duration"] > args.embed_chunk:
            hop = args.embed_hop or args.embed_chunk / 2
            offset = 0.0
            while offset < s["duration"] - 1e-6:
                end = min(s["duration"], offset + args.embed_chunk)
                piece = crop(chunk, sr, offset, end)
                if len(piece) >= sr * 0.4:
                    emb_list.append(embedder(piece))
                    emb_seg_idx.append(i)
                    emb_weights.append(end - offset)
                offset += hop
            continue
        emb_list.append(embedder(center_crop(chunk, sr, 10.0)))
        emb_seg_idx.append(i)
        emb_weights.append(s["duration"])
    embed_time = time.time() - emb_t0
    embs = np.asarray(emb_list, dtype=np.float32)
    weights = np.asarray(emb_weights, dtype=np.float32)

    # cluster
    cl_t0 = time.time()
    if len(embs) == 0:
        labels = np.zeros(0, dtype=int)
    elif args.num_clusters and args.num_clusters > 1 and len(embs) >= args.num_clusters:
        labels = AgglomerativeClustering(
            n_clusters=args.num_clusters, metric="cosine", linkage="average"
        ).fit_predict(embs)
    else:
        labels = AgglomerativeClustering(
            n_clusters=None,
            distance_threshold=args.cluster_threshold,
            metric="cosine",
            linkage="average",
        ).fit_predict(embs)
    cluster_time = time.time() - cl_t0

    # centroid per cluster + fallback assignment for the rest
    clusters = sorted(set(int(x) for x in labels))
    centroids = {}
    for c in clusters:
        mask = labels == c
        if mask.any():
            centroids[c] = mean_embedding(embs[mask], weights[mask])
    used = set()
    assigned = {}
    for i, lab in zip(emb_seg_idx, labels):
        assigned[i] = f"SPK_{int(lab):02d}"
        used.add(int(lab))
    # short/mixed segments: nearest centroid above a low bar, else one shared bucket
    fallback_used = 0
    for i, s in enumerate(segs):
        if i in assigned:
            continue
        if centroids and s["duration"] >= 0.4:
            chunk = center_crop(crop(wav, sr, s["start"], s["end"]), sr, 5.0)
            e = embedder(chunk)
            best_c, best_s = None, -1.0
            for c, cen in centroids.items():
                score = float(e @ cen)
                if score > best_s:
                    best_c, best_s = c, score
            if best_s >= args.assign_threshold:
                assigned[i] = f"SPK_{int(best_c):02d}"
                continue
        assigned[i] = "SPK_99"
        fallback_used += 1

    turns = [
        {"start": s["start"], "end": s["end"], "speaker": assigned[i]}
        for i, s in enumerate(segs)
    ]
    turns.sort(key=lambda t: t["start"])

    cluster_embs = [
        {"speaker": f"SPK_{int(c):02d}", "embedding": centroids[c].tolist()}
        for c in sorted(centroids)
    ]

    total_s = time.time() - t0
    durs: dict[str, float] = {}
    for t in turns:
        durs[t["speaker"]] = durs.get(t["speaker"], 0.0) + (t["end"] - t["start"])
    main_speakers = sorted(k for k, v in durs.items() if v >= 30.0 and k != "SPK_99")
    result = {
        "stack": "onnx",
        "embedding_model": os.path.basename(args.embedding),
        "segmentation_model": os.path.basename(args.segmentation),
        "audio": os.path.abspath(args.audio),
        "duration_s": duration,
        "audio_h": duration / 3600,
        "num_speakers": len(main_speakers),
        "main_speakers": main_speakers,
        "speaker_durations_s": {k: round(v, 1) for k, v in durs.items()},
        "unknown_speech_s": round(durs.get("SPK_99", 0.0), 1),
        "speakers": [f"SPK_{int(c):02d}" for c in clusters],
        "turns": turns,
        "cluster_embeddings": cluster_embs,
        "n_segments": len(segs),
        "n_embedded": len(embs),
        "cluster_threshold": args.cluster_threshold,
        "num_clusters_arg": args.num_clusters,
        "timing": {
            "model_load_s": model_load_s,
            "segmentation_net_s": seg_time,
            "activity_total_s": act_time,
            "embedding_s": embed_time,
            "clustering_s": cluster_time,
            "total_s": total_s,
        },
        "rtf": total_s / duration,
        "threads": args.threads,
    }
    with open(os.path.join(args.out, os.path.splitext(os.path.basename(args.audio))[0] + ".onnx.json"), "w") as f:
        json.dump(result, f, ensure_ascii=False, indent=1)
    np.savez(
        os.path.join(args.out, os.path.splitext(os.path.basename(args.audio))[0] + ".onnx.npz"),
        embeddings=embs,
        labels=labels,
        weights=weights,
        seg_index=np.asarray(emb_seg_idx),
    )
    print(
        json.dumps(
            {
                "num_speakers": result["num_speakers"],
                "segments": len(segs),
                "embedded": len(embs),
                "total_s": round(total_s, 1),
                "rtf": round(result["rtf"], 4),
            },
            indent=1,
        )
    )
    return result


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
    ap.add_argument("--cluster-threshold", type=float, default=0.5)
    ap.add_argument("--min-on", type=float, default=0.3)
    ap.add_argument("--min-gap", type=float, default=0.5)
    ap.add_argument("--min-embed", type=float, default=0.8)
    ap.add_argument("--max-overlap", type=float, default=0.2)
    ap.add_argument("--assign-threshold", type=float, default=0.5)
    ap.add_argument("--embed-chunk", type=float, default=0.0,
                    help="split long segments into <=N s pieces for the cluster centroid")
    ap.add_argument("--embed-hop", type=float, default=0.0)
    ap.add_argument("--reuse-segments", default=None)
    args = ap.parse_args()
    diarize(args)


if __name__ == "__main__":
    main()
