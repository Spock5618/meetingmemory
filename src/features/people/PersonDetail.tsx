import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { meetingAudioSource, toAudioUrl } from "@/features/meetings/api";
import {
  formatDate,
  formatDuration,
  formatTimestamp,
} from "@/features/meetings/format";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import { useAppStore } from "@/stores/useAppStore";

import { AudioSamplePlayer } from "./AudioSamplePlayer";
import { voiceExampleSource } from "./api";
import { ApplyNameDialog } from "./ApplyNameDialog";
import { DeletePersonDialog } from "./DeletePersonDialog";
import { MergePersonDialog } from "./MergePersonDialog";
import { PersonForm } from "./PersonForm";
import { usePeopleStore } from "./usePeopleStore";
import type { PersonListItem, PersonUpdateInput } from "./types";

interface PersonDetailProps {
  people: PersonListItem[];
}

export function PersonDetail({ people }: PersonDetailProps) {
  const { t, i18n } = useTranslation();
  const language = i18n.language === "ru" ? "ru" : "en";
  const detail = usePeopleStore((state) => state.detail);
  const detailLoading = usePeopleStore((state) => state.detailLoading);
  const voiceExamples = usePeopleStore((state) => state.voiceExamples);
  const examplesLoading = usePeopleStore((state) => state.examplesLoading);
  const busy = usePeopleStore((state) => state.busy);
  const selectedId = usePeopleStore((state) => state.selectedId);
  const updateSelected = usePeopleStore((state) => state.updateSelected);
  const mergeSelected = usePeopleStore((state) => state.mergeSelected);
  const deleteSelected = usePeopleStore((state) => state.deleteSelected);

  const [editing, setEditing] = useState(false);
  const [mergeOpen, setMergeOpen] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [pendingInput, setPendingInput] = useState<PersonUpdateInput | null>(
    null,
  );

  if (detailLoading && !detail) {
    return (
      <p className="px-2 py-6 text-sm text-muted-foreground">
        {t("people.loading")}
      </p>
    );
  }

  if (!detail || !selectedId) {
    return (
      <div className="flex h-full min-h-48 items-center justify-center rounded-lg border border-dashed p-6 text-center text-sm text-muted-foreground">
        {t("people.selectHint")}
      </div>
    );
  }

  const { person, profiles, meetings } = detail;
  const displayName = person.name ?? person.id;
  const examples = voiceExamples?.examples ?? [];

  const commit = async (input: PersonUpdateInput) => {
    setPendingInput(null);
    await updateSelected(input);
    if (usePeopleStore.getState().error === null) {
      setEditing(false);
      setNotice(t("people.updateSuccess"));
    }
  };

  const save = async (input: PersonUpdateInput) => {
    const nameChanged = (input.name ?? null) !== (person.name ?? null);
    if (nameChanged && meetings.length > 0) {
      setPendingInput(input);
      return;
    }
    await commit(input);
  };

  const showEverywhere = async () => {
    await commit({
      name: person.name,
      aliases: person.aliases,
      notes: person.notes,
      color: person.color,
      nameScope: "all",
    });
  };

  const confirmMerge = async (targetId: string) => {
    const target = people.find((entry) => entry.id === targetId);
    const targetName = target?.name ?? target?.aliases[0] ?? targetId;
    await mergeSelected(targetId);
    if (usePeopleStore.getState().error === null) {
      setMergeOpen(false);
      setNotice(t("people.mergeSuccess", { name: targetName }));
    }
  };

  const confirmDelete = async () => {
    await deleteSelected();
    if (usePeopleStore.getState().error === null) {
      setDeleteOpen(false);
      setNotice(t("people.deleteSuccess"));
    }
  };

  const openMeeting = (meetingId: string) => {
    useAppStore.getState().setView("meetings");
    void useMeetingsStore.getState().selectMeeting(meetingId);
  };

  return (
    <article className="flex flex-col gap-6">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 className="flex items-center gap-2 text-2xl font-semibold tracking-tight">
            <span
              aria-hidden="true"
              className="h-3 w-3 rounded-full bg-muted-foreground/40"
              style={person.color ? { backgroundColor: person.color } : undefined}
            />
            {displayName}
          </h2>
          <p className="text-sm text-muted-foreground">{person.id}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={busy}
            onClick={() => {
              setEditing(true);
              setNotice(null);
            }}
          >
            {t("people.edit")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={busy}
            onClick={() => {
              setMergeOpen(true);
              setNotice(null);
            }}
          >
            {t("people.merge")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="text-status-danger"
            disabled={busy}
            onClick={() => {
              setDeleteOpen(true);
              setNotice(null);
            }}
          >
            {t("people.delete")}
          </Button>
        </div>
      </header>

      {notice ? (
        <p className="text-sm" role="status">
          {notice}
        </p>
      ) : null}

      {detail.hiddenMeetings > 0 ? (
        <div
          role="status"
          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border bg-muted/40 p-3 text-sm"
        >
          <p>
            {t("people.hiddenNotice", {
              count: detail.hiddenMeetings,
              id: person.id,
            })}
          </p>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={busy}
            onClick={() => void showEverywhere()}
          >
            {t("people.showNameEverywhere")}
          </Button>
        </div>
      ) : null}

      <section className="flex flex-col gap-2">
        <div className="flex flex-col gap-1">
          <h3 className="text-lg font-semibold">
            {t("people.voiceExamples")}
          </h3>
          <p className="text-sm text-muted-foreground">
            {t("people.voiceExamplesHint")}
          </p>
        </div>
        {examplesLoading && examples.length === 0 ? (
          <p className="text-sm text-muted-foreground" role="status">
            {t("people.voiceExamplesLoading")}
          </p>
        ) : examples.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {t("people.noVoiceExamples")}
          </p>
        ) : (
          <ul className="flex flex-col gap-2">
            {examples.map((example) => (
              <li
                key={example.id}
                className="flex flex-col gap-1 rounded-lg border p-3 text-sm"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="font-medium">
                    {t(`voiceExampleCategory.${example.category}`)}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {formatDuration(example.durationMs, t)}
                  </span>
                </div>
                <div className="flex flex-wrap gap-3 text-xs text-muted-foreground">
                  <span>
                    {t("people.exampleQuality", {
                      percent: Math.round(example.quality * 100),
                    })}
                  </span>
                  <span>
                    {t("people.exampleGuess", { name: displayName })}
                  </span>
                </div>
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="flex flex-wrap gap-2 text-xs text-muted-foreground">
                    <span>
                      {t("people.exampleSource", {
                        source:
                          example.sourceMeetingTitle ??
                          example.sourceMeetingId,
                      })}
                    </span>
                    {example.sourceMeetingStartedAt ? (
                      <span>
                        {formatDate(
                          example.sourceMeetingStartedAt,
                          language,
                          t,
                        )}
                      </span>
                    ) : null}
                  </span>
                  {example.audioAvailable ? (
                    <AudioSamplePlayer
                      durationMs={example.durationMs}
                      disabled={busy}
                      label={t("people.playExample", {
                        category: t(
                          `voiceExampleCategory.${example.category}`,
                        ),
                      })}
                      source={async () => {
                        const path = await voiceExampleSource(
                          person.id,
                          example.id,
                        );
                        return path ? toAudioUrl(path) : null;
                      }}
                    />
                  ) : (
                    <span className="text-xs text-muted-foreground" role="note">
                      {t("people.exampleFileMissing")}
                    </span>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>

      {editing ? (
        <PersonForm
          person={person}
          busy={busy}
          onSubmit={(input) => void save(input)}
          onCancel={() => setEditing(false)}
        />
      ) : (
        <section className="flex flex-col gap-4">
          <div className="flex flex-col gap-2">
            <h3 className="text-sm uppercase tracking-wide text-muted-foreground">
              {t("people.aliases")}
            </h3>
            {person.aliases.length === 0 ? (
              <p className="text-sm text-muted-foreground">
                {t("people.noAliases")}
              </p>
            ) : (
              <ul className="flex flex-wrap gap-2">
                {person.aliases.map((alias) => (
                  <li
                    key={alias}
                    className="rounded-full border px-2 py-1 text-sm"
                  >
                    {alias}
                  </li>
                ))}
              </ul>
            )}
          </div>

          <div className="flex flex-col gap-2">
            <h3 className="text-sm uppercase tracking-wide text-muted-foreground">
              {t("people.notes")}
            </h3>
            <p className="whitespace-pre-wrap text-sm">
              {person.notes ?? t("people.noNotes")}
            </p>
          </div>
        </section>
      )}

      {mergeOpen ? (
        <MergePersonDialog
          people={people}
          sourceId={person.id}
          busy={busy}
          onConfirm={(targetId) => void confirmMerge(targetId)}
          onClose={() => setMergeOpen(false)}
        />
      ) : null}

      {deleteOpen ? (
        <DeletePersonDialog
          busy={busy}
          onConfirm={() => void confirmDelete()}
          onClose={() => setDeleteOpen(false)}
        />
      ) : null}

      {pendingInput ? (
        <ApplyNameDialog
          open
          count={meetings.length}
          busy={busy}
          onApplyAll={() =>
            void commit({ ...pendingInput, nameScope: "all" })
          }
          onApplyFuture={() =>
            void commit({ ...pendingInput, nameScope: "future" })
          }
          onCancel={() => setPendingInput(null)}
        />
      ) : null}

      <section className="flex flex-col gap-2">
        <h3 className="text-lg font-semibold">{t("people.profiles")}</h3>
        {profiles.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {t("people.noProfiles")}
          </p>
        ) : (
          <ul className="flex flex-col gap-2">
            {profiles.map((profile) => (
              <li
                key={profile.id}
                className="flex flex-col gap-1 rounded-lg border p-3 text-sm"
              >
                <span className="flex flex-wrap items-center justify-between gap-2">
                  <span className="font-medium">{profile.id}</span>
                  <span className="text-xs text-muted-foreground">
                    {t(`profileStatus.${profile.status}`)}
                  </span>
                </span>
                <span className="text-xs text-muted-foreground">
                  {profile.model} · {profile.modelVersion}
                </span>
                <span className="flex flex-wrap gap-3 text-xs text-muted-foreground">
                  <span>
                    {t("people.speechDuration", {
                      duration: formatDuration(profile.speechMs, t),
                    })}
                  </span>
                  <span>
                    {t("people.sampleCount", { count: profile.samples })}
                  </span>
                  <span>
                    {t("people.qualityValue", {
                      percent: Math.round(profile.quality * 100),
                    })}
                  </span>
                </span>
                <span className="text-xs text-muted-foreground">
                  {t("people.source", {
                    source:
                      profile.sourceMeetingTitle ??
                      profile.sourceMeetingId ??
                      t("people.noSource"),
                  })}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="flex flex-col gap-2">
        <h3 className="text-lg font-semibold">{t("people.meetings")}</h3>
        {meetings.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {t("people.noMeetings")}
          </p>
        ) : (
          <ul className="flex flex-col gap-2">
            {meetings.map((meeting) => {
              const audioDeleted = !meeting.audioAvailable;
              return (
                <li key={meeting.meetingId}>
                  <div className="flex flex-col gap-3 rounded-lg border p-3 text-sm">
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div className="flex flex-col gap-0.5">
                        <span className="font-medium">
                          {meeting.title ?? t("format.untitled")}
                        </span>
                        <span className="text-xs text-muted-foreground">
                          {formatDate(meeting.startedAt, language, t)}
                        </span>
                        {meeting.nameHidden ? (
                          <span className="text-xs text-muted-foreground">
                            {t("people.nameHiddenInMeeting", { id: person.id })}
                          </span>
                        ) : null}
                      </div>
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        onClick={() => openMeeting(meeting.meetingId)}
                      >
                        {t("people.openMeeting")}
                      </Button>
                    </div>

                    <div className="flex flex-col gap-2">
                      {meeting.clusters.map((cluster) => (
                        <div
                          key={cluster.localLabel}
                          className="flex flex-col gap-1"
                        >
                          <span className="flex flex-wrap gap-2 text-xs text-muted-foreground">
                            <span className="rounded-full border px-2 py-0.5">
                              {cluster.localLabel} ·{" "}
                              {t(`status.${cluster.status}`)} ·{" "}
                              {formatDuration(cluster.speechMs, t)}
                            </span>
                          </span>
                          {cluster.clips.length > 0 ? (
                            <ul
                              className="flex flex-col gap-1"
                              aria-label={t("people.excerpts")}
                            >
                              {cluster.clips.map((clip, index) => {
                                const key = `${meeting.meetingId}:${cluster.localLabel}:${clip.startMs}:${index}`;
                                return (
                                  <li
                                    key={key}
                                    className="flex flex-col gap-1 rounded bg-muted/40 px-2 py-1"
                                  >
                                    <span className="min-w-0">
                                      {clip.text ?? t("people.clipWithoutText")}
                                    </span>
                                    {audioDeleted ? (
                                      <span
                                        className="text-xs text-muted-foreground"
                                        role="note"
                                      >
                                        {t("people.clipAudioDeleted")}
                                      </span>
                                    ) : (
                                      <div className="flex flex-col gap-1">
                                        <span className="text-xs tabular-nums text-muted-foreground">
                                          {formatTimestamp(clip.startMs)}–
                                          {formatTimestamp(clip.endMs)}
                                        </span>
                                        <AudioSamplePlayer
                                          durationMs={clip.endMs - clip.startMs}
                                          startMs={clip.startMs}
                                          disabled={busy}
                                          label={t("people.playClipAt", {
                                            start: formatTimestamp(
                                              clip.startMs,
                                            ),
                                            end: formatTimestamp(clip.endMs),
                                          })}
                                          source={async () => {
                                            const path =
                                              await meetingAudioSource(
                                                meeting.meetingId,
                                              );
                                            return path
                                              ? toAudioUrl(path)
                                              : null;
                                          }}
                                        />
                                      </div>
                                    )}
                                  </li>
                                );
                              })}
                            </ul>
                          ) : null}
                        </div>
                      ))}
                    </div>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </article>
  );
}
