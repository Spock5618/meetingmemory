import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import type { RetentionMode } from "./types";
import { AsrForm } from "./AsrForm";
import { LocalWhisperSection } from "./LocalWhisperSection";
import { useSettingsStore } from "./useSettingsStore";

const STEPS = ["privacy", "asr", "models", "retention", "done"] as const;
const RETENTION_MODES: RetentionMode[] = ["keep", "after_processing", "days"];

function modeKey(mode: RetentionMode, suffix: "label" | "hint") {
  const name = mode === "after_processing" ? "afterProcessing" : mode;
  return `settings.retention.mode.${name}.${suffix}`;
}

export function Onboarding() {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const busy = useSettingsStore((state) => state.busy);
  const saveRetention = useSettingsStore((state) => state.saveRetention);
  const completeOnboarding = useSettingsStore(
    (state) => state.completeOnboarding,
  );
  const [step, setStep] = useState(0);
  const [mode, setMode] = useState<RetentionMode>(
    settings?.retention.mode ?? "keep",
  );
  const [days, setDays] = useState(String(settings?.retention.days ?? 7));

  if (!settings) {
    return null;
  }

  const current = STEPS[step] ?? "privacy";
  const last = step === STEPS.length - 1;
  const maxDays = settings.retention.maxDays;
  const value = Number.parseInt(days, 10);
  const daysValid = Number.isInteger(value) && value >= 1 && value <= maxDays;
  const fallbackDays = Math.min(Math.max(1, settings.retention.days), maxDays);
  const storedDays =
    Number.isInteger(value) && value >= 0 && value <= maxDays
      ? value
      : fallbackDays;

  const finish = async () => {
    await completeOnboarding();
  };

  const next = async () => {
    if (last) {
      await finish();
      return;
    }
    if (current === "retention") {
      const daysToSave =
        mode === "days" && !daysValid ? fallbackDays : storedDays;
      await saveRetention(mode, daysToSave);
    }
    setStep((previous) => Math.min(previous + 1, STEPS.length - 1));
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4"
      role="dialog"
      aria-modal="true"
      aria-label={t("onboarding.title")}
    >
      <div className="flex max-h-[90vh] w-full max-w-2xl flex-col gap-4 overflow-auto rounded-xl border bg-background p-6 shadow-xl">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-2xl font-semibold">{t("onboarding.title")}</h2>
            <p className="text-sm text-muted-foreground">
              {t("onboarding.stepOf", {
                current: step + 1,
                total: STEPS.length,
              })}
            </p>
          </div>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={busy}
            onClick={() => void completeOnboarding()}
          >
            {t("onboarding.skip")}
          </Button>
        </div>

        <div className="flex flex-col gap-3">
          {current === "privacy" ? (
            <>
              <h3 className="text-lg font-semibold">
                {t("onboarding.privacy.title")}
              </h3>
              <p className="text-sm text-muted-foreground">
                {t("onboarding.privacy.body")}
              </p>
            </>
          ) : null}

          {current === "asr" ? (
            <>
              <h3 className="text-lg font-semibold">
                {t("onboarding.asr.title")}
              </h3>
              <p className="text-sm text-muted-foreground">
                {t("onboarding.asr.body")}
              </p>
              <AsrForm settings={settings} />
            </>
          ) : null}

          {current === "models" ? (
            <>
              <h3 className="text-lg font-semibold">
                {t("onboarding.models.title")}
              </h3>
              <p className="text-sm text-muted-foreground">
                {t("onboarding.models.body")}
              </p>
              <p className="text-sm text-muted-foreground">
                {t("onboarding.models.releaseNotice")}
              </p>
              <p className="text-sm text-muted-foreground">
                {t("onboarding.models.whisperHint")}
              </p>
              <LocalWhisperSection settings={settings} activateLocal />
              <ul className="flex flex-col gap-2 text-sm">
                <li className="rounded-lg border p-3">
                  {settings.models.segmentation.label} ·{" "}
                  {settings.models.segmentation.installed
                    ? t("settings.models.installed")
                    : t("settings.models.notInstalled")}
                </li>
                {settings.models.embedding.map((model) => (
                  <li key={model.id} className="rounded-lg border p-3">
                    {model.label}
                    {model.active ? ` · ${t("settings.models.active")}` : ""} ·{" "}
                    {model.installed
                      ? t("settings.models.installed")
                      : t("settings.models.notInstalled")}
                  </li>
                ))}
              </ul>
              <p className="text-xs text-muted-foreground">
                {t("onboarding.models.devHint")}
              </p>
            </>
          ) : null}

          {current === "retention" ? (
            <>
              <h3 className="text-lg font-semibold">
                {t("onboarding.retention.title")}
              </h3>
              <p className="text-sm text-muted-foreground">
                {t("onboarding.retention.body")}
              </p>
              <label className="flex flex-col gap-1 text-sm">
                <span className="font-medium">
                  {t("settings.retention.modeLabel")}
                </span>
                <select
                  className="w-full max-w-sm rounded-md border border-input bg-background px-3 py-2"
                  value={mode}
                  disabled={busy}
                  onChange={(event) =>
                    setMode(event.target.value as RetentionMode)
                  }
                >
                  {RETENTION_MODES.map((option) => (
                    <option key={option} value={option}>
                      {t(modeKey(option, "label"))}
                    </option>
                  ))}
                </select>
              </label>
              <p className="text-xs text-muted-foreground">
                {t(modeKey(mode, "hint"))}
              </p>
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
                  <label className="flex flex-col gap-1 text-sm">
                    <span className="font-medium">
                      {t("settings.retention.days")}
                    </span>
                    <input
                      className="w-32 rounded-md border border-input bg-background px-3 py-2"
                      type="number"
                      min={1}
                      max={maxDays}
                      value={days}
                      onChange={(event) => setDays(event.target.value)}
                    />
                  </label>
                  <p className="text-xs text-muted-foreground">
                    {t("settings.retention.daysHint", { max: maxDays })}
                  </p>
                </>
              ) : null}
            </>
          ) : null}

          {current === "done" ? (
            <>
              <h3 className="text-lg font-semibold">
                {t("onboarding.done.title")}
              </h3>
              <p className="text-sm text-muted-foreground">
                {t("onboarding.done.body")}
              </p>
            </>
          ) : null}
        </div>

        <div className="flex flex-wrap justify-between gap-2 border-t pt-3">
          <Button
            type="button"
            variant="outline"
            disabled={step === 0 || busy}
            onClick={() => setStep((previous) => Math.max(previous - 1, 0))}
          >
            {t("actions.back")}
          </Button>
          <Button type="button" disabled={busy} onClick={() => void next()}>
            {last ? t("onboarding.finish") : t("actions.next")}
          </Button>
        </div>
      </div>
    </div>
  );
}
