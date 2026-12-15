import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import type { SettingsView } from "@/features/settings/types";

import { UpdateProgressView } from "./UpdateProgressView";
import { useUpdateStore } from "./useUpdateStore";

interface UpdaterSectionProps {
  settings: SettingsView;
}

export function UpdaterSection({ settings }: UpdaterSectionProps) {
  const { t } = useTranslation();
  const status = useUpdateStore((state) => state.status);
  const info = useUpdateStore((state) => state.info);
  const progress = useUpdateStore((state) => state.progress);
  const error = useUpdateStore((state) => state.error);
  const check = useUpdateStore((state) => state.check);
  const install = useUpdateStore((state) => state.install);
  const restart = useUpdateStore((state) => state.restart);
  const [confirming, setConfirming] = useState(false);

  const processingMeeting = useMeetingsStore((state) =>
    state.meetings.some(
      (meeting) => meeting.status === "processing" || meeting.job?.active,
    ),
  );
  const hasActiveWork = settings.diagnostics.activeJobs > 0 || processingMeeting;
  const busy =
    status === "checking" || status === "downloading" || status === "installing";
  const restartFailed = error === "update_restart_failed";
  const canInstall =
    Boolean(info) &&
    (status === "available" || (status === "error" && !restartFailed));
  const canRestart = status === "restartRequired" || restartFailed;

  const startInstall = () => {
    if (hasActiveWork) {
      setConfirming(true);
      return;
    }
    void install();
  };

  const statusText =
    status === "checking"
      ? t("updates.checking")
      : status === "upToDate"
        ? t("updates.upToDate")
        : status === "available" && info
          ? t("updates.availableVersion", { version: info.version })
          : status === "downloading"
            ? t("updates.downloading")
            : status === "installing"
              ? t("updates.installing")
              : status === "restartRequired"
                ? t("updates.restartRequired")
                : status === "error"
                  ? t("updates.error")
                  : t("updates.notChecked");

  return (
    <section className="flex flex-col gap-4 rounded-xl border p-4">
      <div>
        <h2 className="text-lg font-semibold">{t("updates.title")}</h2>
        <p className="text-sm text-muted-foreground">
          {t("updates.currentVersion")}:{" "}
          <span className="font-mono text-xs">
            {settings.diagnostics.appVersion}
          </span>
        </p>
      </div>

      <p aria-live="polite" className="text-sm">
        {statusText}
      </p>

      {error ? (
        <p role="alert" className="text-sm text-status-danger">
          {t(`errors.${error}`)}
        </p>
      ) : null}

      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          variant="outline"
          disabled={busy}
          onClick={() => void check()}
        >
          {status === "checking"
            ? t("updates.checking")
            : status === "error" && !info
              ? t("updates.retry")
              : t("updates.check")}
        </Button>
        {canInstall ? (
          <Button
            type="button"
            disabled={busy}
            onClick={startInstall}
          >
            {status === "error" ? t("updates.retry") : t("updates.download")}
          </Button>
        ) : null}
        {canRestart ? (
          <Button type="button" onClick={() => void restart()}>
            {t("updates.restartNow")}
          </Button>
        ) : null}
      </div>

      {confirming ? (
        <Modal
          labelledBy="updater-confirm-title"
          busy={busy}
          onClose={() => setConfirming(false)}
        >
          <h2 id="updater-confirm-title" className="text-lg font-semibold">
            {t("updates.title")}
          </h2>
          <p className="text-sm text-muted-foreground">
            {t("updates.activeJobWarning")}
          </p>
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
              onClick={() => {
                setConfirming(false);
                void install();
              }}
            >
              {t("updates.install")}
            </Button>
          </div>
        </Modal>
      ) : null}

      {status === "downloading" || status === "installing" ? (
        <UpdateProgressView progress={progress} />
      ) : null}

      {info?.notes ? (
        <div className="flex flex-col gap-1">
          <h3 className="text-sm font-medium">{t("updates.releaseNotes")}</h3>
          <p className="max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-lg border bg-muted/30 p-3 text-sm">
            {info.notes}
          </p>
        </div>
      ) : null}

      <p className="text-xs text-muted-foreground">
        {t("updates.githubNotice")}
      </p>
    </section>
  );
}
