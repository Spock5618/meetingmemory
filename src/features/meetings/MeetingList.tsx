import { useTranslation } from "react-i18next";

import { formatDate, formatDuration } from "./format";
import { progressPercent, progressStageKey, meetingStatusKey } from "./status";
import { useMeetingsStore } from "./useMeetingsStore";
import type { MeetingListItem } from "./types";

const statusClasses: Record<MeetingListItem["status"], string> = {
  imported: "bg-slate-100 text-slate-700",
  processing: "bg-amber-100 text-amber-800",
  ready: "bg-emerald-100 text-emerald-800",
  failed: "bg-rose-100 text-rose-800",
};

interface MeetingListProps {
  onToggleSelected: (meetingId: string) => void;
}

export function MeetingList({ onToggleSelected }: MeetingListProps) {
  const { t, i18n } = useTranslation();
  const language = i18n.language === "ru" ? "ru" : "en";
  const meetings = useMeetingsStore((state) => state.meetings);
  const selectedId = useMeetingsStore((state) => state.selectedId);
  const listLoading = useMeetingsStore((state) => state.listLoading);
  const detailCollapsed = useMeetingsStore((state) => state.detailCollapsed);
  const selectMeeting = useMeetingsStore((state) => state.selectMeeting);

  if (listLoading && meetings.length === 0) {
    return (
      <p className="px-2 py-6 text-sm text-muted-foreground">
        {t("meetings.loading")}
      </p>
    );
  }

  if (meetings.length === 0) {
    return (
      <div className="flex flex-col items-start gap-3 rounded-lg border border-dashed p-6">
        <p className="text-base font-medium">{t("meetings.emptyTitle")}</p>
        <p className="text-sm text-muted-foreground">
          {t("meetings.emptyBody")}
        </p>
      </div>
    );
  }

  return (
    <ul className="flex flex-col gap-2" aria-label={t("meetings.listLabel")}>
      {meetings.map((meeting) => {
        const selected = meeting.id === selectedId;
        const job = meeting.job;
        const percent = job ? progressPercent(job.progress) : 0;
        return (
          <li key={meeting.id}>
            <button
              type="button"
              aria-pressed={selected}
              aria-expanded={selected ? !detailCollapsed : undefined}
              data-meeting-card={meeting.id}
              onClick={() => {
                if (selected) {
                  onToggleSelected(meeting.id);
                } else {
                  void selectMeeting(meeting.id);
                }
              }}
              className={[
                "flex w-full flex-col gap-2 rounded-lg border p-3 text-left transition-colors",
                selected
                  ? "border-primary bg-primary/5"
                  : "border-border hover:bg-muted/60",
              ].join(" ")}
            >
              <span className="flex items-start justify-between gap-2">
                <span className="font-medium">
                  {meeting.title ?? t("format.untitled")}
                </span>
                <span
                  aria-live="polite"
                  className={[
                    "shrink-0 rounded-full px-2 py-0.5 text-xs font-medium",
                    statusClasses[meeting.status],
                  ].join(" ")}
                >
                  {t(meetingStatusKey(meeting.status))}
                </span>
              </span>

              <span className="flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground">
                <span>{formatDate(meeting.startedAt, language, t)}</span>
                <span aria-hidden="true">·</span>
                <span>{formatDuration(meeting.durationMs, t)}</span>
                {!meeting.audioAvailable ? (
                  <span className="text-amber-700">
                    {t("meetings.audioDeletedShort")}
                  </span>
                ) : null}
              </span>

              {job && job.active ? (
                <span className="flex flex-col gap-1">
                  <span
                    role="progressbar"
                    aria-label={t("meetings.progressLabel")}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={percent}
                    className="block h-1.5 w-full overflow-hidden rounded-full bg-muted"
                  >
                    <span
                      className="block h-full rounded-full bg-primary"
                      style={{ width: `${percent}%` }}
                    />
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {t(progressStageKey(job.progress))} · {percent}% ·{" "}
                    {t("meetings.attempts", { count: job.attempts })}
                  </span>
                </span>
              ) : job?.status === "failed" ? (
                <span className="text-xs text-rose-700">
                  {t("meetings.failedAttempts", { count: job.attempts })}
                </span>
              ) : null}
            </button>
          </li>
        );
      })}
    </ul>
  );
}
