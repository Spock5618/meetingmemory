import { invoke } from "@tauri-apps/api/core";

import type {
  AsrProbeInput,
  AsrSettingsInput,
  IdentitySettingsInput,
  ModelMigrationPreview,
  ModelMigrationReport,
  RetentionApplyReport,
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

export function saveAudioRetention(days: number): Promise<SettingsView> {
  return invoke<SettingsView>("save_audio_retention", { days });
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

export function setOnboardingCompleted(
  completed: boolean,
): Promise<SettingsView> {
  return invoke<SettingsView>("set_onboarding_completed", { completed });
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
