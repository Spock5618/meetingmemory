-- MeetingMemory schema v1.
--
-- All data stays in the user's app data directory. Timestamps are ISO 8601
-- strings supplied by the caller; this schema never reads the clock.
-- Embeddings are little-endian f32 BLOBs with exactly dim * 4 bytes.

CREATE TABLE meetings (
    id TEXT PRIMARY KEY
        CHECK (
            length(id) BETWEEN 2 AND 64
            AND id GLOB '[A-Za-z0-9]*'
            AND id NOT GLOB '*[^A-Za-z0-9._-]*'
        ),
    title TEXT,
    started_at TEXT NOT NULL,
    duration_ms INTEGER NOT NULL CHECK (duration_ms >= 0),
    status TEXT NOT NULL CHECK (status IN ('imported', 'processing', 'ready', 'failed')),
    language TEXT,
    asr_provider TEXT,
    asr_model TEXT,
    audio_path TEXT,
    audio_delete_after TEXT
);

CREATE TABLE people (
    id TEXT PRIMARY KEY
        CHECK (
            length(id) >= 8
            AND substr(id, 1, 4) = 'spk_'
            AND substr(id, 5) NOT GLOB '*[^0-9]*'
        ),
    display_name TEXT,
    aliases_json TEXT NOT NULL DEFAULT '[]'
        CHECK (json_valid(aliases_json) AND json_type(aliases_json) = 'array'),
    notes TEXT,
    color TEXT CHECK (color IS NULL OR color GLOB '#[0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f]'),
    created_at TEXT NOT NULL,
    merged_into TEXT REFERENCES people(id) ON DELETE RESTRICT,
    deleted_at TEXT,
    CHECK (merged_into IS NULL OR merged_into <> id)
);

CREATE TABLE voice_profiles (
    id TEXT PRIMARY KEY
        CHECK (
            length(id) >= 7
            AND substr(id, 1, 3) = 'vp_'
            AND substr(id, 4) NOT GLOB '*[^0-9]*'
        ),
    person_id TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    embedding BLOB NOT NULL,
    dim INTEGER NOT NULL CHECK (dim >= 1 AND dim <= 4096),
    model TEXT NOT NULL CHECK (length(model) BETWEEN 1 AND 128),
    model_version TEXT NOT NULL CHECK (length(model_version) BETWEEN 1 AND 64),
    source_meeting_id TEXT REFERENCES meetings(id) ON DELETE SET NULL,
    speech_ms INTEGER NOT NULL CHECK (speech_ms >= 0),
    samples INTEGER NOT NULL CHECK (samples >= 0),
    quality REAL NOT NULL CHECK (quality >= 0.0 AND quality <= 1.0),
    status TEXT NOT NULL CHECK (status IN ('active', 'stale', 'rejected')),
    created_at TEXT NOT NULL,
    rejected_at TEXT,
    CHECK (length(embedding) = dim * 4),
    CHECK (
        (status = 'rejected' AND rejected_at IS NOT NULL)
        OR (status <> 'rejected' AND rejected_at IS NULL)
    )
);

CREATE TABLE meeting_speakers (
    id TEXT PRIMARY KEY
        CHECK (
            length(id) >= 7
            AND substr(id, 1, 3) = 'ms_'
            AND substr(id, 4) NOT GLOB '*[^0-9]*'
        ),
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    local_label TEXT NOT NULL
        CHECK (
            length(local_label) BETWEEN 1 AND 32
            AND local_label NOT GLOB '*[^A-Za-z0-9_.:-]*'
        ),
    turns_json TEXT NOT NULL
        CHECK (json_valid(turns_json) AND json_type(turns_json) = 'array' AND json_array_length(turns_json) >= 1),
    speech_ms INTEGER NOT NULL CHECK (speech_ms >= 0),
    embedding BLOB NOT NULL,
    dim INTEGER NOT NULL CHECK (dim >= 1 AND dim <= 4096),
    model TEXT NOT NULL CHECK (length(model) BETWEEN 1 AND 128),
    model_version TEXT NOT NULL CHECK (length(model_version) BETWEEN 1 AND 64),
    quality REAL NOT NULL CHECK (quality >= 0.0 AND quality <= 1.0),
    profile_id TEXT REFERENCES voice_profiles(id) ON DELETE SET NULL,
    person_id TEXT REFERENCES people(id) ON DELETE SET NULL,
    confidence REAL CHECK (confidence IS NULL OR (confidence >= 0.0 AND confidence <= 1.0)),
    runner_up REAL CHECK (runner_up IS NULL OR (runner_up >= 0.0 AND runner_up <= 1.0)),
    margin REAL CHECK (margin IS NULL OR (margin >= 0.0 AND margin <= 1.0)),
    candidates_json TEXT NOT NULL DEFAULT '[]'
        CHECK (json_valid(candidates_json) AND json_type(candidates_json) = 'array'),
    status TEXT NOT NULL CHECK (
        status IN ('auto', 'confirmed', 'new', 'needs_review', 'unknown', 'rejected', 'superseded')
    ),
    link_source TEXT CHECK (link_source IS NULL OR link_source IN ('auto', 'user')),
    superseded_by_json TEXT NOT NULL DEFAULT '[]'
        CHECK (json_valid(superseded_by_json) AND json_type(superseded_by_json) = 'array'),
    created_at TEXT NOT NULL,
    updated_at TEXT,
    UNIQUE (meeting_id, local_label),
    CHECK (length(embedding) = dim * 4),
    CHECK (
        (status IN ('auto', 'confirmed', 'new') AND person_id IS NOT NULL)
        OR (status IN ('needs_review', 'unknown', 'rejected', 'superseded') AND person_id IS NULL AND profile_id IS NULL)
    ),
    CHECK (status <> 'auto' OR profile_id IS NOT NULL),
    CHECK (
        (status IN ('auto', 'confirmed', 'new', 'rejected') AND link_source IS NOT NULL)
        OR (status IN ('needs_review', 'unknown', 'superseded') AND link_source IS NULL)
    )
);

CREATE TABLE speaker_link_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    action TEXT NOT NULL CHECK (
        action IN (
            'match', 'unmatch', 'merge_clusters', 'split_cluster', 'new_person',
            'rename', 'merge_people', 'profile_create', 'profile_reject',
            'profile_stale', 'model_migration', 'person_delete'
        )
    ),
    actor TEXT NOT NULL CHECK (actor IN ('auto', 'user', 'migration', 'system')),
    meeting_speaker_id TEXT,
    person_id TEXT,
    payload_json TEXT NOT NULL
        CHECK (json_valid(payload_json) AND json_type(payload_json) = 'object')
);

CREATE TABLE segments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    start_ms INTEGER NOT NULL CHECK (start_ms >= 0),
    end_ms INTEGER NOT NULL CHECK (end_ms > start_ms),
    local_label TEXT NOT NULL
        CHECK (
            length(local_label) BETWEEN 1 AND 32
            AND local_label NOT GLOB '*[^A-Za-z0-9_.:-]*'
        ),
    text TEXT NOT NULL,
    words_json TEXT NOT NULL DEFAULT '[]'
        CHECK (json_valid(words_json) AND json_type(words_json) = 'array')
);

CREATE TABLE jobs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    meeting_id TEXT REFERENCES meetings(id) ON DELETE CASCADE,
    type TEXT NOT NULL CHECK (length(type) BETWEEN 1 AND 64),
    status TEXT NOT NULL CHECK (status IN ('pending', 'running', 'done', 'failed', 'cancelled')),
    progress REAL NOT NULL DEFAULT 0.0 CHECK (progress >= 0.0 AND progress <= 1.0),
    error TEXT,
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_retry_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT
);

CREATE TABLE settings (
    key TEXT PRIMARY KEY CHECK (length(key) BETWEEN 1 AND 64),
    value_json TEXT NOT NULL CHECK (json_valid(value_json))
);

CREATE TABLE id_sequences (
    entity TEXT PRIMARY KEY CHECK (entity IN ('person', 'voice_profile', 'meeting_speaker')),
    next_value INTEGER NOT NULL CHECK (next_value >= 1)
);

CREATE INDEX voice_profiles_person_status_idx
    ON voice_profiles (person_id, status);
CREATE INDEX voice_profiles_model_idx
    ON voice_profiles (model, model_version, dim, status);
CREATE INDEX meeting_speakers_meeting_idx
    ON meeting_speakers (meeting_id);
CREATE INDEX speaker_link_history_speaker_idx
    ON speaker_link_history (meeting_speaker_id);
CREATE INDEX segments_meeting_start_idx
    ON segments (meeting_id, start_ms);
CREATE INDEX jobs_status_retry_idx
    ON jobs (status, next_retry_at);
CREATE INDEX meetings_started_at_idx
    ON meetings (started_at);

-- The link history is an audit log: only INSERT is allowed.
CREATE TRIGGER speaker_link_history_no_update
BEFORE UPDATE ON speaker_link_history
BEGIN
    SELECT RAISE(ABORT, 'speaker_link_history is append-only: UPDATE is forbidden');
END;

CREATE TRIGGER speaker_link_history_no_delete
BEFORE DELETE ON speaker_link_history
BEGIN
    SELECT RAISE(ABORT, 'speaker_link_history is append-only: DELETE is forbidden');
END;

-- Identity settings defaults from docs/speaker-identity.md §4.
INSERT INTO settings (key, value_json) VALUES
    ('score_auto', '0.80'),
    ('margin_auto', '0.10'),
    ('score_review', '0.70'),
    ('min_speech_match_ms', '10000'),
    ('min_speech_profile_ms', '30000'),
    ('min_speech_auto_ms', '120000'),
    ('quality_profile_min', '0.55'),
    ('quality_auto_min', '0.60'),
    ('max_profiles_per_person', '8'),
    ('top_candidates', '3');

INSERT INTO id_sequences (entity, next_value) VALUES
    ('person', 1),
    ('voice_profile', 1),
    ('meeting_speaker', 1);
