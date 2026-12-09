import { create } from "zustand";

import i18n, {
  LANGUAGE_STORAGE_KEY,
  initialLanguage,
  type Language,
} from "@/i18n";
import {
  readThemeMode,
  writeThemeMode,
  type ThemeMode,
} from "@/lib/theme";

export type AppView = "meetings" | "people" | "settings";

interface AppState {
  view: AppView;
  language: Language;
  theme: ThemeMode;
  setView: (view: AppView) => void;
  setLanguage: (language: Language) => void;
  setTheme: (theme: ThemeMode) => void;
}

export const useAppStore = create<AppState>((set) => ({
  // The view is intentionally not persisted: the app opens on meetings.
  view: "meetings",
  language: initialLanguage,
  theme: readThemeMode(),
  setView: (view) => set({ view }),
  setLanguage: (language) => {
    void i18n.changeLanguage(language);
    localStorage.setItem(LANGUAGE_STORAGE_KEY, language);
    set({ language });
  },
  setTheme: (theme) => {
    writeThemeMode(theme);
    set({ theme });
  },
}));
