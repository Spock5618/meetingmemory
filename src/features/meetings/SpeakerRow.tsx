import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";

import { NewPersonForm } from "./NewPersonForm";
import { SpeakerSearch } from "./SpeakerSearch";
import { speakerDisplayName } from "./display";
import { formatDuration, formatTimestamp } from "./format";
import type { SpeakerView } from "./types";

interface SpeakerRowProps {
  meetingId: string;
  speaker: SpeakerView;
  audioAvailable: boolean;
  diarizerConfigured: boolean;
  busy: boolean;
  blocked: boolean;
  selected: boolean;
  onSelect: (checked: boolean) => void;
  onAssign: (localLabel: string, personId: string) => void;
  onCreate: (localLabel: string, name: string | null) => void;
  onRename: (localLabel: string, name: string) => void;
  onUnknown: (localLabel: string) => void;
  onAddProfile: (localLabel: string) => void;
  onPlayExcerpt: (startMs: number, endMs: number) => void;
  onSplit: (localLabel: string) => void;
  onUnmatch: (localLabel: string) => void;
}

function percent(value: number | null): string | null {
  return value === null ? null : `${Math.round(value * 100)}%`;
}

export function SpeakerRow({
  meetingId,
  speaker,
  audioAvailable,
  diarizerConfigured,
  busy,
  blocked,
  selected,
  onSelect,
  onAssign,
  onCreate,
  onRename,
  onUnknown,
  onAddProfile,
  onPlayExcerpt,
  onSplit,
  onUnmatch,
}: SpeakerRowProps) {
  const { t } = useTranslation();
  const [name, setName] = useState(speaker.name ?? "");
  const [showSearch, setShowSearch] = useState(false);
  const [showNew, setShowNew] = useState(false);
  const [skipped, setSkipped] = useState(false);

  const disabled = blocked || busy;
  const displayName = speakerDisplayName(speaker);
  const confidence = percent(speaker.confidence);
  const canRename =
    speaker.status === "auto" ||
    speaker.status === "confirmed" ||
    speaker.status === "new";
  const canSearch =
    speaker.status === "auto" ||
    speaker.status === "needs_review" ||
    speaker.status === "unknown";
  const canCreate =
    speaker.status === "needs_review" || speaker.status === "unknown";
  const canUnmatch =
    speaker.status === "auto" ||
    speaker.status === "confirmed" ||
    speaker.status === "new";
  const canSplit = speaker.turns.length >= 2;
  const splitEnabled = canSplit && audioAvailable && diarizerConfigured;
  const splitUnavailableHint =
    canSplit && !splitEnabled
      ? !audioAvailable
        ? t("speakerReview.splitAudioUnavailable")
        : t("speakerReview.splitModelUnavailable")
      : null;
  const profileAddHint =
    speaker.profileAdd === "speech_too_short"
      ? t("speakerReview.profile_speech_too_short")
      : speaker.profileAdd === "quality_too_low"
        ? t("speakerReview.profile_quality_too_low")
        : speaker.profileAdd === "model_mismatch"
          ? t("speakerReview.profile_model_mismatch")
          : null;

  const saveName = () => {
    const trimmed = name.trim();
    if (trimmed.length === 0 || trimmed === speaker.name) {
      return;
    }
    onRename(speaker.localLabel, trimmed);
  };

  return (
    <li
      className="flex flex-col gap-3 rounded-lg border p-3"
      aria-label={displayName}
    >
      <label className="flex items-center gap-2 text-xs text-muted-foreground">
        <input
          type="checkbox"
          checked={selected}
          disabled={disabled}
          onChange={(event) => onSelect(event.target.checked)}
        />
        {t("speakerReview.selectSpeaker", { name: displayName })}
      </label>
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <div className="flex items-center gap-2">
          <span
            aria-hidden="true"
            className="h-2.5 w-2.5 rounded-full bg-muted-foreground/40"
            style={
              speaker.color ? { backgroundColor: speaker.color } : undefined
            }
          />
          <span className="font-medium">{displayName}</span>
          <span className="text-xs text-muted-foreground">
            {t(`status.${speaker.status}`)}
          </span>
        </div>
        <div className="flex flex-wrap gap-3 text-xs text-muted-foreground">
          <span>
            {t("speakerReview.speech", {
              duration: formatDuration(speaker.speechMs, t),
            })}
          </span>
          <span>
            {t("speakerReview.quality", {
              percent: Math.round(speaker.quality * 100),
            })}
          </span>
        </div>
      </div>

      {speaker.status === "auto" ? (
        <p className="text-sm">
          {t("speakerReview.autoMatch", {
            name: displayName,
            percent: confidence ?? "—",
          })}
        </p>
      ) : null}

      {speaker.status === "confirmed" ? (
        <p className="text-sm">
          {t("speakerReview.confirmed", { name: displayName })}
        </p>
      ) : null}

      {speaker.status === "new" ? (
        <p className="text-sm">
          {speaker.name
            ? t("speakerReview.newPersonCreated", { name: speaker.name })
            : t("speakerReview.newPersonUnnamed")}
        </p>
      ) : null}

      {speaker.status === "unknown" ? (
        <p className="text-sm text-muted-foreground">
          {t("speakerReview.unknownSpeaker")}
        </p>
      ) : null}

      {speaker.status === "rejected" ? (
        <p className="text-sm text-muted-foreground">
          {t("speakerReview.rejected")}
        </p>
      ) : null}

      {speaker.status === "needs_review" && speaker.candidates.length > 0 ? (
        <div className="flex flex-col gap-1">
          <span className="text-xs uppercase tracking-wide text-muted-foreground">
            {t("speakerReview.candidates")}
          </span>
          <ul className="flex flex-wrap gap-1">
            {speaker.candidates.map((candidate) => (
              <li key={candidate.personId}>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={disabled}
                  onClick={() =>
                    onAssign(speaker.localLabel, candidate.personId)
                  }
                >
                  {t("speakerReview.thisIs", {
                    name: candidate.name ?? candidate.personId,
                    percent: percent(candidate.score) ?? "—",
                  })}
                </Button>
              </li>
            ))}
          </ul>
        </div>
      ) : null}

      {speaker.excerpt ? (
        audioAvailable ? (
          <div>
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={disabled}
              aria-label={t("speakerReview.playExcerptAt", {
                start: formatTimestamp(speaker.excerpt.startMs),
                end: formatTimestamp(speaker.excerpt.endMs),
              })}
              onClick={() =>
                onPlayExcerpt(
                  speaker.excerpt?.startMs ?? 0,
                  speaker.excerpt?.endMs ?? 0,
                )
              }
            >
              {t("speakerReview.playExcerpt")}
            </Button>
          </div>
        ) : (
          <p className="text-xs text-muted-foreground" role="note">
            {t("speakerReview.audioDeleted")}
          </p>
        )
      ) : null}

      {speaker.profileAdd === "available" ? (
        <div>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={disabled}
            onClick={() => onAddProfile(speaker.localLabel)}
          >
            {t("speakerReview.addProfile")}
          </Button>
        </div>
      ) : null}

      {speaker.profileAdd === "recorded" ? (
        <p className="text-xs text-muted-foreground">
          {t("speakerReview.profileRecorded")}
        </p>
      ) : null}

      {speaker.profileAdd === "similarity_high" ? (
        <p className="text-xs text-muted-foreground">
          {t("speakerReview.profileSimilarityHigh")}
        </p>
      ) : null}

      {profileAddHint ? (
        <p className="text-xs text-muted-foreground">{profileAddHint}</p>
      ) : null}

      {canRename ? (
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            saveName();
          }}
        >
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-xs uppercase tracking-wide text-muted-foreground">
              {t("speakerReview.name")}
            </span>
            <input
              type="text"
              value={name}
              disabled={disabled}
              onChange={(event) => setName(event.target.value)}
              className="rounded-md border px-2 py-1 text-sm"
            />
          </label>
          <Button
            type="submit"
            size="sm"
            disabled={disabled || name.trim().length === 0}
          >
            {t("speakerReview.save")}
          </Button>
        </form>
      ) : null}

      {speaker.status === "auto" && speaker.personId ? (
        <div>
          <Button
            type="button"
            size="sm"
            disabled={disabled}
            onClick={() => {
              if (speaker.personId) {
                onAssign(speaker.localLabel, speaker.personId);
              }
            }}
          >
            {t("speakerReview.confirm")}
          </Button>
        </div>
      ) : null}

      {skipped ? (
        <p className="text-xs text-muted-foreground">
          {t("speakerReview.skipped")}
        </p>
      ) : null}

      {speaker.status === "needs_review" && !skipped ? (
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={disabled}
            onClick={() => onUnknown(speaker.localLabel)}
          >
            {t("speakerReview.unknown")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={disabled}
            onClick={() => setSkipped(true)}
          >
            {t("speakerReview.skip")}
          </Button>
        </div>
      ) : null}

      {canSearch || canCreate ? (
        <div className="flex flex-wrap gap-2">
          {canSearch ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={disabled}
              aria-expanded={showSearch}
              onClick={() => setShowSearch((value) => !value)}
            >
              {t("speakerReview.search")}
            </Button>
          ) : null}
          {canCreate ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={disabled}
              aria-expanded={showNew}
              onClick={() => setShowNew((value) => !value)}
            >
              {t("speakerReview.newPerson")}
            </Button>
          ) : null}
        </div>
      ) : null}

      {showSearch && canSearch ? (
        <SpeakerSearch
          meetingId={meetingId}
          localLabel={speaker.localLabel}
          disabled={disabled}
          onSelect={(personId) =>
            onAssign(speaker.localLabel, personId)
          }
        />
      ) : null}

      {showNew && canCreate ? (
        <NewPersonForm
          eligibility={speaker.profileEligibility}
          disabled={disabled}
          onCreate={(newName) => {
            setShowNew(false);
            onCreate(speaker.localLabel, newName);
          }}
          onCancel={() => setShowNew(false)}
        />
      ) : null}

      {canSplit || canUnmatch ? (
        <div className="flex flex-wrap gap-2">
          {canSplit ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={disabled || !splitEnabled}
              onClick={() => onSplit(speaker.localLabel)}
            >
              {t("speakerReview.split")}
            </Button>
          ) : null}
          {canUnmatch ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={disabled}
              onClick={() => onUnmatch(speaker.localLabel)}
            >
              {t("speakerReview.unmatch")}
            </Button>
          ) : null}
        </div>
      ) : null}

      {splitUnavailableHint ? (
        <p className="text-xs text-muted-foreground" role="note">
          {splitUnavailableHint}
        </p>
      ) : null}

      {blocked ? (
        <p className="text-xs text-muted-foreground">
          {t("speakerReview.waitProcessing")}
        </p>
      ) : null}
    </li>
  );
}
