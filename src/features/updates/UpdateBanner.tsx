import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import { useSettingsStore } from "@/features/settings/useSettingsStore";
import { useAppStore } from "@/stores/useAppStore";

import { UpdateProgressView } from "./UpdateProgressView";
import { useUpdateStore } from "./useUpdateStore";

export function UpdateBanner() {
  const { t } = useTranslation();
  const status = useUpdateStore((state) => state.status);
  const info = useUpdateStore((state) => state.info);
  const progress = useUpdateStore((state) => state.progress);
  const error = useUpdateStore((state) => state.error);
  const dismissedVersion = useUpdateStore((state) => state.dismissedVersion);
  const install = useUpdateStore((state) => state.install);
  const restart = useUpdateStore((state) => state.restart);
  const dismiss = useUpdateStore((state) => state.dismiss);
  const setView = useAppStore((state) => state.setView);
  const activeJobs = useSettingsStore(
    (state) => state.settings?.diagnostics.activeJobs ?? 0,
  );
  const processingMeeting = useMeetingsStore((state) =>
    state.meetings.some(
      (meeting) => meeting.status === "processing" || meeting.job?.active,
    ),
  );
  const hasActiveWork = activeJobs > 0 || processingMeeting;
  const [confirming, setConfirming] = useState(false);

  if (!info || info.version === dismissedVersion) {
    return null;
  }

  if (
    status === "idle" ||
    status === "checking" ||
    status === "upToDate"
  ) {
    return null;
  }

  const restartFailed = error === "update_restart_failed";
  const canInstall =
    status === "available" || (status === "error" && !restartFailed);
  const canRestart = status === "restartRequired" || restartFailed;
  const busy = status === "downloading" || status === "installing";

  const startInstall = () => {
    if (hasActiveWork) {
      setConfirming(true);
      return;
    }
    void install();
  };

  const statusText =
    status === "available"
      ? t("updates.availableVersion", { version: info.version })
      : status === "downloading"
        ? t("updates.downloading")
        : status === "installing"
          ? t("updates.installing")
          : status === "restartRequired"
            ? t("updates.restartRequired")
            : status === "error"
              ? t("updates.error")
              : t("updates.availableVersion", { version: info.version });

  return (
    <section
      role="status"
      aria-label={t("updates.title")}
      className="flex flex-col gap-3 rounded-xl border border-status-info-border bg-status-info-soft p-4 text-sm text-status-info"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <p className="font-medium">{statusText}</p>
          {status === "error" ? (
            <p role="alert" className="text-status-danger">
              {error ? t(`errors.${error}`) : null}
            </p>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => setView("settings")}
          >
            {t("updates.details")}
          </Button>
          {canInstall ? (
            <Button type="button" size="sm" onClick={startInstall}>
              {status === "error" ? t("updates.retry") : t("updates.install")}
            </Button>
          ) : null}
          {canRestart ? (
            <Button type="button" size="sm" onClick={() => void restart()}>
              {t("updates.restartNow")}
            </Button>
          ) : null}
          {status === "available" ? (
            <Button
              type="button"
              size="sm"
              variant="ghost"
              onClick={() => dismiss(info.version)}
            >
              {t("updates.later")}
            </Button>
          ) : null}
        </div>
      </div>

      {status === "downloading" || status === "installing" ? (
        <UpdateProgressView progress={progress} />
      ) : null}

      {confirming ? (
        <Modal
          labelledBy="update-banner-confirm-title"
          busy={busy}
          onClose={() => setConfirming(false)}
        >
          <h2 id="update-banner-confirm-title" className="text-lg font-semibold">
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
    </section>
  );
}
