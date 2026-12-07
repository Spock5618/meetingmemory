import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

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

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !busy) {
        onCancel();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [busy, onCancel]);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="reprocess-meeting-title"
        className="flex w-full max-w-lg flex-col gap-4 rounded-xl border bg-background p-5 shadow-xl"
      >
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
      </div>
    </div>
  );
}
