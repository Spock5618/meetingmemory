import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { speakerDisplayName } from "./display";
import type { SpeakerView } from "./types";

interface UnmatchSpeakerDialogProps {
  open: boolean;
  speaker: SpeakerView | null;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function UnmatchSpeakerDialog({
  open,
  speaker,
  busy,
  onConfirm,
  onCancel,
}: UnmatchSpeakerDialogProps) {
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

  if (!open || !speaker) {
    return null;
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="unmatch-speaker-title"
        className="flex w-full max-w-lg flex-col gap-4 rounded-xl border bg-background p-5 shadow-xl"
      >
        <h2 id="unmatch-speaker-title" className="text-lg font-semibold">
          {t("speakerReview.unmatchTitle", {
            name: speakerDisplayName(speaker),
          })}
        </h2>
        <p className="text-sm text-muted-foreground">
          {t("speakerReview.unmatchHint")}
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
            {t("speakerReview.unmatchConfirm")}
          </Button>
        </div>
      </div>
    </div>
  );
}
