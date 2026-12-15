import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";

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

  if (!open) {
    return null;
  }

  const chosen = speakers.filter((speaker) =>
    labels.includes(speaker.localLabel),
  );

  return (
    <Modal labelledBy="merge-speakers-title" busy={busy} onClose={onCancel}>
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
    </Modal>
  );
}