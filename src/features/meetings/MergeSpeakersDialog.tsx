import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { speakerDisplayName } from "./display";
import type { SpeakerView } from "./types";

interface MergeSpeakersDialogProps {
  open: boolean;
  labels: string[];
  speakers: SpeakerView[];
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function MergeSpeakersDialog({
  open,
  labels,
  speakers,
  busy,
  onConfirm,
  onCancel,
}: MergeSpeakersDialogProps) {
  const { t } = useTranslation();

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

  if (!open) {
    return null;
  }

  const chosen = speakers.filter((speaker) =>
    labels.includes(speaker.localLabel),
  );

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="merge-speakers-title"
        className="flex w-full max-w-lg flex-col gap-4 rounded-xl border bg-background p-5 shadow-xl"
      >
        <h2 id="merge-speakers-title" className="text-lg font-semibold">
          {t("speakerReview.mergeTitle")}
        </h2>
        <ul className="flex flex-col gap-1 text-sm">
          {chosen.map((speaker) => (
            <li key={speaker.localLabel}>
              {speakerDisplayName(speaker)} · {speaker.localLabel}
            </li>
          ))}
        </ul>
        <p className="text-sm text-muted-foreground">
          {t("speakerReview.mergeHint")}
        </p>
        <div className="flex justify-end gap-2">
          <Button
            type="button"
            variant="outline"
            disabled={busy}
            onClick={onCancel}
          >
            {t("speakerReview.cancel")}
          </Button>
          <Button type="button" disabled={busy} onClick={onConfirm}>
            {t("speakerReview.mergeConfirm")}
          </Button>
        </div>
      </div>
    </div>
  );
}
