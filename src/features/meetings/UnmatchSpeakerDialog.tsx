import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";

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

  if (!open || !speaker) {
    return null;
  }

  return (
    <Modal labelledBy="unmatch-speaker-title" busy={busy} onClose={onCancel}>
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
    </Modal>
  );
}