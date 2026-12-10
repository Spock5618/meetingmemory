-- UX-003 / ADR 0016: short-window attribution kept separately from turns.
-- Applied migrations are never edited; this file is append-only.

ALTER TABLE meeting_speakers ADD COLUMN exclusive_turns_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE meeting_speakers ADD COLUMN active_turns_json TEXT NOT NULL DEFAULT '[]';

ALTER TABLE segments ADD COLUMN speakers_json TEXT NOT NULL DEFAULT '[]';
