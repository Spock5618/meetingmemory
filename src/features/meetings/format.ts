import type { TFunction } from "i18next";

import type { Language } from "@/i18n";

/** Human-readable duration built from localized unit strings. */
export function formatDuration(ms: number, t: TFunction): string {
  const totalSeconds = Math.max(0, Math.round(ms / 1000));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;

  if (hours > 0) {
    return t("format.hoursMinutesSeconds", { hours, minutes, seconds });
  }
  if (minutes > 0) {
    return t("format.minutesSeconds", { minutes, seconds });
  }
  return t("format.seconds", { seconds });
}

/** Localized date and time; invalid values fall back to a safe label. */
export function formatDate(
  value: string | null,
  language: Language,
  t: TFunction,
): string {
  if (!value) {
    return t("format.unknownDate");
  }
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return t("format.unknownDate");
  }
  return new Intl.DateTimeFormat(language, {
    dateStyle: "medium",
    timeStyle: "short",
  }).format(date);
}

/** Short numeric timestamp used inside transcript rows. */
export function formatTimestamp(ms: number): string {
  const totalSeconds = Math.max(0, Math.round(ms / 1000));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  const padded = (value: number) => String(value).padStart(2, "0");

  if (hours > 0) {
    return `${hours}:${padded(minutes)}:${padded(seconds)}`;
  }
  return `${padded(minutes)}:${padded(seconds)}`;
}
