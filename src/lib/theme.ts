import { getCurrentWindow } from "@tauri-apps/api/window";

export const THEME_STORAGE_KEY = "meetingmemory.theme";

export type ThemeMode = "light" | "dark" | "system";

export type ResolvedTheme = "light" | "dark";

const themeModes: readonly ThemeMode[] = ["light", "dark", "system"];

export function isThemeMode(value: unknown): value is ThemeMode {
  return (
    typeof value === "string" &&
    (themeModes as readonly string[]).includes(value)
  );
}

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** Persisted mode; an invalid or unavailable value falls back to `system`. */
export function readThemeMode(): ThemeMode {
  try {
    const stored = storage()?.getItem(THEME_STORAGE_KEY);
    return isThemeMode(stored) ? stored : "system";
  } catch {
    return "system";
  }
}

export function writeThemeMode(mode: ThemeMode): void {
  try {
    storage()?.setItem(THEME_STORAGE_KEY, mode);
  } catch {
    // Private mode or a locked profile: keep the choice for this session.
  }
}

export function prefersDarkScheme(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  try {
    return window.matchMedia("(prefers-color-scheme: dark)").matches;
  } catch {
    return false;
  }
}

export function resolveTheme(
  mode: ThemeMode,
  prefersDark: boolean,
): ResolvedTheme {
  if (mode === "system") {
    return prefersDark ? "dark" : "light";
  }
  return mode;
}

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function setWindowTheme(theme: ResolvedTheme): Promise<void> {
  if (!isTauri()) {
    return;
  }
  try {
    await getCurrentWindow().setTheme(theme);
  } catch {
    // The window manager may ignore the theme (notably on Linux).
  }
}

/** Applies the resolved theme to the document and the Tauri window frame. */
export function applyTheme(theme: ResolvedTheme): void {
  if (typeof document !== "undefined") {
    const root = document.documentElement;
    root.classList.toggle("dark", theme === "dark");
    root.style.colorScheme = theme;
    root.style.backgroundColor = theme === "dark" ? "#0a0a0a" : "#ffffff";
  }
  void setWindowTheme(theme);
}

/**
 * Listens for OS appearance changes. Callers subscribe only in `system` mode.
 * Returns a no-op unsubscribe outside a browser or without `matchMedia`.
 */
export function subscribeToPreferredTheme(
  callback: (prefersDark: boolean) => void,
): () => void {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return () => undefined;
  }
  let media: MediaQueryList;
  try {
    media = window.matchMedia("(prefers-color-scheme: dark)");
  } catch {
    return () => undefined;
  }

  const listener = (event: MediaQueryListEvent) => callback(event.matches);
  if (typeof media.addEventListener === "function") {
    media.addEventListener("change", listener);
    return () => media.removeEventListener("change", listener);
  }

  // Older WebKit exposes only the deprecated listener API.
  const legacy = media as MediaQueryList & {
    addListener?: (callback: (event: MediaQueryListEvent) => void) => void;
    removeListener?: (callback: (event: MediaQueryListEvent) => void) => void;
  };
  legacy.addListener?.(listener);
  return () => legacy.removeListener?.(listener);
}
