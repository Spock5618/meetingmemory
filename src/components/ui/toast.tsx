import { useTranslation } from "react-i18next";

import { cn } from "@/lib/utils";
import { useToastStore } from "@/stores/useToastStore";

export function Toaster() {
  const { t } = useTranslation();
  const toasts = useToastStore((state) => state.toasts);
  const dismiss = useToastStore((state) => state.dismiss);
  const pause = useToastStore((state) => state.pause);
  const resume = useToastStore((state) => state.resume);

  return (
    <div
      className="pointer-events-none fixed bottom-4 right-4 z-50 flex w-[min(24rem,calc(100vw-2rem))] flex-col gap-2"
      data-testid="toaster"
    >
      {toasts.map((toast) => {
        const isError = toast.kind === "error";
        return (
          <div
            key={toast.id}
            data-toast-kind={toast.kind}
            role={isError ? "alert" : "status"}
            aria-live={isError ? undefined : "polite"}
            aria-atomic="true"
            onMouseEnter={() => pause(toast.id)}
            onMouseLeave={() => resume(toast.id)}
            onFocus={() => pause(toast.id)}
            onBlur={() => resume(toast.id)}
            className={cn(
              "toast-enter pointer-events-auto relative flex items-start gap-3 overflow-hidden rounded-lg border p-3 text-sm shadow-lg",
              isError
                ? "border-status-danger-border bg-status-danger-soft text-status-danger"
                : "border-status-success-border bg-status-success-soft text-status-success",
            )}
          >
            <p className="min-w-0 flex-1 whitespace-pre-line break-words">
              {toast.message}
            </p>
            {toast.action ? (
              <button
                type="button"
                onClick={() => {
                  dismiss(toast.id);
                  toast.action?.onClick();
                }}
                className={cn(
                  "shrink-0 rounded-md px-2 py-1 text-xs font-medium outline-none transition-colors focus-visible:ring-[3px]",
                  isError
                    ? "hover:bg-status-danger/10 focus-visible:ring-status-danger/40"
                    : "hover:bg-status-success/10 focus-visible:ring-status-success/40",
                )}
              >
                {toast.action.label}
              </button>
            ) : null}
            <button
              type="button"
              aria-label={t("toast.dismiss")}
              onClick={() => dismiss(toast.id)}
              className={cn(
                "inline-flex size-6 shrink-0 items-center justify-center rounded-md outline-none transition-colors focus-visible:ring-[3px]",
                isError
                  ? "hover:bg-status-danger/10 focus-visible:ring-status-danger/40"
                  : "hover:bg-status-success/10 focus-visible:ring-status-success/40",
              )}
            >
              <svg
                aria-hidden="true"
                viewBox="0 0 16 16"
                className="size-3.5"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.8"
                strokeLinecap="round"
              >
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
            </button>
            <span
              aria-hidden="true"
              data-testid="toast-progress"
              className={cn(
                "toast-progress pointer-events-none absolute inset-x-0 bottom-0 h-0.5 origin-left",
                isError ? "bg-status-danger" : "bg-status-success",
              )}
              style={{
                animationDuration: `${toast.duration}ms`,
                animationPlayState:
                  toast.pauseCount > 0 ? "paused" : "running",
              }}
            />
          </div>
        );
      })}
    </div>
  );
}
