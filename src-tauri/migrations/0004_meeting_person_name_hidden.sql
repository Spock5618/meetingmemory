-- Per-meeting visibility of a person's directory name.
--
-- A row means "show the stable spk_XXXX in this meeting instead of the
-- person's current name". The decision is per meeting x person, so merging or
-- splitting clusters and reprocessing a meeting never lose it. Removing the
-- row (or all rows for a person) makes the name visible again.

CREATE TABLE meeting_person_name_hidden (
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    person_id  TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    hidden_at  TEXT NOT NULL,
    PRIMARY KEY (meeting_id, person_id)
);

CREATE INDEX meeting_person_name_hidden_person_idx
    ON meeting_person_name_hidden (person_id);
