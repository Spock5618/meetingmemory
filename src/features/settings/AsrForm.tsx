import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import type { AsrSettingsInput, SettingsView } from "./types";
import { useSettingsStore } from "./useSettingsStore";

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

interface AsrFormProps {
  settings: SettingsView;
}

export function AsrForm({ settings }: AsrFormProps) {
  const { t } = useTranslation();
  const busy = useSettingsStore((state) => state.busy);
  const saveAsr = useSettingsStore((state) => state.saveAsr);
  const clearApiKey = useSettingsStore((state) => state.clearApiKey);

  const [provider, setProvider] = useState(settings.asr.provider);
  const [baseUrl, setBaseUrl] = useState(settings.asr.baseUrl ?? "");
  const [model, setModel] = useState(settings.asr.model ?? "");
  const [language, setLanguage] = useState(settings.asr.language ?? "");
  const [apiKey, setApiKey] = useState("");
  const [consent, setConsent] = useState(settings.asr.consentGiven);
  const [saved, setSaved] = useState(false);

  const remote = isRemoteEndpoint(baseUrl);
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

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setSaved(false);
    const input: AsrSettingsInput = {
      provider,
      baseUrl: baseUrl.trim() ? baseUrl.trim() : null,
      model: model.trim() ? model.trim() : null,
      language: language.trim() ? language.trim() : null,
      apiKey: apiKey.trim() ? apiKey : null,
      clearApiKey: false,
      consent,
    };
    if (await saveAsr(input)) {
      setApiKey("");
      setSaved(true);
    }
  };

  return (
    <form className="flex flex-col gap-4" onSubmit={(event) => void submit(event)}>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="flex flex-col gap-1 text-sm">
          <span className="font-medium">{t("settings.asr.provider")}</span>
          <input
            className="rounded-md border border-input bg-background px-3 py-2"
            value={provider}
            onChange={(event) => setProvider(event.target.value)}
            maxLength={64}
          />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span className="font-medium">{t("settings.asr.model")}</span>
          <input
            className="rounded-md border border-input bg-background px-3 py-2"
            value={model}
            onChange={(event) => setModel(event.target.value)}
            placeholder="whisper-1"
            maxLength={128}
          />
        </label>
      </div>

      <label className="flex flex-col gap-1 text-sm">
        <span className="font-medium">{t("settings.asr.baseUrl")}</span>
        <input
          className="rounded-md border border-input bg-background px-3 py-2 font-mono text-xs"
          value={baseUrl}
          onChange={(event) => setBaseUrl(event.target.value)}
          placeholder="http://127.0.0.1:8000/v1"
          maxLength={2048}
        />
        <span className="text-xs text-muted-foreground">
          {t("settings.asr.baseUrlHint")}
        </span>
      </label>

      <div className="grid gap-3 sm:grid-cols-2">
        <label className="flex flex-col gap-1 text-sm">
          <span className="font-medium">{t("settings.asr.language")}</span>
          <input
            className="rounded-md border border-input bg-background px-3 py-2"
            value={language}
            onChange={(event) => setLanguage(event.target.value)}
            placeholder={t("settings.asr.languagePlaceholder")}
            maxLength={16}
          />
        </label>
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
          <span className="font-medium text-emerald-700">
            {t("settings.asr.apiKeyStored")}
          </span>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={busy}
            onClick={() => void clearApiKey()}
          >
            {t("settings.asr.clearKey")}
          </Button>
        </div>
      ) : null}

      {remote ? (
        <div className="flex flex-col gap-2 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900">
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
        <p role="alert" className="text-sm text-rose-700">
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
          <span role="status" className="text-sm text-emerald-700">
            {t("settings.saved")}
          </span>
        ) : null}
      </div>
    </form>
  );
}
