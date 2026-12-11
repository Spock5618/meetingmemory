import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { speakerSummaryCounts } from "./display";
import type { SpeakerView } from "./types";

interface SpeakerSummaryProps {
  speakers: SpeakerView[];
  onOpenPeople: () => void;
}

/**
 * Compact replacement for the full cluster list at the top of a ready meeting.
 * Naming happens in the «Справочник голосов» section, so the card only links
 * there.
 */
export function SpeakerSummary({
  speakers,
  onOpenPeople,
}: SpeakerSummaryProps) {
  const { t } = useTranslation();
  const { found, unnamed, otherVoicesTurns } =
    speakerSummaryCounts(speakers);
  const empty = found === 0 && otherVoicesTurns === 0;

  return (
    <section
      className="flex flex-wrap items-center justify-between gap-3 rounded-lg border p-4"
      aria-labelledby="speaker-summary-title"
    >
      <div className="flex flex-col gap-1">
        <h3 id="speaker-summary-title" className="text-lg font-semibold">
          {t("meetings.speakers")}
        </h3>
        {empty ? (
          <p className="text-sm text-muted-foreground">
            {t("speakerSummary.empty")}
          </p>
        ) : (
          <p className="text-sm text-muted-foreground">
            {t("speakerSummary.found", { count: found })}
            {" · "}
            {unnamed === 0
              ? t("speakerSummary.allNamed")
              : t("speakerSummary.unnamed", { count: unnamed })}
          </p>
        )}
        {otherVoicesTurns > 0 ? (
          <p className="text-xs text-muted-foreground">
            {t("speakerReview.otherVoices", { count: otherVoicesTurns })}
          </p>
        ) : null}
      </div>
      {empty ? null : (
        <Button type="button" onClick={onOpenPeople}>
          {t("speakerSummary.openPeople")}
        </Button>
      )}
    </section>
  );
}
