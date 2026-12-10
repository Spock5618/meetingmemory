import type { ProfileStatus, SpeakerStatus } from "@/features/meetings/types";

export type { ProfileStatus } from "@/features/meetings/types";

export interface PersonListItem {
  id: string;
  name: string | null;
  aliases: string[];
  color: string | null;
  activeProfiles: number;
  totalProfiles: number;
  meetings: number;
}

export interface PersonView {
  id: string;
  name: string | null;
  aliases: string[];
  notes: string | null;
  color: string | null;
  createdAt: string;
}

export interface VoiceProfileView {
  id: string;
  model: string;
  modelVersion: string;
  speechMs: number;
  samples: number;
  quality: number;
  status: ProfileStatus;
  sourceMeetingId: string | null;
  sourceMeetingTitle: string | null;
  createdAt: string;
}

export interface ClipView {
  startMs: number;
  endMs: number;
  text: string | null;
}

export interface PersonClusterView {
  localLabel: string;
  status: SpeakerStatus;
  speechMs: number;
  confidence: number | null;
  clips: ClipView[];
}

export interface PersonMeetingView {
  meetingId: string;
  title: string | null;
  startedAt: string;
  nameHidden: boolean;
  audioAvailable: boolean;
  clusters: PersonClusterView[];
}

export interface PersonDetail {
  person: PersonView;
  profiles: VoiceProfileView[];
  meetings: PersonMeetingView[];
  hiddenMeetings: number;
}

export type VoiceExampleCategory = "excellent" | "good" | "poor";

export interface VoiceExampleView {
  id: string;
  category: VoiceExampleCategory;
  quality: number;
  durationMs: number;
  sourceMeetingId: string;
  sourceMeetingTitle: string | null;
  sourceMeetingStartedAt: string | null;
  sourceProfileId: string | null;
  createdAt: string;
  audioAvailable: boolean;
}

export interface VoiceExamplesView {
  personId: string;
  name: string | null;
  examples: VoiceExampleView[];
}

export type NameScope = "all" | "future";

export interface PersonUpdateInput {
  name: string | null;
  aliases: string[];
  notes: string | null;
  color: string | null;
  nameScope?: NameScope;
}

export interface MergePeopleResult {
  person: PersonDetail;
  adoptedName: string | null;
  movedProfiles: number;
  movedClusters: number;
  rejectedProfiles: string[];
}

export { errorCodeFrom, type ErrorCode, type UiErrorCode } from "@/features/meetings/types";
