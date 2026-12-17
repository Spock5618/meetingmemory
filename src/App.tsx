import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";

import { Button } from "@/components/ui/button";
import { Toaster } from "@/components/ui/toast";
import { MeetingsScreen } from "@/features/meetings/MeetingsScreen";
import { retryAutoExport } from "@/features/meetings/api";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import {
  errorCodeFrom,
  isUiErrorCode,
  type AutoExportFailure,
  type MeetingListItem,
} from "@/features/meetings/types";
import { PeopleScreen } from "@/features/people/PeopleScreen";
import { Onboarding } from "@/features/settings/Onboarding";
import { SettingsScreen } from "@/features/settings/SettingsScreen";
import { useSettingsStore } from "@/features/settings/useSettingsStore";
import { UpdateBanner } from "@/features/updates/UpdateBanner";
import { useUpdateStore } from "@/features/updates/useUpdateStore";
import { supportedLanguages, type Language } from "@/i18n";
import {
  applyTheme,
  prefersDarkScheme,
  resolveTheme,
  subscribeToPreferredTheme,
} from "@/lib/theme";
import { useAppStore, type AppView } from "@/stores/useAppStore";
import { useToastStore } from "@/stores/useToastStore";

const languageLabelKeys: Record<Language, string> = {
  ru: "language.ru",
  en: "language.en",
};

const viewLabelKeys: Record<AppView, string> = {
  meetings: "nav.meetings",
  people: "nav.people",
  settings: "nav.settings",
};

interface ProcessingSnapshot {
  active: boolean;
  status: MeetingListItem["status"];
  title: string | null;
  error: string | null;
}

function isMeetingActive(meeting: MeetingListItem): boolean {
  return Boolean(
    meeting.job?.active ||
      meeting.status === "processing" ||
      meeting.job?.nextRetryAt,
  );
}

function App() {
  const { t } = useTranslation();
  const language = useAppStore((state) => state.language);
  const setLanguage = useAppStore((state) => state.setLanguage);
  const view = useAppStore((state) => state.view);
  const setView = useAppStore((state) => state.setView);
  const theme = useAppStore((state) => state.theme);
  const runtime = useMeetingsStore((state) => state.runtime);
  const loadRuntime = useMeetingsStore((state) => state.loadRuntime);
  const meetings = useMeetingsStore((state) => state.meetings);
  const loadMeetings = useMeetingsStore((state) => state.loadMeetings);
  const refresh = useMeetingsStore((state) => state.refresh);
  const settings = useSettingsStore((state) => state.settings);
  const loadSettings = useSettingsStore((state) => state.loadSettings);
  const checkForUpdates = useUpdateStore((state) => state.check);
  const autoCheckStarted = useRef(false);
  const pollInFlight = useRef(false);
  const processingSnapshots = useRef<Map<string, ProcessingSnapshot>>(new Map());
  const settingsReady = settings !== null;
  const hasActiveMeetings = meetings.some(isMeetingActive);

  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

  useEffect(() => {
    const apply = (prefersDark: boolean) => {
      applyTheme(resolveTheme(theme, prefersDark));
    };
    apply(prefersDarkScheme());
    if (theme !== "system") {
      return;
    }
    return subscribeToPreferredTheme(apply);
  }, [theme]);

  useEffect(() => {
    void loadRuntime();
    void loadMeetings();
    void loadSettings();
  }, [loadRuntime, loadMeetings, loadSettings]);

  useEffect(() => {
    if (!hasActiveMeetings) {
      return;
    }
    const tick = () => {
      if (pollInFlight.current) {
        return;
      }
      pollInFlight.current = true;
      void refresh().finally(() => {
        pollInFlight.current = false;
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
  }, [hasActiveMeetings, refresh]);

  useEffect(() => {
    const next = new Map<string, ProcessingSnapshot>();
    for (const meeting of meetings) {
      next.set(meeting.id, {
        active: isMeetingActive(meeting),
        status: meeting.status,
        title: meeting.title,
        error: meeting.job?.error ?? null,
      });
    }
    const previous = processingSnapshots.current;
    processingSnapshots.current = next;

    for (const [id, before] of previous) {
      const after = next.get(id);
      if (!after || !before.active || after.active) {
        continue;
      }
      const title = after.title ?? t("format.untitled");
      if (after.status === "ready") {
        useToastStore.getState().push({
          kind: "success",
          message: t("meetings.processingSuccess", { title }),
        });
      } else if (after.status === "failed") {
        const errorText =
          after.error && isUiErrorCode(after.error)
            ? t(`errors.${after.error}`)
            : t("errors.unknown");
        useToastStore.getState().push({
          kind: "error",
          message: t("meetings.processingFailed", {
            title,
            error: errorText,
          }),
        });
      }
    }
  }, [meetings, t]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen<AutoExportFailure>("auto-export-failed", (event) => {
      const payload = event.payload;
      const meeting = useMeetingsStore
        .getState()
        .meetings.find((item) => item.id === payload.meetingId);
      const title = meeting?.title ?? t("format.untitled");
      const errorText = isUiErrorCode(payload.code)
        ? t(`errors.${payload.code}`)
        : t("errors.unknown");
      useToastStore.getState().push({
        kind: "error",
        message: t("meetings.autoExportFailed", {
          title,
          error: errorText,
        }),
        action: {
          label: t("meetings.autoExportRetry"),
          onClick: () => {
            void (async () => {
              try {
                const result = await retryAutoExport(payload.meetingId);
                useToastStore.getState().push({
                  kind: "success",
                  message: t("meetings.autoExportRetried", {
                    jsonFile: result.jsonFile,
                    markdownFile: result.markdownFile,
                  }),
                });
              } catch (error) {
                const code = errorCodeFrom(error);
                useToastStore.getState().push({
                  kind: "error",
                  message: t(`errors.${code}`),
                });
              }
            })();
          },
        },
      });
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
  }, [t]);

  useEffect(() => {
    // One background check per launched production build. Development and
    // tests never reach GitHub on startup; manual checks stay available.
    if (!import.meta.env.PROD || !settingsReady || autoCheckStarted.current) {
      return;
    }
    autoCheckStarted.current = true;
    const timer = window.setTimeout(() => {
      void checkForUpdates({ silent: true });
    }, 5000);
    return () => window.clearTimeout(timer);
  }, [checkForUpdates, settingsReady]);

  const footer = !runtime
    ? t("footer.notConfigured")
    : runtime.asrMode === "local"
      ? t("footer.localOnly")
      : runtime.asrMode === "remote"
        ? t("footer.remoteMode")
        : t("footer.notConfigured");

  const showOnboarding = Boolean(
    settings && !settings.onboardingCompleted,
  );

  return (
    <main className="min-h-screen bg-background text-foreground">
      <div className="mx-auto flex min-h-screen max-w-6xl flex-col gap-8 px-6 py-8 sm:px-10">
        <header className="flex flex-wrap items-center justify-between gap-4 border-b pb-4">
          <span className="text-lg font-semibold tracking-wide">
            {t("app.title")}
          </span>

          <div
            className="flex items-center gap-2"
            role="group"
            aria-label={t("language.label")}
          >
            {supportedLanguages.map((option) => (
              <Button
                key={option}
                type="button"
                size="sm"
                variant={language === option ? "default" : "outline"}
                aria-pressed={language === option}
                onClick={() => setLanguage(option)}
              >
                {t(languageLabelKeys[option])}
              </Button>
            ))}
          </div>
        </header>

        <nav className="flex flex-wrap gap-2" aria-label={t("nav.label")}>
          {(["meetings", "people", "settings"] as const).map((option) => (
            <Button
              key={option}
              type="button"
              size="sm"
              variant={view === option ? "default" : "outline"}
              aria-pressed={view === option}
              onClick={() => setView(option)}
            >
              {t(viewLabelKeys[option])}
            </Button>
          ))}
        </nav>

        <UpdateBanner />

        <div className="flex-1">
          {view === "meetings" ? (
            <MeetingsScreen />
          ) : view === "people" ? (
            <PeopleScreen />
          ) : (
            <SettingsScreen />
          )}
        </div>

        <footer className="border-t pt-4 text-center text-sm text-muted-foreground">
          {footer}
        </footer>
      </div>

      <Toaster />
      {showOnboarding ? <Onboarding /> : null}
    </main>
  );
}

export default App;
