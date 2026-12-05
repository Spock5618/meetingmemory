import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { MeetingsScreen } from "@/features/meetings/MeetingsScreen";
import { PeopleScreen } from "@/features/people/PeopleScreen";
import { supportedLanguages, type Language } from "@/i18n";
import { useAppStore, type AppView } from "@/stores/useAppStore";

const languageLabelKeys: Record<Language, string> = {
  ru: "language.ru",
  en: "language.en",
};

const viewLabelKeys: Record<AppView, string> = {
  meetings: "nav.meetings",
  people: "nav.people",
};

function App() {
  const { t } = useTranslation();
  const language = useAppStore((state) => state.language);
  const setLanguage = useAppStore((state) => state.setLanguage);
  const view = useAppStore((state) => state.view);
  const setView = useAppStore((state) => state.setView);

  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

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

        <nav
          className="flex flex-wrap gap-2"
          aria-label={t("nav.label")}
        >
          {(["meetings", "people"] as const).map((option) => (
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

        <div className="flex-1">
          {view === "meetings" ? <MeetingsScreen /> : <PeopleScreen />}
        </div>

        <footer className="border-t pt-4 text-center text-sm text-muted-foreground">
          {t("footer.localOnly")}
        </footer>
      </div>
    </main>
  );
}

export default App;
