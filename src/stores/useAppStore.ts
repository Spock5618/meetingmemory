import { create } from "zustand";

import i18n, {
  LANGUAGE_STORAGE_KEY,
  initialLanguage,
  type Language,
} from "@/i18n";

export type AppView = "meetings" | "people" | "settings";

interface AppState {
  view: AppView;
  language: Language;
  setView: (view: AppView) => void;
  setLanguage: (language: Language) => void;
}

export const useAppStore = create<AppState>((set) => ({
  // The view is intentionally not persisted: the app opens on meetings.
  view: "meetings",
  language: initialLanguage,
  setView: (view) => set({ view }),
  setLanguage: (language) => {
    void i18n.changeLanguage(language);
    localStorage.setItem(LANGUAGE_STORAGE_KEY, language);
    set({ language });
  },
}));
