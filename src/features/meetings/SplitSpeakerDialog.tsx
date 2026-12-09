import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { speakerDisplayName } from "./display";
import { formatDuration, formatTimestamp } from "./format";
import type { SpeakerView, TimeRangeInput } from "./types";

const MIN_RANGE_MS = 1_000;

interface SplitSpeakerDialogProps {
  open: boolean;
  speaker: SpeakerView | null;
  busy: boolean;
  onConfirm: (ranges: TimeRangeInput[]) => void;
  onCancel: () => void;
}

interface RangePreview {
  startMs: number;
  endMs: number;
  speechMs: number;
}

export function SplitSpeakerDialog({
  open,
  speaker,
  busy,
  onConfirm,
  onCancel,
}: SplitSpeakerDialogProps) {
  const { t } = useTranslation();
  const [splitAfter, setSplitAfter] = useState<number[]>([]);

  useEffect(() => {
    if (!open) {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        onCancel();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onCancel]);

  if (!open || !speaker) {
    return null;
  }

  const turns = speaker.turns;
  const previews = buildRanges(turns, splitAfter);
  const picked = new Set(splitAfter);
  const valid =
    previews.length >= 2 &&
    previews.every((preview) => preview.speechMs >= MIN_RANGE_MS);

  const toggle = (index: number, checked: boolean) => {
    setSplitAfter((current) =>
      checked
        ? [...current, index].sort((left, right) => left - right)
        : current.filter((value) => value !== index),
    );
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="split-speaker-title"
        className="flex max-h-[90vh] w-full max-w-lg flex-col gap-4 overflow-y-auto rounded-xl border bg-background p-5 shadow-xl"
      >
        <h2 id="split-speaker-title" className="text-lg font-semibold">
          {t("speakerReview.splitTitle", {
            name: speakerDisplayName(speaker),
          })}
        </h2>
        <p className="text-sm text-muted-foreground">
          {t("speakerReview.splitHint")}
        </p>

        <ul className="flex flex-col gap-2 text-sm">
          {turns.map((turn, index) => (
            <li key={`${turn.startMs}:${turn.endMs}`} className="flex flex-col gap-1">
              <span>
                {formatTimestamp(turn.startMs)}–{formatTimestamp(turn.endMs)} ·{" "}
                {formatDuration(turn.endMs - turn.startMs, t)}
              </span>
              {index < turns.length - 1 ? (
                <label className="flex items-center gap-2 text-xs text-muted-foreground">
                  <input
                    type="checkbox"
                    checked={picked.has(index)}
                    onChange={(event) => toggle(index, event.target.checked)}
                  />
                  {t("speakerReview.splitAfterTurn", {
                    time: formatTimestamp(turn.endMs),
                  })}
                </label>
              ) : null}
            </li>
          ))}
        </ul>

        <div className="flex flex-col gap-1">
          <span className="text-xs uppercase tracking-wide text-muted-foreground">
            {t("speakerReview.splitPreview")}
          </span>
          <ol className="flex flex-col gap-1 text-sm">
            {previews.map((preview, index) => (
              <li
                key={`${preview.startMs}:${preview.endMs}`}
                className={
                  preview.speechMs < MIN_RANGE_MS ? "text-status-danger" : undefined
                }
              >
                {index + 1}. {formatTimestamp(preview.startMs)}–
                {formatTimestamp(preview.endMs)} ·{" "}
                {formatDuration(preview.speechMs, t)}
              </li>
            ))}
          </ol>
          {!valid && splitAfter.length > 0 && previews.length >= 2 ? (
            <p className="text-xs text-status-danger" role="note">
              {t("speakerReview.splitRangeTooShort")}
            </p>
          ) : null}
        </div>

        <div className="flex justify-end gap-2">
          <Button
            type="button"
            variant="outline"
            disabled={busy}
            onClick={onCancel}
          >
            {t("speakerReview.cancel")}
          </Button>
          <Button
            type="button"
            disabled={busy || !valid}
            onClick={() =>
              onConfirm(
                previews.map(({ startMs, endMs }) => ({ startMs, endMs })),
              )
            }
          >
            {t("speakerReview.splitConfirm")}
          </Button>
        </div>
      </div>
    </div>
  );
}

function buildRanges(
  turns: SpeakerView["turns"],
  splitAfter: number[],
): RangePreview[] {
  const picked = new Set(splitAfter);
  const groups: RangePreview[] = [];
  let current: RangePreview | null = null;
  turns.forEach((turn, index) => {
    if (!current) {
      current = {
        startMs: turn.startMs,
        endMs: turn.endMs,
        speechMs: turn.endMs - turn.startMs,
      };
    } else {
      current.endMs = turn.endMs;
      current.speechMs += turn.endMs - turn.startMs;
    }
    if (picked.has(index) && current) {
      groups.push(current);
      current = null;
    }
  });
  if (current) {
    groups.push(current);
  }
  return groups;
}
