import { create } from "zustand";

import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import { errorCodeFrom, type ErrorCode } from "@/features/meetings/types";

import {
  applyRetentionToExisting,
  clearAsrApiKey,
  exportAllReady as exportAllReadyApi,
  getModelMigrationPreview,
  getSettings,
  migrateEmbeddingModel,
  previewRetentionChange,
  saveAsrSettings,
  saveImportFolder as saveImportFolderApi,
  scanImportFolder as scanImportFolderApi,
  saveAudioRetention,
  saveExportSettings,
  saveIdentitySettings,
  setOnboardingCompleted,
} from "./api";
import type {
  AsrSettingsInput,
  ExportAllResult,
  ExportSettingsInput,
  IdentitySettingsInput,
  WatchScanResult,
  ModelMigrationPreview,
  ModelMigrationReport,
  RetentionApplyReport,
  RetentionMode,
  RetentionPreview,
  SettingsView,
} from "./types";

interface SettingsState {
  settings: SettingsView | null;
  loading: boolean;
  busy: boolean;
  error: ErrorCode | null;
  migrationPreview: ModelMigrationPreview | null;
  migrationReport: ModelMigrationReport | null;
  retentionPreview: RetentionPreview | null;
  retentionReport: RetentionApplyReport | null;
  scanResult: WatchScanResult | null;
  loadSettings: () => Promise<void>;
  saveAsr: (input: AsrSettingsInput) => Promise<boolean>;
  clearApiKey: () => Promise<boolean>;
  saveRetention: (mode: RetentionMode, days: number) => Promise<boolean>;
  previewRetention: (days: number) => Promise<RetentionPreview | null>;
  applyRetention: (days: number) => Promise<boolean>;
  saveIdentity: (input: IdentitySettingsInput) => Promise<boolean>;
  saveExport: (input: ExportSettingsInput) => Promise<boolean>;
  saveImportFolder: (dir: string | null) => Promise<boolean>;
  scanImportFolderNow: () => Promise<boolean>;
  exportAllReady: (
    directory: string,
    locale: "ru" | "en",
  ) => Promise<ExportAllResult | null>;
  completeOnboarding: () => Promise<boolean>;
  previewMigration: (modelId: string) => Promise<ModelMigrationPreview | null>;
  migrateModel: (
    modelId: string,
    archiveMissingAudio: boolean,
  ) => Promise<boolean>;
  clearError: () => void;
  resetMigration: () => void;
  resetRetention: () => void;
}

async function refreshRuntime(): Promise<void> {
  await useMeetingsStore.getState().loadRuntime();
}

export const useSettingsStore = create<SettingsState>((set, get) => {
  const run = async (
    request: () => Promise<SettingsView>,
  ): Promise<boolean> => {
    set({ busy: true, error: null });
    try {
      const settings = await request();
      set({ settings, busy: false });
      await refreshRuntime();
      return true;
    } catch (error) {
      set({ busy: false, error: errorCodeFrom(error) });
      return false;
    }
  };

  return {
    settings: null,
    loading: false,
    busy: false,
    error: null,
    migrationPreview: null,
    migrationReport: null,
    retentionPreview: null,
    retentionReport: null,
    scanResult: null,

    loadSettings: async () => {
      set({ loading: true, error: null, scanResult: null });
      try {
        const settings = await getSettings();
        set({ settings, loading: false });
      } catch (error) {
        set({ loading: false, error: errorCodeFrom(error) });
      }
    },

    saveAsr: (input) => run(() => saveAsrSettings(input)),
    clearApiKey: () => run(async () => clearAsrApiKey()),
    saveRetention: (mode, days) => run(() => saveAudioRetention(mode, days)),
    saveIdentity: (input) => run(() => saveIdentitySettings(input)),
    saveExport: (input) => run(() => saveExportSettings(input)),

    saveImportFolder: async (dir) => {
      const saved = await run(() => saveImportFolderApi(dir));
      if (saved) {
        set({ scanResult: null });
      }
      return saved;
    },

    scanImportFolderNow: async () => {
      set({ busy: true, error: null });
      try {
        const result = await scanImportFolderApi();
        const settings = await getSettings();
        set({ settings, busy: false, scanResult: result });
        return true;
      } catch (error) {
        set({ busy: false, error: errorCodeFrom(error) });
        return false;
      }
    },

    exportAllReady: async (directory, locale) => {
      set({ busy: true, error: null });
      try {
        const result = await exportAllReadyApi(directory, locale);
        set({ busy: false });
        await get().loadSettings();
        return result;
      } catch (error) {
        set({ busy: false, error: errorCodeFrom(error) });
        return null;
      }
    },

    previewRetention: async (days) => {
      set({ busy: true, error: null });
      try {
        const preview = await previewRetentionChange(days);
        set({ retentionPreview: preview, busy: false });
        return preview;
      } catch (error) {
        set({ busy: false, error: errorCodeFrom(error) });
        return null;
      }
    },

    applyRetention: async (days) => {
      set({ busy: true, error: null });
      try {
        const report = await applyRetentionToExisting(days);
        set({ retentionReport: report, busy: false });
        await get().loadSettings();
        await refreshRuntime();
        return true;
      } catch (error) {
        set({ busy: false, error: errorCodeFrom(error) });
        return false;
      }
    },

    completeOnboarding: () => run(() => setOnboardingCompleted(true)),

    previewMigration: async (modelId) => {
      set({ busy: true, error: null, migrationReport: null });
      try {
        const preview = await getModelMigrationPreview(modelId);
        set({ migrationPreview: preview, busy: false });
        return preview;
      } catch (error) {
        set({ busy: false, error: errorCodeFrom(error) });
        return null;
      }
    },

    migrateModel: async (modelId, archiveMissingAudio) => {
      set({ busy: true, error: null });
      try {
        const report = await migrateEmbeddingModel(modelId, archiveMissingAudio);
        set({ migrationReport: report, migrationPreview: null, busy: false });
        await get().loadSettings();
        await refreshRuntime();
        return true;
      } catch (error) {
        set({ busy: false, error: errorCodeFrom(error) });
        return false;
      }
    },

    clearError: () => set({ error: null }),
    resetMigration: () => set({ migrationPreview: null, migrationReport: null }),
    resetRetention: () => set({ retentionPreview: null, retentionReport: null }),
  };
});
