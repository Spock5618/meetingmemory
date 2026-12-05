import type { RefObject } from "react";

interface AudioPlayerProps {
  src: string;
  label: string;
  audioRef: RefObject<HTMLAudioElement | null>;
  onTimeUpdate: (positionMs: number) => void;
}

export function AudioPlayer({
  src,
  label,
  audioRef,
  onTimeUpdate,
}: AudioPlayerProps) {
  return (
    <audio
      ref={audioRef}
      src={src}
      controls
      preload="metadata"
      aria-label={label}
      className="w-full"
      onTimeUpdate={(event) =>
        onTimeUpdate(event.currentTarget.currentTime * 1000)
      }
    />
  );
}
