import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { pipelineStages, progressStageKey, stageIndex } from "./status";
import type { JobView } from "./types";

interface ProcessingProgressProps {
  job: JobView;
  variant: "compact" | "full";
}

type StageState = "done" | "current" | "pending" | "failed";

const stageMarks: Record<StageState, string> = {
  done: "✓",
  current: "●",
  pending: "○",
  failed: "!",
};

const stageClasses: Record<StageState, string> = {
  done: "text-emerald-700",
  current: "font-medium text-foreground",
  pending: "text-muted-foreground",
  failed: "font-medium text-rose-700",
};

const stageStateKey: Record<StageState, string> = {
  done: "meetings.stageDone",
  current: "meetings.stageCurrent",
  pending: "meetings.stagePending",
  failed: "meetings.stageFailed",
};

/** Non-negative elapsed time from an RFC3339 timestamp; `0` if it is invalid. */
function elapsedSince(timestamp: string | null | undefined, now: number): number {
  if (!timestamp) {
    return 0;
  }
  const parsed = Date.parse(timestamp);
  if (Number.isNaN(parsed)) {
    return 0;
  }
  return Math.max(0, now - parsed);
}

/** Non-negative time until an RFC3339 timestamp; `0` if it is invalid. */
function remainingUntil(timestamp: string | null, now: number): number {
  if (!timestamp) {
    return 0;
  }
  const parsed = Date.parse(timestamp);
  if (Number.isNaN(parsed)) {
    return 0;
  }
  return Math.max(0, parsed - now);
}

/** `MM:SS`, or `H:MM:SS` after an hour. */
function formatClock(ms: number): string {
  const totalSeconds = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  const pad = (value: number) => String(value).padStart(2, "0");
  if (hours > 0) {
    return `${hours}:${pad(minutes)}:${pad(seconds)}`;
  }
  return `${pad(minutes)}:${pad(seconds)}`;
}

function useNow(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (!active) {
      return;
    }
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [active]);

  return now;
}

export function ProcessingProgress({ job, variant }: ProcessingProgressProps) {
  const { t } = useTranslation();
  const now = useNow(job.active);
  // Compact is rendered inside the list button, so it must stay phrasing
  // content; the full card may use block elements for the stage list.
  const Wrapper = variant === "full" ? "div" : "span";

  if (!job.active) {
    return null;
  }

  const attempts =
    job.attempts > 0 ? (
      <span className="text-muted-foreground">
        {t("meetings.attempts", { count: job.attempts })}
      </span>
    ) : null;

  if (job.status === "pending") {
    return (
      <Wrapper className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
        <span className="text-muted-foreground">
          {t("meetings.queuedFor", {
            time: formatClock(elapsedSince(job.createdAt, now)),
          })}
        </span>
        {attempts}
      </Wrapper>
    );
  }

  if (job.status === "failed") {
    const remaining = remainingUntil(job.nextRetryAt, now);
    const retryLabel =
      remaining > 0
        ? t("meetings.retryIn", { time: formatClock(remaining) })
        : t("meetings.retrySoon");
    const index = stageIndex(job.progress);

    return (
      <Wrapper className="flex flex-col gap-2">
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
          <span className="font-medium text-rose-700">
            {t(progressStageKey(job.progress))}
          </span>
          <span className="text-rose-700">{retryLabel}</span>
          {attempts}
        </span>
        {variant === "full" ? (
          <StageList current={index} state="failed" />
        ) : null}
      </Wrapper>
    );
  }

  const index = stageIndex(job.progress);
  const stageElapsed = elapsedSince(job.updatedAt ?? job.createdAt, now);
  const totalElapsed = elapsedSince(job.createdAt, now);

  return (
    <Wrapper className="flex flex-col gap-2">
      <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
        <span aria-live="polite" className="font-medium">
          {t(progressStageKey(job.progress))}
        </span>
        <span className="text-muted-foreground">
          {t("meetings.stageCounter", {
            current: index + 1,
            total: pipelineStages.length,
          })}
        </span>
        <span
          className="text-muted-foreground"
          aria-label={t("meetings.stageElapsedLabel")}
        >
          {formatClock(stageElapsed)}
        </span>
        {variant === "full" ? (
          <span
            className="text-muted-foreground"
            aria-label={t("meetings.totalElapsedLabel")}
          >
            {t("meetings.totalTime", { time: formatClock(totalElapsed) })}
          </span>
        ) : null}
        {attempts}
      </span>

      <span
        role="progressbar"
        aria-label={t("meetings.progressLabel")}
        aria-valuemin={0}
        aria-valuemax={100}
        className="block h-1.5 w-full overflow-hidden rounded-full bg-muted"
      >
        <span className="block h-full w-1/3 animate-pulse rounded-full bg-primary" />
      </span>

      {variant === "full" ? <StageList current={index} state="current" /> : null}
    </Wrapper>
  );
}

function StageList({
  current,
  state,
}: {
  current: number;
  state: "current" | "failed";
}) {
  const { t } = useTranslation();

  return (
    <ol className="flex flex-col gap-1 text-xs" aria-label={t("meetings.stagesLabel")}>
      {pipelineStages.map((stage, index) => {
        const stageState: StageState =
          index < current
            ? "done"
            : index === current
              ? state
              : "pending";
        return (
          <li
            key={stage}
            aria-current={index === current ? "step" : undefined}
            className={[
              "flex items-center gap-2",
              stageClasses[stageState],
            ].join(" ")}
          >
            <span aria-hidden="true" className="w-3 text-center">
              {stageMarks[stageState]}
            </span>
            <span>{t(`status.${stage}`)}</span>
            <span className="sr-only">{t(stageStateKey[stageState])}</span>
          </li>
        );
      })}
    </ol>
  );
}
