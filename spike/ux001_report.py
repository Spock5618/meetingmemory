"""Summarize UX-001 diagnostics written by the ignored Rust test.

Usage:
    python3 spike/ux001_report.py --dir /tmp/opencode/ux001

Reads `diag_<fixture>.json` and `manifest.json`, prints the tables used in the
UX-001 report. Synthetic fixtures only.
"""

from __future__ import annotations

import argparse
import glob
import json
import os


def voices_in(manifest: dict, fixture_file: str) -> int:
    entry = manifest.get("fixtures", {}).get(fixture_file.removesuffix(".wav"))
    if not entry:
        return 0
    return len({turn["voice"] for turn in entry["turns"]})


def number(section: dict, key: str) -> str:
    value = section.get(key)
    if value is None:
        return "—"
    if isinstance(value, float):
        return f"{value:.2f}"
    return str(value)


def row(report: dict, manifest: dict) -> str:
    fixture = report["fixture"]
    truth = voices_in(manifest, fixture)
    spans = report["spans"]
    clusters = report["cluster_stats"]
    sim = report["similarity"]
    sweep = report["threshold_sweep"]
    return (
        f"| {fixture} | {truth} | {report['duration_ms'] / 1000:.0f} | "
        f"{spans['count']} | {spans['mixed']} | {spans['lt_500ms']} | "
        f"{spans['lt_1000ms']} | {spans['embedded']} | "
        f"{clusters['total']} | {clusters['singletons']} | "
        f"{clusters['speech_lt_10s']} | {clusters['speech_ge_30s']} | "
        f"{number(spans['duration_ms'], 'p50')} | "
        f"{number(sim['same_voice_pairs'], 'p10')} | "
        f"{number(sim['same_voice_pairs'], 'p50')} | "
        f"{number(sim['different_voice_pairs'], 'p90')} | "
        f"{number(sim['different_voice_pairs'], 'max')} |"
    )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--dir", required=True)
    args = parser.parse_args()

    with open(os.path.join(args.dir, "manifest.json"), encoding="utf-8") as handle:
        manifest = json.load(handle)

    header = (
        "| fixture | voices | s | spans | mixed | <0.5s | <1s | embedded | "
        "clusters | singletons | <10s | ≥30s | span p50 | same p10 | same p50 | "
        "diff p90 | diff max |"
    )
    print(header)
    print("|" + "---|" * 17)
    for path in sorted(glob.glob(os.path.join(args.dir, "diag_*.json"))):
        with open(path, encoding="utf-8") as handle:
            print(row(json.load(handle), manifest))

    print()
    print("Before/after the `min_speech_match_ms = 10 000` gate:")
    print(
        "| fixture | clusters before | clusters after | ui rows | turns before | "
        "turns after | speech before | speech after |"
    )
    print("|---|---|---|---|---|---|---|---|")
    for path in sorted(glob.glob(os.path.join(args.dir, "diag_*.json"))):
        with open(path, encoding="utf-8") as handle:
            report = json.load(handle)
        gated = report["gated"]
        print(
            f"| {report['fixture']} | {report['cluster_stats']['total']} | "
            f"{gated['clusters']} | {gated['ui_rows']} | "
            f"{gated['turns_before']} | {gated['turns_after']} | "
            f"{gated['speech_ms_before']} | {gated['speech_ms_after']} |"
        )

    print()
    print("AHC threshold sweep (number of clusters at cosine-distance threshold):")
    print("| fixture | 0.4 | 0.5 | 0.6 | 0.7 | 0.8 |")
    print("|---|---|---|---|---|---|")
    for path in sorted(glob.glob(os.path.join(args.dir, "diag_*.json"))):
        with open(path, encoding="utf-8") as handle:
            report = json.load(handle)
        cells = [
            str(report["threshold_sweep"][key]["clusters"])
            for key in ("0.4", "0.5", "0.6", "0.7", "0.8")
        ]
        print(f"| {report['fixture']} | " + " | ".join(cells) + " |")

    print()
    for path in sorted(glob.glob(os.path.join(args.dir, "diag_*.json"))):
        with open(path, encoding="utf-8") as handle:
            report = json.load(handle)
        print(f"### {report['fixture']}")
        print(
            f"  clusters={report['official']['clusters']} "
            f"segments={report['official']['segments']} "
            f"turns={report['official']['turns']} "
            f"seg_ms={report['official']['segmentation_ms']} "
            f"clu_ms={report['official']['clustering_ms']}"
        )
        for cluster in report["clusters"]:
            print(
                f"  {cluster['label']:12s} speech_ms={cluster['speech_ms']:7d} "
                f"samples={cluster['samples']:3d} quality={cluster['quality']:.3f} "
                f"turns={cluster['turns']:3d} first={cluster['first_turn_ms']}"
            )
        print()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
