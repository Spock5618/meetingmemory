import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";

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
  }, [open]);

  if (!open) {
    return null;
  }

  return (
    <Modal labelledBy="apply-name-title" busy={busy} onClose={onCancel}>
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
    </Modal>
  );
}