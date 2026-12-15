import { create } from "zustand";

import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import i18n from "@/i18n";
import { registerPeopleRefresh } from "@/lib/people-refresh";
import { useToastStore } from "@/stores/useToastStore";

import {
  deletePerson,
  ensureVoiceExamples,
  getPerson,
  listPeople,
  mergePeople,
  updatePerson,
} from "./api";
import {
  errorCodeFrom,
  type ErrorCode,
  type PersonDetail,
  type PersonListItem,
  type PersonUpdateInput,
  type VoiceExamplesView,
} from "./types";

interface PeopleState {
  people: PersonListItem[];
  selectedId: string | null;
  detail: PersonDetail | null;
  voiceExamples: VoiceExamplesView | null;
  query: string;
  listLoaded: boolean;
  listLoading: boolean;
  detailLoading: boolean;
  examplesLoading: boolean;
  busy: boolean;
  loadPeople: (query?: string) => Promise<void>;
  refreshIfLoaded: () => Promise<void>;
  selectPerson: (personId: string) => Promise<void>;
  loadVoiceExamples: (personId: string) => Promise<void>;
  updateSelected: (input: PersonUpdateInput) => Promise<boolean>;
  mergeSelected: (targetId: string) => Promise<boolean>;
  deleteSelected: () => Promise<boolean>;
}

let listRequest = 0;
let detailRequest = 0;
let examplesRequest = 0;

function notifyError(code: ErrorCode) {
  useToastStore.getState().push({
    kind: "error",
    message: i18n.t(`errors.${code}`),
  });
}

function notifySuccess(message: string) {
  useToastStore.getState().push({ kind: "success", message });
}

export const usePeopleStore = create<PeopleState>((set, get) => {
  const refreshMeetingCard = () => {
    const meetings = useMeetingsStore.getState();
    if (meetings.selectedId) {
      void meetings.refreshSelected();
    }
  };

  const loadList = async (query: string) => {
    const request = ++listRequest;
    set({ listLoading: true });
    try {
      const people = await listPeople(query.trim() || null);
      if (request !== listRequest) {
        return people;
      }
      set({ people, listLoaded: true, listLoading: false });
      return people;
    } catch (error) {
      if (request === listRequest) {
        set({ listLoading: false });
        notifyError(errorCodeFrom(error));
      }
      return get().people;
    }
  };

  const loadExamples = async (personId: string) => {
    const request = ++examplesRequest;
    set({ examplesLoading: true });
    try {
      const voiceExamples = await ensureVoiceExamples(personId);
      if (request === examplesRequest && get().selectedId === personId) {
        set({ voiceExamples, examplesLoading: false });
      }
    } catch {
      // Voice examples are best-effort; the person card stays usable.
      if (request === examplesRequest && get().selectedId === personId) {
        set({ voiceExamples: null, examplesLoading: false });
      }
    }
  };

  return {
    people: [],
    selectedId: null,
    detail: null,
    voiceExamples: null,
    query: "",
    listLoaded: false,
    listLoading: false,
    detailLoading: false,
    examplesLoading: false,
    busy: false,

    loadPeople: async (query) => {
      const nextQuery = query ?? get().query;
      set({ query: nextQuery });
      await loadList(nextQuery);
    },

    refreshIfLoaded: async () => {
      if (!get().listLoaded) {
        return;
      }
      await loadList(get().query);
      const personId = get().selectedId;
      if (!personId) {
        return;
      }
      try {
        const detail = await getPerson(personId);
        if (get().selectedId === personId) {
          set({ detail });
        }
        void loadExamples(personId);
      } catch {
        // The list is still fresh; keep the last good person card.
      }
    },

    selectPerson: async (personId) => {
      const request = ++detailRequest;
      set({
        selectedId: personId,
        detail: null,
        voiceExamples: null,
        detailLoading: true,
        examplesLoading: true,
      });
      try {
        const detail = await getPerson(personId);
        if (request !== detailRequest || get().selectedId !== personId) {
          return;
        }
        set({ detail, detailLoading: false });
        await loadExamples(personId);
      } catch (error) {
        if (request !== detailRequest) {
          return;
        }
        set({ detailLoading: false, examplesLoading: false });
        notifyError(errorCodeFrom(error));
      }
    },

    loadVoiceExamples: async (personId) => {
      await loadExamples(personId);
    },

    updateSelected: async (input) => {
      const personId = get().selectedId;
      if (!personId) {
        return false;
      }
      set({ busy: true });
      try {
        const detail = await updatePerson(personId, input);
        if (get().selectedId === personId) {
          set({ detail });
        }
        await loadList(get().query);
        refreshMeetingCard();
        notifySuccess(i18n.t("people.updateSuccess"));
        return true;
      } catch (error) {
        notifyError(errorCodeFrom(error));
        return false;
      } finally {
        set({ busy: false });
      }
    },

    mergeSelected: async (targetId) => {
      const sourceId = get().selectedId;
      if (!sourceId || sourceId === targetId) {
        return false;
      }
      const target = get().people.find((entry) => entry.id === targetId);
      const targetName = target?.name ?? target?.aliases[0] ?? targetId;
      set({ busy: true });
      try {
        const result = await mergePeople(sourceId, targetId);
        const newId = result.person.person.id;
        set({
          selectedId: newId,
          detail: result.person,
          detailLoading: false,
          voiceExamples: null,
          examplesLoading: true,
        });
        await loadList(get().query);
        await loadExamples(newId);
        refreshMeetingCard();
        notifySuccess(i18n.t("people.mergeSuccess", { name: targetName }));
        return true;
      } catch (error) {
        notifyError(errorCodeFrom(error));
        return false;
      } finally {
        set({ busy: false });
      }
    },

    deleteSelected: async () => {
      const personId = get().selectedId;
      if (!personId) {
        return false;
      }
      set({ busy: true });
      try {
        await deletePerson(personId);
        set({
          selectedId: null,
          detail: null,
          detailLoading: false,
          voiceExamples: null,
          examplesLoading: false,
        });
        const people = await loadList(get().query);
        refreshMeetingCard();
        const first = people[0];
        if (first) {
          await get().selectPerson(first.id);
        }
        notifySuccess(i18n.t("people.deleteSuccess"));
        return true;
      } catch (error) {
        notifyError(errorCodeFrom(error));
        return false;
      } finally {
        set({ busy: false });
      }
    },
  };
});

registerPeopleRefresh(() =>
  usePeopleStore.getState().refreshIfLoaded(),
);
