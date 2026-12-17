//! Build and write a `transcript.json` v2 plus its Markdown rendering.
//!
//! The export is read-only: it takes one consistent database snapshot, builds
//! the whole document in memory, and only then writes files. `superseded`
//! clusters and any dangling speaker reference abort the export instead of
//! producing a silently corrupted contract for agents.

mod auto;
mod error;
mod files;
mod markdown;
mod transcript;

#[cfg(test)]
mod tests;

use std::path::Path;

use rusqlite::Connection;

use crate::db::Database;
use crate::db::codec::{validate_local_label, validate_meeting_id};
use crate::db::jobs::JobsRepo;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::MeetingsRepo;
use crate::db::models::{
    Candidate, EmbeddingModel, Meeting, MeetingSpeaker, MeetingStatus, Person, SpeakerStatus,
};
use crate::db::name_visibility::NameVisibilityRepo;
use crate::db::people::PeopleRepo;
use crate::db::profiles::VoiceProfilesRepo;
use crate::db::segments::SegmentsRepo;
use crate::db::settings::SettingsRepo;
use crate::queue::time::parse_rfc3339_ms;

pub use auto::{
    AUTO_EXPORT_FAILED_EVENT, AutoExportError, AutoExportFailure, auto_export_failure_after_ready,
    auto_export_if_enabled, export_meeting_to_directory, ready_meeting_ids_for_people,
    reexport_if_enabled, resolve_directory, validate_writable_directory,
};
pub use error::{ExportError, ExportResult};
pub use files::{ExportFiles, readable_file_stem, write_named_pair, write_pair};
pub use markdown::render_markdown;
pub use transcript::{
    AsrInfo, DiarizationInfo, EmbeddingInfo, Generator, MeetingExport, SegmentExport,
    SegmentSpeakerExport, SegmentStatus, SpeakerExport, TranscriptExport, WordExport,
};

/// Language used by the Markdown renderer. JSON is locale independent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportLocale {
    Ru,
    En,
}

impl ExportLocale {
    /// Unknown locales fall back to English; the UI only sends `ru` or `en`.
    pub fn parse(value: &str) -> Self {
        if value.eq_ignore_ascii_case("ru") {
            Self::Ru
        } else {
            Self::En
        }
    }
}

const MAX_SPEAKERS: usize = 256;
const MAX_TITLE_CHARS: usize = 500;
const MAX_NAME_CHARS: usize = 200;

/// Build the export document from one snapshot of the database.
pub fn build_export(
    db: &Database,
    meeting_id: &str,
    exported_at: &str,
) -> ExportResult<TranscriptExport> {
    validate_meeting_id(meeting_id).map_err(|_| ExportError::MeetingNotFound)?;
    if parse_rfc3339_ms(exported_at).is_none() {
        return Err(ExportError::Inconsistent(
            "exported_at is not canonical UTC",
        ));
    }
    db.with_conn(|conn| Ok(build_export_with_conn(conn, meeting_id, exported_at)))?
}

/// Write both files into the selected directory.
pub fn write_export(
    directory: &Path,
    meeting_id: &str,
    transcript: &TranscriptExport,
    locale: ExportLocale,
) -> ExportResult<ExportFiles> {
    write_pair(directory, meeting_id, transcript, locale)
}

fn build_export_with_conn(
    conn: &Connection,
    meeting_id: &str,
    exported_at: &str,
) -> ExportResult<TranscriptExport> {
    let meeting = MeetingsRepo::get(conn, meeting_id)?.ok_or(ExportError::MeetingNotFound)?;

    if JobsRepo::active_for_meeting(conn, meeting_id)?.is_some() {
        return Err(ExportError::MeetingBusy);
    }
    if meeting.status != MeetingStatus::Ready {
        return Err(ExportError::MeetingNotReady);
    }

    let mut clusters: Vec<MeetingSpeaker> = MeetingSpeakersRepo::list_by_meeting(conn, meeting_id)?
        .into_iter()
        .filter(|cluster| cluster.status != SpeakerStatus::Superseded)
        .collect();
    clusters.sort_by(|left, right| {
        first_turn_start(left)
            .cmp(&first_turn_start(right))
            .then_with(|| left.local_label.cmp(&right.local_label))
    });

    let generator = build_generator(conn, &meeting, &clusters)?;
    let hidden_people = NameVisibilityRepo::hidden_person_ids_for_meeting(conn, meeting_id)?;
    let speakers = build_speakers(conn, &clusters, &hidden_people)?;
    let score_review = SettingsRepo::identity_settings(conn)?.score_review;
    let similarity_by_label = build_similarity_map(conn, &clusters)?;
    let segments = build_segments(
        conn,
        meeting_id,
        &speakers,
        &similarity_by_label,
        &hidden_people,
        score_review,
    )?;

    Ok(TranscriptExport {
        version: 2,
        exported_at: exported_at.to_string(),
        generator,
        meeting: build_meeting(&meeting),
        speakers,
        segments,
    })
}

/// Effective cosine similarity per local label, including clusters whose
/// confidence was not stored because their profile came from the same cluster.
fn build_similarity_map(
    conn: &Connection,
    clusters: &[MeetingSpeaker],
) -> ExportResult<std::collections::HashMap<String, Option<f64>>> {
    let mut map = std::collections::HashMap::with_capacity(clusters.len());
    for cluster in clusters {
        let mut similarity = valid_confidence(cluster.confidence);
        if similarity.is_none()
            && let Some(profile_id) = cluster.profile_id.as_deref()
        {
            let profile = VoiceProfilesRepo::get(conn, profile_id)?;
            if let Some(profile) = profile
                && profile.model == cluster.model
                && profile.model_version == cluster.model_version
                && profile.dim == cluster.dim
            {
                if profile.source_meeting_id.as_deref() == Some(cluster.meeting_id.as_str()) {
                    similarity = valid_confidence(Some(cluster.quality));
                } else {
                    similarity =
                        crate::identity::math::cosine(&cluster.embedding, &profile.embedding)
                            .ok()
                            .and_then(|value| valid_confidence(Some(value)));
                }
            }
        }
        map.insert(cluster.local_label.clone(), similarity);
    }
    Ok(map)
}

fn build_generator(
    conn: &Connection,
    meeting: &Meeting,
    clusters: &[MeetingSpeaker],
) -> ExportResult<Generator> {
    let embedding = if let Some(first) = clusters.first() {
        validate_embedding_info(&first.model, &first.model_version, first.dim)?;
        for cluster in &clusters[1..] {
            if cluster.model != first.model
                || cluster.model_version != first.model_version
                || cluster.dim != first.dim
            {
                return Err(ExportError::Inconsistent(
                    "meeting clusters use different embedding models",
                ));
            }
        }
        EmbeddingInfo {
            model: first.model.clone(),
            version: first.model_version.clone(),
            dim: first.dim,
        }
    } else {
        let active: Option<EmbeddingModel> = SettingsRepo::active_model(conn)?;
        let Some(model) = active else {
            return Err(ExportError::Inconsistent(
                "no embedding model is available for a meeting without clusters",
            ));
        };
        validate_embedding_info(&model.model, &model.version, model.dim)?;
        EmbeddingInfo {
            model: model.model,
            version: model.version,
            dim: model.dim,
        }
    };

    let asr = match (
        non_empty(meeting.asr_provider.as_deref()),
        non_empty(meeting.asr_model.as_deref()),
    ) {
        (Some(provider), Some(model)) => Some(AsrInfo {
            provider: provider.to_string(),
            model: model.to_string(),
            // ASR version is not stored in schema v1.
            version: None,
        }),
        _ => None,
    };

    let diarization =
        non_empty(meeting.diarization_model.as_deref()).map(|model| DiarizationInfo {
            model: model.to_string(),
            version: non_empty(meeting.diarization_version.as_deref()).map(str::to_string),
        });

    Ok(Generator {
        app: "MeetingMemory".to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        asr,
        diarization,
        embedding,
    })
}

fn build_meeting(meeting: &Meeting) -> MeetingExport {
    let started_at = parse_rfc3339_ms(&meeting.started_at).map(|_| meeting.started_at.clone());
    let date = started_at.as_ref().map(|value| value[..10].to_string());
    let title = meeting
        .title
        .as_deref()
        .map(|value| truncate(value.trim(), MAX_TITLE_CHARS))
        .filter(|value| !value.is_empty());
    let language = meeting
        .language
        .as_deref()
        .filter(|value| is_language(value))
        .map(str::to_string);

    MeetingExport {
        id: meeting.id.clone(),
        title,
        date,
        started_at,
        duration_ms: meeting.duration_ms.max(0),
        language,
    }
}

fn build_speakers(
    conn: &Connection,
    clusters: &[MeetingSpeaker],
    hidden_people: &std::collections::BTreeSet<String>,
) -> ExportResult<Vec<SpeakerExport>> {
    if clusters.len() > MAX_SPEAKERS {
        return Err(ExportError::Inconsistent("too many speakers"));
    }

    let mut speakers = Vec::with_capacity(clusters.len());
    for cluster in clusters {
        validate_local_label(&cluster.local_label)
            .map_err(|_| ExportError::Inconsistent("invalid local label"))?;
        if cluster.speech_ms < 0 {
            return Err(ExportError::Inconsistent("negative speech duration"));
        }

        let person = match cluster.person_id.as_deref() {
            Some(person_id) => Some(load_person(conn, person_id)?),
            None => None,
        };
        // A hidden name is exported as `name: null`; the stable person and
        // cluster IDs keep the contract usable for agents.
        let hide_name = cluster
            .person_id
            .as_deref()
            .is_some_and(|person_id| hidden_people.contains(person_id));
        speakers.push(build_speaker(cluster, person.as_ref(), hide_name)?);
    }
    Ok(speakers)
}

fn build_speaker(
    cluster: &MeetingSpeaker,
    person: Option<&Person>,
    hide_name: bool,
) -> ExportResult<SpeakerExport> {
    let linked_status = matches!(
        cluster.status,
        SpeakerStatus::Auto | SpeakerStatus::Confirmed | SpeakerStatus::New
    );

    let (id, profile_id, confidence, suggested_id) = if linked_status {
        let person_id = cluster
            .person_id
            .clone()
            .ok_or(ExportError::Inconsistent("linked cluster has no person"))?;
        validate_person_id(&person_id)?;

        let profile_id = match cluster.profile_id.as_deref() {
            Some(value) => {
                validate_profile_id(value)?;
                Some(value.to_string())
            }
            None => None,
        };

        match cluster.status {
            SpeakerStatus::Auto => {
                if profile_id.is_none() {
                    return Err(ExportError::Inconsistent(
                        "auto cluster has no voice profile",
                    ));
                }
                let confidence = valid_confidence(cluster.confidence)
                    .ok_or(ExportError::Inconsistent("auto cluster has no confidence"))?;
                (Some(person_id.clone()), profile_id, Some(confidence), None)
            }
            SpeakerStatus::Confirmed => {
                let confidence = match cluster.confidence {
                    Some(value) => Some(valid_confidence(Some(value)).ok_or(
                        ExportError::Inconsistent("confirmed confidence is out of range"),
                    )?),
                    None => None,
                };
                (Some(person_id.clone()), profile_id, confidence, None)
            }
            SpeakerStatus::New => (Some(person_id.clone()), profile_id, None, None),
            _ => unreachable!("linked status is checked above"),
        }
    } else {
        match cluster.status {
            SpeakerStatus::NeedsReview => {
                if cluster.person_id.is_some() || cluster.profile_id.is_some() {
                    return Err(ExportError::Inconsistent(
                        "needs_review cluster references a person",
                    ));
                }
                let confidence = match cluster.confidence {
                    Some(value) => Some(valid_confidence(Some(value)).ok_or(
                        ExportError::Inconsistent("needs_review confidence is out of range"),
                    )?),
                    None => None,
                };
                let suggested_id = match cluster.candidates.first() {
                    Some(candidate) => Some(validate_candidate(candidate)?),
                    None => None,
                };
                (None, None, confidence, suggested_id)
            }
            SpeakerStatus::Unknown | SpeakerStatus::Rejected => {
                if cluster.person_id.is_some() || cluster.profile_id.is_some() {
                    return Err(ExportError::Inconsistent(
                        "unlinked cluster references a person",
                    ));
                }
                (None, None, None, None)
            }
            SpeakerStatus::Superseded => {
                return Err(ExportError::Inconsistent(
                    "superseded cluster reached the export",
                ));
            }
            _ => unreachable!("linked status is checked above"),
        }
    };

    let name = if id.is_some() && !hide_name {
        person
            .and_then(|person| person.display_name.as_deref())
            .map(|value| truncate(value.trim(), MAX_NAME_CHARS))
            .filter(|value| !value.is_empty())
    } else {
        None
    };

    Ok(SpeakerExport {
        local_label: cluster.local_label.clone(),
        id,
        name,
        status: cluster.status,
        speech_ms: cluster.speech_ms,
        confidence,
        suggested_id,
        profile_id,
    })
}

fn build_segments(
    conn: &Connection,
    meeting_id: &str,
    speakers: &[SpeakerExport],
    similarity_by_label: &std::collections::HashMap<String, Option<f64>>,
    hidden_people: &std::collections::BTreeSet<String>,
    score_review: f64,
) -> ExportResult<Vec<SegmentExport>> {
    let by_label: std::collections::HashMap<&str, &SpeakerExport> = speakers
        .iter()
        .map(|speaker| (speaker.local_label.as_str(), speaker))
        .collect();

    let mut segments = SegmentsRepo::list_by_meeting(conn, meeting_id)?;
    segments.sort_by(|left, right| {
        left.start_ms
            .cmp(&right.start_ms)
            .then_with(|| left.end_ms.cmp(&right.end_ms))
            .then_with(|| left.local_label.cmp(&right.local_label))
    });

    let mut exported = Vec::with_capacity(segments.len());
    for segment in segments {
        if segment.start_ms < 0 || segment.end_ms <= segment.start_ms {
            return Err(ExportError::Inconsistent("invalid segment range"));
        }

        let source_speakers = if segment.speakers.is_empty() {
            vec![crate::db::models::WordSpeaker {
                local_label: segment.local_label.clone(),
                similarity: similarity_by_label
                    .get(segment.local_label.as_str())
                    .copied()
                    .flatten(),
            }]
        } else {
            segment.speakers.clone()
        };

        let mut attributed = Vec::with_capacity(source_speakers.len());
        let mut linked = 0;
        for item in &source_speakers {
            let speaker =
                by_label
                    .get(item.local_label.as_str())
                    .ok_or(ExportError::Inconsistent(
                        "segment references an unknown speaker label",
                    ))?;
            let similarity = item
                .similarity
                .or_else(|| {
                    similarity_by_label
                        .get(item.local_label.as_str())
                        .copied()
                        .flatten()
                })
                .or(speaker.confidence)
                .and_then(|value| valid_confidence(Some(value)));
            let suggested = speaker.id.is_none() && speaker.suggested_id.is_some();
            let (person_id, name) = if let Some(person_id) = speaker.id.clone() {
                linked += 1;
                (Some(person_id), speaker.name.clone())
            } else if let Some(person_id) = speaker.suggested_id.clone() {
                let person = load_person(conn, &person_id)?;
                let name = if hidden_people.contains(&person_id) {
                    None
                } else {
                    person
                        .display_name
                        .as_deref()
                        .map(|value| truncate(value.trim(), MAX_NAME_CHARS))
                        .filter(|value| !value.is_empty())
                };
                (Some(person_id), name)
            } else {
                (None, None)
            };
            let below_threshold = similarity.is_some_and(|score| score < score_review);
            attributed.push(SegmentSpeakerExport {
                person_id,
                name,
                similarity,
                suggested,
                below_threshold,
            });
        }
        attributed.dedup_by(|left, right| {
            left.person_id.is_some()
                && left.person_id == right.person_id
                && left.similarity == right.similarity
        });

        let unintelligible = segment.text.trim().is_empty();
        let status = if unintelligible {
            SegmentStatus::Unintelligible
        } else if linked == 0 {
            SegmentStatus::UnknownSpeaker
        } else {
            SegmentStatus::Ok
        };
        let overlap = source_speakers.len() > 1;

        let mut words = Vec::with_capacity(segment.words.len());
        if !unintelligible {
            for word in segment.words {
                if word.start_ms < segment.start_ms
                    || word.end_ms > segment.end_ms
                    || word.start_ms > word.end_ms
                {
                    return Err(ExportError::Inconsistent(
                        "word timestamps fall outside the segment",
                    ));
                }
                let confidence = match word.confidence {
                    Some(value) => Some(
                        valid_confidence(Some(value))
                            .ok_or(ExportError::Inconsistent("word confidence is out of range"))?,
                    ),
                    None => None,
                };
                words.push(WordExport {
                    text: word.text,
                    start_ms: word.start_ms,
                    end_ms: word.end_ms,
                    confidence,
                });
            }
        }

        exported.push(SegmentExport {
            start_ms: segment.start_ms,
            end_ms: segment.end_ms,
            text: if unintelligible {
                String::new()
            } else {
                segment.text
            },
            speakers: attributed,
            overlap,
            status,
            words,
        });
    }
    Ok(exported)
}

fn load_person(conn: &Connection, person_id: &str) -> ExportResult<Person> {
    validate_person_id(person_id)?;
    match PeopleRepo::get(conn, person_id)? {
        Some(person) if person.deleted_at.is_none() && person.merged_into.is_none() => Ok(person),
        _ => Err(ExportError::Inconsistent("linked person is unavailable")),
    }
}

fn validate_candidate(candidate: &Candidate) -> ExportResult<String> {
    validate_person_id(&candidate.person_id)?;
    if !(0.0..=1.0).contains(&candidate.score) {
        return Err(ExportError::Inconsistent("candidate score is out of range"));
    }
    Ok(candidate.person_id.clone())
}

fn validate_embedding_info(model: &str, version: &str, dim: i64) -> ExportResult<()> {
    if model.trim().is_empty() || version.trim().is_empty() {
        return Err(ExportError::Inconsistent("embedding model is incomplete"));
    }
    if !(1..=4096).contains(&dim) {
        return Err(ExportError::Inconsistent(
            "embedding dimension is out of range",
        ));
    }
    Ok(())
}

fn validate_person_id(value: &str) -> ExportResult<()> {
    if valid_prefixed_id(value, "spk_") {
        Ok(())
    } else {
        Err(ExportError::Inconsistent("invalid person id"))
    }
}

fn validate_profile_id(value: &str) -> ExportResult<()> {
    if valid_prefixed_id(value, "vp_") {
        Ok(())
    } else {
        Err(ExportError::Inconsistent("invalid profile id"))
    }
}

fn valid_prefixed_id(value: &str, prefix: &str) -> bool {
    match value.strip_prefix(prefix) {
        Some(digits) => digits.len() >= 4 && digits.bytes().all(|byte| byte.is_ascii_digit()),
        None => false,
    }
}

fn valid_confidence(value: Option<f64>) -> Option<f64> {
    value.filter(|score| (0.0..=1.0).contains(score))
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn truncate(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}

fn is_language(value: &str) -> bool {
    let mut parts = value.split('-');
    let Some(primary) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&primary.len()) || !primary.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return false;
    }
    parts.all(|part| {
        (2..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
    })
}

fn first_turn_start(cluster: &MeetingSpeaker) -> i64 {
    cluster
        .turns
        .iter()
        .map(|turn| turn.start_ms)
        .min()
        .unwrap_or(i64::MAX)
}
