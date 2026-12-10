import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";

import { formatTimestamp } from "./format";
import type { SegmentView } from "./types";

interface TranscriptListProps {
  segments: SegmentView[];
  activeIndex: number;
  onPlay: (positionMs: number) => void;
}

export function TranscriptList({
  segments,
  activeIndex,
  onPlay,
}: TranscriptListProps) {
  const { t } = useTranslation();

  return (
    <ol className="flex flex-col gap-1" aria-label={t("meetings.transcript")}>
      {segments.map((segment, index) => {
        const active = index === activeIndex;
        return (
          <li key={`${segment.startMs}-${segment.endMs}-${index}`}>
            <button
              type="button"
              onClick={() => onPlay(segment.startMs)}
              aria-current={active ? "true" : undefined}
              aria-label={t("audio.playFrom", {
                time: formatTimestamp(segment.startMs),
              })}
              className={[
                "grid w-full grid-cols-[auto_1fr] gap-x-3 rounded-md px-2 py-2 text-left text-sm transition-colors",
                active ? "bg-primary/10" : "hover:bg-muted/70",
              ].join(" ")}
            >
              <span className="text-xs tabular-nums text-muted-foreground">
                {formatTimestamp(segment.startMs)}
              </span>
              <span className="flex flex-col gap-0.5">
                <span className="text-xs font-medium text-muted-foreground">
                  {speakerHeader(segment, t)}
                </span>
                {segment.text ? <span>{segment.text}</span> : null}
              </span>
            </button>
          </li>
        );
      })}
    </ol>
  );
}

function speakerHeader(
  segment: SegmentView,
  t: TFunction,
): string {
  if (segment.status === "unintelligible") {
    return t("meetings.unintelligible");
  }

  let belowThreshold = false;
  const names = segment.speakers
    .map((speaker) => {
      const name = speaker.name ?? speaker.personId;
      if (!name) {
        return null;
      }
      belowThreshold ||= speaker.belowThreshold;
      const similarity =
        speaker.similarity === null
          ? ""
          : ` · ${t("meetings.similarity", {
              value: speaker.similarity.toFixed(2),
            })}`;
      return `${name}${similarity}`;
    })
    .filter((value): value is string => value !== null);

  if (names.length === 0) {
    const best = segment.speakers.reduce<number | null>((value, speaker) => {
      if (speaker.similarity === null) {
        return value;
      }
      belowThreshold ||= speaker.belowThreshold;
      return value === null ? speaker.similarity : Math.max(value, speaker.similarity);
    }, null);
    const similarity =
      best === null
        ? ""
        : ` · ${t("meetings.similarity", { value: best.toFixed(2) })}`;
    const warning = belowThreshold ? ` · ${t("meetings.belowThreshold")}` : "";
    return `${t("meetings.speakerUnknown")}${similarity}${warning}`;
  }

  let header = names.join(" + ");
  if (segment.overlap) {
    header += ` · ${t("meetings.overlap")}`;
  }
  if (belowThreshold) {
    header += ` · ${t("meetings.belowThreshold")}`;
  }
  return header;
}
