import { useTranslation } from "react-i18next";

import type { PersonListItem } from "./types";

interface PeopleListProps {
  people: PersonListItem[];
  selectedId: string | null;
  query: string;
  loading: boolean;
  onQuery: (query: string) => void;
  onSelect: (personId: string) => void;
}

export function PeopleList({
  people,
  selectedId,
  query,
  loading,
  onQuery,
  onSelect,
}: PeopleListProps) {
  const { t } = useTranslation();

  return (
    <div className="flex flex-col gap-3">
      <label className="flex flex-col gap-1 text-sm">
        <span className="text-xs uppercase tracking-wide text-muted-foreground">
          {t("people.search")}
        </span>
        <input
          type="search"
          value={query}
          placeholder={t("people.searchPlaceholder")}
          className="rounded-md border px-3 py-2 text-sm"
          onChange={(event) => onQuery(event.target.value)}
        />
      </label>

      {people.length === 0 ? (
        <p className="rounded-lg border border-dashed p-4 text-sm text-muted-foreground">
          {loading
            ? t("people.loading")
            : query.trim().length > 0
              ? t("people.noResults")
              : t("people.emptyBody")}
        </p>
      ) : (
        <ul
          className="flex flex-col gap-2"
          aria-label={t("people.listLabel")}
        >
          {people.map((person) => {
            const displayName =
              person.name ?? person.aliases[0] ?? person.id;
            const selected = person.id === selectedId;
            return (
              <li key={person.id}>
                <button
                  type="button"
                  aria-pressed={selected}
                  className={`flex w-full flex-col gap-1 rounded-lg border p-3 text-left ${
                    selected ? "border-primary bg-muted/50" : ""
                  }`}
                  onClick={() => onSelect(person.id)}
                >
                  <span className="flex items-center gap-2">
                    <span
                      aria-hidden="true"
                      className="h-2.5 w-2.5 rounded-full bg-muted-foreground/40"
                      style={
                        person.color
                          ? { backgroundColor: person.color }
                          : undefined
                      }
                    />
                    <span className="font-medium">{displayName}</span>
                  </span>
                  {person.name && person.aliases.length > 0 ? (
                    <span className="text-xs text-muted-foreground">
                      {person.aliases.join(" · ")}
                    </span>
                  ) : null}
                  <span className="flex flex-wrap gap-3 text-xs text-muted-foreground">
                    <span>
                      {t("people.activeProfilesCount", {
                        count: person.activeProfiles,
                      })}
                    </span>
                    <span>
                      {t("people.meetingsCount", { count: person.meetings })}
                    </span>
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
