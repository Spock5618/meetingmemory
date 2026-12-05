import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { AudioPlayer } from "./AudioPlayer";
import { TranscriptList } from "./TranscriptList";
import { formatDate, formatDuration } from "./format";
import { meetingStatusKey, progressPercent, progressStageKey } from "./status";
import { useMeetingsStore } from "./useMeetingsStore";
import type { SpeakerView } from "./types";

export function MeetingDetail() {
  const { t, i18n } = useTranslation();
  const language = i18n.language === "ru" ? "ru" : "en";
  const detail = useMeetingsStore((state) => state.detail);
  const detailLoading = useMeetingsStore((state) => state.detailLoading);
  const audioUrl = useMeetingsStore((state) => state.audioUrl);
  const startSelected = useMeetingsStore((state) => state.startSelected);
  const cancelSelected = useMeetingsStore((state) => state.cancelSelected);
  const audioRef = useRef<HTMLAudioElement>(null);
  const [position, setPosition] = useState<{
    meetingId: string | undefined;
    ms: number;
  }>({ meetingId: undefined, ms: -1 });

  const meetingId = detail?.meeting.id;
  const currentMs = position.meetingId === meetingId ? position.ms : -1;
  const setCurrentMs = (ms: number) => setPosition({ meetingId, ms });

  if (detailLoading && !detail) {
    return (
      <p className="px-2 py-6 text-sm text-muted-foreground">
        {t("meetings.loading")}
      </p>
    );
  }

  if (!detail) {
    return (
      <div className="flex h-full min-h-48 items-center justify-center rounded-lg border border-dashed p-6 text-center text-sm text-muted-foreground">
        {t("meetings.selectHint")}
      </div>
    );
  }

  const { meeting, speakers, segments, job } = detail;
  const canStart =
    (meeting.status === "imported" || meeting.status === "failed") &&
    !job?.active;
  const canCancel = Boolean(job?.active);
  const percent = job ? progressPercent(job.progress) : 0;
  const activeIndex = segments.findIndex(
    (segment) => currentMs >= segment.startMs && currentMs < segment.endMs,
  );

  const playFrom = (positionMs: number) => {
    setCurrentMs(positionMs);
    const audio = audioRef.current;
    if (!audio) {
      return;
    }
    audio.currentTime = positionMs / 1000;
    const result = audio.play();
    if (result) {
      void result.catch(() => undefined);
    }
  };

  return (
    <article className="flex flex-col gap-6">
      <header className="flex flex-col gap-3">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="flex flex-col gap-1">
            <h2 className="text-2xl font-semibold tracking-tight">
              {meeting.title ?? t("format.untitled")}
            </h2>
            <p className="text-sm text-muted-foreground">
              {formatDate(meeting.startedAt, language, t)} ·{" "}
              {formatDuration(meeting.durationMs, t)}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {canStart ? (
              <Button type="button" onClick={() => void startSelected()}>
                {meeting.status === "failed"
                  ? t("actions.retry")
                  : t("actions.run")}
              </Button>
            ) : null}
            {canCancel ? (
              <Button
                type="button"
                variant="outline"
                onClick={() => void cancelSelected()}
              >
                {t("actions.cancel")}
              </Button>
            ) : null}
          </div>
        </div>

        <dl className="grid gap-x-6 gap-y-2 text-sm sm:grid-cols-2">
          <MetadataRow
            label={t("meetings.status")}
            value={t(meetingStatusKey(meeting.status))}
          />
          {meeting.language ? (
            <MetadataRow
              label={t("meetings.language")}
              value={meeting.language}
            />
          ) : null}
          {meeting.asrProvider || meeting.asrModel ? (
            <MetadataRow
              label={t("meetings.asr")}
              value={[meeting.asrProvider, meeting.asrModel]
                .filter(Boolean)
                .join(" · ")}
            />
          ) : null}
          {meeting.audioDeleteAfter ? (
            <MetadataRow
              label={t("meetings.audioDeadline")}
              value={formatDate(meeting.audioDeleteAfter, language, t)}
            />
          ) : null}
        </dl>
      </header>

      {job?.active ? (
        <section className="flex flex-col gap-1" aria-live="polite">
          <span
            role="progressbar"
            aria-label={t("meetings.progressLabel")}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={percent}
            className="block h-2 w-full overflow-hidden rounded-full bg-muted"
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
        </section>
      ) : null}

      {job?.status === "failed" && job.error ? (
        <details className="rounded-md border border-rose-200 bg-rose-50 p-3 text-sm">
          <summary className="cursor-pointer font-medium text-rose-800">
            {t("meetings.errorDetails")}
          </summary>
          <p className="mt-2 break-words text-rose-900">{job.error}</p>
        </details>
      ) : null}

      <section className="flex flex-col gap-2">
        <h3 className="text-lg font-semibold">{t("meetings.speakers")}</h3>
        {speakers.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {t("meetings.noSpeakers")}
          </p>
        ) : (
          <ul className="flex flex-wrap gap-2">
            {speakers.map((speaker) => (
              <SpeakerChip key={speaker.localLabel} speaker={speaker} />
            ))}
          </ul>
        )}
      </section>

      <section className="flex flex-col gap-3">
        <h3 className="text-lg font-semibold">{t("meetings.transcript")}</h3>
        <div className="rounded-lg border p-3">
          {audioUrl ? (
            <AudioPlayer
              src={audioUrl}
              label={t("audio.playerLabel")}
              audioRef={audioRef}
              onTimeUpdate={setCurrentMs}
            />
          ) : (
            <p className="text-sm text-muted-foreground" role="note">
              {meeting.audioAvailable
                ? t("audio.unavailable")
                : t("audio.deleted")}
            </p>
          )}
        </div>

        {segments.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {t("meetings.noTranscript")}
          </p>
        ) : (
          <TranscriptList
            segments={segments}
            activeIndex={activeIndex}
            onPlay={playFrom}
          />
        )}
      </section>
    </article>
  );
}

function MetadataRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-col">
      <dt className="text-xs uppercase tracking-wide text-muted-foreground">
        {label}
      </dt>
      <dd>{value}</dd>
    </div>
  );
}

function SpeakerChip({ speaker }: { speaker: SpeakerView }) {
  const { t } = useTranslation();
  const name = speaker.name ?? speaker.localLabel;
  const confidence =
    speaker.confidence === null
      ? null
      : `${Math.round(speaker.confidence * 100)}%`;

  return (
    <li className="flex items-center gap-2 rounded-full border px-3 py-1 text-sm">
      <span
        aria-hidden="true"
        className="h-2.5 w-2.5 rounded-full bg-slate-400"
        style={speaker.color ? { backgroundColor: speaker.color } : undefined}
      />
      <span className="font-medium">{name}</span>
      <span className="text-xs text-muted-foreground">
        {t(`status.${speaker.status}`)}
      </span>
      {confidence ? (
        <span className="text-xs text-muted-foreground">{confidence}</span>
      ) : null}
    </li>
  );
}
