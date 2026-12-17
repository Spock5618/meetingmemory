import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { UpdaterSection } from "@/features/updates/UpdaterSection";

import { AppearanceSection } from "./AppearanceSection";
import { AsrForm } from "./AsrForm";
import { DiagnosticsSection } from "./DiagnosticsSection";
import { ExportSection } from "./ExportSection";
import { IdentitySection } from "./IdentitySection";
import { ImportFolderSection } from "./ImportFolderSection";
import { ModelsSection } from "./ModelsSection";
import { RetentionSection } from "./RetentionSection";
import { useSettingsStore } from "./useSettingsStore";

export function SettingsScreen() {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const loading = useSettingsStore((state) => state.loading);
  const error = useSettingsStore((state) => state.error);
  const loadSettings = useSettingsStore((state) => state.loadSettings);
  const clearError = useSettingsStore((state) => state.clearError);

  useEffect(() => {
    if (!settings) {
      void loadSettings();
    }
  }, [loadSettings, settings]);

  if (loading && !settings) {
    return <p className="text-sm text-muted-foreground">{t("settings.loading")}</p>;
  }

  if (!settings) {
    return (
      <div className="flex flex-col items-start gap-3">
        <p role="alert" className="text-sm text-status-danger">
          {t("settings.loadError")}
        </p>
        <Button type="button" variant="outline" onClick={() => void loadSettings()}>
          {t("actions.refresh")}
        </Button>
      </div>
    );
  }

  return (
    <section className="flex flex-col gap-5">
      <div>
        <h1 className="text-3xl font-semibold tracking-tight">
          {t("settings.title")}
        </h1>
        <p className="text-sm text-muted-foreground">{t("settings.hint")}</p>
      </div>

      {error ? (
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-status-danger-border bg-status-danger-soft p-3 text-sm text-status-danger"
        >
          <p>{t(`errors.${error}`)}</p>
          <Button type="button" size="sm" variant="ghost" onClick={clearError}>
            {t("actions.dismiss")}
          </Button>
        </div>
      ) : null}

      <AppearanceSection />

      <section className="flex flex-col gap-4 rounded-xl border p-4">
        <div>
          <h2 className="text-lg font-semibold">{t("settings.asr.title")}</h2>
          <p className="text-sm text-muted-foreground">
            {t("settings.asr.hint")}
          </p>
        </div>
        <AsrForm settings={settings} />
      </section>

      <RetentionSection settings={settings} />
      <ExportSection settings={settings} />
      <ImportFolderSection settings={settings} />
      <ModelsSection settings={settings} />
      <IdentitySection settings={settings} />
      <DiagnosticsSection settings={settings} />
      <UpdaterSection settings={settings} />
    </section>
  );
}
