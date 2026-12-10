-- UX-003 follow-up: create a voice profile from 10 s of speech.
-- Only the shipped default (30 s) is migrated; a user-chosen value stays.

UPDATE settings
SET value_json = '10000'
WHERE key = 'min_speech_profile_ms' AND value_json = '30000';
