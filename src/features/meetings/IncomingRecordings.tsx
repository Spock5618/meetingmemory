import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";

import { Button } from "@/components/ui/button";
import type { Language } from "@/i18n";

import { formatDate } from "./format";
import { useMeetingsStore } from "./useMeetingsStore";

function formatSize(bytes: number, language: Language, t: TFunction): string {
  if (bytes >= 1024 * 1024) {
    const value = new Intl.NumberFormat(language, {
      maximumFractionDigits: 1,
    }).format(bytes / (1024 * 1024));
    return t("meetings.incoming.sizeMb", { value });
  }
  const value = new Intl.NumberFormat(language).format(
    Math.max(1, Math.round(bytes / 1024)),
  );
  return t("meetings.incoming.sizeKb", { value });
}

export function IncomingRecordings() {
  const { t, i18n } = useTranslation();
  const language: Language = i18n.language === "ru" ? "ru" : "en";
  const incoming = useMeetingsStore((state) => state.incoming);
  const incomingBusy = useMeetingsStore((state) => state.incomingBusy);
  const incomingLoading = useMeetingsStore((state) => state.incomingLoading);
  const scanIncoming = useMeetingsStore((state) => state.scanIncoming);
  const recognizeIncoming = useMeetingsStore((state) => state.recognizeIncoming);
  const addIncoming = useMeetingsStore((state) => state.addIncoming);
  const ignoreIncoming = useMeetingsStore((state) => state.ignoreIncoming);

  if (incoming.length === 0) {
    return null;
  }

  const anyBusy = incomingBusy !== null;

  return (
    <section
      className="flex flex-col gap-2 rounded-lg border border-status-info-border bg-status-info-soft p-3"
      aria-label={t("meetings.incoming.title")}
    >
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold">
          {t("meetings.incoming.title")}{" "}
          <span className="font-normal text-muted-foreground">
            {t("meetings.incoming.count", { count: incoming.length })}
          </span>
        </h2>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={incomingLoading || anyBusy}
          onClick={() => void scanIncoming(false)}
        >
          {incomingLoading
            ? t("meetings.incoming.refreshing")
            : t("meetings.incoming.refresh")}
        </Button>
      </div>

      <ul className="flex flex-col gap-2">
        {incoming.map((candidate) => {
          const busy = incomingBusy === candidate.fingerprint;
          return (
            <li
              key={candidate.fingerprint}
              className="flex flex-col gap-2 rounded-md border border-border bg-background p-2"
            >
              <div className="flex flex-col gap-0.5">
                <span className="text-sm font-medium break-all">
                  {candidate.fileName}
                </span>
                <span className="text-xs text-muted-foreground">
                  {formatSize(candidate.sizeBytes, language, t)}
                  {" · "}
                  {formatDate(candidate.modifiedAt, language, t)}
                </span>
              </div>
              <div className="flex flex-wrap gap-2">
                <Button
                  type="button"
                  size="sm"
                  disabled={busy || anyBusy}
                  onClick={() => void recognizeIncoming(candidate)}
                >
                  {busy
                    ? t("meetings.incoming.importing")
                    : t("meetings.incoming.recognize")}
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={busy || anyBusy}
                  onClick={() => void addIncoming(candidate)}
                >
                  {t("meetings.incoming.add")}
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={busy || anyBusy}
                  onClick={() => void ignoreIncoming(candidate)}
                >
                  {t("meetings.incoming.skip")}
                </Button>
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
