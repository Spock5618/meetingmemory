import { useTranslation } from "react-i18next";

import type { SettingsView } from "./types";

interface DiagnosticsSectionProps {
  settings: SettingsView;
}

export function DiagnosticsSection({ settings }: DiagnosticsSectionProps) {
  const { t } = useTranslation();
  const mode =
    settings.asr.mode === "local"
      ? t("settings.asr.modeLocal")
      : settings.asr.mode === "remote"
        ? t("settings.asr.modeRemote")
        : t("settings.asr.modeNotConfigured");

  const rows: Array<[string, string | number]> = [
    [t("settings.diagnostics.appVersion"), settings.diagnostics.appVersion],
    [t("settings.diagnostics.schemaVersion"), settings.diagnostics.schemaVersion],
    [t("settings.diagnostics.asrMode"), mode],
    [
      t("settings.diagnostics.activeModel"),
      settings.models.active ?? t("settings.models.none"),
    ],
    [t("settings.diagnostics.staleProfiles"), settings.diagnostics.staleProfiles],
    [t("settings.diagnostics.activeJobs"), settings.diagnostics.activeJobs],
  ];

  return (
    <section className="flex flex-col gap-3 rounded-xl border p-4">
      <h2 className="text-lg font-semibold">
        {t("settings.diagnostics.title")}
      </h2>
      <dl className="grid gap-2 text-sm sm:grid-cols-2">
        {rows.map(([label, value]) => (
          <div key={label} className="flex flex-col gap-0.5">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="font-mono text-xs">{value}</dd>
          </div>
        ))}
      </dl>
      <p className="text-xs text-muted-foreground">
        {t("settings.diagnostics.modelListNotStored")}
      </p>
    </section>
  );
}
