//! Manual speaker decisions for one meeting.
//!
//! These operations read settings and voice profiles, compare embeddings in
//! Rust, and write the cluster, person, profile and history in one SQLite
//! transaction. Embeddings, raw SQL and personal data never leave this layer.
//! Merge, split and unmatch are intentionally out of scope and belong to a
//! later task.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde_json::json;

use crate::db::Database;
use crate::db::codec::{validate_local_label, validate_meeting_id};
use crate::db::history::HistoryRepo;
use crate::db::meeting_speakers::{MeetingSpeakersRepo, SpeakerLinkUpdate};
use crate::db::models::{
    EmbeddingModel, HistoryAction, HistoryActor, LinkSource, MeetingSpeaker, ProfileStatus,
    SpeakerLinkEventDraft, SpeakerStatus, VoiceProfile,
};
use crate::db::people::{NewPerson, PeopleRepo};
use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
use crate::db::settings::SettingsRepo;

use super::error::{IdentityError, IdentityResult};
use super::math::{cosine, round6};

/// One person available for a manual match, with the best compatible profile.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonMatch {
    pub person_id: String,
    pub profile_id: String,
    pub score: f64,
}

/// Search compatible active people by display name or alias.
pub fn search_people_for_cluster(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    query: &str,
    limit: usize,
) -> IdentityResult<Vec<PersonMatch>> {
    validate_args(meeting_id, local_label, "")?;
    db.with_conn(|conn| Ok(search_in(conn, meeting_id, local_label, query, limit)))?
}

/// Confirm an existing person for a cluster.
pub fn assign_existing_person(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    person_id: &str,
    at: &str,
) -> IdentityResult<()> {
    validate_args(meeting_id, local_label, at)?;
    if person_id.trim().is_empty() {
        return Err(IdentityError::PersonNotFound);
    }
    db.with_conn(|conn| Ok(assign_in(conn, meeting_id, local_label, person_id, at)))??;
    Ok(())
}

/// Create a new person for a cluster, optionally with a voice profile.
pub fn create_person_for_cluster(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    name: Option<&str>,
    at: &str,
) -> IdentityResult<()> {
    validate_args(meeting_id, local_label, at)?;
    let clean_name = name.and_then(clean_name);
    db.with_conn(|conn| {
        Ok(create_in(
            conn,
            meeting_id,
            local_label,
            clean_name.as_deref(),
            at,
        ))
    })??;
    Ok(())
}

/// Rename the person linked to a cluster without changing the link status.
pub fn rename_linked_person(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    name: &str,
    at: &str,
) -> IdentityResult<()> {
    validate_args(meeting_id, local_label, at)?;
    let clean_name = clean_name(name).ok_or(IdentityError::InvalidName)?;
    db.with_conn(|conn| Ok(rename_in(conn, meeting_id, local_label, &clean_name, at)))??;
    Ok(())
}

/// Mark a `needs_review` cluster as unknown. Writes no history.
pub fn mark_unknown(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    at: &str,
) -> IdentityResult<()> {
    validate_args(meeting_id, local_label, at)?;
    db.with_conn(|conn| Ok(mark_unknown_in(conn, meeting_id, local_label, at)))??;
    Ok(())
}

fn search_in(
    conn: &Connection,
    meeting_id: &str,
    local_label: &str,
    query: &str,
    limit: usize,
) -> IdentityResult<Vec<PersonMatch>> {
    let cluster = load_cluster(conn, meeting_id, local_label)?;
    let _settings = SettingsRepo::identity_settings(conn)?;

    if !has_positive_norm(&cluster.embedding) {
        return Ok(Vec::new());
    }

    let profiles = VoiceProfilesRepo::list_active_by_model(
        conn,
        &cluster.model,
        &cluster.model_version,
        cluster.dim,
    )?;
    let best_by_person = best_profiles_by_person(&cluster, &profiles)?;

    let needle = query.trim().to_lowercase();
    let mut matches = Vec::new();
    for (person_id, (profile_id, score)) in best_by_person {
        let Some(person) = PeopleRepo::get(conn, &person_id)? else {
            continue;
        };
        if person.deleted_at.is_some() || person.merged_into.is_some() {
            continue;
        }
        if !needle.is_empty() {
            let named = person
                .display_name
                .iter()
                .chain(person.aliases.iter())
                .any(|value| value.to_lowercase().contains(&needle));
            if !named {
                continue;
            }
        }
        matches.push((person_id, profile_id, score));
    }

    matches.sort_by(|left, right| {
        right
            .2
            .total_cmp(&left.2)
            .then_with(|| left.0.cmp(&right.0))
            .then_with(|| left.1.cmp(&right.1))
    });
    matches.truncate(limit);
    Ok(matches
        .into_iter()
        .map(|(person_id, profile_id, score)| PersonMatch {
            person_id,
            profile_id,
            score: round6(score),
        })
        .collect())
}

fn assign_in(
    conn: &Connection,
    meeting_id: &str,
    local_label: &str,
    person_id: &str,
    at: &str,
) -> IdentityResult<()> {
    let cluster = load_cluster(conn, meeting_id, local_label)?;
    match cluster.status {
        SpeakerStatus::Confirmed | SpeakerStatus::New => {
            if cluster.person_id.as_deref() == Some(person_id) {
                return Ok(());
            }
            return Err(IdentityError::ClusterNotAssignable);
        }
        SpeakerStatus::Superseded => return Err(IdentityError::ClusterNotAssignable),
        SpeakerStatus::Auto
        | SpeakerStatus::NeedsReview
        | SpeakerStatus::Unknown
        | SpeakerStatus::Rejected => {}
    }

    let person = PeopleRepo::get(conn, person_id)?.ok_or(IdentityError::PersonNotFound)?;
    if person.deleted_at.is_some() || person.merged_into.is_some() {
        return Err(IdentityError::PersonUnavailable);
    }

    let profiles = VoiceProfilesRepo::list_active_by_model(
        conn,
        &cluster.model,
        &cluster.model_version,
        cluster.dim,
    )?;
    let (profile_id, score) = best_profile_for_person(&cluster, &profiles, person_id)?
        .ok_or(IdentityError::ProfileUnavailable)?;
    let score = round6(score);

    MeetingSpeakersRepo::update_link_in(
        conn,
        &cluster.id,
        &SpeakerLinkUpdate {
            profile_id: Some(profile_id.clone()),
            person_id: Some(person_id.to_string()),
            confidence: Some(score),
            runner_up: None,
            margin: None,
            candidates: Vec::new(),
            status: SpeakerStatus::Confirmed,
            link_source: Some(LinkSource::User),
            updated_at: at.to_string(),
        },
        Some(&SpeakerLinkEventDraft {
            at: at.to_string(),
            action: HistoryAction::Match,
            actor: HistoryActor::User,
            meeting_speaker_id: Some(cluster.id.clone()),
            person_id: Some(person_id.to_string()),
            payload: json!({
                "person_id": person_id,
                "profile_id": profile_id,
                "score": score,
                "source": "user",
            }),
        }),
    )?;
    Ok(())
}

fn create_in(
    conn: &Connection,
    meeting_id: &str,
    local_label: &str,
    name: Option<&str>,
    at: &str,
) -> IdentityResult<()> {
    let cluster = load_cluster(conn, meeting_id, local_label)?;
    match cluster.status {
        SpeakerStatus::NeedsReview | SpeakerStatus::Unknown | SpeakerStatus::Rejected => {}
        _ => return Err(IdentityError::ClusterNotAssignable),
    }

    let person = PeopleRepo::create_in(
        conn,
        &NewPerson {
            display_name: name.map(str::to_string),
            aliases: Vec::new(),
            notes: None,
            color: None,
            created_at: at.to_string(),
        },
    )?;

    let cluster_model = EmbeddingModel {
        model: cluster.model.clone(),
        version: cluster.model_version.clone(),
        dim: cluster.dim,
    };
    let profiles = VoiceProfilesRepo::list_all(conn)?;
    let active_model = match SettingsRepo::active_model(conn)? {
        Some(model) => model,
        None => {
            if !profiles.is_empty() {
                return Err(IdentityError::ActiveModelMissing);
            }
            SettingsRepo::set_active_model_in(conn, Some(&cluster_model))?;
            cluster_model.clone()
        }
    };
    let settings = SettingsRepo::identity_settings(conn)?;

    let model_matches = active_model == cluster_model;
    let profile_allowed = model_matches
        && cluster.speech_ms >= settings.min_speech_profile_ms
        && cluster.quality >= settings.quality_profile_min
        && has_positive_norm(&cluster.embedding);

    let mut profile_id = None;
    if profile_allowed {
        let stored = VoiceProfilesRepo::create_in(
            conn,
            &NewVoiceProfile {
                person_id: person.id.clone(),
                embedding: cluster.embedding.clone(),
                model: cluster.model.clone(),
                model_version: cluster.model_version.clone(),
                source_meeting_id: Some(cluster.meeting_id.clone()),
                speech_ms: cluster.speech_ms,
                samples: cluster.samples,
                quality: cluster.quality,
                status: ProfileStatus::Active,
                created_at: at.to_string(),
                rejected_at: None,
            },
        )?;
        profile_id = Some(stored.id);
    }

    MeetingSpeakersRepo::update_link_in(
        conn,
        &cluster.id,
        &SpeakerLinkUpdate {
            profile_id: profile_id.clone(),
            person_id: Some(person.id.clone()),
            confidence: None,
            runner_up: None,
            margin: None,
            candidates: Vec::new(),
            status: SpeakerStatus::New,
            link_source: Some(LinkSource::User),
            updated_at: at.to_string(),
        },
        None,
    )?;

    HistoryRepo::append(
        conn,
        &SpeakerLinkEventDraft {
            at: at.to_string(),
            action: HistoryAction::NewPerson,
            actor: HistoryActor::User,
            meeting_speaker_id: Some(cluster.id.clone()),
            person_id: Some(person.id.clone()),
            payload: json!({
                "person_id": person.id,
                "source": "user",
            }),
        },
    )?;
    if let Some(profile_id) = &profile_id {
        HistoryRepo::append(
            conn,
            &SpeakerLinkEventDraft {
                at: at.to_string(),
                action: HistoryAction::ProfileCreate,
                actor: HistoryActor::User,
                meeting_speaker_id: Some(cluster.id.clone()),
                person_id: Some(person.id.clone()),
                payload: json!({
                    "profile_id": profile_id,
                    "person_id": person.id,
                    "speech_ms": cluster.speech_ms,
                    "quality": cluster.quality,
                    "source": "user",
                }),
            },
        )?;
    }
    Ok(())
}

fn rename_in(
    conn: &Connection,
    meeting_id: &str,
    local_label: &str,
    name: &str,
    at: &str,
) -> IdentityResult<()> {
    let cluster = load_cluster(conn, meeting_id, local_label)?;
    if !matches!(
        cluster.status,
        SpeakerStatus::Auto | SpeakerStatus::Confirmed | SpeakerStatus::New
    ) {
        return Err(IdentityError::ClusterNotAssignable);
    }
    let person_id = cluster
        .person_id
        .clone()
        .ok_or(IdentityError::PersonNotFound)?;
    let person = PeopleRepo::get(conn, &person_id)?.ok_or(IdentityError::PersonNotFound)?;
    if person.deleted_at.is_some() || person.merged_into.is_some() {
        return Err(IdentityError::PersonUnavailable);
    }
    if person.display_name.as_deref() == Some(name) {
        return Ok(());
    }
    let old_name = person.display_name.clone();
    PeopleRepo::update(
        conn,
        &person_id,
        Some(name),
        &person.aliases,
        person.notes.as_deref(),
        person.color.as_deref(),
    )?;
    HistoryRepo::append(
        conn,
        &SpeakerLinkEventDraft {
            at: at.to_string(),
            action: HistoryAction::Rename,
            actor: HistoryActor::User,
            meeting_speaker_id: Some(cluster.id.clone()),
            person_id: Some(person_id.clone()),
            payload: json!({
                "person_id": person_id,
                "old_name": old_name,
                "new_name": name,
            }),
        },
    )?;
    Ok(())
}

fn mark_unknown_in(
    conn: &Connection,
    meeting_id: &str,
    local_label: &str,
    at: &str,
) -> IdentityResult<()> {
    let cluster = load_cluster(conn, meeting_id, local_label)?;
    match cluster.status {
        SpeakerStatus::Unknown => return Ok(()),
        SpeakerStatus::NeedsReview => {}
        _ => return Err(IdentityError::ClusterNotAssignable),
    }
    MeetingSpeakersRepo::update_link_in(
        conn,
        &cluster.id,
        &SpeakerLinkUpdate {
            profile_id: None,
            person_id: None,
            confidence: None,
            runner_up: None,
            margin: None,
            candidates: Vec::new(),
            status: SpeakerStatus::Unknown,
            link_source: None,
            updated_at: at.to_string(),
        },
        None,
    )?;
    Ok(())
}

fn load_cluster(
    conn: &Connection,
    meeting_id: &str,
    local_label: &str,
) -> IdentityResult<MeetingSpeaker> {
    MeetingSpeakersRepo::get_by_label(conn, meeting_id, local_label)?
        .ok_or(IdentityError::ClusterNotFound)
}

fn best_profiles_by_person(
    cluster: &MeetingSpeaker,
    profiles: &[VoiceProfile],
) -> IdentityResult<BTreeMap<String, (String, f64)>> {
    let mut best: BTreeMap<String, (String, f64)> = BTreeMap::new();
    for profile in profiles {
        let score = cosine(&cluster.embedding, &profile.embedding)?.clamp(0.0, 1.0);
        match best.get_mut(&profile.person_id) {
            Some(entry) => {
                let ordering = score.total_cmp(&entry.1);
                if ordering.is_gt() || (ordering.is_eq() && profile.id < entry.0) {
                    entry.0 = profile.id.clone();
                    entry.1 = score;
                }
            }
            None => {
                best.insert(profile.person_id.clone(), (profile.id.clone(), score));
            }
        }
    }
    Ok(best)
}

fn best_profile_for_person(
    cluster: &MeetingSpeaker,
    profiles: &[VoiceProfile],
    person_id: &str,
) -> IdentityResult<Option<(String, f64)>> {
    let best = best_profiles_by_person(cluster, profiles)?;
    Ok(best.get(person_id).cloned())
}

fn validate_args(meeting_id: &str, local_label: &str, at: &str) -> IdentityResult<()> {
    validate_meeting_id(meeting_id)
        .map_err(|error| IdentityError::invalid(format!("invalid meeting id: {error}")))?;
    validate_local_label(local_label)
        .map_err(|error| IdentityError::invalid(format!("invalid local label: {error}")))?;
    if !at.is_empty() && at.trim().is_empty() {
        return Err(IdentityError::invalid("timestamp is required"));
    }
    Ok(())
}

fn clean_name(raw: &str) -> Option<String> {
    let cleaned: String = raw.chars().filter(|ch| !ch.is_control()).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(200).collect();
    let trimmed = truncated.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn has_positive_norm(embedding: &[f32]) -> bool {
    embedding
        .iter()
        .map(|value| {
            let value = f64::from(*value);
            value * value
        })
        .sum::<f64>()
        > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned_and_capped() {
        assert_eq!(clean_name("  Person A  "), Some("Person A".to_string()));
        assert_eq!(clean_name("\u{0} \n "), None);
        assert_eq!(
            clean_name(&"x".repeat(250)).map(|name| name.len()),
            Some(200)
        );
    }
}
