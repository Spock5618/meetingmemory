import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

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
    <div
      role="dialog"
      aria-modal="true"
      aria-label={t("people.deleteTitle")}
      className="flex flex-col gap-3 rounded-lg border border-rose-300 bg-rose-50 p-4 text-rose-900"
    >
      <h3 className="text-lg font-semibold">{t("people.deleteTitle")}</h3>
      <p className="text-sm">{t("people.deleteHint")}</p>
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          size="sm"
          className="bg-rose-700 text-white hover:bg-rose-800"
          disabled={busy}
          onClick={onConfirm}
        >
          {t("people.deleteConfirmAction")}
        </Button>
        <Button
          type="button"
          size="sm"
          variant="ghost"
          disabled={busy}
          onClick={onClose}
        >
          {t("people.cancel")}
        </Button>
      </div>
    </div>
  );
}
