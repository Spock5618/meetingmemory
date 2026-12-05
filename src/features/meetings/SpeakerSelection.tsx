import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

const MAX_MERGE = 16;

interface SpeakerSelectionProps {
  selectedCount: number;
  busy: boolean;
  blocked: boolean;
  onMerge: () => void;
}

export function SpeakerSelection({
  selectedCount,
  busy,
  blocked,
  onMerge,
}: SpeakerSelectionProps) {
  const { t } = useTranslation();
  const canMerge =
    selectedCount >= 2 && selectedCount <= MAX_MERGE && !busy && !blocked;
  const hint =
    selectedCount < 2
      ? t("speakerReview.mergeNeedsTwo")
      : selectedCount > MAX_MERGE
        ? t("speakerReview.mergeLimit", { max: MAX_MERGE })
        : null;

  return (
    <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-muted/40 p-3">
      <p className="text-sm" role="status">
        {t("speakerReview.selectedCount", { count: selectedCount })}
        {hint ? (
          <span className="ml-2 text-xs text-muted-foreground">{hint}</span>
        ) : null}
      </p>
      <Button
        type="button"
        size="sm"
        disabled={!canMerge}
        onClick={onMerge}
      >
        {t("speakerReview.mergeSelected")}
      </Button>
    </div>
  );
}
