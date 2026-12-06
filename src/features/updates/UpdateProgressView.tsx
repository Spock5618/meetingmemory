import { useTranslation } from "react-i18next";

import { formatBytes } from "./format";
import type { UpdateProgress } from "./types";

interface UpdateProgressViewProps {
  progress: UpdateProgress | null;
}

export function UpdateProgressView({ progress }: UpdateProgressViewProps) {
  const { t } = useTranslation();
  const percent = progress?.percent ?? null;
  const downloaded = progress?.downloaded ?? 0;
  const total = progress?.total ?? null;

  return (
    <div className="flex flex-col gap-1">
      <div
        role="progressbar"
        aria-label={t("updates.progressLabel")}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent ?? 0}
        className="h-2 w-full overflow-hidden rounded-full bg-muted"
      >
        <div
          className="h-full rounded-full bg-primary transition-[width]"
          style={{ width: `${percent ?? 0}%` }}
        />
      </div>
      <p className="text-xs text-muted-foreground">
        {total !== null && total > 0
          ? t("updates.downloadedOf", {
              downloaded: formatBytes(downloaded),
              total: formatBytes(total),
            })
          : t("updates.downloaded", {
              downloaded: formatBytes(downloaded),
            })}
        {percent !== null
          ? ` · ${t("updates.percent", { percent })}`
          : null}
      </p>
    </div>
  );
}
