import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { chooseExportDirectory } from "./api";
import type { ExportAllResult, SettingsView } from "./types";
import { useSettingsStore } from "./useSettingsStore";

interface ExportSectionProps {
  settings: SettingsView;
}

export function ExportSection({ settings }: ExportSectionProps) {
  const { t } = useTranslation();
  const busy = useSettingsStore((state) => state.busy);
  const saveExport = useSettingsStore((state) => state.saveExport);
  const exportAllReady = useSettingsStore((state) => state.exportAllReady);

  const [saved, setSaved] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [result, setResult] = useState<ExportAllResult | null>(null);

  const { dir, auto, locale, readyCount, dirAvailable, dirError } =
    settings.export;
  const hasDir = dir !== null;
  const dirBroken = hasDir && (!dirAvailable || dirError !== null);
  const exportDisabled =
    busy || exporting || !hasDir || !dirAvailable || readyCount === 0;

  const save = async (next: {
    dir: string | null;
    auto: boolean;
    locale: "ru" | "en";
  }) => {
    setResult(null);
    setSaved(await saveExport(next));
  };

  const choose = async () => {
    const selected = await chooseExportDirectory();
    if (selected === null) {
      return;
    }
    await save({ dir: selected, auto, locale });
  };

  const runExportAll = async () => {
    if (!hasDir || !dirAvailable) {
      return;
    }
    setExporting(true);
    const outcome = await exportAllReady(dir, locale);
    setExporting(false);
    setResult(outcome);
  };

  return (
    <section className="flex flex-col gap-4 rounded-xl border p-4">
      <div>
        <h2 className="text-lg font-semibold">{t("settings.export.title")}</h2>
        <p className="text-sm text-muted-foreground">
          {t("settings.export.hint")}
        </p>
      </div>

      <div className="flex flex-col gap-1">
        <span className="text-sm font-medium">
          {t("settings.export.dirLabel")}
        </span>
        {hasDir ? (
          <p className="text-sm break-all">{dir}</p>
        ) : (
          <p className="text-sm text-muted-foreground">
            {t("settings.export.noDir")}
          </p>
        )}
        <div className="flex flex-wrap items-center gap-3">
          <Button type="button" disabled={busy} onClick={() => void choose()}>
            {hasDir
              ? t("settings.export.change")
              : t("settings.export.choose")}
          </Button>
          {hasDir ? (
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={() => void save({ dir: null, auto: false, locale })}
            >
              {t("settings.export.clear")}
            </Button>
          ) : null}
        </div>
      </div>

      {dirBroken ? (
        <div
          role="note"
          className="flex flex-wrap items-center justify-between gap-3 rounded-md border border-status-warning-border bg-status-warning-soft p-3 text-sm text-status-warning"
        >
          <p>{t(`errors.${dirError ?? "export_dir_missing"}`)}</p>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={busy}
            onClick={() => void choose()}
          >
            {t("settings.export.chooseAgain")}
          </Button>
        </div>
      ) : null}

      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={auto}
          disabled={!hasDir || busy}
          onChange={(event) =>
            void save({ dir, auto: event.target.checked, locale })
          }
        />
        <span className="font-medium">{t("settings.export.autoLabel")}</span>
      </label>
      {!hasDir ? (
        <p className="text-xs text-muted-foreground">
          {t("settings.export.autoHint")}
        </p>
      ) : null}

      <label className="flex flex-col gap-1 text-sm">
        <span className="font-medium">
          {t("settings.export.localeLabel")}
        </span>
        <select
          className="w-full max-w-sm rounded-md border border-input bg-background px-3 py-2"
          value={locale}
          disabled={busy}
          onChange={(event) =>
            void save({
              dir,
              auto,
              locale: event.target.value as "ru" | "en",
            })
          }
        >
          <option value="ru">{t("settings.export.localeRu")}</option>
          <option value="en">{t("settings.export.localeEn")}</option>
        </select>
      </label>

      <div className="flex flex-wrap items-center gap-3">
        <Button
          type="button"
          disabled={exportDisabled}
          onClick={() => void runExportAll()}
        >
          {exporting
            ? t("settings.export.exportingAll")
            : t("settings.export.exportAll", { count: readyCount })}
        </Button>
      </div>

      {result !== null ? (
        result.failed > 0 || result.error !== null ? (
          <p role="alert" className="text-sm text-status-danger">
            {t("settings.export.allFailed", {
              exported: result.exported,
              failed: result.failed,
              error: t(`errors.${result.error ?? "export_failed"}`),
            })}
          </p>
        ) : (
          <p role="status" className="text-sm text-status-success">
            {t("settings.export.allDone", {
              exported: result.exported,
              failed: result.failed,
            })}
          </p>
        )
      ) : null}

      {saved ? (
        <p role="status" className="text-sm text-status-success">
          {t("settings.saved")}
        </p>
      ) : null}

      <p className="text-xs text-muted-foreground">
        {t("settings.export.filesHint")}
      </p>
    </section>
  );
}
