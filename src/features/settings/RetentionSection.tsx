import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { RecalculateRetentionDialog } from "./RecalculateRetentionDialog";
import type { RetentionMode, SettingsView } from "./types";
import { useSettingsStore } from "./useSettingsStore";

interface RetentionSectionProps {
  settings: SettingsView;
}

const MODES: RetentionMode[] = ["keep", "after_processing", "days"];

function modeKey(mode: RetentionMode, suffix: "label" | "hint") {
  const name = mode === "after_processing" ? "afterProcessing" : mode;
  return `settings.retention.mode.${name}.${suffix}`;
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

  const [mode, setMode] = useState<RetentionMode>(settings.retention.mode);
  const [days, setDays] = useState(String(settings.retention.days));
  const [saved, setSaved] = useState(false);
  const [dialogOpen, setDialogOpen] = useState(false);

  const maxDays = settings.retention.maxDays;
  const value = Number.parseInt(days, 10);
  const daysValid = Number.isInteger(value) && value >= 1 && value <= maxDays;
  const valid = mode !== "days" || daysValid;
  const storedDays =
    Number.isInteger(value) && value >= 0 && value <= maxDays
      ? value
      : Math.min(Math.max(1, settings.retention.days), maxDays);

  const reset = () => {
    setSaved(false);
    resetRetention();
  };

  const changeMode = (next: RetentionMode) => {
    setMode(next);
    reset();
    if (next === "days" && !daysValid) {
      setDays(String(Math.min(Math.max(1, settings.retention.days), maxDays)));
    }
  };

  const changeDays = (next: string) => {
    setDays(next);
    reset();
  };

  const save = async () => {
    if (!valid) {
      return;
    }
    setSaved(await saveRetention(mode, storedDays));
  };

  const openRecalculate = async () => {
    if (!daysValid) {
      return;
    }
    resetRetention();
    setDialogOpen(true);
    await previewRetention(value);
  };

  const apply = async () => {
    if (!daysValid) {
      return;
    }
    await applyRetention(value);
  };

  const closeDialog = () => {
    setDialogOpen(false);
    resetRetention();
  };

  return (
    <section className="flex flex-col gap-4 rounded-xl border p-4">
      <div>
        <h2 className="text-lg font-semibold">{t("settings.retention.title")}</h2>
        <p className="text-sm text-muted-foreground">
          {t("settings.retention.hint")}
        </p>
      </div>

      <label className="flex flex-col gap-1 text-sm">
        <span className="font-medium">
          {t("settings.retention.modeLabel")}
        </span>
        <select
          className="w-full max-w-sm rounded-md border border-input bg-background px-3 py-2"
          value={mode}
          disabled={busy}
          onChange={(event) => changeMode(event.target.value as RetentionMode)}
        >
          {MODES.map((option) => (
            <option key={option} value={option}>
              {t(modeKey(option, "label"))}
            </option>
          ))}
        </select>
      </label>
      <p className="text-xs text-muted-foreground">{t(modeKey(mode, "hint"))}</p>

      {mode === "after_processing" ? (
        <p
          role="note"
          className="rounded-md border border-status-warning-border bg-status-warning-soft p-3 text-sm text-status-warning"
        >
          {t("settings.retention.afterProcessingWarning")}
        </p>
      ) : null}

      {mode === "days" ? (
        <>
          <div className="flex flex-wrap items-end gap-3">
            <label className="flex flex-col gap-1 text-sm">
              <span className="font-medium">
                {t("settings.retention.days")}
              </span>
              <input
                className="w-28 rounded-md border border-input bg-background px-3 py-2"
                type="number"
                min={1}
                max={maxDays}
                value={days}
                onChange={(event) => changeDays(event.target.value)}
              />
            </label>
          </div>
          <p className="text-xs text-muted-foreground">
            {t("settings.retention.daysHint", { max: maxDays })}
          </p>
        </>
      ) : null}

      <div className="flex flex-wrap items-center gap-3">
        <Button type="button" disabled={busy || !valid} onClick={() => void save()}>
          {t("actions.save")}
        </Button>
        {mode === "days" ? (
          <Button
            type="button"
            variant="link"
            className="px-0"
            disabled={busy || !daysValid}
            onClick={() => void openRecalculate()}
          >
            {t("settings.retention.recalculate")}
          </Button>
        ) : null}
      </div>

      {saved ? (
        <p role="status" className="text-sm text-status-success">
          {t("settings.saved")}
        </p>
      ) : null}

      {dialogOpen ? (
        <RecalculateRetentionDialog
          preview={preview}
          report={report}
          busy={busy}
          onApply={() => void apply()}
          onClose={closeDialog}
        />
      ) : null}
    </section>
  );
}
