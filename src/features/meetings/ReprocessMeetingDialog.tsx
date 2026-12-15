import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";

interface ReprocessMeetingDialogProps {
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ReprocessMeetingDialog({
  busy,
  onConfirm,
  onCancel,
}: ReprocessMeetingDialogProps) {
  const { t } = useTranslation();

  return (
    <Modal labelledBy="reprocess-meeting-title" busy={busy} onClose={onCancel}>
      <h2 id="reprocess-meeting-title" className="text-lg font-semibold">
        {t("meetings.reprocessTitle")}
      </h2>
      <p className="text-sm text-muted-foreground">
        {t("meetings.reprocessHint")}
      </p>
      <div className="flex justify-end gap-2">
        <Button
          type="button"
          variant="outline"
          disabled={busy}
          onClick={onCancel}
        >
          {t("actions.cancelDialog")}
        </Button>
        <Button type="button" disabled={busy} onClick={onConfirm}>
          {t("meetings.reprocessConfirm")}
        </Button>
      </div>
    </Modal>
  );
}