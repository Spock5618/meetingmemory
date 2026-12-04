import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { supportedLanguages, type Language } from "@/i18n";
import { useAppStore } from "@/stores/useAppStore";

const languageLabelKeys: Record<Language, string> = {
  ru: "language.ru",
  en: "language.en",
};

function App() {
  const { t } = useTranslation();
  const language = useAppStore((state) => state.language);
  const setLanguage = useAppStore((state) => state.setLanguage);

  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

  return (
    <main className="min-h-screen bg-background text-foreground">
      <div className="mx-auto flex min-h-screen max-w-5xl flex-col px-6 py-8 sm:px-10">
        <header className="flex items-center justify-between gap-4">
          <span className="text-sm font-semibold tracking-wide">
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

        <section className="flex flex-1 flex-col items-center justify-center gap-6 text-center">
          <h1 className="text-5xl font-semibold tracking-tight sm:text-6xl">
            {t("app.title")}
          </h1>
          <p className="max-w-xl text-lg text-balance text-muted-foreground">
            {t("app.subtitle")}
          </p>
          <Button type="button" size="lg">
            {t("actions.getStarted")}
          </Button>
        </section>

        <footer className="text-center text-sm text-muted-foreground">
          {t("footer.localOnly")}
        </footer>
      </div>
    </main>
  );
}

export default App;
