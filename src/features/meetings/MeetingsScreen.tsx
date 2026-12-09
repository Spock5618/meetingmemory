import { useEffect, useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { useAppStore } from "@/stores/useAppStore";

import { MeetingDetail } from "./MeetingDetail";
import { MeetingList } from "./MeetingList";
import { chooseAudioFile, onFileDrop } from "./api";
import { errorCodeFrom } from "./types";
import { useMeetingsStore } from "./useMeetingsStore";

/** Small visual gap between the recording card and the growing detail card. */
const DETAIL_START_GAP = 8;

export function MeetingsScreen() {
  const { t } = useTranslation();
  const meetings = useMeetingsStore((state) => state.meetings);
  const selectedId = useMeetingsStore((state) => state.selectedId);
  const detailCollapsed = useMeetingsStore((state) => state.detailCollapsed);
  const runtime = useMeetingsStore((state) => state.runtime);
  const importing = useMeetingsStore((state) => state.importing);
  const error = useMeetingsStore((state) => state.error);
  const deleteNotice = useMeetingsStore((state) => state.deleteNotice);
  const clearDeleteNotice = useMeetingsStore((state) => state.clearDeleteNotice);
  const loadRuntime = useMeetingsStore((state) => state.loadRuntime);
  const loadMeetings = useMeetingsStore((state) => state.loadMeetings);
  const selectMeeting = useMeetingsStore((state) => state.selectMeeting);
  const refresh = useMeetingsStore((state) => state.refresh);
  const importFromPath = useMeetingsStore((state) => state.importFromPath);
  const setError = useMeetingsStore((state) => state.setError);
  const clearError = useMeetingsStore((state) => state.clearError);
  const setView = useAppStore((state) => state.setView);
  const setDetailCollapsed = useMeetingsStore(
    (state) => state.setDetailCollapsed,
  );
  const inFlight = useRef(false);
  const detailPanelRef = useRef<HTMLDivElement>(null);
  const animationRef = useRef<Animation | null>(null);
  const pendingExpandRef = useRef<string | null>(null);
  const collapsingRef = useRef(false);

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
    stopPanelAnimations(detailPanelRef.current);
    animationRef.current = null;
    pendingExpandRef.current = null;
    collapsingRef.current = false;
  }, [selectedId]);

  useLayoutEffect(() => {
    const meetingId = pendingExpandRef.current;
    if (!meetingId || detailCollapsed) {
      return;
    }
    pendingExpandRef.current = null;
    const panel = detailPanelRef.current;
    if (!panel) {
      return;
    }
    const card = meetingCardRect(meetingId);
    if (
      !card ||
      typeof panel.animate !== "function" ||
      reducedMotion()
    ) {
      panel.style.opacity = "";
      return;
    }
    const target = panel.getBoundingClientRect();
    if (target.width === 0 || target.height === 0) {
      panel.style.opacity = "";
      return;
    }
    // Start to the right of the selected recording, not on top of it.
    const dx = card.right + DETAIL_START_GAP - target.left;
    const dy = card.top - target.top;
    const scaleX = card.width / target.width;
    const scaleY = card.height / target.height;
    animationRef.current?.cancel();
    // The section is inserted at full size before its height is measured.
    // Keep it transparent for the first 12% and fade in quickly so the
    // first-frame layout is not visible.
    const animation = panel.animate(
      [
        {
          offset: 0,
          transformOrigin: "top left",
          transform: `translate(${dx}px, ${dy}px) scale(${scaleX}, ${scaleY})`,
          opacity: 0,
        },
        { offset: 0.12, opacity: 0 },
        { offset: 0.3, opacity: 1 },
        {
          offset: 1,
          transformOrigin: "top left",
          transform: "translate(0px, 0px) scale(1, 1)",
          opacity: 1,
        },
      ],
      {
        duration: 420,
        easing: "cubic-bezier(0.22, 1, 0.36, 1)",
        fill: "both",
      },
    );
    animationRef.current = animation;
    animation.onfinish = () => {
      if (animationRef.current === animation) {
        animationRef.current = null;
        panel.style.opacity = "";
        animation.cancel();
      }
    };
  }, [detailCollapsed]);

  const expandDetail = (meetingId: string) => {
    const panel = detailPanelRef.current;
    stopPanelAnimations(panel);
    animationRef.current = null;
    collapsingRef.current = false;
    if (reducedMotion() || typeof panel?.animate !== "function") {
      if (panel) {
        panel.style.opacity = "";
      }
      setDetailCollapsed(false);
      return;
    }
    // Hide the full-size section until the FLIP animation starts.
    if (panel) {
      panel.style.opacity = "0";
    }
    pendingExpandRef.current = meetingId;
    setDetailCollapsed(false);
  };

  const collapseDetail = (meetingId: string) => {
    const panel = detailPanelRef.current;
    const card = meetingCardRect(meetingId);
    if (
      !panel ||
      !card ||
      typeof panel.animate !== "function" ||
      reducedMotion()
    ) {
      collapsingRef.current = false;
      setDetailCollapsed(true);
      return;
    }
    // Cancel a running expand before measuring, so the reverse animation
    // starts from the panel's untransformed rectangle.
    stopPanelAnimations(panel);
    const start = panel.getBoundingClientRect();
    if (start.width === 0 || start.height === 0) {
      collapsingRef.current = false;
      setDetailCollapsed(true);
      return;
    }
    // Collapse to the right edge of the selected recording, not over it.
    const dx = card.right + DETAIL_START_GAP - start.left;
    const dy = card.top - start.top;
    const scaleX = card.width / start.width;
    const scaleY = card.height / start.height;
    const animation = panel.animate(
      [
        {
          offset: 0,
          transformOrigin: "top left",
          transform: "translate(0px, 0px) scale(1, 1)",
          opacity: 1,
        },
        { offset: 0.7, opacity: 1 },
        {
          offset: 1,
          transformOrigin: "top left",
          transform: `translate(${dx}px, ${dy}px) scale(${scaleX}, ${scaleY})`,
          opacity: 0,
        },
      ],
      {
        duration: 380,
        easing: "cubic-bezier(0.4, 0, 0.2, 1)",
        fill: "forwards",
      },
    );
    animationRef.current = animation;
    animation.onfinish = () => {
      if (animationRef.current !== animation) {
        return;
      }
      animationRef.current = null;
      collapsingRef.current = false;
      if (useMeetingsStore.getState().selectedId === meetingId) {
        setDetailCollapsed(true);
      }
      // Keep `fill: forwards` until the panel is hidden: canceling here would
      // flash the full-size section for a frame before React commits.
    };
  };

  const toggleSelected = (meetingId: string) => {
    if (collapsingRef.current) {
      return;
    }
    if (detailCollapsed) {
      expandDetail(meetingId);
    } else {
      collapsingRef.current = true;
      collapseDetail(meetingId);
    }
  };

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
          className="flex flex-col gap-2 rounded-lg border border-status-warning-border bg-status-warning-soft p-3 text-sm text-status-warning"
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
          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-status-danger-border bg-status-danger-soft p-3 text-sm text-status-danger"
        >
          <p>{t(`errors.${error}`)}</p>
          <Button type="button" size="sm" variant="ghost" onClick={clearError}>
            {t("actions.dismiss")}
          </Button>
        </div>
      ) : null}

      {deleteNotice ? (
        <div
          role="status"
          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-status-success-border bg-status-success-soft p-3 text-sm text-status-success"
        >
          <p>
            {t("meetings.deleteSuccess", {
              title: deleteNotice.title ?? t("format.untitled"),
              people: deleteNotice.result.peopleDeleted,
              profiles: deleteNotice.result.profilesDeleted,
              keptShared: deleteNotice.result.profilesKeptShared,
              keptByChoice: deleteNotice.result.profilesKeptByChoice,
            })}
          </p>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            onClick={clearDeleteNotice}
          >
            {t("actions.dismiss")}
          </Button>
        </div>
      ) : null}

      <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,340px)_minmax(0,1fr)]">
        <div className="flex flex-col gap-3">
          <MeetingList onToggleSelected={toggleSelected} />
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
        <div className="relative min-w-0">
          <div
            ref={detailPanelRef}
            className={detailCollapsed ? "hidden" : undefined}
            aria-hidden={detailCollapsed}
            inert={detailCollapsed ? true : undefined}
          >
            <MeetingDetail />
          </div>
          {detailCollapsed ? (
            <div className="flex min-h-48 items-center justify-center rounded-lg border border-dashed p-6 text-center text-sm text-muted-foreground">
              {t("meetings.collapsedHint")}
            </div>
          ) : null}
        </div>
      </div>
    </section>
  );
}

function meetingCardRect(meetingId: string): DOMRect | null {
  const card = document.querySelector<HTMLElement>(
    `[data-meeting-card="${meetingId}"]`,
  );
  return card ? card.getBoundingClientRect() : null;
}

function stopPanelAnimations(panel: HTMLElement | null) {
  if (!panel) {
    return;
  }
  if (typeof panel.getAnimations === "function") {
    for (const animation of panel.getAnimations()) {
      animation.cancel();
    }
  }
  panel.style.opacity = "";
}

function reducedMotion(): boolean {
  return (
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}
