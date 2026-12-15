import { useEffect, type ReactNode } from "react";

import { cn } from "@/lib/utils";

interface ModalProps {
  labelledBy?: string;
  label?: string;
  busy?: boolean;
  onClose?: () => void;
  className?: string;
  children: ReactNode;
}

/**
 * Shared modal shell for confirmations.
 *
 * Escape closes the dialog only while not busy; clicking the backdrop never
 * closes it. The panel reproduces the visual style of the existing dialogs.
 */
export function Modal({
  labelledBy,
  label,
  busy = false,
  onClose,
  className,
  children,
}: ModalProps) {
  useEffect(() => {
    if (!onClose) {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !busy) {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [busy, onClose]);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={labelledBy}
        aria-label={labelledBy ? undefined : label}
        className={cn(
          "flex w-full max-w-lg flex-col gap-4 rounded-xl border bg-background p-5 shadow-xl",
          className,
        )}
      >
        {children}
      </div>
    </div>
  );
}
