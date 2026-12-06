import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { useAppStore } from "@/stores/useAppStore";

import { MeetingDetail } from "./MeetingDetail";
import { MeetingList } from "./MeetingList";
import { chooseAudioFile, onFileDrop } from "./api";
import { errorCodeFrom } from "./types";
import { useMeetingsStore } from "./useMeetingsStore";

export function MeetingsScreen() {
  const { t } = useTranslation();
  const meetings = useMeetingsStore((state) => state.meetings);
  const selectedId = useMeetingsStore((state) => state.selectedId);
  const runtime = useMeetingsStore((state) => state.runtime);
  const importing = useMeetingsStore((state) => state.importing);
  const error = useMeetingsStore((state) => state.error);
  const loadRuntime = useMeetingsStore((state) => state.loadRuntime);
  const loadMeetings = useMeetingsStore((state) => state.loadMeetings);
  const selectMeeting = useMeetingsStore((state) => state.selectMeeting);
  const refresh = useMeetingsStore((state) => state.refresh);
  const importFromPath = useMeetingsStore((state) => state.importFromPath);
  const setError = useMeetingsStore((state) => state.setError);
  const clearError = useMeetingsStore((state) => state.clearError);
  const setView = useAppStore((state) => state.setView);
  const inFlight = useRef(false);

  useEffect(() => {
    void loadRuntime();
    void loadMeetings();
  }, [loadRuntime, loadMeetings]);

  useEffect(() => {
    if (selectedId) {
      return;
    }
    const first = meetings[0];
    if (first) {
      void selectMeeting(first.id);
    }
  }, [meetings, selectedId, selectMeeting]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;

    void onFileDrop((paths) => {
      if (paths.length !== 1) {
        setError("multiple_files");
        return;
      }
      const path = paths[0];
      if (path) {
        void importFromPath(path);
      }
    })
      .then((stop) => {
        if (disposed) {
          stop();
        } else {
          unlisten = stop;
        }
      })
      .catch(() => undefined);

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [importFromPath, setError]);

  const hasActive = meetings.some(
    (meeting) => meeting.job?.active || meeting.status === "processing",
  );

  useEffect(() => {
    if (!hasActive) {
      return;
    }
    const tick = () => {
      if (inFlight.current) {
        return;
      }
      inFlight.current = true;
      void refresh().finally(() => {
        inFlight.current = false;
      });
    };
    const timer = window.setInterval(tick, 1000);
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") {
        tick();
      }
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [hasActive, refresh]);

  const chooseFile = async () => {
    try {
      const path = await chooseAudioFile();
      if (path) {
        await importFromPath(path);
      }
    } catch (chooseError) {
      setError(errorCodeFrom(chooseError));
    }
  };

  return (
    <section className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h1 className="text-3xl font-semibold tracking-tight">
            {t("meetings.listTitle")}
          </h1>
          <p className="text-sm text-muted-foreground">
            {t("meetings.importHint")}
          </p>
        </div>
        <Button
          type="button"
          onClick={() => void chooseFile()}
          disabled={importing}
        >
          {importing ? t("meetings.importing") : t("actions.import")}
        </Button>
      </div>

      {runtime &&
      (!runtime.asrConfigured ||
        !runtime.diarizerConfigured ||
        runtime.asrConsentRequired ||
        runtime.migrating) ? (
        <div
          role="status"
          className="flex flex-col gap-2 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900"
        >
          {!runtime.asrConfigured ? (
            <p>
              {runtime.asrError
                ? t(`errors.${runtime.asrError}`, {
                    defaultValue: t("runtime.asrNotConfigured"),
                  })
                : t("runtime.asrNotConfigured")}
            </p>
          ) : null}
          {runtime.asrConsentRequired ? (
            <p>{t("runtime.consentRequired")}</p>
          ) : null}
          {!runtime.diarizerConfigured ? (
            <p>{t("runtime.diarizerNotConfigured")}</p>
          ) : null}
          {runtime.migrating ? <p>{t("runtime.migrating")}</p> : null}
          <div>
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() => setView("settings")}
            >
              {t("runtime.openSettings")}
            </Button>
          </div>
        </div>
      ) : null}

      {error ? (
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-rose-300 bg-rose-50 p-3 text-sm text-rose-900"
        >
          <p>{t(`errors.${error}`)}</p>
          <Button type="button" size="sm" variant="ghost" onClick={clearError}>
            {t("actions.dismiss")}
          </Button>
        </div>
      ) : null}

      <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,340px)_minmax(0,1fr)]">
        <div className="flex flex-col gap-3">
          <MeetingList />
          {meetings.length === 0 && !importing ? (
            <Button
              type="button"
              variant="outline"
              onClick={() => void chooseFile()}
            >
              {t("actions.importFirst")}
            </Button>
          ) : null}
        </div>
        <div className="min-w-0">
          <MeetingDetail />
        </div>
      </div>
    </section>
  );
}
