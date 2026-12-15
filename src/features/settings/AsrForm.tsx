import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";
import { errorCodeFrom } from "@/features/meetings/types";

import { probeAsrModels } from "./api";
import { LocalWhisperSection } from "./LocalWhisperSection";
import type { AsrProbeState, AsrSettingsInput, SettingsView } from "./types";
import { useSettingsStore } from "./useSettingsStore";

const LANGUAGE_CODES = [
  "ru",
  "en",
  "de",
  "fr",
  "es",
  "it",
  "pt",
  "uk",
  "pl",
  "tr",
  "zh",
  "ja",
] as const;

const OTHER_LANGUAGE = "__other__";
const LOCAL_PROVIDER = "local-whisper";
const API_PROVIDER = "openai-compatible";

function isRemoteEndpoint(value: string): boolean {
  const trimmed = value.trim();
  if (!trimmed) {
    return false;
  }
  try {
    const url = new URL(trimmed);
    const host = url.hostname.replace(/^\[/, "").replace(/\]$/, "");
    return !(
      host === "localhost" ||
      host === "::1" ||
      host.startsWith("127.")
    );
  } catch {
    return false;
  }
}

function supportedLanguage(value: string | null): boolean {
  return (
    !!value && (LANGUAGE_CODES as readonly string[]).includes(value)
  );
}

function languageName(code: string, locale: string): string {
  try {
    return new Intl.DisplayNames([locale], { type: "language" }).of(code) ?? code;
  } catch {
    return code;
  }
}

interface AsrFormProps {
  settings: SettingsView;
}

export function AsrForm({ settings }: AsrFormProps) {
  const { t, i18n } = useTranslation();
  const busy = useSettingsStore((state) => state.busy);
  const saveAsr = useSettingsStore((state) => state.saveAsr);
  const clearApiKey = useSettingsStore((state) => state.clearApiKey);

  const [provider, setProvider] = useState(
    settings.asr.provider === LOCAL_PROVIDER ? LOCAL_PROVIDER : API_PROVIDER,
  );
  const local = provider === LOCAL_PROVIDER;
  const savedModel = settings.asr.model?.trim() ?? "";
  const [baseUrl, setBaseUrl] = useState(settings.asr.baseUrl ?? "");
  const [model, setModel] = useState(savedModel);
  const [language, setLanguage] = useState(
    settings.asr.language === null
      ? ""
      : supportedLanguage(settings.asr.language)
        ? settings.asr.language
        : OTHER_LANGUAGE,
  );
  const [customLanguage, setCustomLanguage] = useState(
    settings.asr.language !== null && !supportedLanguage(settings.asr.language)
      ? settings.asr.language
      : "",
  );
  const [apiKey, setApiKey] = useState("");
  const [consent, setConsent] = useState(settings.asr.consentGiven);
  const [saved, setSaved] = useState(false);
  const [probeState, setProbeState] = useState<AsrProbeState>("idle");
  const [models, setModels] = useState<string[]>([]);
  const [probeError, setProbeError] = useState<string | null>(null);
  const [showInstructions, setShowInstructions] = useState(false);
  const [clearKeyOpen, setClearKeyOpen] = useState(false);

  const remote = isRemoteEndpoint(baseUrl);
  const hasModelList = probeState === "ok" && models.length > 0;
  const selectedModel = model.trim();
  const missingModel =
    hasModelList && selectedModel !== "" && !models.includes(selectedModel)
      ? selectedModel
      : "";
  const probeFailed = probeState === "failed" || probeState === "unsupported";
  const modeLabel =
    settings.asr.mode === "local"
      ? t("settings.asr.modeLocal")
      : settings.asr.mode === "remote"
        ? t("settings.asr.modeRemote")
        : t("settings.asr.modeNotConfigured");
  const sourceLabel =
    settings.asr.source === "database"
      ? t("settings.asr.sourceDatabase")
      : settings.asr.source === "environment"
        ? t("settings.asr.sourceEnvironment")
        : t("settings.asr.sourceNone");
  const probeMessage =
    probeError === "asr_probe_unauthorized"
      ? t("settings.asr.probeUnauthorized")
      : t("settings.asr.probeFailed");

  const resetProbe = () => {
    if (probeState !== "idle" || models.length > 0 || probeError !== null) {
      setProbeState("idle");
      setModels([]);
      setProbeError(null);
      setShowInstructions(false);
    }
  };

  const checkConnection = async () => {
    const endpoint = baseUrl.trim();
    if (!endpoint) {
      return;
    }
    setProbeState("checking");
    setProbeError(null);
    setShowInstructions(false);
    try {
      const fetched = await probeAsrModels({
        baseUrl: endpoint,
        apiKey: apiKey.trim() ? apiKey : null,
      });
      setModels(fetched);
      if (fetched.length === 0) {
        setProbeState("unsupported");
        return;
      }
      setProbeState("ok");
      setModel((current) => {
        if (current.trim()) {
          return current;
        }
        return savedModel || fetched[0] || "";
      });
    } catch (error) {
      const code = errorCodeFrom(error);
      setProbeState(
        code === "asr_probe_unsupported" ? "unsupported" : "failed",
      );
      setProbeError(code);
    }
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setSaved(false);
    const languageValue =
      language === OTHER_LANGUAGE ? customLanguage.trim() : language;
    const input: AsrSettingsInput = {
      provider:
        settings.asr.provider !== LOCAL_PROVIDER
          ? settings.asr.provider || API_PROVIDER
          : API_PROVIDER,
      baseUrl: baseUrl.trim() ? baseUrl.trim() : null,
      model: model.trim() ? model.trim() : null,
      language: languageValue ? languageValue : null,
      apiKey: apiKey.trim() ? apiKey : null,
      clearApiKey: false,
      consent,
    };
    if (await saveAsr(input)) {
      setApiKey("");
      setSaved(true);
    }
  };

  const localSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setSaved(false);
    const languageValue =
      language === OTHER_LANGUAGE ? customLanguage.trim() : language;
    if (
      await saveAsr({
        provider: LOCAL_PROVIDER,
        baseUrl: null,
        model:
          settings.asr.provider === LOCAL_PROVIDER ? settings.asr.model : null,
        language: languageValue ? languageValue : null,
        apiKey: null,
        clearApiKey: false,
        consent: false,
      })
    ) {
      setSaved(true);
    }
  };

  const modeToggle = (
    <label className="flex flex-col gap-1 text-sm">
      <span className="font-medium">{t("settings.asr.modeLabel")}</span>
      <select
        className="rounded-md border border-input bg-background px-3 py-2"
        value={provider}
        onChange={(event) => setProvider(event.target.value)}
      >
        <option value={LOCAL_PROVIDER}>{t("settings.asr.localProvider")}</option>
        <option value={API_PROVIDER}>{t("settings.asr.apiProvider")}</option>
      </select>
    </label>
  );

  if (local) {
    return (
      <form className="flex flex-col gap-4" onSubmit={(event) => void localSubmit(event)}>
        {modeToggle}
        <p className="text-sm text-muted-foreground">
          {t("settings.localAsr.hint")}
        </p>
        <LocalWhisperSection settings={settings} />
        {settings.asr.error ? (
          <p role="alert" className="text-sm text-status-danger">
            {t(`errors.${settings.asr.error}`, {
              defaultValue: t("errors.asr_engine_failed"),
            })}
          </p>
        ) : null}
        <label className="flex flex-col gap-1 text-sm">
          <span className="font-medium">{t("settings.asr.language")}</span>
          <select
            className="rounded-md border border-input bg-background px-3 py-2"
            value={language}
            onChange={(event) => setLanguage(event.target.value)}
          >
            <option value="">{t("settings.asr.languageAuto")}</option>
            {LANGUAGE_CODES.map((code) => (
              <option key={code} value={code}>
                {languageName(code, i18n.language)}
              </option>
            ))}
            <option value={OTHER_LANGUAGE}>
              {t("settings.asr.languageOther")}
            </option>
          </select>
        </label>
        {language === OTHER_LANGUAGE ? (
          <label className="flex flex-col gap-1 text-sm">
            <span className="font-medium">{t("settings.asr.languageCustom")}</span>
            <input
              className="rounded-md border border-input bg-background px-3 py-2 font-mono text-xs"
              value={customLanguage}
              onChange={(event) => setCustomLanguage(event.target.value)}
              placeholder="ru"
              maxLength={16}
            />
          </label>
        ) : null}
        <div className="flex items-center gap-3">
          <Button type="submit" disabled={busy}>
            {busy ? t("actions.saving") : t("actions.save")}
          </Button>
          {saved ? (
            <span role="status" className="text-sm text-status-success">
              {t("settings.saved")}
            </span>
          ) : null}
        </div>
      </form>
    );
  }

  return (
    <form className="flex flex-col gap-4" onSubmit={(event) => void submit(event)}>
      {modeToggle}
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="flex flex-col gap-1 text-sm">
          <span className="font-medium">{t("settings.asr.provider")}</span>
          <span className="rounded-md border border-input bg-muted px-3 py-2 text-muted-foreground">
            {t("settings.asr.providerFixed")}
          </span>
        </div>
        <div className="flex flex-col gap-1 text-sm">
          <span className="font-medium">{t("settings.asr.model")}</span>
          <span className="text-xs text-muted-foreground">
            {hasModelList
              ? t("settings.asr.modelListHint")
              : t("settings.asr.manualModelHint")}
          </span>
        </div>
      </div>

      <div className="flex flex-col gap-1 text-sm">
        <label className="flex flex-col gap-1">
          <span className="font-medium">{t("settings.asr.baseUrl")}</span>
          <input
            className="rounded-md border border-input bg-background px-3 py-2 font-mono text-xs"
            value={baseUrl}
            onChange={(event) => {
              setBaseUrl(event.target.value);
              resetProbe();
            }}
            placeholder="http://127.0.0.1:8000/v1"
            maxLength={2048}
          />
        </label>
        <span className="text-xs text-muted-foreground">
          {t("settings.asr.baseUrlHint")}
        </span>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={busy || probeState === "checking" || !baseUrl.trim()}
            onClick={() => void checkConnection()}
          >
            {probeState === "checking"
              ? t("settings.asr.checking")
              : t("settings.asr.checkConnection")}
          </Button>
          {probeState === "checking" ? (
            <span role="status" className="text-xs text-muted-foreground">
              {t("settings.asr.checking")}
            </span>
          ) : null}
          {probeState === "ok" ? (
            <span role="status" className="text-xs text-status-success">
              {t("settings.asr.connected", { count: models.length })}
            </span>
          ) : null}
        </div>
      </div>

      <div className="flex flex-col gap-1 text-sm">
        {hasModelList ? (
          <label className="flex flex-col gap-1">
            <span className="font-medium">{t("settings.asr.model")}</span>
            <select
              className="rounded-md border border-input bg-background px-3 py-2"
              value={model}
              onChange={(event) => setModel(event.target.value)}
            >
              {missingModel ? (
                <option value={missingModel}>
                  {`${missingModel} (${t("settings.asr.savedModelMissing")})`}
                </option>
              ) : null}
              {models.map((option) => (
                <option key={option} value={option}>
                  {option}
                </option>
              ))}
            </select>
          </label>
        ) : (
          <label className="flex flex-col gap-1">
            <span className="font-medium">{t("settings.asr.manualModel")}</span>
            <input
              className="rounded-md border border-input bg-background px-3 py-2"
              value={model}
              onChange={(event) => setModel(event.target.value)}
              placeholder="whisper-1"
              maxLength={128}
            />
          </label>
        )}
        {missingModel ? (
          <span className="text-xs text-status-warning">
            {missingModel === savedModel
              ? t("settings.asr.savedModelMissingHint", { model: missingModel })
              : t("settings.asr.manualModelMissingHint", {
                  model: missingModel,
                })}
          </span>
        ) : null}
      </div>

      {probeFailed ? (
        <div
          role="alert"
          className="flex flex-col gap-2 rounded-lg border border-status-danger-border bg-status-danger-soft p-3 text-sm text-status-danger"
        >
          <p>
            {probeState === "unsupported"
              ? t("settings.asr.probeUnsupported")
              : probeMessage}
          </p>
          {probeError && probeState === "failed" ? (
            <p className="text-xs">{t(`errors.${probeError}`)}</p>
          ) : null}
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={busy || !baseUrl.trim()}
              onClick={() => void checkConnection()}
            >
              {t("settings.asr.retry")}
            </Button>
            <button
              type="button"
              className="text-xs underline"
              onClick={() => setShowInstructions((visible) => !visible)}
            >
              {t("settings.asr.instructions.title")}
            </button>
          </div>
          {showInstructions ? (
            <ol className="list-decimal space-y-1 pl-5 text-xs">
              <li>{t("settings.asr.instructions.localServer")}</li>
              <li>{t("settings.asr.instructions.urlPath")}</li>
              <li>{t("settings.asr.instructions.auth")}</li>
              <li>{t("settings.asr.instructions.noModels")}</li>
            </ol>
          ) : null}
        </div>
      ) : null}

      <div className="grid gap-3 sm:grid-cols-2">
        <div className="flex flex-col gap-1 text-sm">
          <label className="flex flex-col gap-1">
            <span className="font-medium">{t("settings.asr.language")}</span>
            <select
              className="rounded-md border border-input bg-background px-3 py-2"
              value={language}
              onChange={(event) => setLanguage(event.target.value)}
            >
              <option value="">{t("settings.asr.languageAuto")}</option>
              {LANGUAGE_CODES.map((code) => (
                <option key={code} value={code}>
                  {languageName(code, i18n.language)}
                </option>
              ))}
              <option value={OTHER_LANGUAGE}>
                {t("settings.asr.languageOther")}
              </option>
            </select>
          </label>
          {language === OTHER_LANGUAGE ? (
            <label className="flex flex-col gap-1">
              <span className="font-medium">
                {t("settings.asr.languageCustom")}
              </span>
              <input
                className="rounded-md border border-input bg-background px-3 py-2 font-mono text-xs"
                value={customLanguage}
                onChange={(event) => setCustomLanguage(event.target.value)}
                placeholder="ru"
                maxLength={16}
              />
            </label>
          ) : null}
        </div>
        <label className="flex flex-col gap-1 text-sm">
          <span className="font-medium">{t("settings.asr.apiKey")}</span>
          <input
            className="rounded-md border border-input bg-background px-3 py-2"
            type="password"
            value={apiKey}
            onChange={(event) => setApiKey(event.target.value)}
            placeholder={
              settings.asr.apiKeySet
                ? t("settings.asr.apiKeyStored")
                : t("settings.asr.apiKeyPlaceholder")
            }
            autoComplete="new-password"
          />
        </label>
      </div>

      {settings.asr.apiKeySet ? (
        <div className="flex flex-wrap items-center gap-3 text-sm">
          <span className="font-medium text-status-success">
            {t("settings.asr.apiKeyStored")}
          </span>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={busy}
            onClick={() => setClearKeyOpen(true)}
          >
            {t("settings.asr.clearKey")}
          </Button>
        </div>
      ) : null}

      {clearKeyOpen ? (
        <Modal
          labelledBy="clear-key-title"
          busy={busy}
          onClose={() => setClearKeyOpen(false)}
        >
          <h2 id="clear-key-title" className="text-lg font-semibold">
            {t("settings.asr.clearKeyTitle")}
          </h2>
          <p className="text-sm text-muted-foreground">
            {t("settings.asr.clearKeyHint")}
          </p>
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={() => setClearKeyOpen(false)}
            >
              {t("actions.cancelDialog")}
            </Button>
            <Button
              type="button"
              variant="destructive"
              disabled={busy}
              onClick={async () => {
                if (await clearApiKey()) {
                  setClearKeyOpen(false);
                  setApiKey("");
                }
              }}
            >
              {t("settings.asr.clearKeyConfirm")}
            </Button>
          </div>
        </Modal>
      ) : null}

      <div className="rounded-lg border border-status-info-border bg-status-info-soft p-3 text-xs text-status-info">
        <p>{t("settings.asr.remoteProbeNotice")}</p>
      </div>

      {remote ? (
        <div className="flex flex-col gap-2 rounded-lg border border-status-warning-border bg-status-warning-soft p-3 text-sm text-status-warning">
          <p>{t("settings.asr.remoteWarning")}</p>
          <label className="flex items-start gap-2">
            <input
              type="checkbox"
              checked={consent}
              onChange={(event) => setConsent(event.target.checked)}
            />
            <span>{t("settings.asr.consent")}</span>
          </label>
        </div>
      ) : null}

      <div className="flex flex-wrap items-center gap-3 text-xs text-muted-foreground">
        <span>{t("settings.asr.mode", { mode: modeLabel })}</span>
        <span>{t("settings.asr.source", { source: sourceLabel })}</span>
      </div>

      {settings.asr.error ? (
        <p role="alert" className="text-sm text-status-danger">
          {t(`errors.${settings.asr.error}`, {
            defaultValue: t("errors.asr_build_failed"),
          })}
        </p>
      ) : null}

      <div className="flex items-center gap-3">
        <Button type="submit" disabled={busy}>
          {busy ? t("actions.saving") : t("actions.save")}
        </Button>
        {saved ? (
          <span role="status" className="text-sm text-status-success">
            {t("settings.saved")}
          </span>
        ) : null}
      </div>
    </form>
  );
}
