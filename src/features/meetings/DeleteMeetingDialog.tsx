import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Modal } from "@/components/ui/modal";

import type { MeetingDeletionInfo } from "./types";

interface DeleteMeetingDialogProps {
  meetingTitle: string;
  info: MeetingDeletionInfo | null;
  infoLoading: boolean;
  busy: boolean;
  onConfirm: (deleteSpeakers: boolean) => void;
  onCancel: () => void;
}

export function DeleteMeetingDialog({
  meetingTitle,
  info,
  infoLoading,
  busy,
  onConfirm,
  onCancel,
}: DeleteMeetingDialogProps) {
  const { t } = useTranslation();
  const [deleteSpeakers, setDeleteSpeakers] = useState(false);

  const names = (people: MeetingDeletionInfo["peopleDeletable"]) =>
    people
      .map((person) => person.name ?? t("speakerReview.withoutName"))
      .join(", ");
  const canOfferSpeakers = Boolean(info && info.peopleDeletable.length > 0);
  const hasSpeakers = Boolean(
    info &&
      (info.peopleDeletable.length > 0 || info.peopleShared.length > 0),
  );

  return (
    <Modal labelledBy="delete-meeting-title" busy={busy} onClose={onCancel}>
      <h2 id="delete-meeting-title" className="text-lg font-semibold">
        {t("meetings.deleteTitle", { title: meetingTitle })}
      </h2>
      <p className="text-sm text-muted-foreground">
        {t("meetings.deleteHint")}
      </p>

      {infoLoading ? (
        <p className="text-sm text-muted-foreground" role="status">
          {t("meetings.deleteInfoLoading")}
        </p>
      ) : info ? (
        canOfferSpeakers ? (
          <div className="flex flex-col gap-2 rounded-md border p-3">
            <label className="flex items-start gap-2 text-sm font-medium">
              <input
                type="checkbox"
                className="mt-0.5"
                checked={deleteSpeakers}
                onChange={(event) => setDeleteSpeakers(event.target.checked)}
              />
              <span>{t("meetings.deleteSpeakersLabel")}</span>
            </label>
            <p className="text-xs text-muted-foreground">
              {t("meetings.deleteSpeakersHint")}
            </p>
            <p className="text-xs text-muted-foreground">
              {t("meetings.deleteSpeakersEligible", {
                count: info.peopleDeletable.length,
                profiles: info.profilesDeletable,
                names: names(info.peopleDeletable),
              })}
            </p>
          </div>
        ) : (
          <p className="text-sm text-muted-foreground" role="note">
            {t(
              hasSpeakers
                ? "meetings.deleteNoDeletableSpeakers"
                : "meetings.deleteNoSpeakers",
            )}
          </p>
        )
      ) : (
        <p className="text-sm text-muted-foreground" role="note">
          {t("meetings.deleteInfoFailed")}
        </p>
      )}

      {info && info.peopleShared.length > 0 ? (
        <p className="text-xs text-muted-foreground">
          {t("meetings.deleteSpeakersShared", {
            names: names(info.peopleShared),
          })}
        </p>
      ) : null}

      <div className="flex justify-end gap-2">
        <Button
          type="button"
          variant="outline"
          disabled={busy}
          onClick={onCancel}
        >
          {t("actions.cancelDialog")}
        </Button>
        <Button
          type="button"
          variant="destructive"
          disabled={busy || infoLoading}
          onClick={() => onConfirm(canOfferSpeakers && deleteSpeakers)}
        >
          {t("meetings.deleteConfirm")}
        </Button>
      </div>
    </Modal>
  );
}