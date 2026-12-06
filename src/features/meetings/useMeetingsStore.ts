import { create } from "zustand";

import { refreshPeopleIfLoaded } from "@/lib/people-refresh";

import {
  addSpeakerProfile as addSpeakerProfileApi,
  assignSpeaker as assignSpeakerApi,
  cancelMeeting,
  createSpeakerPerson as createSpeakerPersonApi,
  exportMeeting as exportMeetingApi,
  getMeeting,
  importMeeting,
  listMeetings,
  markSpeakerUnknown as markSpeakerUnknownApi,
  meetingAudioSource,
  mergeSpeakers as mergeSpeakersApi,
  renameSpeakerPerson as renameSpeakerPersonApi,
  runtimeStatus,
  splitSpeaker as splitSpeakerApi,
  startMeeting,
  toAudioUrl,
  unmatchSpeaker as unmatchSpeakerApi,
} from "./api";
import {
  errorCodeFrom,
  type AddSpeakerProfileResult,
  type ErrorCode,
  type MeetingDetail,
  type MeetingListItem,
  type RuntimeStatus,
  type TimeRangeInput,
} from "./types";

interface MeetingsState {
  meetings: MeetingListItem[];
  selectedId: string | null;
  detail: MeetingDetail | null;
  audioUrl: string | null;
  runtime: RuntimeStatus | null;
  listLoading: boolean;
  detailLoading: boolean;
  importing: boolean;
  speakerBusy: string | null;
  exporting: boolean;
  exportResult: {
    meetingId: string;
    jsonFile: string;
    markdownFile: string;
  } | null;
  error: ErrorCode | null;
  loadRuntime: () => Promise<void>;
  loadMeetings: () => Promise<void>;
  selectMeeting: (meetingId: string) => Promise<void>;
  refreshSelected: () => Promise<void>;
  refresh: () => Promise<void>;
  importFromPath: (path: string) => Promise<void>;
  startSelected: () => Promise<void>;
  cancelSelected: () => Promise<void>;
  assignSpeaker: (localLabel: string, personId: string) => Promise<void>;
  createSpeakerPerson: (
    localLabel: string,
    name: string | null,
  ) => Promise<void>;
  renameSpeakerPerson: (localLabel: string, name: string) => Promise<void>;
  markSpeakerUnknown: (localLabel: string) => Promise<void>;
  addSpeakerProfile: (
    localLabel: string,
  ) => Promise<AddSpeakerProfileResult | null>;
  mergeSpeakers: (localLabels: string[]) => Promise<boolean>;
  splitSpeaker: (
    localLabel: string,
    ranges: TimeRangeInput[],
  ) => Promise<boolean>;
  unmatchSpeaker: (localLabel: string) => Promise<boolean>;
  exportSelected: (
    directory: string,
    locale: "ru" | "en",
  ) => Promise<boolean>;
  setError: (code: ErrorCode) => void;
  clearError: () => void;
}

let detailRequest = 0;

export const useMeetingsStore = create<MeetingsState>((set, get) => {
  const mutateSpeaker = async (
    localLabel: string,
    request: (meetingId: string) => Promise<MeetingDetail>,
  ) => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return;
    }
    set({ speakerBusy: localLabel, error: null });
    try {
      const detail = await request(meetingId);
      if (get().selectedId === meetingId) {
        set({ detail });
      }
    } catch (error) {
      if (get().selectedId === meetingId) {
        set({ error: errorCodeFrom(error) });
      }
    } finally {
      set({ speakerBusy: null });
    }
  };

  const mutateCluster = async (
    busyLabel: string,
    request: (meetingId: string) => Promise<MeetingDetail>,
  ): Promise<boolean> => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return false;
    }
    set({ speakerBusy: busyLabel, error: null });
    try {
      const detail = await request(meetingId);
      if (get().selectedId === meetingId) {
        set({ detail });
      }
      await refreshPeopleIfLoaded();
      return true;
    } catch (error) {
      if (get().selectedId === meetingId) {
        set({ error: errorCodeFrom(error) });
      }
      return false;
    } finally {
      set({ speakerBusy: null });
    }
  };

  return {
    meetings: [],
    selectedId: null,
    detail: null,
    audioUrl: null,
    runtime: null,
    listLoading: false,
    detailLoading: false,
    importing: false,
    speakerBusy: null,
    exporting: false,
    exportResult: null,
    error: null,

  loadRuntime: async () => {
    try {
      const runtime = await runtimeStatus();
      set({ runtime });
    } catch (error) {
      set({ error: errorCodeFrom(error) });
    }
  },

  loadMeetings: async () => {
    set({ listLoading: true });
    try {
      const meetings = await listMeetings();
      set({ meetings, listLoading: false });
    } catch (error) {
      set({ listLoading: false, error: errorCodeFrom(error) });
    }
  },

  selectMeeting: async (meetingId) => {
    const request = ++detailRequest;
    set({
      selectedId: meetingId,
      detail: null,
      audioUrl: null,
      detailLoading: true,
      error: null,
      exportResult: null,
    });
    try {
      const [detail, source] = await Promise.all([
        getMeeting(meetingId),
        meetingAudioSource(meetingId),
      ]);
      if (get().selectedId !== meetingId || request !== detailRequest) {
        return;
      }
      set({
        detail,
        audioUrl: source ? toAudioUrl(source) : null,
        detailLoading: false,
      });
    } catch (error) {
      if (get().selectedId !== meetingId || request !== detailRequest) {
        return;
      }
      set({ detailLoading: false, error: errorCodeFrom(error) });
    }
  },

  refreshSelected: async () => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return;
    }
    try {
      const [detail, source] = await Promise.all([
        getMeeting(meetingId),
        meetingAudioSource(meetingId),
      ]);
      if (get().selectedId !== meetingId) {
        return;
      }
      set({
        detail,
        audioUrl: source ? toAudioUrl(source) : null,
        detailLoading: false,
      });
    } catch {
      // Polling errors are transient; keep the last good card on screen.
    }
  },

  refresh: async () => {
    await Promise.all([get().loadMeetings(), get().refreshSelected()]);
  },

  importFromPath: async (path) => {
    set({ importing: true, error: null });
    try {
      const item = await importMeeting(path);
      await get().loadMeetings();
      await get().selectMeeting(item.id);

      try {
        const detail = await startMeeting(item.id);
        set({ detail });
        await get().loadMeetings();
      } catch (error) {
        // The recording is already imported and visible; the user can start it
        // again after configuring ASR/diarization.
        set({ error: errorCodeFrom(error) });
      }
    } catch (error) {
      set({ error: errorCodeFrom(error) });
    } finally {
      set({ importing: false });
    }
  },

  startSelected: async () => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return;
    }
    set({ error: null });
    try {
      const detail = await startMeeting(meetingId);
      set({ detail });
      await get().loadMeetings();
    } catch (error) {
      set({ error: errorCodeFrom(error) });
    }
  },

  cancelSelected: async () => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return;
    }
    set({ error: null });
    try {
      const detail = await cancelMeeting(meetingId);
      set({ detail });
      await get().loadMeetings();
    } catch (error) {
      set({ error: errorCodeFrom(error) });
    }
  },

  assignSpeaker: async (localLabel, personId) => {
    await mutateSpeaker(localLabel, (meetingId) =>
      assignSpeakerApi(meetingId, localLabel, personId),
    );
  },

  createSpeakerPerson: async (localLabel, name) => {
    await mutateSpeaker(localLabel, (meetingId) =>
      createSpeakerPersonApi(meetingId, localLabel, name),
    );
  },

  renameSpeakerPerson: async (localLabel, name) => {
    await mutateSpeaker(localLabel, (meetingId) =>
      renameSpeakerPersonApi(meetingId, localLabel, name),
    );
  },

  markSpeakerUnknown: async (localLabel) => {
    await mutateSpeaker(localLabel, (meetingId) =>
      markSpeakerUnknownApi(meetingId, localLabel),
    );
  },

  addSpeakerProfile: async (localLabel) => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return null;
    }
    set({ speakerBusy: localLabel, error: null });
    try {
      const result = await addSpeakerProfileApi(meetingId, localLabel);
      if (get().selectedId === meetingId) {
        set({ detail: result.detail });
      }
      return result;
    } catch (error) {
      if (get().selectedId === meetingId) {
        set({ error: errorCodeFrom(error) });
      }
      return null;
    } finally {
      set({ speakerBusy: null });
    }
  },

  mergeSpeakers: async (localLabels) => {
    const busyLabel = localLabels[0] ?? "";
    return mutateCluster(busyLabel, async (meetingId) => {
      const result = await mergeSpeakersApi(meetingId, localLabels);
      return result.detail;
    });
  },

  splitSpeaker: async (localLabel, ranges) => {
    return mutateCluster(localLabel, async (meetingId) => {
      const result = await splitSpeakerApi(meetingId, localLabel, ranges);
      return result.detail;
    });
  },

  unmatchSpeaker: async (localLabel) => {
    return mutateCluster(localLabel, (meetingId) =>
      unmatchSpeakerApi(meetingId, localLabel),
    );
  },

  exportSelected: async (directory, locale) => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return false;
    }
    set({ exporting: true, error: null, exportResult: null });
    try {
      const result = await exportMeetingApi(meetingId, directory, locale);
      if (get().selectedId === meetingId) {
        set({
          exportResult: {
            meetingId,
            jsonFile: result.jsonFile,
            markdownFile: result.markdownFile,
          },
        });
      }
      return true;
    } catch (error) {
      if (get().selectedId === meetingId) {
        set({ error: errorCodeFrom(error) });
      }
      return false;
    } finally {
      set({ exporting: false });
    }
  },

  setError: (code) => set({ error: code }),
  clearError: () => set({ error: null }),
  };
});
