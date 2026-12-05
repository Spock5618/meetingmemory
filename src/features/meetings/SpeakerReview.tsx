import { useTranslation } from "react-i18next";

import { SpeakerRow } from "./SpeakerRow";
import type { SpeakerView } from "./types";

interface SpeakerReviewProps {
  meetingId: string;
  speakers: SpeakerView[];
  audioAvailable: boolean;
  busyLabel: string | null;
  blocked: boolean;
  onAssign: (localLabel: string, personId: string) => void;
  onCreate: (localLabel: string, name: string | null) => void;
  onRename: (localLabel: string, name: string) => void;
  onUnknown: (localLabel: string) => void;
  onAddProfile: (localLabel: string) => void;
  onPlayExcerpt: (startMs: number, endMs: number) => void;
}

export function SpeakerReview({
  meetingId,
  speakers,
  audioAvailable,
  busyLabel,
  blocked,
  onAssign,
  onCreate,
  onRename,
  onUnknown,
  onAddProfile,
  onPlayExcerpt,
}: SpeakerReviewProps) {
  const { t } = useTranslation();
  const visible = speakers.filter(
    (speaker) => speaker.status !== "superseded",
  );

  if (visible.length === 0) {
    return null;
  }

  return (
    <section
      className="flex flex-col gap-3"
      aria-labelledby="speaker-review-title"
    >
      <div className="flex flex-col gap-1">
        <h3
          id="speaker-review-title"
          className="text-lg font-semibold"
        >
          {t("speakerReview.title")}
        </h3>
        <p className="text-sm text-muted-foreground">
          {t("speakerReview.hint")}
        </p>
      </div>
      <ul className="flex flex-col gap-2">
        {visible.map((speaker) => (
          <SpeakerRow
            key={`${speaker.id}:${speaker.status}:${speaker.name ?? ""}`}
            meetingId={meetingId}
            speaker={speaker}
            audioAvailable={audioAvailable}
            busy={busyLabel === speaker.localLabel}
            blocked={blocked}
            onAssign={onAssign}
            onCreate={onCreate}
            onRename={onRename}
            onUnknown={onUnknown}
            onAddProfile={onAddProfile}
            onPlayExcerpt={onPlayExcerpt}
          />
        ))}
      </ul>
    </section>
  );
}
