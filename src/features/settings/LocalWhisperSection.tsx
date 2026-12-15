import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import { errorCodeFrom, type ErrorCode } from "@/features/meetings/types";

import {
  cancelAsrModelDownload,
  deleteAsrModel,
  downloadAsrModel,
  type ModelDownloadEvent,
} from "./api";
import type {
  AsrModelOptionView,
  AsrSettingsInput,
  SettingsView,
} from "./types";
import { useSettingsStore } from "./useSettingsStore";

interface LocalWhisperSectionProps {
  settings: SettingsView;
  activateLocal?: boolean;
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

function localInput(
  settings: SettingsView,
  model: string | null,
): AsrSettingsInput {
  return {
    provider: "local-whisper",
    baseUrl: null,
    model,
    language: settings.asr.language,
    apiKey: null,
    clearApiKey: false,
    consent: false,
  };
}

export function LocalWhisperSection({
  settings,
  activateLocal = false,
}: LocalWhisperSectionProps) {
  const { t } = useTranslation();
  const busy = useSettingsStore((state) => state.busy);
  const saveAsr = useSettingsStore((state) => state.saveAsr);
  const loadSettings = useSettingsStore((state) => state.loadSettings);
  const active = settings.asrModels.active;
  const localActive =
    settings.asr.provider === "local-whisper" ? active : null;
  const [download, setDownload] = useState<DownloadState | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [deleteError, setDeleteError] = useState<ErrorCode | null>(null);

  const select = async (model: AsrModelOptionView) => {
    if (!model.installed || model.active) {
      return;
    }
    await saveAsr(localInput(settings, model.id));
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

  const confirmDownload = async (model: AsrModelOptionView) => {
    setDownload({
      id: model.id,
      phase: "downloading",
      downloaded: 0,
      total: null,
      error: null,
    });
    const onEvent = (event: ModelDownloadEvent) => {
      if (event.event === "started") {
        setDownload({
          id: model.id,
          phase: "downloading",
          downloaded: 0,
          total: event.total,
          error: null,
        });
      } else if (event.event === "progress") {
        setDownload({
          id: model.id,
          phase: "downloading",
          downloaded: event.downloaded,
          total: event.total,
          error: null,
        });
      } else {
        setDownload({
          id: model.id,
          phase: "done",
          downloaded: event.size,
          total: event.size,
          error: null,
        });
      }
    };
    try {
      await downloadAsrModel(model.id, onEvent);
      const apiConfigured =
        settings.asr.provider !== "local-whisper" &&
        Boolean(settings.asr.baseUrl?.trim());
      const shouldActivate =
        (settings.asr.provider === "local-whisper" &&
          (settings.asrModels.active === null ||
            settings.asrModels.active === model.id)) ||
        (activateLocal && !apiConfigured);
      if (shouldActivate) {
        const saved = await saveAsr(localInput(settings, model.id));
        if (!saved) {
          const code =
            useSettingsStore.getState().error ?? "asr_model_download_failed";
          setDownload({
            id: model.id,
            phase: "error",
            downloaded: 0,
            total: null,
            error: code,
          });
          await loadSettings();
          await useMeetingsStore.getState().loadRuntime();
          return;
        }
      }
      await loadSettings();
      await useMeetingsStore.getState().loadRuntime();
    } catch (error) {
      setDownload({
        id: model.id,
        phase: "error",
        downloaded: 0,
        total: null,
        error: errorCodeFrom(error),
      });
    }
  };

  const cancelDownload = async (id: string) => {
    setDownload({
      id,
      phase: "cancelling",
      downloaded: 0,
      total: null,
      error: null,
    });
    try {
      await cancelAsrModelDownload(id);
    } catch {
      // The download command reports the final state.
    }
  };

  const confirmDelete = async (model: AsrModelOptionView) => {
    setDeleteError(null);
    try {
      await deleteAsrModel(model.id);
      setDeleting(null);
      await loadSettings();
      await useMeetingsStore.getState().loadRuntime();
    } catch (error) {
      setDeleteError(errorCodeFrom(error));
    }
  };

  const status = (model: AsrModelOptionView) => {
    if (model.corrupt) {
      return { label: t("settings.localAsr.corrupt"), tone: "text-status-danger" };
    }
    if (!model.installed) {
      return { label: t("settings.localAsr.notInstalled"), tone: "text-muted-foreground" };
    }
    if (model.active) {
      return { label: t("settings.localAsr.active"), tone: "text-status-success" };
    }
    return { label: t("settings.localAsr.installed"), tone: "text-status-success" };
  };

  const downloadPanel = (model: AsrModelOptionView) => {
    if (!download || download.id !== model.id) {
      return null;
    }
    if (download.phase === "confirm") {
      return null;
    }
    if (download.phase === "downloading" || download.phase === "cancelling") {
      const total = download.total ?? model.sizeBytes;
      const percent =
        total > 0
          ? Math.min(100, Math.floor((download.downloaded / total) * 100))
          : null;
      return (
        <div className="mt-2 flex flex-col gap-2 rounded-lg border bg-muted/30 p-3 text-xs">
          <p>{t("settings.localAsr.downloading", { model: model.label })}</p>
          <progress
            role="progressbar"
            aria-label={t("settings.localAsr.downloadProgress", {
              model: model.label,
            })}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={percent ?? undefined}
            value={percent ?? undefined}
            max={100}
            className="h-2 w-full"
          />
          <div>
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={download.phase === "cancelling"}
              onClick={() => void cancelDownload(model.id)}
            >
              {download.phase === "cancelling"
                ? t("settings.localAsr.cancelling")
                : t("settings.localAsr.cancelDownload")}
            </Button>
          </div>
        </div>
      );
    }
    if (download.phase === "done") {
      return (
        <p role="status" className="mt-2 text-xs text-status-success">
          {t("settings.localAsr.downloadDone", { model: model.label })}
        </p>
      );
    }
    if (download.phase === "error" && download.error) {
      return (
        <div className="mt-2 flex flex-col gap-2 rounded-lg border border-status-danger-border bg-status-danger-soft p-3 text-xs text-status-danger">
          <p role="alert">{t(`errors.${download.error}`)}</p>
          <div className="flex gap-2">
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() => startDownload(model.id)}
            >
              {t("settings.localAsr.retry")}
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
      ? settings.asrModels.models.find((model) => model.id === download.id) ??
        null
      : null;
  const deleteConfirmModel = deleting
    ? settings.asrModels.models.find((model) => model.id === deleting) ?? null
    : null;

  return (
    <div className="flex flex-col gap-3">
      <div className="rounded-lg border bg-muted/30 p-3 text-xs text-muted-foreground">
        <p>
          {t("settings.localAsr.engine", {
            version: settings.asrModels.engineVersion,
          })}
        </p>
        {!settings.asrModels.engineAvailable ? (
          <p role="alert" className="text-status-danger">
            {t("errors.asr_engine_missing")}
          </p>
        ) : null}
        {localActive && !settings.asrModels.models.some(
          (model) => model.id === localActive && model.installed,
        ) ? (
          <p role="alert" className="text-status-warning">
            {t("errors.asr_model_missing")}
          </p>
        ) : null}
      </div>

      {deleteError ? (
        <p role="alert" className="text-sm text-status-danger">
          {t(`errors.${deleteError}`)}
        </p>
      ) : null}

      <ul className="flex flex-col gap-2">
        {settings.asrModels.models.map((model) => {
          const modelStatus = status(model);
          const showDownload = model.downloadable && !model.installed;
          return (
            <li
              key={model.id}
              className="flex flex-col gap-1 rounded-lg border p-3 text-sm"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <label className="flex items-center gap-2">
                  <input
                    type="radio"
                    name="local-asr-model"
                    value={model.id}
                    checked={model.active}
                    disabled={!model.installed || busy}
                    onChange={() => void select(model)}
                  />
                  <span>
                    <span className="font-medium">
                      {t(`settings.localAsr.modelNames.${model.id}`, {
                        defaultValue: model.label,
                      })}
                    </span>
                    <span className="block text-xs text-muted-foreground">
                      {t("settings.localAsr.optionDetails", {
                        size: formatBytes(model.sizeBytes),
                        ram: model.ramMb,
                        speed: model.speedRtf.toFixed(2),
                      })}
                    </span>
                  </span>
                </label>
                <span className={`text-xs ${modelStatus.tone}`}>
                  {modelStatus.label}
                </span>
              </div>

              <div className="flex flex-wrap items-center gap-2 text-xs">
                <span>{model.license}</span>
                {showDownload ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() => startDownload(model.id)}
                  >
                    {t("settings.localAsr.download")}
                  </Button>
                ) : null}
                {model.installed || model.corrupt ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    disabled={busy}
                    onClick={() => setDeleting(model.id)}
                  >
                    {t("settings.localAsr.delete")}
                  </Button>
                ) : null}
              </div>
              {downloadPanel(model)}
            </li>
          );
        })}
      </ul>

      {downloadConfirmModel ? (
        <Modal
          labelledBy="local-asr-download-confirm-title"
          busy={busy}
          onClose={() => setDownload(null)}
        >
          <h2
            id="local-asr-download-confirm-title"
            className="text-lg font-semibold"
          >
            {t("settings.localAsr.downloadTitle", {
              model: downloadConfirmModel.label,
            })}
          </h2>
          <p className="text-sm text-muted-foreground">
            {t("settings.localAsr.downloadBody", {
              size: formatBytes(downloadConfirmModel.sizeBytes),
              license: downloadConfirmModel.license,
            })}
          </p>
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={() => setDownload(null)}
            >
              {t("settings.localAsr.cancelDownloadConfirm")}
            </Button>
            <Button
              type="button"
              disabled={busy}
              onClick={() => void confirmDownload(downloadConfirmModel)}
            >
              {t("settings.localAsr.confirmDownload")}
            </Button>
          </div>
        </Modal>
      ) : null}

      {deleteConfirmModel ? (
        <Modal
          labelledBy="delete-asr-model-title"
          busy={busy}
          onClose={() => setDeleting(null)}
        >
          <h2 id="delete-asr-model-title" className="text-lg font-semibold">
            {t("settings.localAsr.delete")}
          </h2>
          <p className="text-sm text-muted-foreground">
            {t(`settings.localAsr.modelNames.${deleteConfirmModel.id}`, {
              defaultValue: deleteConfirmModel.label,
            })}
          </p>
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={() => setDeleting(null)}
            >
              {t("settings.localAsr.cancelDelete")}
            </Button>
            <Button
              type="button"
              variant="destructive"
              disabled={busy}
              onClick={() => void confirmDelete(deleteConfirmModel)}
            >
              {t("settings.localAsr.confirmDelete")}
            </Button>
          </div>
        </Modal>
      ) : null}
    </div>
  );
}
