import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import type { SettingsView } from "./types";
import { useSettingsStore } from "./useSettingsStore";

interface RetentionSectionProps {
  settings: SettingsView;
}

export function RetentionSection({ settings }: RetentionSectionProps) {
  const { t } = useTranslation();
  const busy = useSettingsStore((state) => state.busy);
  const preview = useSettingsStore((state) => state.retentionPreview);
  const report = useSettingsStore((state) => state.retentionReport);
  const saveRetention = useSettingsStore((state) => state.saveRetention);
  const previewRetention = useSettingsStore((state) => state.previewRetention);
  const applyRetention = useSettingsStore((state) => state.applyRetention);
  const resetRetention = useSettingsStore((state) => state.resetRetention);

  const [days, setDays] = useState(String(settings.retention.days));
  const [confirming, setConfirming] = useState(false);
  const [saved, setSaved] = useState(false);

  const value = Number.parseInt(days, 10);
  const valid =
    Number.isInteger(value) &&
    value >= 0 &&
    value <= settings.retention.maxDays;

  const change = (next: string) => {
    setDays(next);
    setSaved(false);
    setConfirming(false);
    resetRetention();
  };

  const save = async () => {
    if (!valid) {
      return;
    }
    setSaved(await saveRetention(value));
  };

  const runPreview = async () => {
    if (!valid) {
      return;
    }
    setConfirming(false);
    await previewRetention(value);
  };

  const confirm = async () => {
    if (!valid) {
      return;
    }
    if (await applyRetention(value)) {
      setConfirming(false);
    }
  };

  return (
    <section className="flex flex-col gap-4 rounded-xl border p-4">
      <div>
        <h2 className="text-lg font-semibold">{t("settings.retention.title")}</h2>
        <p className="text-sm text-muted-foreground">
          {t("settings.retention.hint")}
        </p>
      </div>

      <div className="flex flex-wrap items-end gap-3">
        <label className="flex flex-col gap-1 text-sm">
          <span className="font-medium">{t("settings.retention.days")}</span>
          <input
            className="w-28 rounded-md border border-input bg-background px-3 py-2"
            type="number"
            min={0}
            max={settings.retention.maxDays}
            value={days}
            onChange={(event) => change(event.target.value)}
          />
        </label>
        <Button type="button" disabled={busy || !valid} onClick={() => void save()}>
          {t("actions.save")}
        </Button>
        <Button
          type="button"
          variant="outline"
          disabled={busy || !valid}
          onClick={() => void runPreview()}
        >
          {t("settings.retention.preview")}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.retention.daysHint", { max: settings.retention.maxDays })}
      </p>
      {saved ? (
        <p role="status" className="text-sm text-status-success">
          {t("settings.saved")}
        </p>
      ) : null}

      {preview ? (
        <div className="flex flex-col gap-2 rounded-lg border bg-muted/30 p-3 text-sm">
          <p>
            {t("settings.retention.previewResult", {
              affected: preview.affected,
              expired: preview.expired,
              busy: preview.skippedBusy,
            })}
          </p>
          {preview.expired > 0 ? (
            <p className="font-medium text-status-danger">
              {t("settings.retention.expiredWarning", {
                count: preview.expired,
              })}
            </p>
          ) : null}
          {!confirming ? (
            <Button
              type="button"
              variant="destructive"
              disabled={busy || preview.affected === 0}
              onClick={() => setConfirming(true)}
            >
              {t("settings.retention.applyExisting")}
            </Button>
          ) : (
            <div className="flex flex-col gap-2 rounded-md border border-status-danger-border bg-status-danger-soft p-3 text-status-danger">
              <p>{t("settings.retention.confirmApply")}</p>
              <div className="flex gap-2">
                <Button
                  type="button"
                  variant="destructive"
                  disabled={busy}
                  onClick={() => void confirm()}
                >
                  {t("settings.retention.confirmAction")}
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => setConfirming(false)}
                >
                  {t("actions.cancel")}
                </Button>
              </div>
            </div>
          )}
        </div>
      ) : null}

      {report ? (
        <p role="status" className="text-sm text-status-success">
          {t("settings.retention.applied", {
            updated: report.updated,
            expired: report.expired,
            deleted: report.cleanup.deleted,
            busy: report.skippedBusy,
          })}
        </p>
      ) : null}
    </section>
  );
}
