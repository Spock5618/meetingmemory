import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { useAppStore } from "@/stores/useAppStore";

import { AudioPlayer } from "./AudioPlayer";
import { DeleteMeetingDialog } from "./DeleteMeetingDialog";
import { ReprocessMeetingDialog } from "./ReprocessMeetingDialog";
import { SpeakerSummary } from "./SpeakerSummary";
import { TranscriptList } from "./TranscriptList";
import { chooseExportDirectory } from "./api";
import { formatDate, formatDuration } from "./format";
import { meetingStatusKey, progressPercent, progressStageKey } from "./status";
import {
  errorCodeFrom,
  isUiErrorCode,
  type MeetingDeletionInfo,
} from "./types";
import { useMeetingsStore } from "./useMeetingsStore";

export function MeetingDetail() {
  const { t, i18n } = useTranslation();
  const language = i18n.language === "ru" ? "ru" : "en";
  const detail = useMeetingsStore((state) => state.detail);
  const detailLoading = useMeetingsStore((state) => state.detailLoading);
  const audioUrl = useMeetingsStore((state) => state.audioUrl);
  const startSelected = useMeetingsStore((state) => state.startSelected);
  const cancelSelected = useMeetingsStore((state) => state.cancelSelected);
  const exporting = useMeetingsStore((state) => state.exporting);
  const exportResult = useMeetingsStore((state) => state.exportResult);
  const exportSelected = useMeetingsStore((state) => state.exportSelected);
  const reprocessing = useMeetingsStore((state) => state.reprocessing);
  const deleting = useMeetingsStore((state) => state.deleting);
  const reprocessSelected = useMeetingsStore((state) => state.reprocessSelected);
  const deleteSelected = useMeetingsStore((state) => state.deleteSelected);
  const loadDeletionInfo = useMeetingsStore((state) => state.loadDeletionInfo);
  const detailCollapsed = useMeetingsStore((state) => state.detailCollapsed);
  const setError = useMeetingsStore((state) => state.setError);
  const setView = useAppStore((state) => state.setView);
  const audioRef = useRef<HTMLAudioElement>(null);
  const [position, setPosition] = useState<{
    meetingId: string | undefined;
    ms: number;
  }>({ meetingId: undefined, ms: -1 });
  const [reprocessFor, setReprocessFor] = useState<string | null>(null);
  const [deleteFor, setDeleteFor] = useState<string | null>(null);
  const [deleteInfo, setDeleteInfo] = useState<MeetingDeletionInfo | null>(null);
  const [deleteInfoLoading, setDeleteInfoLoading] = useState(false);

  const meetingId = detail?.meeting.id;
  const currentMs = position.meetingId === meetingId ? position.ms : -1;
  const setCurrentMs = (ms: number) => setPosition({ meetingId, ms });

  useEffect(() => {
    if (detailCollapsed) {
      audioRef.current?.pause();
    }
  }, [detailCollapsed]);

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
  const exportReady = meeting.status === "ready" && !job?.active;
  const canExport = exportReady && !exporting;
  const canReprocess =
    !job?.active && (meeting.status === "ready" || meeting.status === "failed");
  const deleteBusy = Boolean(job?.active) || meeting.status === "processing";
  const summaryReady = meeting.status === "ready" && !job?.active;
  const exportHintId = "meeting-export-hint";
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

  const handleTimeUpdate = (positionMs: number) => {
    setCurrentMs(positionMs);
  };

  const handleReprocess = async () => {
    setReprocessFor(null);
    await reprocessSelected();
  };

  const handleOpenDelete = () => {
    setDeleteFor(meeting.id);
    setDeleteInfo(null);
    setDeleteInfoLoading(true);
    const requested = meeting.id;
    void loadDeletionInfo(requested).then((info) => {
      if (useMeetingsStore.getState().detail?.meeting.id !== requested) {
        return;
      }
      setDeleteInfo(info);
      setDeleteInfoLoading(false);
    });
  };

  const handleDelete = async (deleteSpeakers: boolean) => {
    setDeleteFor(null);
    await deleteSelected(deleteSpeakers);
  };

  const handleExport = async () => {
    try {
      const directory = await chooseExportDirectory();
      if (directory) {
        await exportSelected(directory, language);
      }
    } catch (error) {
      setError(errorCodeFrom(error));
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
            {canReprocess ? (
              <Button
                type="button"
                variant="outline"
                disabled={reprocessing}
                onClick={() => setReprocessFor(meeting.id)}
              >
                {reprocessing
                  ? t("meetings.reprocessing")
                  : t("actions.reprocess")}
              </Button>
            ) : null}
            <Button
              type="button"
              variant="outline"
              onClick={handleOpenDelete}
              disabled={deleteBusy || deleting}
              title={deleteBusy ? t("meetings.deleteBusy") : undefined}
            >
              {deleting ? t("meetings.deleting") : t("actions.delete")}
            </Button>
            <Button
              type="button"
              variant="outline"
              onClick={() => void handleExport()}
              disabled={!canExport}
              title={
                exportReady
                  ? t("meetings.exportHint")
                  : t("meetings.exportNotReady")
              }
              aria-describedby={!exportReady ? exportHintId : undefined}
            >
              {exporting ? t("actions.exporting") : t("actions.export")}
            </Button>
            {!exportReady ? (
              <span id={exportHintId} className="sr-only">
                {t("meetings.exportNotReady")}
              </span>
            ) : null}
          </div>
        </div>

        {exportResult && exportResult.meetingId === meeting.id ? (
          <p className="text-sm" role="status">
            {t("meetings.exportSuccess", {
              jsonFile: exportResult.jsonFile,
              markdownFile: exportResult.markdownFile,
            })}
          </p>
        ) : null}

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
          <p className="mt-2 break-words text-rose-900">
            {isUiErrorCode(job.error)
              ? t(`errors.${job.error}`)
              : job.error}
          </p>
        </details>
      ) : null}

      {summaryReady ? (
        <SpeakerSummary
          speakers={speakers}
          onOpenPeople={() => setView("people")}
        />
      ) : null}

      <section className="flex flex-col gap-3">
        <h3 className="text-lg font-semibold">{t("meetings.transcript")}</h3>
        <div className="rounded-lg border p-3">
          {audioUrl ? (
            <AudioPlayer
              src={audioUrl}
              label={t("audio.playerLabel")}
              audioRef={audioRef}
              onTimeUpdate={handleTimeUpdate}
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

      {reprocessFor === meeting.id ? (
        <ReprocessMeetingDialog
          busy={reprocessing}
          onConfirm={() => void handleReprocess()}
          onCancel={() => setReprocessFor(null)}
        />
      ) : null}

      {deleteFor === meeting.id ? (
        <DeleteMeetingDialog
          meetingTitle={meeting.title ?? t("format.untitled")}
          info={deleteInfo}
          infoLoading={deleteInfoLoading}
          busy={deleting}
          onConfirm={(deleteSpeakers) => void handleDelete(deleteSpeakers)}
          onCancel={() => setDeleteFor(null)}
        />
      ) : null}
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
