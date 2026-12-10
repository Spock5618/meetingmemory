//! Transactional registration of one diarization result.
//!
//! `register_diarization` writes meeting clusters, people, voice profiles and
//! history in a single SQLite transaction. A matching decision for one cluster
//! immediately joins the live registry for the following clusters of the same
//! meeting, so a re-clustered voice does not become a duplicate person.

use std::collections::BTreeSet;

use rusqlite::Connection;
use serde_json::json;

use crate::db::Database;
use crate::db::codec::validate_local_label;
use crate::db::error::DbError;
use crate::db::history::HistoryRepo;
use crate::db::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker, SpeakerLinkUpdate};
use crate::db::meetings::MeetingsRepo;
use crate::db::models::{
    EmbeddingModel, HistoryAction, HistoryActor, LinkSource, ProfileStatus, SpeakerLinkEventDraft,
    SpeakerStatus,
};
use crate::db::people::{NewPerson, PeopleRepo};
use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
use crate::db::settings::SettingsRepo;
use crate::diarize::{Cluster, Diarization, UNKNOWN_LABEL};

use super::apply::{apply_auto, apply_review, apply_unknown};
use super::error::{IdentityError, IdentityResult};
use super::matching::{MatchDecision, MatchResult, match_cluster};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RegistrationSummary {
    pub clusters: usize,
    pub auto: usize,
    pub new_people: usize,
    pub needs_review: usize,
    pub unknown: usize,
}

/// Register all clusters of a diarization result for one existing meeting.
pub fn register_diarization(
    db: &Database,
    meeting_id: &str,
    diarization: &Diarization,
    at: &str,
) -> IdentityResult<RegistrationSummary> {
    if at.trim().is_empty() {
        return Err(IdentityError::invalid("registration timestamp is required"));
    }
    let model = validate_diarization(diarization)?;
    db.with_conn(|conn| Ok(register_in(conn, meeting_id, diarization, &model, at)))?
}

fn register_in(
    conn: &mut Connection,
    meeting_id: &str,
    diarization: &Diarization,
    model: &EmbeddingModel,
    at: &str,
) -> IdentityResult<RegistrationSummary> {
    if MeetingsRepo::get(conn, meeting_id)?.is_none() {
        return Err(IdentityError::MeetingNotFound);
    }

    let tx = conn.transaction().map_err(DbError::from)?;
    if MeetingSpeakersRepo::has_clusters(&tx, meeting_id)? {
        return Err(IdentityError::MeetingAlreadyRegistered);
    }

    let settings = SettingsRepo::identity_settings(&tx)?;
    let mut profiles = VoiceProfilesRepo::list_all(&tx)?;
    let active_model = match SettingsRepo::active_model(&tx)? {
        Some(active_model) => active_model,
        None => {
            if !profiles.is_empty() {
                return Err(IdentityError::ActiveModelMissing);
            }
            SettingsRepo::set_active_model_in(&tx, Some(model))?;
            model.clone()
        }
    };

    let mut summary = RegistrationSummary::default();
    for cluster in &diarization.clusters {
        let stored = MeetingSpeakersRepo::create_in(
            &tx,
            &NewMeetingSpeaker {
                meeting_id: meeting_id.to_string(),
                local_label: cluster.local_label.clone(),
                turns: cluster.turns.clone(),
                speech_ms: cluster.speech_ms,
                samples: cluster.samples,
                embedding: cluster.embedding.clone(),
                model: model.model.clone(),
                model_version: model.version.clone(),
                quality: cluster.quality,
                created_at: at.to_string(),
                exclusive_turns: cluster.exclusive_turns.clone(),
                active_turns: cluster.active_turns.clone(),
            },
        )?;

        let result = match_cluster(&stored, &profiles, &settings, &active_model)?;
        match result.decision {
            MatchDecision::Auto => {
                apply_auto(&tx, &stored, &result, at)?;
                summary.auto += 1;
            }
            MatchDecision::New => {
                if let Some(profile) = apply_new(&tx, &stored, cluster, &result, at)? {
                    profiles.push(profile);
                }
                summary.new_people += 1;
            }
            MatchDecision::NeedsReview => {
                apply_review(&tx, &stored, &result, at)?;
                summary.needs_review += 1;
            }
            MatchDecision::Unknown => {
                apply_unknown(&tx, &stored, at)?;
                summary.unknown += 1;
            }
        }
        summary.clusters += 1;
    }

    tx.commit().map_err(DbError::from)?;
    Ok(summary)
}

/// Re-evaluate eligible `unknown` clusters after a threshold change.
///
/// Only clusters with a concrete local label (not `SPK_UNKNOWN`), enough
/// speech for a profile and sufficient quality are considered. The stored
/// embedding is reused, so ASR and diarization are not rerun.
pub fn reconcile_unknown_clusters(
    db: &Database,
    meeting_id: &str,
    at: &str,
) -> IdentityResult<usize> {
    if at.trim().is_empty() {
        return Err(IdentityError::invalid("registration timestamp is required"));
    }
    db.with_conn(|conn| Ok(reconcile_unknown_in(conn, meeting_id, at)))?
}

fn reconcile_unknown_in(
    conn: &mut Connection,
    meeting_id: &str,
    at: &str,
) -> IdentityResult<usize> {
    if MeetingsRepo::get(conn, meeting_id)?.is_none() {
        return Err(IdentityError::MeetingNotFound);
    }

    let tx = conn.transaction().map_err(DbError::from)?;
    let settings = SettingsRepo::identity_settings(&tx)?;
    let mut profiles = VoiceProfilesRepo::list_all(&tx)?;
    let Some(active_model) = SettingsRepo::active_model(&tx)? else {
        return Ok(0);
    };
    let clusters = MeetingSpeakersRepo::list_by_meeting(&tx, meeting_id)?;
    let mut changed = 0;
    for cluster in clusters {
        if cluster.status != SpeakerStatus::Unknown
            || cluster.local_label == UNKNOWN_LABEL
            || cluster.speech_ms < settings.min_speech_profile_ms
            || cluster.quality < settings.quality_profile_min
        {
            continue;
        }
        let Ok(dim) = usize::try_from(cluster.dim) else {
            continue;
        };
        let result = match_cluster(&cluster, &profiles, &settings, &active_model)?;
        match result.decision {
            MatchDecision::Auto => {
                apply_auto(&tx, &cluster, &result, at)?;
                changed += 1;
            }
            MatchDecision::New => {
                let source = Cluster {
                    local_label: cluster.local_label.clone(),
                    turns: cluster.turns.clone(),
                    exclusive_turns: cluster.exclusive_turns.clone(),
                    active_turns: cluster.active_turns.clone(),
                    speech_ms: cluster.speech_ms,
                    embedding: cluster.embedding.clone(),
                    dim,
                    quality: cluster.quality,
                    samples: cluster.samples,
                };
                if let Some(profile) = apply_new(&tx, &cluster, &source, &result, at)? {
                    profiles.push(profile);
                }
                changed += 1;
            }
            MatchDecision::NeedsReview => {
                apply_review(&tx, &cluster, &result, at)?;
                changed += 1;
            }
            MatchDecision::Unknown => {}
        }
    }
    tx.commit().map_err(DbError::from)?;
    Ok(changed)
}

fn apply_new(
    conn: &Connection,
    cluster: &crate::db::models::MeetingSpeaker,
    source: &Cluster,
    result: &MatchResult,
    at: &str,
) -> IdentityResult<Option<crate::db::models::VoiceProfile>> {
    let person = PeopleRepo::create_in(
        conn,
        &NewPerson {
            display_name: None,
            aliases: Vec::new(),
            notes: None,
            color: None,
            created_at: at.to_string(),
        },
    )?;

    let mut profile_id = None;
    let mut created_profile = None;
    if result.auto_profile_allowed {
        let profile = VoiceProfilesRepo::create_in(
            conn,
            &NewVoiceProfile {
                person_id: person.id.clone(),
                embedding: cluster.embedding.clone(),
                model: cluster.model.clone(),
                model_version: cluster.model_version.clone(),
                source_meeting_id: Some(cluster.meeting_id.clone()),
                speech_ms: cluster.speech_ms,
                samples: source.samples,
                quality: cluster.quality,
                status: ProfileStatus::Active,
                created_at: at.to_string(),
                rejected_at: None,
            },
        )?;
        profile_id = Some(profile.id.clone());
        created_profile = Some(profile);
    }

    let update = SpeakerLinkUpdate {
        profile_id: profile_id.clone(),
        person_id: Some(person.id.clone()),
        confidence: None,
        runner_up: None,
        margin: None,
        candidates: Vec::new(),
        status: SpeakerStatus::New,
        link_source: Some(LinkSource::Auto),
        updated_at: at.to_string(),
    };
    MeetingSpeakersRepo::update_link_in(conn, &cluster.id, &update, None)?;

    HistoryRepo::append(
        conn,
        &SpeakerLinkEventDraft {
            at: at.to_string(),
            action: HistoryAction::NewPerson,
            actor: HistoryActor::Auto,
            meeting_speaker_id: Some(cluster.id.clone()),
            person_id: Some(person.id.clone()),
            payload: json!({
                "source": "auto",
                "speech_ms": cluster.speech_ms,
                "quality": cluster.quality,
            }),
        },
    )?;
    if let Some(profile_id) = &profile_id {
        HistoryRepo::append(
            conn,
            &SpeakerLinkEventDraft {
                at: at.to_string(),
                action: HistoryAction::ProfileCreate,
                actor: HistoryActor::Auto,
                meeting_speaker_id: Some(cluster.id.clone()),
                person_id: Some(person.id.clone()),
                payload: json!({
                    "source": "auto",
                    "profile_id": profile_id,
                    "speech_ms": cluster.speech_ms,
                    "quality": cluster.quality,
                    "samples": source.samples,
                }),
            },
        )?;
    }

    Ok(created_profile)
}

fn validate_diarization(diarization: &Diarization) -> IdentityResult<EmbeddingModel> {
    if diarization.clusters.is_empty() {
        return Err(IdentityError::InvalidDiarization(
            "diarization returned no clusters".to_string(),
        ));
    }
    if diarization.model.embedding_model.trim().is_empty()
        || diarization.model.model_version.trim().is_empty()
    {
        return Err(IdentityError::InvalidDiarization(
            "the diarization model and version are required".to_string(),
        ));
    }
    let dim = i64::try_from(diarization.model.dim).map_err(|_| {
        IdentityError::InvalidDiarization("the embedding dimension does not fit i64".to_string())
    })?;
    if !(1..=4096).contains(&dim) {
        return Err(IdentityError::InvalidDiarization(
            "the embedding dimension is out of range".to_string(),
        ));
    }

    let mut labels = BTreeSet::new();
    for cluster in &diarization.clusters {
        if cluster.local_label.trim().is_empty() {
            return Err(IdentityError::InvalidDiarization(
                "a cluster label must not be empty".to_string(),
            ));
        }
        validate_local_label(&cluster.local_label).map_err(|error| {
            IdentityError::InvalidDiarization(format!("invalid cluster label: {error}"))
        })?;
        if !labels.insert(cluster.local_label.as_str()) {
            return Err(IdentityError::InvalidDiarization(format!(
                "duplicate cluster label: {}",
                cluster.local_label
            )));
        }
        let cluster_dim = i64::try_from(cluster.dim).map_err(|_| {
            IdentityError::InvalidDiarization("a cluster dimension does not fit i64".to_string())
        })?;
        if cluster_dim != dim {
            return Err(IdentityError::InvalidDiarization(
                "a cluster dimension does not match the model".to_string(),
            ));
        }
        let embedding_len = i64::try_from(cluster.embedding.len()).map_err(|_| {
            IdentityError::InvalidDiarization(
                "a cluster embedding length does not fit i64".to_string(),
            )
        })?;
        if embedding_len != dim {
            return Err(IdentityError::InvalidDiarization(
                "a cluster embedding length does not match its dimension".to_string(),
            ));
        }
        if cluster.turns.is_empty() {
            return Err(IdentityError::InvalidDiarization(
                "a cluster requires at least one turn".to_string(),
            ));
        }
    }

    Ok(EmbeddingModel {
        model: diarization.model.embedding_model.clone(),
        version: diarization.model.model_version.clone(),
        dim,
    })
}
