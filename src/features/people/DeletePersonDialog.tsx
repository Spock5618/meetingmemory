import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";

interface DeletePersonDialogProps {
  busy: boolean;
  onConfirm: () => void;
  onClose: () => void;
}

export function DeletePersonDialog({
  busy,
  onConfirm,
  onClose,
}: DeletePersonDialogProps) {
  const { t } = useTranslation();

  return (
    <Modal labelledBy="delete-person-title" busy={busy} onClose={onClose}>
      <h2 id="delete-person-title" className="text-lg font-semibold">
        {t("people.deleteTitle")}
      </h2>
      <p className="text-sm text-muted-foreground">{t("people.deleteHint")}</p>
      <div className="flex justify-end gap-2">
        <Button
          type="button"
          variant="outline"
          disabled={busy}
          onClick={onClose}
        >
          {t("people.cancel")}
        </Button>
        <Button
          type="button"
          variant="destructive"
          disabled={busy}
          onClick={onConfirm}
        >
          {t("people.deleteConfirmAction")}
        </Button>
      </div>
    </Modal>
  );
}