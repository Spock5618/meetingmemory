"""Render aggregate spike results to spike/RESULTS.md (no names, no audio)."""

from __future__ import annotations

import json
import os


def fmt(x, nd=3):
    return f"{x:.{nd}f}" if isinstance(x, (int, float)) else "—"


def main() -> None:
    root = os.path.dirname(os.path.abspath(__file__))
    r = json.load(open(os.path.join(root, "out", "metrics.json")))
    lines = [
        "# Результаты TASK-001 (сгенерировано из spike/out/metrics.json)",
        "",
        "Только агрегаты. Имена, аудио и эмбеддинги остаются вне git.",
        "",
        "## Диаризация",
        "",
        "| Стек | Запись | DER | Точность кадров | Контрольные | Кластеров (осн.) |",
        "|---|---|---|---|---|---|",
    ]
    for stack in sorted(r["stacks"]):
        for m in ("meeting-a", "meeting-b"):
            d = r["stacks"][stack].get(m)
            if not d or "der" not in d:
                continue
            lines.append(
                f"| {stack} | {m[-1]} | {d['der']:.3f} | {d['accuracy']:.3f} | "
                f"{sum(x['correct'] for x in d['control_rows'])}/{d['control_n']} | "
                f"{d['n_hyp_clusters']} ({d['n_main_clusters']}) |"
            )

    lines += [
        "",
        "## Идентичность (основные кластеры)",
        "",
        "| Стек | Кластеров | Purity | Стабильность @0.8 | Ложные слияния | min свой | max чужой |",
        "|---|---|---|---|---|---|---|",
    ]
    for stack in sorted(r["stacks"]):
        i = r["stacks"][stack].get("identity")
        if not i or "thresholds" not in i:
            continue
        g = i["thresholds"]["0.8"]
        lines.append(
            f"| {stack} | {i['n_main_clusters']} | {i['purity_mean']:.3f} | "
            f"{g['stability']:.2f} | {g['false_merge_rate']:.2f} | "
            f"{fmt(g['min_genuine_sim'])} | {fmt(g['max_impostor_sim'])} |"
        )

    lines += [
        "",
        "## Эмбеддинги (сегментные пары)",
        "",
        "| Модель | dim | EER | TPR@FPR=1% | min свой (кластер) | max чужой (кластер) |",
        "|---|---|---|---|---|---|",
    ]
    for name in sorted(r["embeddings"]):
        e = r["embeddings"][name]
        p = e["pair_scores"]
        cm = e["centroid_matrix_b_vs_a"]
        genuine, impostor = [], []
        for row in e["cross_meeting_at_fpr5"]["rows"]:
            scores = list(cm[row["probe"]].values())
            if row["correct"]:
                genuine.append(row["score"])
                scores.remove(row["score"])
            impostor += scores
        lines.append(
            f"| {name} | {e['dim']} | {p['eer']:.3f} | {p['tpr_at_fpr_0.01']:.3f} | "
            f"{min(genuine):.3f} | {max(impostor):.3f} |"
        )

    lines += ["", "## Производительность", "",
              "| Стек / запись | RTF | Пик RSS, МБ |", "|---|---|---|"]
    reused = []
    for key in sorted(r["benchmarks"]):
        b = r["benchmarks"][key]
        if b.get("rtf") is None:
            continue
        timing = b.get("timing") or {}
        partial = timing.get("segmentation_net_s") == 0
        if partial:
            reused.append(key)
        lines.append(
            f"| {key}{' *' if partial else ''} | {b['rtf']:.3f} | {fmt(b.get('peak_rss_mb'), 1)} |"
        )
    if reused:
        lines += ["", "\\* Прогон с переиспользованной сегментацией (менялся только "
                      "эмбеддинг); полный RTF ≈ 0.034–0.039 плюс указанное значение."]

    out = os.path.join(root, "RESULTS.md")
    open(out, "w").write("\n".join(lines) + "\n")
    print("wrote", out)


if __name__ == "__main__":
    main()
