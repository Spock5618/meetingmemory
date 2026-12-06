import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { formatDuration, formatTimestamp } from "./format";
import type { SpeakerView } from "./types";

interface OtherVoicesRowProps {
  speaker: SpeakerView;
  audioAvailable: boolean;
  busy: boolean;
  blocked: boolean;
  onPlayExcerpt: (startMs: number, endMs: number) => void;
}

/**
 * One summary row for `SPK_UNKNOWN`: short, noisy or mixed fragments that did
 * not pass the speech gate. They are not offered for naming or profile
 * creation; only playback is available.
 */
export function OtherVoicesRow({
  speaker,
  audioAvailable,
  busy,
  blocked,
  onPlayExcerpt,
}: OtherVoicesRowProps) {
  const { t } = useTranslation();
  const turns = speaker.turns.length;
  if (turns === 0) {
    return null;
  }

  const title = t("speakerReview.otherVoices", { count: turns });
  const disabled = blocked || busy;

  return (
    <li
      className="flex flex-col gap-2 rounded-lg border border-dashed p-3"
      aria-label={title}
    >
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <span className="font-medium">{title}</span>
        <span className="text-xs text-muted-foreground">
          {t("speakerReview.speech", {
            duration: formatDuration(speaker.speechMs, t),
          })}
        </span>
      </div>
      <p className="text-sm text-muted-foreground">
        {t("speakerReview.otherVoicesHint")}
      </p>
      {speaker.excerpt ? (
        audioAvailable ? (
          <div>
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={disabled}
              aria-label={t("speakerReview.playExcerptAt", {
                start: formatTimestamp(speaker.excerpt.startMs),
                end: formatTimestamp(speaker.excerpt.endMs),
              })}
              onClick={() =>
                onPlayExcerpt(
                  speaker.excerpt?.startMs ?? 0,
                  speaker.excerpt?.endMs ?? 0,
                )
              }
            >
              {t("speakerReview.playExcerpt")}
            </Button>
          </div>
        ) : (
          <p className="text-xs text-muted-foreground" role="note">
            {t("speakerReview.audioDeleted")}
          </p>
        )
      ) : null}
    </li>
  );
}
