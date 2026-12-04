import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import App from "@/App";
import i18n, { LANGUAGE_STORAGE_KEY } from "@/i18n";
import { useAppStore } from "@/stores/useAppStore";

describe("App", () => {
  beforeEach(async () => {
    localStorage.clear();
    useAppStore.setState({ language: "ru" });
    await i18n.changeLanguage("ru");
  });

  it("renders the Russian start screen", () => {
    render(<App />);

    expect(
      screen.getByRole("heading", { name: "MeetingMemory" }),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Транскрипты встреч, которые помнят спикеров"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Начать" }),
    ).toBeInTheDocument();
  });

  it("switches the interface to English and persists the choice", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "English" }));

    expect(
      screen.getByText("Meeting transcripts that remember speakers"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Get started" }),
    ).toBeInTheDocument();
    expect(useAppStore.getState().language).toBe("en");
    expect(localStorage.getItem(LANGUAGE_STORAGE_KEY)).toBe("en");
    expect(document.documentElement.lang).toBe("en");
  });
});
