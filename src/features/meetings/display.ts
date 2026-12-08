import {
  UNKNOWN_LOCAL_LABEL,
  type SegmentView,
  type SpeakerView,
} from "./types";

export interface SpeakerSummaryCounts {
  /** Clusters that represent voices still worth naming. */
  found: number;
  /** Found clusters shown as `spk_XXXX`: no person, no name, or a hidden name. */
  unnamed: number;
  /** Turns grouped under «Другие голоса» (`SPK_UNKNOWN`). */
  otherVoicesTurns: number;
}

/**
 * Counts for the meeting-card summary.
 *
 * `unknown` (marked «Не знаю») and `rejected` (match cancelled) clusters are
 * deliberately excluded: the user already set them aside.
 */
export function speakerSummaryCounts(
  speakers: SpeakerView[],
): SpeakerSummaryCounts {
  const visible = speakers.filter(
    (speaker) => speaker.status !== "superseded",
  );
  const found = visible.filter(
    (speaker) =>
      speaker.localLabel !== UNKNOWN_LOCAL_LABEL &&
      speaker.status !== "unknown" &&
      speaker.status !== "rejected",
  );
  const unnamed = found.filter(
    (speaker) =>
      speaker.personId === null ||
      speaker.name === null ||
      speaker.nameHidden,
  );
  const otherVoicesTurns = visible
    .filter((speaker) => speaker.localLabel === UNKNOWN_LOCAL_LABEL)
    .reduce((sum, speaker) => sum + speaker.turns.length, 0);

  return {
    found: found.length,
    unnamed: unnamed.length,
    otherVoicesTurns,
  };
}

type SpeakerNameParts = Pick<
  SpeakerView,
  "name" | "nameHidden" | "personId" | "localLabel"
>;

/**
 * Display name for a speaker cluster.
 *
 * A hidden directory name falls back to the stable `spk_XXXX`; a linked
 * cluster without a name also shows its stable ID; an unlinked cluster keeps
 * the meeting-local label.
 */
export function speakerDisplayName(speaker: SpeakerNameParts): string {
  if (speaker.nameHidden) {
    return speaker.personId ?? speaker.localLabel;
  }
  return speaker.name ?? speaker.personId ?? speaker.localLabel;
}

type SegmentNameParts = Pick<
  SegmentView,
  "speakerName" | "speakerId" | "localLabel"
>;

/** Transcript speaker: person name, then stable ID, then local label. */
export function segmentSpeakerName(segment: SegmentNameParts): string {
  return segment.speakerName ?? segment.speakerId ?? segment.localLabel;
}
