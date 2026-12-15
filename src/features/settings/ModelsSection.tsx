import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";
import {
  errorCodeFrom,
  type ErrorCode,
} from "@/features/meetings/types";

import { cancelModelDownload, downloadModel } from "./api";
import type { ModelOptionView, SettingsView } from "./types";
import { useSettingsStore } from "./useSettingsStore";

interface ModelsSectionProps {
  settings: SettingsView;
}

type DownloadPhase = "confirm" | "downloading" | "cancelling" | "done" | "error";

interface DownloadState {
  id: string;
  phase: DownloadPhase;
  downloaded: number;
  total: number | null;
  error: ErrorCode | null;
}

function formatBytes(bytes: number): string {
  if (bytes <= 0) {
    return "—";
  }
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
  if (bytes >= 1024) {
    return `${Math.round(bytes / 1024)} KB`;
  }
  return `${bytes} B`;
}

function sizeOf(model: ModelOptionView): number {
  return model.sizeBytes > 0 ? model.sizeBytes : (model.downloadSizeBytes ?? 0);
}

function LicenseLink({
  label,
  url,
}: {
  label: string;
  url: string;
}) {
  const { t } = useTranslation();
  if (!url) {
    return null;
  }
  return (
    <a
      className="underline"
      href={url}
      target="_blank"
      rel="noreferrer"
      onClick={(event) => event.stopPropagation()}
    >
      {label || t("settings.models.licenseLink")}
    </a>
  );
}

export function ModelsSection({ settings }: ModelsSectionProps) {
  const { t } = useTranslation();
  const busy = useSettingsStore((state) => state.busy);
  const preview = useSettingsStore((state) => state.migrationPreview);
  const report = useSettingsStore((state) => state.migrationReport);
  const previewMigration = useSettingsStore((state) => state.previewMigration);
  const migrateModel = useSettingsStore((state) => state.migrateModel);
  const resetMigration = useSettingsStore((state) => state.resetMigration);
  const loadSettings = useSettingsStore((state) => state.loadSettings);

  const activeId = settings.models.active ?? "";
  const [selected, setSelected] = useState(activeId);
  const [archiveMissingAudio, setArchiveMissingAudio] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [download, setDownload] = useState<DownloadState | null>(null);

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

  const startDownload = (id: string) => {
    setDownload({
      id,
      phase: "confirm",
      downloaded: 0,
      total: null,
      error: null,
    });
  };

  const confirmDownload = async (id: string) => {
    setDownload({ id, phase: "downloading", downloaded: 0, total: null, error: null });
    try {
      await downloadModel(id, (event) => {
        if (event.event === "started") {
          setDownload({
            id,
            phase: "downloading",
            downloaded: 0,
            total: event.total,
            error: null,
          });
        } else if (event.event === "progress") {
          setDownload({
            id,
            phase: "downloading",
            downloaded: event.downloaded,
            total: event.total,
            error: null,
          });
        } else {
          setDownload({
            id,
            phase: "done",
            downloaded: event.size,
            total: event.size,
            error: null,
          });
        }
      });
      await loadSettings();
    } catch (error) {
      const code = errorCodeFrom(error);
      setDownload({
        id,
        phase: "error",
        downloaded: 0,
        total: null,
        error: code,
      });
    }
  };

  const cancelDownload = async (id: string) => {
    setDownload({ id, phase: "cancelling", downloaded: 0, total: null, error: null });
    try {
      await cancelModelDownload(id);
    } catch {
      // Cancellation is best effort; the download command reports the result.
    }
  };

  const commonDetails = (model: ModelOptionView) =>
    t("settings.models.optionDetails", {
      version: model.version,
      license: model.license,
      size: formatBytes(sizeOf(model)),
    });

  const status = (model: ModelOptionView) => {
    if (model.bundled) {
      return { label: t("settings.models.bundled"), className: "text-status-info" };
    }
    if (model.installed && model.compatible) {
      return {
        label: t("settings.models.installed"),
        className: "text-status-success",
      };
    }
    return {
      label: t("settings.models.notInstalled"),
      className: "text-status-danger",
    };
  };

  const downloadPanel = (model: ModelOptionView) => {
    if (!download || download.id !== model.id) {
      return null;
    }
    if (download.phase === "confirm") {
      return null;
    }
    if (download.phase === "downloading" || download.phase === "cancelling") {
      const total = download.total ?? model.downloadSizeBytes ?? 0;
      const percent =
        total > 0
          ? Math.min(100, Math.floor((download.downloaded / total) * 100))
          : null;
      return (
        <div className="mt-2 flex flex-col gap-2 rounded-lg border bg-muted/30 p-3 text-xs">
          <p>{t("settings.models.downloading", { model: model.label })}</p>
          <progress
            role="progressbar"
            aria-label={t("settings.models.downloadProgress", {
              model: model.label,
            })}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={percent ?? undefined}
            value={percent ?? undefined}
            max={100}
            className="h-2 w-full"
          />
          <p className="text-muted-foreground">
            {percent === null
              ? t("settings.models.downloadUnknown")
              : t("settings.models.downloadPercent", { percent })}
          </p>
          <div>
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={download.phase === "cancelling"}
              onClick={() => void cancelDownload(model.id)}
            >
              {download.phase === "cancelling"
                ? t("settings.models.cancelling")
                : t("settings.models.cancelDownload")}
            </Button>
          </div>
        </div>
      );
    }
    if (download.phase === "done") {
      return (
        <p role="status" className="mt-2 text-xs text-status-success">
          {t("settings.models.downloadDone", { model: model.label })}
        </p>
      );
    }
    if (download.phase === "error" && download.error) {
      const cancelled = download.error === "model_download_cancelled";
      return (
        <div className="mt-2 flex flex-col gap-2 rounded-lg border border-status-danger-border bg-status-danger-soft p-3 text-xs text-status-danger">
          <p role="alert">
            {cancelled
              ? t("settings.models.downloadCancelled")
              : t(`errors.${download.error}`, {
                  defaultValue: t("errors.model_download_failed"),
                })}
          </p>
          <div className="flex gap-2">
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() => startDownload(model.id)}
            >
              {t("settings.models.retry")}
            </Button>
            <Button
              type="button"
              size="sm"
              variant="ghost"
              onClick={() => setDownload(null)}
            >
              {t("actions.dismiss")}
            </Button>
          </div>
        </div>
      );
    }
    return null;
  };

  const downloadConfirmModel =
    download?.phase === "confirm"
      ? settings.models.embedding.find((model) => model.id === download.id) ??
        null
      : null;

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
          {commonDetails(settings.models.segmentation)} ·{" "}
          <LicenseLink
            label={settings.models.segmentation.license}
            url={settings.models.segmentation.licenseUrl}
          />
        </p>
        <p
          className={
            settings.models.segmentation.installed ||
            settings.models.segmentation.bundled
              ? "text-xs text-status-success"
              : "text-xs text-status-danger"
          }
        >
          {status(settings.models.segmentation).label}
        </p>
      </div>

      <div className="flex flex-col gap-2">
        <p className="text-sm font-medium">
          {t("settings.models.embedding")}
        </p>
        <ul className="flex flex-col gap-2">
          {settings.models.embedding.map((model) => {
            const modelStatus = status(model);
            const showDownload =
              model.downloadable && !model.installed && !model.bundled;
            return (
              <li
                key={model.id}
                className="flex flex-col gap-1 rounded-lg border p-3 text-sm"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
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
                        {commonDetails(model)} ·{" "}
                        <LicenseLink
                          label={model.license}
                          url={model.licenseUrl}
                        />
                        {` · ${t("settings.models.dim", { dim: model.dim })}`}
                      </span>
                    </span>
                  </label>
                  <span className="flex items-center gap-2 text-xs">
                    {model.active ? (
                      <span className="rounded bg-status-success-soft px-2 py-0.5 text-status-success">
                        {t("settings.models.active")}
                      </span>
                    ) : null}
                    <span className={modelStatus.className}>
                      {modelStatus.label}
                    </span>
                    {showDownload ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        onClick={() => startDownload(model.id)}
                      >
                        {t("settings.models.download")}
                      </Button>
                    ) : null}
                  </span>
                </div>
                {downloadPanel(model)}
              </li>
            );
          })}
        </ul>
      </div>

      {settings.models.diarizerError ? (
        <p role="alert" className="text-sm text-status-danger">
          {t(`errors.${settings.models.diarizerError}`, {
            defaultValue: t("errors.model_unavailable"),
          })}
        </p>
      ) : null}

      {installed.length === 0 ? (
        <p className="rounded-lg border border-status-warning-border bg-status-warning-soft p-3 text-sm text-status-warning">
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
        <Modal
          labelledBy="models-migration-confirm-title"
          busy={busy}
          onClose={() => setConfirming(false)}
        >
          <h2
            id="models-migration-confirm-title"
            className="text-lg font-semibold"
          >
            {t("settings.models.previewTitle")}
          </h2>
          <p className="text-sm text-muted-foreground">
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
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={() => setConfirming(false)}
            >
              {t("actions.cancel")}
            </Button>
            <Button
              type="button"
              variant="destructive"
              disabled={busy}
              onClick={() => void confirm()}
            >
              {busy ? t("settings.models.migrating") : t("settings.models.confirm")}
            </Button>
          </div>
        </Modal>
      ) : null}

      {report ? (
        <p role="status" className="text-sm text-status-success">
          {t("settings.models.report", {
            reembedded: report.reembedded,
            archived: report.archived,
            skipped: report.skipped,
            failed: report.failed,
          })}
        </p>
      ) : null}

      {downloadConfirmModel ? (
        <Modal
          labelledBy="models-download-confirm-title"
          busy={busy}
          onClose={() => setDownload(null)}
        >
          <h2
            id="models-download-confirm-title"
            className="text-lg font-semibold"
          >
            {t("settings.models.downloadTitle", {
              model: downloadConfirmModel.label,
            })}
          </h2>
          <p className="text-sm text-muted-foreground">
            {t("settings.models.downloadLicense", {
              license: downloadConfirmModel.license,
            })}{" "}
            <LicenseLink
              label={t("settings.models.licenseLink")}
              url={downloadConfirmModel.licenseUrl}
            />
          </p>
          <p className="text-sm text-muted-foreground">
            {t("settings.models.downloadBody")}
          </p>
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={() => setDownload(null)}
            >
              {t("actions.cancel")}
            </Button>
            <Button
              type="button"
              disabled={busy}
              onClick={() => void confirmDownload(downloadConfirmModel.id)}
            >
              {t("settings.models.confirmDownload")}
            </Button>
          </div>
        </Modal>
      ) : null}
    </section>
  );
}
