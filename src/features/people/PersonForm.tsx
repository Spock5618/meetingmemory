import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { AliasEditor } from "./AliasEditor";
import type { PersonUpdateInput, PersonView } from "./types";

const MAX_NAME_LENGTH = 200;
const MAX_NOTES_LENGTH = 4_000;

interface PersonFormProps {
  person: PersonView;
  busy: boolean;
  onSubmit: (input: PersonUpdateInput) => void;
  onCancel: () => void;
}

export function PersonForm({
  person,
  busy,
  onSubmit,
  onCancel,
}: PersonFormProps) {
  const { t } = useTranslation();
  const [name, setName] = useState(person.name ?? "");
  const [aliases, setAliases] = useState(person.aliases);
  const [notes, setNotes] = useState(person.notes ?? "");
  const [color, setColor] = useState<string | null>(person.color);

  return (
    <form
      className="flex flex-col gap-3 rounded-lg border p-3"
      onSubmit={(event) => {
        event.preventDefault();
        const trimmedName = name.trim();
        const trimmedNotes = notes.trim();
        onSubmit({
          name: trimmedName.length > 0 ? trimmedName : null,
          aliases,
          notes: trimmedNotes.length > 0 ? trimmedNotes : null,
          color,
        });
      }}
    >
      <label className="flex flex-col gap-1 text-sm">
        <span className="text-xs uppercase tracking-wide text-muted-foreground">
          {t("people.name")}
        </span>
        <input
          type="text"
          value={name}
          maxLength={MAX_NAME_LENGTH}
          disabled={busy}
          placeholder={t("people.namePlaceholder")}
          className="rounded-md border px-2 py-1 text-sm"
          onChange={(event) => setName(event.target.value)}
        />
      </label>

      <AliasEditor aliases={aliases} disabled={busy} onChange={setAliases} />

      <label className="flex flex-col gap-1 text-sm">
        <span className="text-xs uppercase tracking-wide text-muted-foreground">
          {t("people.notes")}
        </span>
        <textarea
          value={notes}
          maxLength={MAX_NOTES_LENGTH}
          disabled={busy}
          rows={4}
          placeholder={t("people.notesPlaceholder")}
          className="rounded-md border px-2 py-1 text-sm"
          onChange={(event) => setNotes(event.target.value)}
        />
      </label>

      <div className="flex flex-wrap items-end gap-2">
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-xs uppercase tracking-wide text-muted-foreground">
            {t("people.color")}
          </span>
          <input
            type="color"
            value={color ?? "#64748b"}
            disabled={busy}
            aria-label={t("people.color")}
            className="h-8 w-12 rounded border"
            onChange={(event) => setColor(event.target.value.toUpperCase())}
          />
        </label>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={busy}
          onClick={() => setColor(null)}
        >
          {t("people.noColor")}
        </Button>
      </div>

      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" disabled={busy}>
          {t("people.save")}
        </Button>
        <Button
          type="button"
          size="sm"
          variant="ghost"
          disabled={busy}
          onClick={onCancel}
        >
          {t("people.cancel")}
        </Button>
      </div>
    </form>
  );
}
