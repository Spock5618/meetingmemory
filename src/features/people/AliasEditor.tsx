import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

export const MAX_ALIASES = 32;
export const MAX_ALIAS_LENGTH = 200;

interface AliasEditorProps {
  aliases: string[];
  disabled?: boolean;
  onChange: (aliases: string[]) => void;
}

export function AliasEditor({
  aliases,
  disabled = false,
  onChange,
}: AliasEditorProps) {
  const { t } = useTranslation();
  const [value, setValue] = useState("");
  const [invalid, setInvalid] = useState(false);

  const addAlias = () => {
    const trimmed = value.trim();
    if (
      trimmed.length === 0 ||
      trimmed.length > MAX_ALIAS_LENGTH ||
      aliases.length >= MAX_ALIASES ||
      aliases.some((alias) => alias.toLowerCase() === trimmed.toLowerCase())
    ) {
      setInvalid(trimmed.length > 0);
      return;
    }
    onChange([...aliases, trimmed]);
    setValue("");
    setInvalid(false);
  };

  return (
    <div className="flex flex-col gap-2">
      <span className="text-xs uppercase tracking-wide text-muted-foreground">
        {t("people.aliases")}
      </span>
      <ul className="flex flex-wrap gap-2">
        {aliases.map((alias) => (
          <li
            key={alias}
            className="flex items-center gap-1 rounded-full border px-2 py-1 text-sm"
          >
            <span>{alias}</span>
            <button
              type="button"
              className="text-muted-foreground hover:text-foreground"
              disabled={disabled}
              aria-label={t("people.removeAlias", { alias })}
              onClick={() =>
                onChange(aliases.filter((entry) => entry !== alias))
              }
            >
              ×
            </button>
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap items-end gap-2">
        <label className="flex flex-col gap-1 text-sm">
          <span className="text-xs text-muted-foreground">
            {t("people.aliasLimit", {
              count: aliases.length,
              max: MAX_ALIASES,
            })}
          </span>
          <input
            type="text"
            value={value}
            maxLength={MAX_ALIAS_LENGTH}
            disabled={disabled || aliases.length >= MAX_ALIASES}
            placeholder={t("people.addAliasPlaceholder")}
            className="rounded-md border px-2 py-1 text-sm"
            onChange={(event) => {
              setValue(event.target.value);
              setInvalid(false);
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                addAlias();
              }
            }}
          />
        </label>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={
            disabled || aliases.length >= MAX_ALIASES || value.trim().length === 0
          }
          onClick={addAlias}
        >
          {t("people.addAlias")}
        </Button>
      </div>
      {invalid ? (
        <p className="text-xs text-status-danger" role="alert">
          {t("people.aliasInvalid")}
        </p>
      ) : null}
    </div>
  );
}
