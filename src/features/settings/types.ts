import type { AsrMode } from "@/features/meetings/types";

export type SettingsSource = "database" | "environment" | "none";

export interface AsrSettingsView {
  provider: string;
  baseUrl: string | null;
  model: string | null;
  language: string | null;
  apiKeySet: boolean;
  source: SettingsSource;
  mode: AsrMode;
  consentGiven: boolean;
  consentRequired: boolean;
  error: string | null;
}

export interface ModelOptionView {
  id: string;
  label: string;
  version: string;
  dim: number;
  license: string;
  licenseUrl: string;
  installed: boolean;
  compatible: boolean;
  active: boolean;
  sizeBytes: number;
  bundled: boolean;
  downloadable: boolean;
  downloadSizeBytes: number | null;
}

export interface ModelsView {
  active: string | null;
  segmentation: ModelOptionView;
  embedding: ModelOptionView[];
  diarizerError: string | null;
}

export type RetentionMode = "keep" | "after_processing" | "days";

export interface RetentionSettingsView {
  mode: RetentionMode;
  days: number;
  maxDays: number;
}

export interface ExportSettingsView {
  dir: string | null;
  auto: boolean;
  locale: "ru" | "en";
  readyCount: number;
  dirAvailable: boolean;
  dirError: string | null;
}

export interface ExportSettingsInput {
  dir: string | null;
  auto: boolean;
  locale: "ru" | "en";
}

export interface ExportAllResult {
  exported: number;
  failed: number;
  error: string | null;
}

export interface ImportFolderSettingsView {
  dir: string | null;
  dirAvailable: boolean;
  dirError: string | null;
  newCount: number;
  extensions: string[];
}

export interface ImportCandidateView {
  fingerprint: string;
  fileName: string;
  sizeBytes: number;
  modifiedAt: string;
}

export interface WatchScanResult {
  candidates: ImportCandidateView[];
  newCount: number;
  dirAvailable: boolean;
  dirError: string | null;
}

export interface IdentitySettingsView {
  scoreAuto: number;
  marginAuto: number;
  scoreReview: number;
  minSpeechAutoMs: number;
  minSpeechProfileMs: number;
  minSpeechMatchMs: number;
  qualityProfileMin: number;
  qualityAutoMin: number;
  maxProfilesPerPerson: number;
  topCandidates: number;
}

export interface DiagnosticsView {
  appVersion: string;
  schemaVersion: number;
  staleProfiles: number;
  activeJobs: number;
}

export interface AsrModelOptionView {
  id: string;
  label: string;
  version: string;
  sizeBytes: number;
  license: string;
  languages: string[];
  ramMb: number;
  speedRtf: number;
  installed: boolean;
  corrupt: boolean;
  active: boolean;
  downloadable: boolean;
  bundled: boolean;
}

export interface AsrModelsView {
  engineVersion: string;
  engineAvailable: boolean;
  active: string | null;
  models: AsrModelOptionView[];
}

export interface SettingsView {
  onboardingCompleted: boolean;
  asr: AsrSettingsView;
  retention: RetentionSettingsView;
  export: ExportSettingsView;
  importFolder: ImportFolderSettingsView;
  identity: IdentitySettingsView;
  models: ModelsView;
  asrModels: AsrModelsView;
  diagnostics: DiagnosticsView;
}

export interface AsrSettingsInput {
  provider: string;
  baseUrl: string | null;
  model: string | null;
  language: string | null;
  apiKey: string | null;
  clearApiKey: boolean;
  consent: boolean;
}

export interface AsrProbeInput {
  baseUrl: string;
  apiKey: string | null;
}

export type AsrProbeState =
  | "idle"
  | "checking"
  | "ok"
  | "failed"
  | "unsupported";

export type IdentitySettingsInput = IdentitySettingsView;

export interface ModelMigrationPreview {
  from: string | null;
  to: string;
  stale: number;
  reembeddable: number;
  withoutAudio: number;
  activeJobs: number;
}

export interface ModelMigrationReport {
  from: string | null;
  to: string;
  stale: number;
  reembedded: number;
  archived: number;
  skipped: number;
  failed: number;
}

export interface RetentionPreview {
  days: number;
  affected: number;
  expired: number;
  skippedBusy: number;
}

export interface CleanupView {
  due: number;
  deleted: number;
  missing: number;
  skipped: number;
  failed: number;
  orphansRemoved: number;
  partialsRemoved: number;
}

export interface RetentionApplyReport {
  days: number;
  updated: number;
  expired: number;
  skippedBusy: number;
  cleanup: CleanupView;
}

export const DEFAULT_IDENTITY_SETTINGS: IdentitySettingsView = {
  scoreAuto: 0.8,
  marginAuto: 0.1,
  scoreReview: 0.7,
  minSpeechAutoMs: 120_000,
  minSpeechProfileMs: 30_000,
  minSpeechMatchMs: 10_000,
  qualityProfileMin: 0.55,
  qualityAutoMin: 0.6,
  maxProfilesPerPerson: 8,
  topCandidates: 3,
};
