import { create } from "zustand";

import i18n from "@/i18n";
import { refreshPeopleIfLoaded } from "@/lib/people-refresh";
import { useToastStore } from "@/stores/useToastStore";

import {
  addSpeakerProfile as addSpeakerProfileApi,
  assignSpeaker as assignSpeakerApi,
  cancelMeeting,
  createSpeakerPerson as createSpeakerPersonApi,
  deleteMeeting as deleteMeetingApi,
  exportMeeting as exportMeetingApi,
  getMeeting,
  getMeetingDeletionInfo,
  ignoreWatchedFile,
  importFromWatch,
  importMeeting,
  listMeetings,
  markSpeakerUnknown as markSpeakerUnknownApi,
  meetingAudioSource,
  mergeSpeakers as mergeSpeakersApi,
  renameSpeakerPerson as renameSpeakerPersonApi,
  reprocessMeeting as reprocessMeetingApi,
  runtimeStatus,
  scanImportFolder as scanImportFolderApi,
  splitSpeaker as splitSpeakerApi,
  startMeeting,
  toAudioUrl,
  unmatchSpeaker as unmatchSpeakerApi,
} from "./api";
import {
  errorCodeFrom,
  type AddSpeakerProfileResult,
  type DeleteMeetingResult,
  type ErrorCode,
  type ImportCandidateView,
  type MeetingDeletionInfo,
  type MeetingDetail,
  type MeetingListItem,
  type RuntimeStatus,
  type TimeRangeInput,
} from "./types";

interface MeetingsState {
  meetings: MeetingListItem[];
  selectedId: string | null;
  detail: MeetingDetail | null;
  detailCollapsed: boolean;
  audioUrl: string | null;
  runtime: RuntimeStatus | null;
  listLoading: boolean;
  detailLoading: boolean;
  importing: boolean;
  speakerBusy: string | null;
  exporting: boolean;
  reprocessing: boolean;
  deleting: boolean;
  incoming: ImportCandidateView[];
  incomingBusy: string | null;
  incomingLoading: boolean;
  incomingScanned: boolean;
  loadRuntime: () => Promise<void>;
  loadMeetings: () => Promise<void>;
  selectMeeting: (meetingId: string) => Promise<void>;
  setDetailCollapsed: (collapsed: boolean) => void;
  refreshSelected: () => Promise<void>;
  refresh: () => Promise<void>;
  importFromPath: (path: string) => Promise<void>;
  startSelected: () => Promise<void>;
  cancelSelected: () => Promise<void>;
  reprocessSelected: () => Promise<boolean>;
  deleteSelected: (
    deleteSpeakers: boolean,
  ) => Promise<DeleteMeetingResult | null>;
  loadDeletionInfo: (
    meetingId: string,
  ) => Promise<MeetingDeletionInfo | null>;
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
  scanIncoming: (silent: boolean) => Promise<void>;
  recognizeIncoming: (candidate: ImportCandidateView) => Promise<void>;
  addIncoming: (candidate: ImportCandidateView) => Promise<void>;
  ignoreIncoming: (candidate: ImportCandidateView) => Promise<void>;
  setError: (code: ErrorCode) => void;
}

let detailRequest = 0;
let runtimeRequest: Promise<void> | null = null;
let meetingsRequest: Promise<void> | null = null;
let incomingRequest: Promise<void> | null = null;

function notifyError(code: ErrorCode) {
  useToastStore.getState().push({
    kind: "error",
    message: i18n.t(`errors.${code}`),
  });
}

function notifyIncomingError(fileName: string, code: ErrorCode) {
  useToastStore.getState().push({
    kind: "error",
    message: i18n.t("meetings.incoming.errorWithFile", {
      fileName,
      message: i18n.t(`errors.${code}`),
    }),
  });
}

export const useMeetingsStore = create<MeetingsState>((set, get) => {
  const mutateSpeaker = async (
    localLabel: string,
    request: (meetingId: string) => Promise<MeetingDetail>,
  ) => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return;
    }
    set({ speakerBusy: localLabel });
    try {
      const detail = await request(meetingId);
      if (get().selectedId === meetingId) {
        set({ detail });
      }
    } catch (error) {
      if (get().selectedId === meetingId) {
        notifyError(errorCodeFrom(error));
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
    set({ speakerBusy: busyLabel });
    try {
      const detail = await request(meetingId);
      if (get().selectedId === meetingId) {
        set({ detail });
      }
      await refreshPeopleIfLoaded();
      return true;
    } catch (error) {
      if (get().selectedId === meetingId) {
        notifyError(errorCodeFrom(error));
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
    detailCollapsed: false,
    audioUrl: null,
    runtime: null,
    listLoading: false,
    detailLoading: false,
    importing: false,
    speakerBusy: null,
    exporting: false,
    reprocessing: false,
    deleting: false,
    incoming: [],
    incomingBusy: null,
    incomingLoading: false,
    incomingScanned: false,

  loadRuntime: () => {
    if (runtimeRequest) {
      return runtimeRequest;
    }
    const request = (async () => {
      try {
        const runtime = await runtimeStatus();
        set({ runtime });
      } catch (error) {
        notifyError(errorCodeFrom(error));
      }
    })();
    runtimeRequest = request;
    void request.finally(() => {
      if (runtimeRequest === request) {
        runtimeRequest = null;
      }
    });
    return request;
  },

  loadMeetings: () => {
    if (meetingsRequest) {
      return meetingsRequest;
    }
    const request = (async () => {
      set({ listLoading: true });
      try {
        const meetings = await listMeetings();
        set({ meetings, listLoading: false });
      } catch (error) {
        set({ listLoading: false });
        notifyError(errorCodeFrom(error));
      }
    })();
    meetingsRequest = request;
    void request.finally(() => {
      if (meetingsRequest === request) {
        meetingsRequest = null;
      }
    });
    return request;
  },

  selectMeeting: async (meetingId) => {
    const request = ++detailRequest;
    set({
      selectedId: meetingId,
      detail: null,
      detailCollapsed: false,
      audioUrl: null,
      detailLoading: true,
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
      set({ detailLoading: false });
      notifyError(errorCodeFrom(error));
    }
  },

  setDetailCollapsed: (collapsed) => {
    if (!get().selectedId) {
      return;
    }
    set({ detailCollapsed: collapsed });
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
    const list =
      meetingsRequest ??
      (async () => {
        try {
          const meetings = await listMeetings();
          set({ meetings });
        } catch {
          // Polling errors are transient; keep the last good list.
        }
      })();
    await Promise.all([list, get().refreshSelected()]);
  },

  importFromPath: async (path) => {
    set({ importing: true });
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
        notifyError(errorCodeFrom(error));
      }
    } catch (error) {
      notifyError(errorCodeFrom(error));
    } finally {
      set({ importing: false });
    }
  },

  startSelected: async () => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return;
    }
    try {
      const detail = await startMeeting(meetingId);
      set({ detail });
      await get().loadMeetings();
    } catch (error) {
      notifyError(errorCodeFrom(error));
    }
  },

  cancelSelected: async () => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return;
    }
    try {
      const detail = await cancelMeeting(meetingId);
      set({ detail });
      await get().loadMeetings();
    } catch (error) {
      notifyError(errorCodeFrom(error));
    }
  },

  reprocessSelected: async () => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return false;
    }
    set({ reprocessing: true });
    try {
      const result = await reprocessMeetingApi(meetingId);
      if (get().selectedId === meetingId) {
        set({ detail: result.detail });
      }
      await get().loadMeetings();
      await refreshPeopleIfLoaded();
      return true;
    } catch (error) {
      if (get().selectedId === meetingId) {
        notifyError(errorCodeFrom(error));
      }
      return false;
    } finally {
      set({ reprocessing: false });
    }
  },

  deleteSelected: async (deleteSpeakers) => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return null;
    }
    const title = get().meetings.find((item) => item.id === meetingId)?.title ?? null;
    set({ deleting: true });
    try {
      const result = await deleteMeetingApi(meetingId, deleteSpeakers);
      useToastStore.getState().push({
        kind: "success",
        message: i18n.t("meetings.deleteSuccess", {
          title: title ?? i18n.t("format.untitled"),
          people: result.peopleDeleted,
          profiles: result.profilesDeleted,
          keptShared: result.profilesKeptShared,
          keptByChoice: result.profilesKeptByChoice,
        }),
      });
      // Reload first and drop the deleted row even if the reload failed, so the
      // auto-select effect never picks the meeting that no longer exists.
      await get().loadMeetings();
      ++detailRequest;
      const remaining = get().meetings.filter((item) => item.id !== meetingId);
      set({
        meetings: remaining,
        detail: null,
        detailCollapsed: false,
        audioUrl: null,
        detailLoading: false,
      });
      const next = remaining[0]?.id ?? null;
      if (next) {
        await get().selectMeeting(next);
      } else {
        set({ selectedId: null });
      }
      await refreshPeopleIfLoaded();
      return result;
    } catch (error) {
      notifyError(errorCodeFrom(error));
      return null;
    } finally {
      set({ deleting: false });
    }
  },

  loadDeletionInfo: async (meetingId) => {
    try {
      return await getMeetingDeletionInfo(meetingId);
    } catch {
      // The dialog explains the fallback; do not duplicate it in the banner.
      return null;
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
    set({ speakerBusy: localLabel });
    try {
      const result = await addSpeakerProfileApi(meetingId, localLabel);
      if (get().selectedId === meetingId) {
        set({ detail: result.detail });
      }
      return result;
    } catch (error) {
      if (get().selectedId === meetingId) {
        notifyError(errorCodeFrom(error));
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

  scanIncoming: (silent) => {
    if (incomingRequest) {
      return incomingRequest;
    }
    const request = (async () => {
      set({ incomingLoading: true });
      try {
        const result = await scanImportFolderApi();
        set({
          incoming: result.candidates,
          incomingScanned: true,
          incomingLoading: false,
        });
      } catch (error) {
        set({ incomingLoading: false });
        if (!silent) {
          notifyError(errorCodeFrom(error));
        }
      }
    })();
    incomingRequest = request;
    void request.finally(() => {
      if (incomingRequest === request) {
        incomingRequest = null;
      }
    });
    return request;
  },

  recognizeIncoming: async (candidate) => {
    set({ incomingBusy: candidate.fingerprint });
    try {
      const detail = await importFromWatch(candidate.fingerprint, true);
      set((state) => ({
        incoming: state.incoming.filter(
          (item) => item.fingerprint !== candidate.fingerprint,
        ),
        incomingBusy: null,
      }));
      useToastStore.getState().push({
        kind: "success",
        message: i18n.t("meetings.incoming.recognized", {
          fileName: candidate.fileName,
        }),
      });
      await get().loadMeetings();
      await get().selectMeeting(detail.meeting.id);
    } catch (error) {
      set({ incomingBusy: null });
      notifyIncomingError(candidate.fileName, errorCodeFrom(error));
    }
  },

  addIncoming: async (candidate) => {
    set({ incomingBusy: candidate.fingerprint });
    try {
      const detail = await importFromWatch(candidate.fingerprint, false);
      set((state) => ({
        incoming: state.incoming.filter(
          (item) => item.fingerprint !== candidate.fingerprint,
        ),
        incomingBusy: null,
      }));
      useToastStore.getState().push({
        kind: "success",
        message: i18n.t("meetings.incoming.added", {
          fileName: candidate.fileName,
        }),
      });
      await get().loadMeetings();
      await get().selectMeeting(detail.meeting.id);
    } catch (error) {
      set({ incomingBusy: null });
      notifyIncomingError(candidate.fileName, errorCodeFrom(error));
    }
  },

  ignoreIncoming: async (candidate) => {
    set({ incomingBusy: candidate.fingerprint });
    try {
      await ignoreWatchedFile(candidate.fingerprint);
      set((state) => ({
        incoming: state.incoming.filter(
          (item) => item.fingerprint !== candidate.fingerprint,
        ),
        incomingBusy: null,
      }));
    } catch (error) {
      set({ incomingBusy: null });
      notifyIncomingError(candidate.fileName, errorCodeFrom(error));
    }
  },

  exportSelected: async (directory, locale) => {
    const meetingId = get().selectedId;
    if (!meetingId) {
      return false;
    }
    set({ exporting: true });
    try {
      const result = await exportMeetingApi(meetingId, directory, locale);
      useToastStore.getState().push({
        kind: "success",
        message: i18n.t("meetings.exportSuccess", {
          jsonFile: result.jsonFile,
          markdownFile: result.markdownFile,
        }),
      });
      return true;
    } catch (error) {
      if (get().selectedId === meetingId) {
        notifyError(errorCodeFrom(error));
      }
      return false;
    } finally {
      set({ exporting: false });
    }
  },

  setError: (code) => notifyError(code),
  };
});
