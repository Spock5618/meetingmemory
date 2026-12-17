import { Channel, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

import type {
  AsrProbeInput,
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

export function getSettings(): Promise<SettingsView> {
  return invoke<SettingsView>("get_settings");
}

export function saveAsrSettings(
  input: AsrSettingsInput,
): Promise<SettingsView> {
  return invoke<SettingsView>("save_asr_settings", { input });
}

/** Metadata-only `GET {base}/models`; never sends audio or saves the result. */
export function probeAsrModels(input: AsrProbeInput): Promise<string[]> {
  return invoke<string[]>("probe_asr_models", { input });
}

export function clearAsrApiKey(): Promise<SettingsView> {
  return invoke<SettingsView>("clear_asr_api_key");
}

export function saveAudioRetention(
  mode: RetentionMode,
  days: number,
): Promise<SettingsView> {
  return invoke<SettingsView>("save_audio_retention", { mode, days });
}

export function previewRetentionChange(
  days: number,
): Promise<RetentionPreview> {
  return invoke<RetentionPreview>("preview_retention_change", { days });
}

export function applyRetentionToExisting(
  days: number,
): Promise<RetentionApplyReport> {
  return invoke<RetentionApplyReport>("apply_retention_to_existing", { days });
}

export function saveIdentitySettings(
  input: IdentitySettingsInput,
): Promise<SettingsView> {
  return invoke<SettingsView>("save_identity_settings", { input });
}

/** Choose an existing folder for automatic export. */
export async function chooseExportDirectory(): Promise<string | null> {
  const selected = await open({
    multiple: false,
    directory: true,
  });
  return typeof selected === "string" ? selected : null;
}

export function saveExportSettings(
  input: ExportSettingsInput,
): Promise<SettingsView> {
  return invoke<SettingsView>("save_export_settings", { input });
}

export function exportAllReady(
  directory: string,
  locale: "ru" | "en",
): Promise<ExportAllResult> {
  return invoke<ExportAllResult>("export_all_ready", { directory, locale });
}

/** Choose an existing folder with incoming recordings; read-only. */
export async function chooseImportDirectory(): Promise<string | null> {
  const selected = await open({
    multiple: false,
    directory: true,
  });
  return typeof selected === "string" ? selected : null;
}

export function saveImportFolder(
  dir: string | null,
): Promise<SettingsView> {
  return invoke<SettingsView>("save_import_folder", { dir });
}

export function scanImportFolder(): Promise<WatchScanResult> {
  return invoke<WatchScanResult>("scan_import_folder");
}

export function setOnboardingCompleted(
  completed: boolean,
): Promise<SettingsView> {
  return invoke<SettingsView>("set_onboarding_completed", { completed });
}

export type ModelDownloadEvent =
  | { event: "started"; total: number }
  | { event: "progress"; downloaded: number; total: number }
  | { event: "finished"; size: number };

/** Explicit download of an optional model; only the catalog id is sent. */
export function downloadModel(
  id: string,
  onEvent: (event: ModelDownloadEvent) => void,
): Promise<void> {
  const channel = new Channel<ModelDownloadEvent>();
  channel.onmessage = onEvent;
  return invoke<void>("download_model", { id, onEvent: channel });
}

export function cancelModelDownload(id: string): Promise<boolean> {
  return invoke<boolean>("cancel_model_download", { id });
}

/** Explicit download of a Whisper model; only the catalog id is sent. */
export function downloadAsrModel(
  id: string,
  onEvent: (event: ModelDownloadEvent) => void,
): Promise<void> {
  const channel = new Channel<ModelDownloadEvent>();
  channel.onmessage = onEvent;
  return invoke<void>("download_asr_model", { id, onEvent: channel });
}

export function cancelAsrModelDownload(id: string): Promise<boolean> {
  return invoke<boolean>("cancel_asr_model_download", { id });
}

export function deleteAsrModel(id: string): Promise<void> {
  return invoke<void>("delete_asr_model", { id });
}

export function getModelMigrationPreview(
  modelId: string,
): Promise<ModelMigrationPreview> {
  return invoke<ModelMigrationPreview>("get_model_migration_preview", {
    modelId,
  });
}

export function migrateEmbeddingModel(
  modelId: string,
  archiveMissingAudio: boolean,
): Promise<ModelMigrationReport> {
  return invoke<ModelMigrationReport>("migrate_embedding_model", {
    modelId,
    archiveMissingAudio,
  });
}
