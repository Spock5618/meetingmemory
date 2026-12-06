-- Model provenance does not exist in schema v1. Old meetings get NULL.
ALTER TABLE meetings ADD COLUMN diarization_model TEXT;
ALTER TABLE meetings ADD COLUMN diarization_version TEXT;
