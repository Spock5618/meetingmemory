import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";
import { useSettingsStore } from "@/features/settings/useSettingsStore";
import type { SettingsView } from "@/features/settings/types";

import { UpdateBanner } from "./UpdateBanner";
import { UpdaterSection } from "./UpdaterSection";
import * as api from "./api";
import {
  UPDATE_DISMISSED_STORAGE_KEY,
  type UpdateInfo,
} from "./types";
import { useUpdateStore } from "./useUpdateStore";

vi.mock("./api", () => ({
  checkForUpdate: vi.fn(),
  downloadAndInstall: vi.fn(),
  relaunchApp: vi.fn(),
}));

const checkMock = api.checkForUpdate as unknown as ReturnType<typeof vi.fn>;
const downloadMock = api.downloadAndInstall as unknown as ReturnType<
  typeof vi.fn
>;
const relaunchMock = api.relaunchApp as unknown as ReturnType<typeof vi.fn>;

const info: UpdateInfo = {
  version: "0.2.0",
  currentVersion: "0.1.0",
  date: "2026-12-06T10:00:00Z",
  notes: "Security fixes and small improvements.",
};

const settingsFixture = {
  diagnostics: {
    appVersion: "0.1.0",
    schemaVersion: 3,
    staleProfiles: 0,
    activeJobs: 0,
  },
} as unknown as SettingsView;

function resetStores() {
  vi.clearAllMocks();
  localStorage.clear();
  useUpdateStore.setState(useUpdateStore.getInitialState(), true);
  useSettingsStore.setState({ settings: settingsFixture });
}

describe("updates", () => {
  beforeEach(async () => {
    resetStores();
    await i18n.changeLanguage("ru");
  });

  it("reports an up-to-date state without a banner", async () => {
    checkMock.mockResolvedValue(null);
    render(<UpdateBanner />);

    await act(async () => {
      await useUpdateStore.getState().check();
    });

    expect(useUpdateStore.getState().status).toBe("upToDate");
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("shows the available version in the banner", () => {
    useUpdateStore.setState({ status: "available", info });
    render(<UpdateBanner />);

    expect(screen.getByRole("status")).toHaveTextContent(
      "Доступна версия 0.2.0.",
    );
    expect(
      screen.getByRole("button", { name: "Установить" }),
    ).toBeInTheDocument();
  });

  it("shows a localized retry after a manual check failure", async () => {
    const user = userEvent.setup();
    checkMock
      .mockRejectedValueOnce(new Error("https://github.com/secret/raw"))
      .mockResolvedValueOnce(info);

    render(<UpdaterSection settings={settingsFixture} />);

    await user.click(
      screen.getByRole("button", { name: "Проверить обновления" }),
    );

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(
      "Не удалось проверить обновления. Проверьте подключение к сети и повторите попытку.",
    );
    expect(screen.queryByText(/github\.com\/secret/)).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Повторить" }),
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Повторить" }));
    expect(await screen.findByText("Доступна версия 0.2.0.")).toBeInTheDocument();
  });

  it("keeps the previous state when a silent check fails", async () => {
    checkMock.mockRejectedValue(new Error("raw plugin text"));
    useUpdateStore.setState({
      status: "available",
      info,
      progress: null,
      error: null,
    });

    await act(async () => {
      await useUpdateStore.getState().check({ silent: true });
    });

    const state = useUpdateStore.getState();
    expect(state.status).toBe("available");
    expect(state.info).toEqual(info);
    expect(state.error).toBeNull();
  });

  it("ignores a parallel check while another one is running", async () => {
    let resolveCheck: (value: UpdateInfo | null) => void = () => undefined;
    checkMock.mockReturnValue(
      new Promise<UpdateInfo | null>((resolve) => {
        resolveCheck = resolve;
      }),
    );

    let first: Promise<boolean> = Promise.resolve(false);
    act(() => {
      first = useUpdateStore.getState().check();
    });
    const second = useUpdateStore.getState().check();

    expect(checkMock).toHaveBeenCalledTimes(1);
    await expect(second).resolves.toBe(false);

    resolveCheck(info);
    await expect(first).resolves.toBe(true);
  });

  it("moves through downloading and installing to restart required", async () => {
    downloadMock.mockImplementation(
      async (
        _update: UpdateInfo,
        onProgress: (progress: {
          downloaded: number;
          total: number | null;
          percent: number | null;
        }) => void,
        onInstalling?: () => void,
      ) => {
        expect(useUpdateStore.getState().status).toBe("downloading");
        onProgress({ downloaded: 50, total: 200, percent: 25 });
        expect(useUpdateStore.getState().progress).toEqual({
          downloaded: 50,
          total: 200,
          percent: 25,
        });
        onInstalling?.();
        expect(useUpdateStore.getState().status).toBe("installing");
        onProgress({ downloaded: 200, total: 200, percent: 100 });
      },
    );
    useUpdateStore.setState({ status: "available", info });

    let result = false;
    await act(async () => {
      result = await useUpdateStore.getState().install();
    });

    expect(result).toBe(true);
    expect(useUpdateStore.getState().status).toBe("restartRequired");
    expect(downloadMock).toHaveBeenCalledWith(
      info,
      expect.any(Function),
      expect.any(Function),
    );
  });

  it("maps a download failure to a stable code without raw text", async () => {
    downloadMock.mockRejectedValue(new Error("https://example.test/raw"));
    useUpdateStore.setState({ status: "available", info });

    await act(async () => {
      await useUpdateStore.getState().install();
    });

    expect(useUpdateStore.getState().status).toBe("error");
    expect(useUpdateStore.getState().error).toBe("update_download_failed");

    render(<UpdaterSection settings={settingsFixture} />);
    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("Не удалось скачать обновление");
    expect(screen.queryByText(/example\.test\/raw/)).not.toBeInTheDocument();
  });

  it("distinguishes an install failure from a download failure", async () => {
    downloadMock.mockImplementation(
      async (
        _update: UpdateInfo,
        _onProgress: unknown,
        onInstalling?: () => void,
      ) => {
        onInstalling?.();
        throw new Error("installer failed");
      },
    );
    useUpdateStore.setState({ status: "available", info });

    await act(async () => {
      await useUpdateStore.getState().install();
    });

    expect(useUpdateStore.getState().error).toBe("update_install_failed");
  });

  it("retries a restart and reports a restart failure", async () => {
    useUpdateStore.setState({ status: "restartRequired", info });
    relaunchMock.mockResolvedValueOnce(undefined);

    render(<UpdaterSection settings={settingsFixture} />);
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Перезапустить" }));

    expect(relaunchMock).toHaveBeenCalledTimes(1);

    relaunchMock.mockRejectedValueOnce(new Error("restart failed"));
    await act(async () => {
      await useUpdateStore.getState().restart();
    });

    expect(useUpdateStore.getState().error).toBe("update_restart_failed");
    expect(
      screen.getByRole("button", { name: "Перезапустить" }),
    ).toBeInTheDocument();
  });

  it("renders release notes as literal plain text", () => {
    useUpdateStore.setState({
      status: "available",
      info: {
        ...info,
        notes: "<b>Bold</b>\n<script>alert(1)</script>",
      },
    });

    render(<UpdaterSection settings={settingsFixture} />);

    const notes = screen.getByText(/<b>Bold<\/b>/);
    expect(notes.textContent).toContain("<script>alert(1)</script>");
    expect(notes.querySelector("b")).toBeNull();
    expect(notes.querySelector("script")).toBeNull();
  });

  it("dismisses the banner for a version and stores the flag", async () => {
    useUpdateStore.setState({ status: "available", info });
    render(<UpdateBanner />);

    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Позже" }));

    expect(useUpdateStore.getState().dismissedVersion).toBe("0.2.0");
    expect(localStorage.getItem(UPDATE_DISMISSED_STORAGE_KEY)).toBe("0.2.0");
    expect(
      screen.queryByText("Доступна версия 0.2.0."),
    ).not.toBeInTheDocument();
  });

  it("asks for confirmation before installing over an active job", async () => {
    useSettingsStore.setState({
      settings: {
        ...settingsFixture,
        diagnostics: {
          ...settingsFixture.diagnostics,
          activeJobs: 1,
        },
      } as SettingsView,
    });
    useUpdateStore.setState({ status: "available", info });

    render(<UpdateBanner />);
    const user = userEvent.setup();

    await user.click(screen.getByRole("button", { name: "Установить" }));
    expect(downloadMock).not.toHaveBeenCalled();

    const dialog = screen.getByRole("dialog", { name: "Обновления" });
    expect(dialog).toHaveTextContent("Идёт обработка записи");

    await user.click(
      within(dialog).getByRole("button", { name: "Установить" }),
    );
    await waitFor(() => expect(downloadMock).toHaveBeenCalledTimes(1));
  });

  it("cancels, escapes and blocks the banner confirmation while busy", async () => {
    useSettingsStore.setState({
      settings: {
        ...settingsFixture,
        diagnostics: {
          ...settingsFixture.diagnostics,
          activeJobs: 1,
        },
      } as SettingsView,
    });
    useUpdateStore.setState({ status: "available", info });
    const user = userEvent.setup();
    render(<UpdateBanner />);

    await user.click(screen.getByRole("button", { name: "Установить" }));
    expect(
      screen.getByRole("dialog", { name: "Обновления" }),
    ).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("dialog", { name: "Обновления" }),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Установить" }));
    const dialog = screen.getByRole("dialog", { name: "Обновления" });
    await user.click(
      within(dialog).getByRole("button", { name: "Отменить обработку" }),
    );
    expect(
      screen.queryByRole("dialog", { name: "Обновления" }),
    ).not.toBeInTheDocument();
    expect(downloadMock).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Установить" }));
    await act(async () => {
      useUpdateStore.setState({ status: "downloading" });
    });
    await user.keyboard("{Escape}");
    const busyDialog = screen.getByRole("dialog", { name: "Обновления" });
    expect(busyDialog).toBeInTheDocument();
    expect(
      within(busyDialog).getByRole("button", { name: "Установить" }),
    ).toBeDisabled();
    expect(
      within(busyDialog).getByRole("button", { name: "Отменить обработку" }),
    ).toBeDisabled();
  });

  it("asks for confirmation in settings with cancel, escape and busy lock", async () => {
    const active = {
      ...settingsFixture,
      diagnostics: {
        ...settingsFixture.diagnostics,
        activeJobs: 1,
      },
    } as SettingsView;
    downloadMock.mockResolvedValue(undefined);
    useUpdateStore.setState({ status: "available", info });
    const user = userEvent.setup();
    render(<UpdaterSection settings={active} />);

    await user.click(
      screen.getByRole("button", { name: "Скачать и установить" }),
    );
    expect(
      screen.getByRole("dialog", { name: "Обновления" }),
    ).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("dialog", { name: "Обновления" }),
    ).not.toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: "Скачать и установить" }),
    );
    let dialog = screen.getByRole("dialog", { name: "Обновления" });
    await user.click(
      within(dialog).getByRole("button", { name: "Отменить обработку" }),
    );
    expect(
      screen.queryByRole("dialog", { name: "Обновления" }),
    ).not.toBeInTheDocument();
    expect(downloadMock).not.toHaveBeenCalled();

    await user.click(
      screen.getByRole("button", { name: "Скачать и установить" }),
    );
    dialog = screen.getByRole("dialog", { name: "Обновления" });
    await user.click(
      within(dialog).getByRole("button", { name: "Установить" }),
    );
    await waitFor(() => expect(downloadMock).toHaveBeenCalledTimes(1));

    await act(async () => {
      useUpdateStore.setState({
        status: "available",
        info,
        progress: null,
        error: null,
      });
    });
    await user.click(
      screen.getByRole("button", { name: "Скачать и установить" }),
    );
    await act(async () => {
      useUpdateStore.setState({ status: "downloading" });
    });
    await user.keyboard("{Escape}");
    const busyDialog = screen.getByRole("dialog", { name: "Обновления" });
    expect(busyDialog).toBeInTheDocument();
    expect(
      within(busyDialog).getByRole("button", { name: "Установить" }),
    ).toBeDisabled();
  });
});
