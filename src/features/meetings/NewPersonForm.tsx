import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { ProfileEligibility } from "./types";

interface NewPersonFormProps {
  eligibility: ProfileEligibility;
  disabled: boolean;
  onCreate: (name: string | null) => void;
  onCancel: () => void;
}

function eligibilityKey(eligibility: ProfileEligibility): string {
  return `speakerReview.profile_${eligibility}`;
}

export function NewPersonForm({
  eligibility,
  disabled,
  onCreate,
  onCancel,
}: NewPersonFormProps) {
  const { t } = useTranslation();
  const [name, setName] = useState("");

  const submit = () => {
    const trimmed = name.trim();
    onCreate(trimmed.length > 0 ? trimmed : null);
  };

  return (
    <form
      className="flex flex-col gap-2 rounded-md border border-dashed p-3"
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      <label className="flex flex-col gap-1 text-sm">
        <span className="text-xs uppercase tracking-wide text-muted-foreground">
          {t("speakerReview.name")}
        </span>
        <input
          type="text"
          value={name}
          disabled={disabled}
          placeholder={t("speakerReview.namePlaceholder")}
          onChange={(event) => setName(event.target.value)}
          className="rounded-md border px-2 py-1 text-sm"
        />
      </label>
      <p className="text-xs text-muted-foreground">
        {t(eligibilityKey(eligibility))}
      </p>
      <div className="flex flex-wrap gap-2">
        <button
          type="submit"
          disabled={disabled}
          className="rounded-md bg-primary px-3 py-1 text-sm text-primary-foreground disabled:opacity-60"
        >
          {name.trim().length > 0
            ? t("speakerReview.create")
            : t("speakerReview.createWithoutName")}
        </button>
        <button
          type="button"
          disabled={disabled}
          onClick={onCancel}
          className="rounded-md border px-3 py-1 text-sm disabled:opacity-60"
        >
          {t("speakerReview.cancel")}
        </button>
      </div>
    </form>
  );
}
