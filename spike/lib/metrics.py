"""Frame-level diarization metrics for the spike.

The reference diarization is produced by the old `meeting-worker` pipeline
(pyannote `speaker-diarization-community-1`). Speaker *names* are human
decisions: registry profiles are created by `speakers assign`, where a person
listens to a cluster and attaches a name. Meetings are matched to that registry
automatically. So identity is human-defined; turn boundaries are automatic.
The short clips in `data/control` are an optional spot-check, not a blocker.
"""

from __future__ import annotations

import numpy as np
from scipy.optimize import linear_sum_assignment


def frame_grid(duration: float, step: float = 0.02) -> int:
    return int(np.ceil(duration / step))


def turns_to_labels(turns, n_frames: int, step: float, labels: list[str]) -> np.ndarray:
    idx = {lab: i + 1 for i, lab in enumerate(labels)}
    out = np.zeros(n_frames, dtype=np.int16)
    for t in turns:
        lab = idx.get(t.get("speaker"))
        if lab is None:
            continue
        a = max(0, int(np.floor(t["start"] / step)))
        b = min(n_frames, int(np.ceil(t["end"] / step)))
        if b <= a:
            continue
        seg = out[a:b]
        # overlap or different label already present -> mark as overlap (-1)
        conflict = (seg != 0) & (seg != lab)
        seg[conflict] = -1
        seg[~conflict] = lab
        out[a:b] = seg
    return out


def map_labels(ref: np.ndarray, hyp: np.ndarray) -> dict[int, int]:
    """Optimal one-to-one mapping hyp -> ref by co-occurrence."""
    ref_labs = [x for x in np.unique(ref) if x > 0]
    hyp_labs = [x for x in np.unique(hyp) if x > 0]
    if not ref_labs or not hyp_labs:
        return {}
    r_index = {v: i for i, v in enumerate(ref_labs)}
    h_index = {v: i for i, v in enumerate(hyp_labs)}
    m = np.zeros((len(hyp_labs), len(ref_labs)), dtype=np.int64)
    mask = (ref > 0) & (hyp > 0)
    for r, h in zip(ref[mask], hyp[mask]):
        m[h_index[h], r_index[r]] += 1
    rows, cols = linear_sum_assignment(-m)
    return {hyp_labs[r]: ref_labs[c] for r, c in zip(rows, cols)}


def der_and_accuracy(
    ref_turns, hyp_turns, duration: float, step: float = 0.02
) -> dict:
    ref_labels = sorted({t["speaker"] for t in ref_turns})
    hyp_labels = sorted({t["speaker"] for t in hyp_turns})
    n = frame_grid(duration, step)
    ref = turns_to_labels(ref_turns, n, step, ref_labels)
    hyp = turns_to_labels(hyp_turns, n, step, hyp_labels)
    mp = map_labels(ref, hyp)
    hyp_mapped = hyp.copy()
    for h, r in mp.items():
        hyp_mapped[hyp == h] = r
    hyp_mapped[hyp == -1] = -1

    ref_speech = ref > 0
    hyp_speech = hyp_mapped > 0
    total_ref = int(ref_speech.sum())

    miss = int((ref_speech & ~hyp_speech).sum())
    fa = int((~ref_speech & hyp_speech).sum())
    confusion = int((ref_speech & hyp_speech & (ref != hyp_mapped)).sum())
    correct = int(((ref > 0) & (ref == hyp_mapped)).sum())

    # accuracy on frames where the reference has exactly one speaker
    single = ref > 0
    acc = correct / max(1, int(single.sum()))

    return {
        "frame_step": step,
        "duration_s": duration,
        "ref_speech_s": total_ref * step,
        "n_ref_speakers": len(ref_labels),
        "n_hyp_speakers": len(hyp_labels),
        "mapping": {str(k): str(v) for k, v in mp.items()},
        "der": (miss + fa + confusion) / max(1, total_ref),
        "miss_rate": miss / max(1, total_ref),
        "false_alarm_rate": fa / max(1, total_ref),
        "confusion_rate": confusion / max(1, total_ref),
        "accuracy": acc,
        "speaker_count_error": len(hyp_labels) - len(ref_labels),
    }


def control_segments(
    ref_turns,
    n: int = 12,
    min_len: float = 2.0,
    max_len: float = 10.0,
    min_gap: float = 0.4,
) -> list[dict]:
    """Deterministic set of unambiguous reference segments.

    A candidate is a turn that does not overlap any other turn, lasts at least
    `min_len`, and is separated from neighbouring turns by `min_gap`.
    """
    turns = sorted(ref_turns, key=lambda t: t["start"])
    candidates = []
    for i, t in enumerate(turns):
        dur = t["end"] - t["start"]
        if dur < min_len:
            continue
        overlap = False
        gap_ok = True
        for j, o in enumerate(turns):
            if i == j:
                continue
            if min(t["end"], o["end"]) - max(t["start"], o["start"]) > 0:
                overlap = True
                break
            if o["end"] <= t["start"]:
                if t["start"] - o["end"] < min_gap:
                    gap_ok = False
            elif o["start"] >= t["end"]:
                if o["start"] - t["end"] < min_gap:
                    gap_ok = False
        if overlap or not gap_ok:
            continue
        candidates.append(
            {"start": t["start"], "end": min(t["end"], t["start"] + max_len),
             "speaker": t["speaker"]}
        )
    if len(candidates) <= n:
        return candidates
    # even sampling across the meeting
    idx = np.linspace(0, len(candidates) - 1, n).round().astype(int)
    return [candidates[i] for i in idx]


def speaker_at(turns, t: float) -> str | None:
    for s in turns:
        if s["start"] <= t < s["end"]:
            return s["speaker"]
    return None
