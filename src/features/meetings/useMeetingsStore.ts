import { create } from "zustand";

import {
  cancelMeeting,
  getMeeting,
  importMeeting,
  listMeetings,
  meetingAudioSource,
  runtimeStatus,
  startMeeting,
  toAudioUrl,
} from "./api";
import {
  errorCodeFrom,
  type ErrorCode,
  type MeetingDetail,
  type MeetingListItem,
  type RuntimeStatus,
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
  error: ErrorCode | null;
  loadRuntime: () => Promise<void>;
  loadMeetings: () => Promise<void>;
  selectMeeting: (meetingId: string) => Promise<void>;
  refreshSelected: () => Promise<void>;
  refresh: () => Promise<void>;
  importFromPath: (path: string) => Promise<void>;
  startSelected: () => Promise<void>;
  cancelSelected: () => Promise<void>;
  setError: (code: ErrorCode) => void;
  clearError: () => void;
}

let detailRequest = 0;

export const useMeetingsStore = create<MeetingsState>((set, get) => ({
  meetings: [],
  selectedId: null,
  detail: null,
  audioUrl: null,
  runtime: null,
  listLoading: false,
  detailLoading: false,
  importing: false,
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

  setError: (code) => set({ error: code }),
  clearError: () => set({ error: null }),
}));
