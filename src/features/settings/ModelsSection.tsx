import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import type { SettingsView } from "./types";
import { useSettingsStore } from "./useSettingsStore";

interface ModelsSectionProps {
  settings: SettingsView;
}

export function ModelsSection({ settings }: ModelsSectionProps) {
  const { t } = useTranslation();
  const busy = useSettingsStore((state) => state.busy);
  const preview = useSettingsStore((state) => state.migrationPreview);
  const report = useSettingsStore((state) => state.migrationReport);
  const previewMigration = useSettingsStore((state) => state.previewMigration);
  const migrateModel = useSettingsStore((state) => state.migrateModel);
  const resetMigration = useSettingsStore((state) => state.resetMigration);

  const activeId = settings.models.active ?? "";
  const [selected, setSelected] = useState(activeId);
  const [archiveMissingAudio, setArchiveMissingAudio] = useState(false);
  const [confirming, setConfirming] = useState(false);

  const busyJobs = settings.diagnostics.activeJobs > 0;
  const installed = settings.models.embedding.filter(
    (model) => model.installed && model.compatible,
  );
  const canPreview =
    !busy &&
    !busyJobs &&
    selected !== "" &&
    selected !== activeId &&
    installed.some((model) => model.id === selected);

  const runPreview = async () => {
    setConfirming(false);
    if (await previewMigration(selected)) {
      setConfirming(true);
    }
  };

  const confirm = async () => {
    if (await migrateModel(selected, archiveMissingAudio)) {
      setConfirming(false);
    }
  };

  return (
    <section className="flex flex-col gap-4 rounded-xl border p-4">
      <div>
        <h2 className="text-lg font-semibold">{t("settings.models.title")}</h2>
        <p className="text-sm text-muted-foreground">
          {t("settings.models.hint")}
        </p>
      </div>

      <div className="rounded-lg border p-3 text-sm">
        <p className="font-medium">{t("settings.models.segmentation")}</p>
        <p>{settings.models.segmentation.label}</p>
        <p className="text-xs text-muted-foreground">
          {t("settings.models.optionDetails", {
            version: settings.models.segmentation.version,
            license: settings.models.segmentation.license,
            size: settings.models.segmentation.sizeBytes,
          })}
        </p>
        <p
          className={
            settings.models.segmentation.installed
              ? "text-xs text-emerald-700"
              : "text-xs text-rose-700"
          }
        >
          {settings.models.segmentation.installed
            ? t("settings.models.installed")
            : t("settings.models.notInstalled")}
        </p>
      </div>

      <div className="flex flex-col gap-2">
        <p className="text-sm font-medium">
          {t("settings.models.embedding")}
        </p>
        <ul className="flex flex-col gap-2">
          {settings.models.embedding.map((model) => (
            <li
              key={model.id}
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border p-3 text-sm"
            >
              <label className="flex items-center gap-2">
                <input
                  type="radio"
                  name="embedding-model"
                  value={model.id}
                  checked={selected === model.id}
                  onChange={() => {
                    setSelected(model.id);
                    setConfirming(false);
                    resetMigration();
                  }}
                />
                <span>
                  <span className="font-medium">{model.label}</span>
                  <span className="block text-xs text-muted-foreground">
                    {t("settings.models.optionDetails", {
                      version: model.version,
                      license: model.license,
                      size: model.sizeBytes,
                    })}
                    {` · ${t("settings.models.dim", { dim: model.dim })}`}
                  </span>
                </span>
              </label>
              <span className="flex items-center gap-2 text-xs">
                {model.active ? (
                  <span className="rounded bg-emerald-100 px-2 py-0.5 text-emerald-800">
                    {t("settings.models.active")}
                  </span>
                ) : null}
                <span
                  className={
                    model.installed && model.compatible
                      ? "text-emerald-700"
                      : "text-rose-700"
                  }
                >
                  {model.installed && model.compatible
                    ? t("settings.models.installed")
                    : t("settings.models.notInstalled")}
                </span>
              </span>
            </li>
          ))}
        </ul>
      </div>

      {settings.models.diarizerError ? (
        <p role="alert" className="text-sm text-rose-700">
          {t(`errors.${settings.models.diarizerError}`, {
            defaultValue: t("errors.model_unavailable"),
          })}
        </p>
      ) : null}

      {installed.length === 0 ? (
        <p className="rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900">
          {t("settings.models.noEmbeddingFiles")}
        </p>
      ) : null}

      <div className="flex flex-wrap items-center gap-3">
        <Button
          type="button"
          variant="outline"
          disabled={!canPreview}
          onClick={() => void runPreview()}
        >
          {t("settings.models.changeModel")}
        </Button>
        {busyJobs ? (
          <span className="text-sm text-muted-foreground">
            {t("settings.models.activeJobs")}
          </span>
        ) : null}
      </div>

      {preview && confirming ? (
        <div className="flex flex-col gap-3 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900">
          <p className="font-medium">{t("settings.models.previewTitle")}</p>
          <p>
            {t("settings.models.previewBody", {
              from: preview.from ?? t("settings.models.none"),
              to: preview.to,
              stale: preview.stale,
              reembeddable: preview.reembeddable,
              withoutAudio: preview.withoutAudio,
              activeJobs: preview.activeJobs,
            })}
          </p>
          {preview.withoutAudio > 0 ? (
            <label className="flex items-start gap-2">
              <input
                type="checkbox"
                checked={archiveMissingAudio}
                onChange={(event) =>
                  setArchiveMissingAudio(event.target.checked)
                }
              />
              <span>{t("settings.models.archiveMissingAudio")}</span>
            </label>
          ) : null}
          <div className="flex gap-2">
            <Button
              type="button"
              variant="destructive"
              disabled={busy}
              onClick={() => void confirm()}
            >
              {busy ? t("settings.models.migrating") : t("settings.models.confirm")}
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
      ) : null}

      {report ? (
        <p role="status" className="text-sm text-emerald-700">
          {t("settings.models.report", {
            reembedded: report.reembedded,
            archived: report.archived,
            skipped: report.skipped,
            failed: report.failed,
          })}
        </p>
      ) : null}
    </section>
  );
}
