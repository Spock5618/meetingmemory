import { useState } from "react";
import { useTranslation } from "react-i18next";

import { MergeSpeakersDialog } from "./MergeSpeakersDialog";
import { SpeakerRow } from "./SpeakerRow";
import { SpeakerSelection } from "./SpeakerSelection";
import { SplitSpeakerDialog } from "./SplitSpeakerDialog";
import { UnmatchSpeakerDialog } from "./UnmatchSpeakerDialog";
import type { SpeakerView, TimeRangeInput } from "./types";

type Notice = "merge" | "split" | "unmatch" | null;
type Dialog = "merge" | "split" | "unmatch" | null;

interface SpeakerReviewProps {
  meetingId: string;
  speakers: SpeakerView[];
  audioAvailable: boolean;
  diarizerConfigured: boolean;
  busyLabel: string | null;
  blocked: boolean;
  onAssign: (localLabel: string, personId: string) => void;
  onCreate: (localLabel: string, name: string | null) => void;
  onRename: (localLabel: string, name: string) => void;
  onUnknown: (localLabel: string) => void;
  onAddProfile: (localLabel: string) => void;
  onPlayExcerpt: (startMs: number, endMs: number) => void;
  onMerge: (localLabels: string[]) => Promise<boolean>;
  onSplit: (localLabel: string, ranges: TimeRangeInput[]) => Promise<boolean>;
  onUnmatch: (localLabel: string) => Promise<boolean>;
}

export function SpeakerReview({
  meetingId,
  speakers,
  audioAvailable,
  diarizerConfigured,
  busyLabel,
  blocked,
  onAssign,
  onCreate,
  onRename,
  onUnknown,
  onAddProfile,
  onPlayExcerpt,
  onMerge,
  onSplit,
  onUnmatch,
}: SpeakerReviewProps) {
  const { t } = useTranslation();
  const [selected, setSelected] = useState<string[]>([]);
  const [dialog, setDialog] = useState<Dialog>(null);
  const [target, setTarget] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice>(null);

  const visible = speakers.filter(
    (speaker) => speaker.status !== "superseded",
  );

  if (visible.length === 0) {
    return null;
  }

  const busy = busyLabel !== null;
  const targetSpeaker = visible.find(
    (speaker) => speaker.localLabel === target,
  ) ?? null;

  const toggleSelect = (localLabel: string, checked: boolean) => {
    setSelected((current) =>
      checked
        ? [...current, localLabel]
        : current.filter((label) => label !== localLabel),
    );
  };

  const confirmMerge = async () => {
    const ok = await onMerge(selected);
    setDialog(null);
    if (ok) {
      setSelected([]);
      setNotice("merge");
    }
  };

  const confirmSplit = async (ranges: TimeRangeInput[]) => {
    if (!target) {
      return;
    }
    const ok = await onSplit(target, ranges);
    setDialog(null);
    setTarget(null);
    if (ok) {
      setNotice("split");
    }
  };

  const confirmUnmatch = async () => {
    if (!target) {
      return;
    }
    const ok = await onUnmatch(target);
    setDialog(null);
    setTarget(null);
    if (ok) {
      setNotice("unmatch");
    }
  };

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

      <SpeakerSelection
        selectedCount={selected.length}
        busy={busy}
        blocked={blocked}
        onMerge={() => setDialog("merge")}
      />

      <ul className="flex flex-col gap-2">
        {visible.map((speaker) => (
          <SpeakerRow
            key={`${speaker.id}:${speaker.status}:${speaker.name ?? ""}`}
            meetingId={meetingId}
            speaker={speaker}
            audioAvailable={audioAvailable}
            diarizerConfigured={diarizerConfigured}
            busy={busyLabel === speaker.localLabel}
            blocked={blocked}
            selected={selected.includes(speaker.localLabel)}
            onSelect={(checked) =>
              toggleSelect(speaker.localLabel, checked)
            }
            onAssign={onAssign}
            onCreate={onCreate}
            onRename={onRename}
            onUnknown={onUnknown}
            onAddProfile={onAddProfile}
            onPlayExcerpt={onPlayExcerpt}
            onSplit={(localLabel) => {
              setTarget(localLabel);
              setDialog("split");
            }}
            onUnmatch={(localLabel) => {
              setTarget(localLabel);
              setDialog("unmatch");
            }}
          />
        ))}
      </ul>

      {notice ? (
        <p className="text-sm" role="status">
          {t(
            notice === "merge"
              ? "speakerReview.mergeSuccess"
              : notice === "split"
                ? "speakerReview.splitSuccess"
                : "speakerReview.unmatchSuccess",
          )}
        </p>
      ) : null}

      <MergeSpeakersDialog
        open={dialog === "merge"}
        labels={selected}
        speakers={visible}
        busy={busy}
        onConfirm={() => void confirmMerge()}
        onCancel={() => setDialog(null)}
      />

      {dialog === "split" ? (
        <SplitSpeakerDialog
          key={target ?? "split"}
          open
          speaker={targetSpeaker}
          busy={busy}
          onConfirm={(ranges) => void confirmSplit(ranges)}
          onCancel={() => {
            setDialog(null);
            setTarget(null);
          }}
        />
      ) : null}

      {dialog === "unmatch" ? (
        <UnmatchSpeakerDialog
          open
          speaker={targetSpeaker}
          busy={busy}
          onConfirm={() => void confirmUnmatch()}
          onCancel={() => {
            setDialog(null);
            setTarget(null);
          }}
        />
      ) : null}
    </section>
  );
}
