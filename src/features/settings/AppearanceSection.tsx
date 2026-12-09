import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  prefersDarkScheme,
  resolveTheme,
  subscribeToPreferredTheme,
  type ThemeMode,
} from "@/lib/theme";
import { useAppStore } from "@/stores/useAppStore";

const modes: readonly ThemeMode[] = ["light", "dark", "system"];

const modeLabelKeys: Record<ThemeMode, string> = {
  light: "theme.light",
  dark: "theme.dark",
  system: "theme.system",
};

export function AppearanceSection() {
  const { t } = useTranslation();
  const theme = useAppStore((state) => state.theme);
  const setTheme = useAppStore((state) => state.setTheme);
  const [systemDark, setSystemDark] = useState(prefersDarkScheme);
  const buttons = useRef<Array<HTMLButtonElement | null>>([]);

  useEffect(() => {
    if (theme !== "system") {
      return;
    }
    return subscribeToPreferredTheme(setSystemDark);
  }, [theme]);

  const resolved = resolveTheme(theme, systemDark);

  const choose = (mode: ThemeMode) => {
    if (mode === "system") {
      setSystemDark(prefersDarkScheme());
    }
    setTheme(mode);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const current = modes.indexOf(theme);
    let next: number | null = null;
    if (event.key === "ArrowRight" || event.key === "ArrowDown") {
      next = (current + 1) % modes.length;
    } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
      next = (current - 1 + modes.length) % modes.length;
    } else if (event.key === "Home") {
      next = 0;
    } else if (event.key === "End") {
      next = modes.length - 1;
    }
    if (next === null) {
      return;
    }
    event.preventDefault();
    const mode = modes[next];
    if (!mode) {
      return;
    }
    choose(mode);
    buttons.current[next]?.focus();
  };

  return (
    <section className="flex flex-col gap-4 rounded-xl border p-4">
      <div>
        <h2 className="text-lg font-semibold">
          {t("settings.appearance.title")}
        </h2>
        <p className="text-sm text-muted-foreground">
          {t("settings.appearance.hint")}
        </p>
      </div>

      <div
        role="radiogroup"
        aria-label={t("settings.appearance.modeLabel")}
        className="flex flex-wrap gap-2"
        onKeyDown={onKeyDown}
      >
        {modes.map((mode, index) => (
          <Button
            key={mode}
            ref={(node) => {
              buttons.current[index] = node;
            }}
            type="button"
            size="sm"
            role="radio"
            aria-checked={theme === mode}
            tabIndex={theme === mode ? 0 : -1}
            variant={theme === mode ? "default" : "outline"}
            onClick={() => choose(mode)}
          >
            {t(modeLabelKeys[mode])}
          </Button>
        ))}
      </div>

      <p aria-live="polite" className="text-xs text-muted-foreground">
        {t(
          resolved === "dark"
            ? "settings.appearance.currentDark"
            : "settings.appearance.currentLight",
        )}
      </p>
    </section>
  );
}
