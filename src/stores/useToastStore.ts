import { create } from "zustand";

export type ToastKind = "success" | "error";

export interface ToastAction {
  label: string;
  onClick: () => void;
}

export interface ToastInput {
  kind: ToastKind;
  message: string;
  action?: ToastAction;
}

export interface ToastEntry extends ToastInput {
  id: string;
  duration: number;
  remaining: number;
  startedAt: number;
  pauseCount: number;
}

export const TOAST_DURATION_MS = 5000;
export const TOAST_ERROR_DURATION_MS = 8000;
export const TOAST_LIMIT = 4;

interface ToastState {
  toasts: ToastEntry[];
  push: (input: ToastInput) => string;
  dismiss: (id: string) => void;
  pause: (id: string) => void;
  resume: (id: string) => void;
  reset: () => void;
}

let nextToastId = 0;
const timers = new Map<string, ReturnType<typeof setTimeout>>();

function clearTimer(id: string) {
  const timer = timers.get(id);
  if (timer !== undefined) {
    clearTimeout(timer);
    timers.delete(id);
  }
}

export const useToastStore = create<ToastState>((set, get) => {
  const scheduleDismiss = (id: string, delay: number) => {
    clearTimer(id);
    const timer = setTimeout(() => {
      timers.delete(id);
      useToastStore.getState().dismiss(id);
    }, delay);
    timers.set(id, timer);
  };

  return {
    toasts: [],

    push: (input) => {
      const id = `toast_${++nextToastId}`;
      const duration =
        input.kind === "error" ? TOAST_ERROR_DURATION_MS : TOAST_DURATION_MS;
      const toast: ToastEntry = {
        id,
        kind: input.kind,
        message: input.message,
        action: input.action,
        duration,
        remaining: duration,
        startedAt: Date.now(),
        pauseCount: 0,
      };
      const next = [...get().toasts, toast];
      const overflow = next.slice(0, Math.max(0, next.length - TOAST_LIMIT));
      for (const old of overflow) {
        clearTimer(old.id);
      }
      set({ toasts: next.slice(-TOAST_LIMIT) });
      scheduleDismiss(id, duration);
      return id;
    },

    dismiss: (id) => {
      clearTimer(id);
      set({ toasts: get().toasts.filter((toast) => toast.id !== id) });
    },

    pause: (id) => {
      const toast = get().toasts.find((entry) => entry.id === id);
      if (!toast) {
        return;
      }
      if (toast.pauseCount > 0) {
        set({
          toasts: get().toasts.map((entry) =>
            entry.id === id
              ? { ...entry, pauseCount: entry.pauseCount + 1 }
              : entry,
          ),
        });
        return;
      }
      clearTimer(id);
      const elapsed = Math.max(0, Date.now() - toast.startedAt);
      const remaining = Math.max(0, toast.remaining - elapsed);
      set({
        toasts: get().toasts.map((entry) =>
          entry.id === id
            ? { ...entry, remaining, pauseCount: 1 }
            : entry,
        ),
      });
    },

    resume: (id) => {
      const toast = get().toasts.find((entry) => entry.id === id);
      if (!toast || toast.pauseCount === 0) {
        return;
      }
      if (toast.pauseCount > 1) {
        set({
          toasts: get().toasts.map((entry) =>
            entry.id === id
              ? { ...entry, pauseCount: entry.pauseCount - 1 }
              : entry,
          ),
        });
        return;
      }
      if (toast.remaining <= 0) {
        get().dismiss(id);
        return;
      }
      set({
        toasts: get().toasts.map((entry) =>
          entry.id === id
            ? { ...entry, startedAt: Date.now(), pauseCount: 0 }
            : entry,
        ),
      });
      scheduleDismiss(id, toast.remaining);
    },

    reset: () => {
      for (const id of timers.keys()) {
        clearTimer(id);
      }
      timers.clear();
      set({ toasts: [] });
    },
  };
});
