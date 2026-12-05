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
    Candidate as DbCandidate, EmbeddingModel, HistoryAction, HistoryActor, LinkSource,
    ProfileStatus, SpeakerLinkEventDraft, SpeakerStatus,
};
use crate::db::people::{NewPerson, PeopleRepo};
use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
use crate::db::settings::SettingsRepo;
use crate::diarize::{Cluster, Diarization};

use super::error::{IdentityError, IdentityResult};
use super::matching::{Candidate, MatchDecision, MatchResult, match_cluster};
use super::math::round6;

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

fn apply_auto(
    conn: &Connection,
    cluster: &crate::db::models::MeetingSpeaker,
    result: &MatchResult,
    at: &str,
) -> IdentityResult<()> {
    let Some(person_id) = result.person_id.clone() else {
        return Err(IdentityError::invalid("auto decision requires a person_id"));
    };
    let Some(profile_id) = result.profile_id.clone() else {
        return Err(IdentityError::invalid(
            "auto decision requires a profile_id",
        ));
    };
    let Some(score) = result.score else {
        return Err(IdentityError::invalid("auto decision requires a score"));
    };
    let score = round6(score);
    let runner_up = result.runner_up.map(round6);
    let margin = result.margin.map(round6);

    let update = SpeakerLinkUpdate {
        profile_id: Some(profile_id.clone()),
        person_id: Some(person_id.clone()),
        confidence: Some(score),
        runner_up,
        margin,
        candidates: Vec::new(),
        status: SpeakerStatus::Auto,
        link_source: Some(LinkSource::Auto),
        updated_at: at.to_string(),
    };
    let event = SpeakerLinkEventDraft {
        at: at.to_string(),
        action: HistoryAction::Match,
        actor: HistoryActor::Auto,
        meeting_speaker_id: Some(cluster.id.clone()),
        person_id: Some(person_id.clone()),
        payload: json!({
            "source": "auto",
            "profile_id": profile_id,
            "score": score,
            "runner_up": runner_up,
            "margin": margin,
        }),
    };
    MeetingSpeakersRepo::update_link_in(conn, &cluster.id, &update, Some(&event))?;
    Ok(())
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

fn apply_review(
    conn: &Connection,
    cluster: &crate::db::models::MeetingSpeaker,
    result: &MatchResult,
    at: &str,
) -> IdentityResult<()> {
    let update = SpeakerLinkUpdate {
        profile_id: None,
        person_id: None,
        confidence: result.score.map(round6),
        runner_up: result.runner_up.map(round6),
        margin: result.margin.map(round6),
        candidates: to_db_candidates(&result.candidates),
        status: SpeakerStatus::NeedsReview,
        link_source: None,
        updated_at: at.to_string(),
    };
    MeetingSpeakersRepo::update_link_in(conn, &cluster.id, &update, None)?;
    Ok(())
}

fn apply_unknown(
    conn: &Connection,
    cluster: &crate::db::models::MeetingSpeaker,
    at: &str,
) -> IdentityResult<()> {
    let update = SpeakerLinkUpdate {
        profile_id: None,
        person_id: None,
        confidence: None,
        runner_up: None,
        margin: None,
        candidates: Vec::new(),
        status: SpeakerStatus::Unknown,
        link_source: None,
        updated_at: at.to_string(),
    };
    MeetingSpeakersRepo::update_link_in(conn, &cluster.id, &update, None)?;
    Ok(())
}

fn to_db_candidates(candidates: &[Candidate]) -> Vec<DbCandidate> {
    candidates
        .iter()
        .map(|candidate| DbCandidate {
            person_id: candidate.person_id.clone(),
            profile_id: candidate.profile_id.clone(),
            score: round6(candidate.score),
        })
        .collect()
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
