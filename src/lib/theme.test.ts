import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  THEME_STORAGE_KEY,
  applyTheme,
  isThemeMode,
  prefersDarkScheme,
  readThemeMode,
  resolveTheme,
  subscribeToPreferredTheme,
  writeThemeMode,
} from "./theme";

const setThemeMock = vi.hoisted(() => vi.fn(async () => undefined));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: vi.fn(() => ({ setTheme: setThemeMock })),
}));

function setTauri(value: boolean) {
  if (value) {
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      configurable: true,
      value: {},
    });
  } else {
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
  }
}

describe("theme", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    setTauri(false);
    document.documentElement.classList.remove("dark");
    document.documentElement.style.colorScheme = "";
    document.documentElement.style.backgroundColor = "";
  });

  it("validates theme modes", () => {
    expect(isThemeMode("light")).toBe(true);
    expect(isThemeMode("dark")).toBe(true);
    expect(isThemeMode("system")).toBe(true);
    expect(isThemeMode("sepia")).toBe(false);
    expect(isThemeMode(null)).toBe(false);
  });

  it("reads and writes the persisted mode", () => {
    expect(readThemeMode()).toBe("system");
    writeThemeMode("dark");
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("dark");
    expect(readThemeMode()).toBe("dark");
  });

  it("falls back to system for an invalid stored value", () => {
    localStorage.setItem(THEME_STORAGE_KEY, "sepia");
    expect(readThemeMode()).toBe("system");
  });

  it("resolves system mode through the OS preference", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
  });

  it("applies the class, color scheme and background", () => {
    applyTheme("dark");
    expect(document.documentElement).toHaveClass("dark");
    expect(document.documentElement.style.colorScheme).toBe("dark");
    expect(document.documentElement.style.backgroundColor).toBe(
      "rgb(10, 10, 10)",
    );

    applyTheme("light");
    expect(document.documentElement).not.toHaveClass("dark");
    expect(document.documentElement.style.colorScheme).toBe("light");
    expect(document.documentElement.style.backgroundColor).toBe(
      "rgb(255, 255, 255)",
    );
  });

  it("syncs the Tauri window theme when running under Tauri", async () => {
    setTauri(true);

    applyTheme("dark");

    await vi.waitFor(() =>
      expect(setThemeMock).toHaveBeenCalledWith("dark"),
    );
  });

  it("does not touch the Tauri window outside Tauri", async () => {
    expect(() => applyTheme("dark")).not.toThrow();
    await Promise.resolve();
    expect(setThemeMock).not.toHaveBeenCalled();
  });

  it("subscribes and unsubscribes to the OS preference", () => {
    let listener: ((event: MediaQueryListEvent) => void) | null = null;
    const removeEventListener = vi.fn();
    window.matchMedia = vi.fn(() => ({
      matches: false,
      media: "(prefers-color-scheme: dark)",
      onchange: null,
      addEventListener: vi.fn(
        (_event: string, next: (event: MediaQueryListEvent) => void) => {
          listener = next;
        },
      ),
      removeEventListener,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })) as unknown as typeof window.matchMedia;

    const callback = vi.fn();
    const unsubscribe = subscribeToPreferredTheme(callback);

    expect(prefersDarkScheme()).toBe(false);
    const emit = listener as unknown as (
      event: MediaQueryListEvent,
    ) => void;
    emit({ matches: true } as MediaQueryListEvent);
    expect(callback).toHaveBeenCalledWith(true);

    unsubscribe();
    expect(removeEventListener).toHaveBeenCalledWith("change", emit);
  });

  it("survives a missing matchMedia", () => {
    const original = window.matchMedia;
    // @ts-expect-error simulate an old WebKit without matchMedia
    window.matchMedia = undefined;

    expect(prefersDarkScheme()).toBe(false);
    expect(() => subscribeToPreferredTheme(() => undefined)()).not.toThrow();

    window.matchMedia = original;
  });
});
