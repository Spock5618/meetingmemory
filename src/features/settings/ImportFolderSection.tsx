import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { chooseImportDirectory } from "./api";
import type { SettingsView } from "./types";
import { useSettingsStore } from "./useSettingsStore";

interface ImportFolderSectionProps {
  settings: SettingsView;
}

export function ImportFolderSection({ settings }: ImportFolderSectionProps) {
  const { t } = useTranslation();
  const busy = useSettingsStore((state) => state.busy);
  const saveImportFolder = useSettingsStore((state) => state.saveImportFolder);
  const scanImportFolderNow = useSettingsStore(
    (state) => state.scanImportFolderNow,
  );
  const scanResult = useSettingsStore((state) => state.scanResult);

  const [saved, setSaved] = useState(false);
  const [scanning, setScanning] = useState(false);

  const { dir, dirAvailable, dirError, newCount, extensions } =
    settings.importFolder;
  const hasDir = dir !== null;
  const dirBroken = hasDir && (!dirAvailable || dirError !== null);

  const save = async (next: string | null) => {
    setSaved(await saveImportFolder(next));
  };

  const choose = async () => {
    const selected = await chooseImportDirectory();
    if (selected === null) {
      return;
    }
    await save(selected);
  };

  const runScan = async () => {
    setScanning(true);
    await scanImportFolderNow();
    setScanning(false);
  };

  return (
    <section className="flex flex-col gap-4 rounded-xl border p-4">
      <div>
        <h2 className="text-lg font-semibold">
          {t("settings.importFolder.title")}
        </h2>
        <p className="text-sm text-muted-foreground">
          {t("settings.importFolder.hint")}
        </p>
      </div>

      <div className="flex flex-col gap-1">
        <span className="text-sm font-medium">
          {t("settings.importFolder.dirLabel")}
        </span>
        {hasDir ? (
          <p className="text-sm break-all">{dir}</p>
        ) : (
          <p className="text-sm text-muted-foreground">
            {t("settings.importFolder.noDir")}
          </p>
        )}
        <div className="flex flex-wrap items-center gap-3">
          <Button type="button" disabled={busy} onClick={() => void choose()}>
            {hasDir
              ? t("settings.importFolder.change")
              : t("settings.importFolder.choose")}
          </Button>
          {hasDir ? (
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={() => void save(null)}
            >
              {t("settings.importFolder.clear")}
            </Button>
          ) : null}
          {hasDir && !dirBroken ? (
            <Button
              type="button"
              variant="outline"
              disabled={busy || scanning}
              onClick={() => void runScan()}
            >
              {scanning
                ? t("settings.importFolder.scanning")
                : t("settings.importFolder.scanNow")}
            </Button>
          ) : null}
        </div>
      </div>

      {dirBroken ? (
        <div
          role="note"
          className="flex flex-wrap items-center justify-between gap-3 rounded-md border border-status-warning-border bg-status-warning-soft p-3 text-sm text-status-warning"
        >
          <p>{t(`errors.${dirError ?? "import_dir_missing"}`)}</p>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={busy}
            onClick={() => void choose()}
          >
            {t("settings.importFolder.chooseAgain")}
          </Button>
        </div>
      ) : null}

      {hasDir && dirAvailable && dirError === null && newCount > 0 ? (
        <p role="status" className="text-sm text-status-info">
          {t("settings.importFolder.newCount", { count: newCount })}
        </p>
      ) : null}

      <p className="text-xs text-muted-foreground">
        {t("settings.importFolder.extensionsHint", {
          extensions: extensions.join(", "),
        })}
      </p>

      {scanResult !== null &&
      scanResult.dirAvailable &&
      scanResult.dirError === null ? (
        scanResult.newCount > 0 ? (
          <p role="status" className="text-sm text-status-success">
            {t("settings.importFolder.scanNew", {
              count: scanResult.newCount,
            })}
          </p>
        ) : (
          <p role="status" className="text-sm text-muted-foreground">
            {t("settings.importFolder.scanDone")}
          </p>
        )
      ) : null}

      {saved ? (
        <p role="status" className="text-sm text-status-success">
          {t("settings.saved")}
        </p>
      ) : null}

      <p className="text-xs text-muted-foreground">
        {t("settings.importFolder.filesHint")}
      </p>
    </section>
  );
}
