import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import i18n from "@/i18n";
import { THEME_STORAGE_KEY } from "@/lib/theme";
import { useAppStore } from "@/stores/useAppStore";

import { AppearanceSection } from "./AppearanceSection";

describe("AppearanceSection", () => {
  beforeEach(async () => {
    localStorage.clear();
    document.documentElement.classList.remove("dark");
    document.documentElement.style.colorScheme = "";
    useAppStore.setState({ theme: "system" });
    await i18n.changeLanguage("ru");
  });

  it("offers three modes and marks the active one", () => {
    render(<AppearanceSection />);

    const group = screen.getByRole("radiogroup", {
      name: "Тема интерфейса",
    });
    const radios = within(group).getAllByRole("radio");
    expect(radios).toHaveLength(3);

    const system = within(group).getByRole("radio", {
      name: "Как в системе",
    });
    expect(system).toHaveAttribute("aria-checked", "true");
    expect(system).toHaveAttribute("tabindex", "0");
    expect(
      within(group).getByRole("radio", { name: "Светлая" }),
    ).toHaveAttribute("tabindex", "-1");
    expect(screen.getByText("Сейчас: светлая")).toBeInTheDocument();
  });

  it("changes the theme immediately and persists it", async () => {
    const user = userEvent.setup();
    render(<AppearanceSection />);

    await user.click(screen.getByRole("radio", { name: "Тёмная" }));

    expect(useAppStore.getState().theme).toBe("dark");
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("dark");
    expect(screen.getByRole("radio", { name: "Тёмная" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.getByText("Сейчас: тёмная")).toBeInTheDocument();
  });

  it("supports roving focus and arrow keys", async () => {
    const user = userEvent.setup();
    render(<AppearanceSection />);

    const light = screen.getByRole("radio", { name: "Светлая" });
    await user.click(light);
    expect(light).toHaveFocus();

    await user.keyboard("{ArrowRight}");

    const dark = screen.getByRole("radio", { name: "Тёмная" });
    expect(dark).toHaveFocus();
    expect(dark).toHaveAttribute("aria-checked", "true");
    expect(useAppStore.getState().theme).toBe("dark");
  });
});
