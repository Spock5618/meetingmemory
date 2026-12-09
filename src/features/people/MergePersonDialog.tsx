import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import type { PersonListItem } from "./types";

interface MergePersonDialogProps {
  people: PersonListItem[];
  sourceId: string;
  busy: boolean;
  onConfirm: (targetId: string) => void;
  onClose: () => void;
}

function displayName(person: PersonListItem): string {
  return person.name ?? person.aliases[0] ?? person.id;
}

export function MergePersonDialog({
  people,
  sourceId,
  busy,
  onConfirm,
  onClose,
}: MergePersonDialogProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [targetId, setTargetId] = useState<string | null>(null);

  const needle = query.trim().toLowerCase();
  const candidates = people.filter(
    (person) =>
      person.id !== sourceId &&
      (needle.length === 0 ||
        person.name?.toLowerCase().includes(needle) ||
        person.aliases.some((alias) =>
          alias.toLowerCase().includes(needle),
        )),
  );
  const target = people.find((person) => person.id === targetId) ?? null;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={t("people.mergeTitle")}
      className="flex flex-col gap-3 rounded-lg border border-status-warning-border bg-status-warning-soft p-4"
    >
      <h3 className="text-lg font-semibold">{t("people.mergeTitle")}</h3>
      <p className="text-sm text-muted-foreground">{t("people.mergeHint")}</p>

      <label className="flex flex-col gap-1 text-sm">
        <span className="text-xs uppercase tracking-wide text-muted-foreground">
          {t("people.mergeSearch")}
        </span>
        <input
          type="search"
          value={query}
          placeholder={t("people.searchPlaceholder")}
          className="rounded-md border px-3 py-2 text-sm"
          onChange={(event) => setQuery(event.target.value)}
        />
      </label>

      {candidates.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {t("people.noResults")}
        </p>
      ) : (
        <ul className="flex max-h-48 flex-col gap-1 overflow-auto">
          {candidates.map((person) => (
            <li key={person.id}>
              <button
                type="button"
                aria-pressed={person.id === targetId}
                className={`flex w-full items-center justify-between gap-2 rounded-md border px-3 py-2 text-left text-sm ${
                  person.id === targetId ? "border-primary bg-card" : ""
                }`}
                onClick={() => setTargetId(person.id)}
              >
                <span>{displayName(person)}</span>
                <span className="text-xs text-muted-foreground">
                  {person.id}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}

      {target ? (
        <p className="text-sm">
          {t("people.mergeConfirm", { name: displayName(target) })}
        </p>
      ) : null}

      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          size="sm"
          disabled={busy || targetId === null}
          onClick={() => {
            if (targetId) {
              onConfirm(targetId);
            }
          }}
        >
          {t("people.mergeConfirmAction")}
        </Button>
        <Button
          type="button"
          size="sm"
          variant="ghost"
          disabled={busy}
          onClick={onClose}
        >
          {t("people.cancel")}
        </Button>
      </div>
    </div>
  );
}
