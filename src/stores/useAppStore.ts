import { create } from "zustand";

import i18n, {
  LANGUAGE_STORAGE_KEY,
  initialLanguage,
  type Language,
} from "@/i18n";

interface AppState {
  language: Language;
  setLanguage: (language: Language) => void;
}

export const useAppStore = create<AppState>((set) => ({
  language: initialLanguage,
  setLanguage: (language) => {
    void i18n.changeLanguage(language);
    localStorage.setItem(LANGUAGE_STORAGE_KEY, language);
    set({ language });
  },
}));
