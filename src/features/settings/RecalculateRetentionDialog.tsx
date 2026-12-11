import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import type { RetentionApplyReport, RetentionPreview } from "./types";

interface RecalculateRetentionDialogProps {
  preview: RetentionPreview | null;
  report: RetentionApplyReport | null;
  busy: boolean;
  onApply: () => void;
  onClose: () => void;
}

export function RecalculateRetentionDialog({
  preview,
  report,
  busy,
  onApply,
  onClose,
}: RecalculateRetentionDialogProps) {
  const { t } = useTranslation();

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !busy) {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [busy, onClose]);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="recalculate-retention-title"
        className="flex w-full max-w-lg flex-col gap-4 rounded-xl border bg-background p-5 shadow-xl"
      >
        <h2 id="recalculate-retention-title" className="text-lg font-semibold">
          {t("settings.retention.dialogTitle")}
        </h2>
        <p className="text-sm text-muted-foreground">
          {t("settings.retention.dialogHint")}
        </p>

        {report ? (
          <div
            role="status"
            className="rounded-lg border border-status-success-border bg-status-success-soft p-3"
          >
            <dl className="grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
              <Metric
                label={t("settings.retention.metrics.updated")}
                value={report.updated}
              />
              <Metric
                label={t("settings.retention.metrics.didExpire")}
                value={report.expired}
              />
              <Metric
                label={t("settings.retention.metrics.deleted")}
                value={report.cleanup.deleted}
              />
              <Metric
                label={t("settings.retention.metrics.busy")}
                value={report.skippedBusy}
              />
            </dl>
          </div>
        ) : preview ? (
          <div className="flex flex-col gap-3 rounded-lg border bg-muted/30 p-3 text-sm">
            <dl className="grid grid-cols-2 gap-x-4 gap-y-3">
              <Metric
                label={t("settings.retention.metrics.affected")}
                value={preview.affected}
              />
              <Metric
                label={t("settings.retention.metrics.willExpire")}
                value={preview.expired}
              />
              <Metric
                label={t("settings.retention.metrics.busy")}
                value={preview.skippedBusy}
              />
            </dl>
            {preview.expired > 0 ? (
              <p className="font-medium text-status-danger">
                {t("settings.retention.expiredWarning", {
                  count: preview.expired,
                })}
              </p>
            ) : null}
          </div>
        ) : busy ? (
          <p role="status" className="text-sm text-muted-foreground">
            {t("settings.retention.previewLoading")}
          </p>
        ) : (
          <p role="alert" className="text-sm text-status-danger">
            {t("settings.retention.previewFailed")}
          </p>
        )}

        <div className="flex flex-wrap justify-end gap-2">
          <Button
            type="button"
            variant="outline"
            disabled={busy}
            onClick={onClose}
          >
            {report ? t("settings.retention.close") : t("actions.cancel")}
          </Button>
          {!report ? (
            <Button
              type="button"
              variant="destructive"
              disabled={busy || !preview}
              onClick={onApply}
            >
              {t("settings.retention.confirmAction")}
            </Button>
          ) : null}
        </div>
      </div>
    </div>
  );
}

function Metric({ label, value }: { label: string; value: number }) {
  return (
    <div className="flex flex-col">
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="text-lg font-semibold tabular-nums">{value}</dd>
    </div>
  );
}
