import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

interface ApplyNameDialogProps {
  open: boolean;
  count: number;
  busy: boolean;
  onApplyAll: () => void;
  onApplyFuture: () => void;
  onCancel: () => void;
}

/**
 * Asks where a renamed person should show the new name.
 *
 * "All recordings" is the default action: the dialog opens with focus on it.
 */
export function ApplyNameDialog({
  open,
  count,
  busy,
  onApplyAll,
  onApplyFuture,
  onCancel,
}: ApplyNameDialogProps) {
  const { t } = useTranslation();
  const allRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) {
      return;
    }
    allRef.current?.focus();
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        onCancel();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onCancel]);

  if (!open) {
    return null;
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="apply-name-title"
        className="flex w-full max-w-lg flex-col gap-4 rounded-xl border bg-background p-5 shadow-xl"
      >
        <h2 id="apply-name-title" className="text-lg font-semibold">
          {t("people.applyNameTitle")}
        </h2>
        <p className="text-sm text-muted-foreground">
          {t("people.applyNameHint", { count })}
        </p>
        <div className="flex flex-col gap-2">
          <Button
            ref={allRef}
            type="button"
            disabled={busy}
            onClick={onApplyAll}
          >
            {t("people.applyNameAll", { count })}
          </Button>
          <Button
            type="button"
            variant="outline"
            disabled={busy}
            onClick={onApplyFuture}
          >
            {t("people.applyNameFuture")}
          </Button>
          <Button
            type="button"
            variant="ghost"
            disabled={busy}
            onClick={onCancel}
          >
            {t("people.applyNameCancel")}
          </Button>
        </div>
      </div>
    </div>
  );
}
