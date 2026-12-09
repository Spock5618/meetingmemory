import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { MeetingsScreen } from "@/features/meetings/MeetingsScreen";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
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

const languageLabelKeys: Record<Language, string> = {
  ru: "language.ru",
  en: "language.en",
};

const viewLabelKeys: Record<AppView, string> = {
  meetings: "nav.meetings",
  people: "nav.people",
  settings: "nav.settings",
};

function App() {
  const { t } = useTranslation();
  const language = useAppStore((state) => state.language);
  const setLanguage = useAppStore((state) => state.setLanguage);
  const view = useAppStore((state) => state.view);
  const setView = useAppStore((state) => state.setView);
  const theme = useAppStore((state) => state.theme);
  const runtime = useMeetingsStore((state) => state.runtime);
  const loadRuntime = useMeetingsStore((state) => state.loadRuntime);
  const settings = useSettingsStore((state) => state.settings);
  const loadSettings = useSettingsStore((state) => state.loadSettings);
  const checkForUpdates = useUpdateStore((state) => state.check);
  const autoCheckStarted = useRef(false);
  const settingsReady = settings !== null;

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
    void loadSettings();
  }, [loadRuntime, loadSettings]);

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

      {showOnboarding ? <Onboarding /> : null}
    </main>
  );
}

export default App;
