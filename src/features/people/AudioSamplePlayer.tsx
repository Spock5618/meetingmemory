import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { formatTimestamp } from "@/features/meetings/format";

interface AudioSamplePlayerProps {
  /** Lazily resolves the playable URL. `null` means the file is unavailable. */
  source: () => Promise<string | null>;
  /** Length of the playable fragment in milliseconds. */
  durationMs: number;
  /** Offset of the fragment inside the source file. */
  startMs?: number;
  disabled?: boolean;
  label: string;
}

/**
 * Compact inline player for a voice fragment. It shows play/pause, a seek bar
 * and timecode, and stops at the end of the fragment instead of playing the
 * rest of the meeting audio.
 */
export function AudioSamplePlayer({
  source,
  durationMs,
  startMs = 0,
  disabled = false,
  label,
}: AudioSamplePlayerProps) {
  const { t } = useTranslation();
  const audioRef = useRef<HTMLAudioElement>(null);
  const sourceUrl = useRef<string | null>(null);
  const [playing, setPlaying] = useState(false);
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState(false);
  const [positionMs, setPositionMs] = useState(0);

  const ensureSource = async () => {
    const audio = audioRef.current;
    if (!audio) {
      return null;
    }
    if (sourceUrl.current) {
      return sourceUrl.current;
    }
    setLoading(true);
    try {
      const url = await source();
      if (!url) {
        setFailed(true);
        return null;
      }
      sourceUrl.current = url;
      audio.src = url;
      return url;
    } catch {
      setFailed(true);
      return null;
    } finally {
      setLoading(false);
    }
  };

  const toggle = async () => {
    const audio = audioRef.current;
    if (!audio) {
      return;
    }
    if (playing) {
      audio.pause();
      setPlaying(false);
      return;
    }
    if (!(await ensureSource())) {
      return;
    }
    const endMs = startMs + durationMs;
    if (
      audio.currentTime * 1000 < startMs ||
      audio.currentTime * 1000 >= endMs
    ) {
      audio.currentTime = startMs / 1000;
      setPositionMs(0);
    }
    try {
      await audio.play();
      setPlaying(true);
    } catch {
      setFailed(true);
    }
  };

  const updatePosition = () => {
    const audio = audioRef.current;
    if (!audio) {
      return;
    }
    const relative = audio.currentTime * 1000 - startMs;
    if (relative >= durationMs) {
      audio.pause();
      setPlaying(false);
      setPositionMs(durationMs);
      return;
    }
    setPositionMs(Math.max(0, relative));
  };

  const seek = (value: number) => {
    const audio = audioRef.current;
    if (!audio) {
      return;
    }
    const next = Math.min(Math.max(value, 0), durationMs);
    audio.currentTime = (startMs + next) / 1000;
    setPositionMs(next);
  };

  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-center gap-2">
        <button
          type="button"
          aria-label={playing ? t("people.pauseExample") : label}
          disabled={disabled || loading || failed}
          onClick={() => void toggle()}
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full border text-xs transition-colors hover:bg-accent disabled:pointer-events-none disabled:opacity-50"
        >
          <span aria-hidden="true">{playing ? "❚❚" : "▶"}</span>
        </button>
        <input
          type="range"
          min={0}
          max={durationMs}
          step={100}
          value={Math.min(positionMs, durationMs)}
          onChange={(event) => seek(Number(event.target.value))}
          disabled={disabled || loading || failed}
          aria-label={t("people.seekExample", { label })}
          className="h-1 min-w-24 flex-1 cursor-pointer accent-current disabled:opacity-50"
        />
        <span className="w-20 shrink-0 text-right text-xs tabular-nums text-muted-foreground">
          {formatTimestamp(positionMs)} / {formatTimestamp(durationMs)}
        </span>
      </div>
      {failed ? (
        <span className="text-xs text-muted-foreground" role="note">
          {t("people.exampleFileMissing")}
        </span>
      ) : null}
      <audio
        ref={audioRef}
        className="hidden"
        onTimeUpdate={updatePosition}
        onEnded={() => {
          setPlaying(false);
          setPositionMs(durationMs);
        }}
        onPause={() => setPlaying(false)}
        onPlay={() => setPlaying(true)}
      />
    </div>
  );
}
