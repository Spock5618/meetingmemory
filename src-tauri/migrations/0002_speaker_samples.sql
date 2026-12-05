-- Number of exclusive centroid segments behind a cluster.
-- Existing rows get 0: diarization did not persist this value in schema v1.
ALTER TABLE meeting_speakers
    ADD COLUMN samples INTEGER NOT NULL DEFAULT 0 CHECK (samples >= 0);
