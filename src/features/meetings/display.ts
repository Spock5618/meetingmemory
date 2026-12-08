import type { SegmentView, SpeakerView } from "./types";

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
