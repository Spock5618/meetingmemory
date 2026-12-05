import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { searchPeople } from "./api";
import type { PersonMatchView } from "./types";

interface SpeakerSearchProps {
  meetingId: string;
  localLabel: string;
  disabled: boolean;
  onSelect: (personId: string) => void;
}

const DEBOUNCE_MS = 250;

export function SpeakerSearch({
  meetingId,
  localLabel,
  disabled,
  onSelect,
}: SpeakerSearchProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [result, setResult] = useState<{
    query: string;
    items: PersonMatchView[];
  }>({ query: "", items: [] });
  const token = useRef(0);

  useEffect(() => {
    const trimmed = query.trim();
    const current = ++token.current;
    if (trimmed.length < 2) {
      return;
    }
    const timer = window.setTimeout(async () => {
      try {
        const matches = await searchPeople(meetingId, localLabel, trimmed);
        if (current === token.current) {
          setResult({ query: trimmed, items: matches });
        }
      } catch {
        if (current === token.current) {
          setResult({ query: trimmed, items: [] });
        }
      }
    }, DEBOUNCE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [query, meetingId, localLabel]);

  const trimmed = query.trim();
  const searching = trimmed.length >= 2 && result.query !== trimmed;
  const results = result.query === trimmed ? result.items : [];

  return (
    <div className="flex flex-col gap-2">
      <label className="flex flex-col gap-1 text-sm">
        <span className="text-xs uppercase tracking-wide text-muted-foreground">
          {t("speakerReview.search")}
        </span>
        <input
          type="search"
          value={query}
          disabled={disabled}
          placeholder={t("speakerReview.searchPlaceholder")}
          onChange={(event) => setQuery(event.target.value)}
          className="rounded-md border px-2 py-1 text-sm"
        />
      </label>
      {searching ? (
        <p className="text-xs text-muted-foreground">
          {t("speakerReview.searching")}
        </p>
      ) : null}
      {!searching && trimmed.length >= 2 && results.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          {t("speakerReview.noResults")}
        </p>
      ) : null}
      {!searching && results.length > 0 ? (
        <ul className="flex flex-col gap-1">
          {results.map((match) => (
            <li key={match.personId}>
              <button
                type="button"
                disabled={disabled}
                onClick={() => onSelect(match.personId)}
                className="flex w-full items-center justify-between gap-2 rounded-md border px-2 py-1 text-left text-sm hover:bg-muted/70 disabled:opacity-60"
              >
                <span>{match.name ?? match.personId}</span>
                <span className="text-xs text-muted-foreground">
                  {Math.round(match.score * 100)}%
                </span>
              </button>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}
