import { useTranslation } from "react-i18next";

import { segmentSpeakerName } from "./display";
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
        const speaker = segmentSpeakerName(segment);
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
                  {speaker}
                </span>
                <span>{segment.text}</span>
              </span>
            </button>
          </li>
        );
      })}
    </ol>
  );
}
