import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import {
  DEFAULT_IDENTITY_SETTINGS,
  type IdentitySettingsView,
  type SettingsView,
} from "./types";
import { useSettingsStore } from "./useSettingsStore";

interface Field {
  key: keyof IdentitySettingsView;
  label: string;
  step: string;
}

const FIELDS: Field[] = [
  { key: "scoreAuto", label: "settings.identity.scoreAuto", step: "0.01" },
  { key: "marginAuto", label: "settings.identity.marginAuto", step: "0.01" },
  { key: "scoreReview", label: "settings.identity.scoreReview", step: "0.01" },
  {
    key: "minSpeechAutoMs",
    label: "settings.identity.minSpeechAuto",
    step: "1000",
  },
  {
    key: "minSpeechProfileMs",
    label: "settings.identity.minSpeechProfile",
    step: "1000",
  },
  {
    key: "minSpeechMatchMs",
    label: "settings.identity.minSpeechMatch",
    step: "1000",
  },
  {
    key: "qualityProfileMin",
    label: "settings.identity.qualityProfile",
    step: "0.01",
  },
  {
    key: "qualityAutoMin",
    label: "settings.identity.qualityAuto",
    step: "0.01",
  },
  {
    key: "maxProfilesPerPerson",
    label: "settings.identity.maxProfiles",
    step: "1",
  },
  { key: "topCandidates", label: "settings.identity.topCandidates", step: "1" },
];

interface IdentitySectionProps {
  settings: SettingsView;
}

export function IdentitySection({ settings }: IdentitySectionProps) {
  const { t } = useTranslation();
  const busy = useSettingsStore((state) => state.busy);
  const saveIdentity = useSettingsStore((state) => state.saveIdentity);
  const [form, setForm] = useState<IdentitySettingsView>(settings.identity);
  const [saved, setSaved] = useState(false);

  const update = (key: keyof IdentitySettingsView, raw: string) => {
    const value = Number(raw);
    if (!Number.isFinite(value)) {
      return;
    }
    setSaved(false);
    setForm((previous) => ({ ...previous, [key]: value }));
  };

  return (
    <section className="flex flex-col gap-4 rounded-xl border p-4">
      <div>
        <h2 className="text-lg font-semibold">{t("settings.identity.title")}</h2>
        <p className="text-sm text-muted-foreground">
          {t("settings.identity.hint")}
        </p>
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        {FIELDS.map((field) => (
          <label key={field.key} className="flex flex-col gap-1 text-sm">
            <span className="font-medium">{t(field.label)}</span>
            <input
              className="rounded-md border border-input bg-background px-3 py-2"
              type="number"
              step={field.step}
              value={form[field.key]}
              onChange={(event) => update(field.key, event.target.value)}
            />
          </label>
        ))}
      </div>

      <div className="flex flex-wrap items-center gap-3">
        <Button
          type="button"
          disabled={busy}
          onClick={() => void saveIdentity(form).then(setSaved)}
        >
          {t("actions.save")}
        </Button>
        <Button
          type="button"
          variant="outline"
          onClick={() => {
            setForm(DEFAULT_IDENTITY_SETTINGS);
            setSaved(false);
          }}
        >
          {t("settings.identity.resetDefaults")}
        </Button>
        {saved ? (
          <span role="status" className="text-sm text-status-success">
            {t("settings.saved")}
          </span>
        ) : null}
      </div>
    </section>
  );
}
