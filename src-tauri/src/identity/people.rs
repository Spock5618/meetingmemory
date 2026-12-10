//! People directory operations.
//!
//! The directory edits people, merges duplicates, deletes a person under the
//! privacy rules, and records an extra voice profile from a linked cluster.
//! Every operation runs in one SQLite transaction and keeps embeddings, raw
//! SQL, audio paths and personal data inside Rust.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde_json::json;

use crate::db::codec::{validate_local_label, validate_meeting_id};
use crate::db::history::HistoryRepo;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::MeetingsRepo;
use crate::db::models::{
    EmbeddingModel, HistoryAction, HistoryActor, Meeting, MeetingSpeaker, Person, ProfileStatus,
    SpeakerLinkEventDraft, SpeakerStatus, VoiceProfile,
};
use crate::db::name_visibility::NameVisibilityRepo;
use crate::db::people::PeopleRepo;
use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
use crate::db::settings::SettingsRepo;
use crate::db::{Database, DbError};

use super::error::{IdentityError, IdentityResult};
use super::math::cosine;

const MAX_NAME_CHARS: usize = 200;
const MAX_ALIAS_CHARS: usize = 200;
const MAX_ALIASES: usize = 32;
const MAX_NOTES_CHARS: usize = 4_000;

/// Directory row with counters, without embeddings or meeting data.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonSummary {
    pub id: String,
    pub display_name: Option<String>,
    pub aliases: Vec<String>,
    pub color: Option<String>,
    pub active_profiles: i64,
    pub total_profiles: i64,
    pub meetings: i64,
}

/// One meeting where a person is linked to at least one active cluster.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonAppearance {
    pub meeting: Meeting,
    pub clusters: Vec<MeetingSpeaker>,
}

/// Full person card: editable fields, profiles and meetings.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonDetailData {
    pub person: Person,
    pub profiles: Vec<VoiceProfile>,
    pub appearances: Vec<PersonAppearance>,
}

/// How a new directory name applies to meetings that already exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameScope {
    /// Show the name in every meeting.
    All,
    /// Keep the stable `spk_XXXX` in current meetings; new meetings show the name.
    Future,
}

impl NameScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Future => "future",
        }
    }
}

/// Editable fields of a person. `None` clears name/notes/color.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonUpdate {
    pub display_name: Option<String>,
    pub aliases: Vec<String>,
    pub notes: Option<String>,
    pub color: Option<String>,
    /// Visibility of the name in meetings where the person already appears.
    pub name_scope: Option<NameScope>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MergeSummary {
    pub adopted_name: Option<String>,
    pub moved_profiles: usize,
    pub moved_clusters: usize,
    pub rejected_profiles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeleteSummary {
    pub profiles_deleted: usize,
    pub clusters_depersonalized: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProfileAddOutcome {
    pub profile_id: String,
    pub active: bool,
    pub archived_profile_id: Option<String>,
}

/// Case-insensitive search over display names and aliases.
///
/// Search runs in Rust because SQLite `LIKE` only folds ASCII, and names may be
/// Cyrillic. The caller passes the limit (the UI uses 200).
pub fn search_people(
    db: &Database,
    query: &str,
    limit: usize,
) -> IdentityResult<Vec<PersonSummary>> {
    db.with_conn(|conn| Ok(search_in(conn, query, limit)))?
}

/// Load a person with profiles and appearances.
pub fn get_person(db: &Database, person_id: &str) -> IdentityResult<PersonDetailData> {
    validate_person_id(person_id)?;
    db.with_conn(|conn| Ok(get_in(conn, person_id)))?
}

/// Replace name, aliases, notes and color. Renaming writes one history event.
pub fn update_person(
    db: &Database,
    person_id: &str,
    update: &PersonUpdate,
    at: &str,
) -> IdentityResult<()> {
    validate_person_id(person_id)?;
    validate_at(at)?;
    db.with_conn(|conn| Ok(update_in(conn, person_id, update, at)))?
}

/// Merge `source_id` into `target_id` under the rules of
/// `docs/speaker-identity.md` §7.4.
pub fn merge_people(
    db: &Database,
    source_id: &str,
    target_id: &str,
    at: &str,
) -> IdentityResult<MergeSummary> {
    validate_person_id(source_id)?;
    validate_person_id(target_id)?;
    validate_at(at)?;
    if source_id == target_id {
        return Err(IdentityError::SamePerson);
    }
    db.with_conn(|conn| Ok(merge_in(conn, source_id, target_id, at)))?
}

/// Delete a person under the privacy rules of
/// `docs/speaker-identity.md` §7.5.
pub fn delete_person(db: &Database, person_id: &str, at: &str) -> IdentityResult<DeleteSummary> {
    validate_person_id(person_id)?;
    validate_at(at)?;
    db.with_conn(|conn| Ok(delete_in(conn, person_id, at)))?
}

/// Record the linked cluster as an additional voice profile of its person.
pub fn add_profile_for_cluster(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    at: &str,
) -> IdentityResult<ProfileAddOutcome> {
    validate_meeting_id(meeting_id)
        .map_err(|error| IdentityError::invalid(format!("invalid meeting id: {error}")))?;
    validate_local_label(local_label)
        .map_err(|error| IdentityError::invalid(format!("invalid local label: {error}")))?;
    validate_at(at)?;
    db.with_conn(|conn| Ok(add_profile_in(conn, meeting_id, local_label, at)))?
}

fn search_in(conn: &Connection, query: &str, limit: usize) -> IdentityResult<Vec<PersonSummary>> {
    let people = PeopleRepo::list_active(conn)?;
    let profile_counts = VoiceProfilesRepo::counts_by_person(conn)?;
    let meeting_counts = MeetingSpeakersRepo::meeting_counts_by_person(conn)?;
    let needle = query.trim().to_lowercase();

    let mut summaries = Vec::new();
    for person in people {
        let matches = needle.is_empty()
            || person
                .display_name
                .iter()
                .chain(person.aliases.iter())
                .any(|value| value.to_lowercase().contains(&needle));
        if !matches {
            continue;
        }
        let counts = profile_counts.get(&person.id);
        summaries.push(PersonSummary {
            id: person.id.clone(),
            display_name: person.display_name,
            aliases: person.aliases,
            color: person.color,
            active_profiles: counts.map_or(0, |counts| counts.active),
            total_profiles: counts.map_or(0, |counts| counts.total),
            meetings: meeting_counts.get(&person.id).copied().unwrap_or(0),
        });
    }

    summaries.sort_by(|left, right| {
        let left_name = left.display_name.as_deref().unwrap_or("").to_lowercase();
        let right_name = right.display_name.as_deref().unwrap_or("").to_lowercase();
        left_name
            .cmp(&right_name)
            .then_with(|| left.id.cmp(&right.id))
    });
    summaries.truncate(limit);
    Ok(summaries)
}

fn get_in(conn: &Connection, person_id: &str) -> IdentityResult<PersonDetailData> {
    let person = PeopleRepo::get(conn, person_id)?.ok_or(IdentityError::PersonNotFound)?;
    if person.deleted_at.is_some() || person.merged_into.is_some() {
        return Err(IdentityError::PersonUnavailable);
    }

    let profiles = VoiceProfilesRepo::list_by_person(conn, person_id)?;
    let clusters = MeetingSpeakersRepo::list_by_person(conn, person_id, false)?;

    let mut by_meeting: BTreeMap<String, Vec<MeetingSpeaker>> = BTreeMap::new();
    for cluster in clusters {
        by_meeting
            .entry(cluster.meeting_id.clone())
            .or_default()
            .push(cluster);
    }

    let mut appearances = Vec::new();
    for (meeting_id, mut clusters) in by_meeting {
        let Some(meeting) = MeetingsRepo::get(conn, &meeting_id)? else {
            continue;
        };
        clusters.sort_by(|left, right| left.local_label.cmp(&right.local_label));
        appearances.push(PersonAppearance { meeting, clusters });
    }
    appearances.sort_by(|left, right| {
        right
            .meeting
            .started_at
            .cmp(&left.meeting.started_at)
            .then_with(|| left.meeting.id.cmp(&right.meeting.id))
    });

    Ok(PersonDetailData {
        person,
        profiles,
        appearances,
    })
}

fn update_in(
    conn: &mut Connection,
    person_id: &str,
    update: &PersonUpdate,
    at: &str,
) -> IdentityResult<()> {
    let tx = conn.transaction().map_err(DbError::from)?;
    let person = load_available(&tx, person_id)?;

    let display_name = clean_name(update.display_name.as_deref())?;
    let aliases = clean_aliases(&update.aliases)?;
    let notes = clean_notes(update.notes.as_deref())?;
    let color = clean_color(update.color.as_deref())?;

    let renamed = person.display_name != display_name;
    // "Show everywhere" reports how many meetings it changed; "only new"
    // reports how many meetings now hide the name.
    let hidden_meetings = match update.name_scope {
        Some(NameScope::Future) => {
            NameVisibilityRepo::hide_in_all_meetings(&tx, person_id, at)?;
            NameVisibilityRepo::count(&tx, person_id)?
        }
        Some(NameScope::All) => NameVisibilityRepo::show_in_all_meetings(&tx, person_id)? as i64,
        None => 0,
    };

    if renamed || update.name_scope == Some(NameScope::All) {
        let mut payload = json!({
            "person_id": person_id,
            "old_name": person.display_name,
            "new_name": display_name,
        });
        if let Some(scope) = update.name_scope {
            payload["name_scope"] = json!(scope.as_str());
            payload["hidden_meetings"] = json!(hidden_meetings);
        }
        HistoryRepo::append(
            &tx,
            &SpeakerLinkEventDraft {
                at: at.to_string(),
                action: HistoryAction::Rename,
                actor: HistoryActor::User,
                meeting_speaker_id: None,
                person_id: Some(person_id.to_string()),
                payload,
            },
        )?;
    }

    PeopleRepo::update(
        &tx,
        person_id,
        display_name.as_deref(),
        &aliases,
        notes.as_deref(),
        color.as_deref(),
    )?;
    tx.commit().map_err(DbError::from)?;
    Ok(())
}

fn merge_in(
    conn: &mut Connection,
    source_id: &str,
    target_id: &str,
    at: &str,
) -> IdentityResult<MergeSummary> {
    let tx = conn.transaction().map_err(DbError::from)?;
    let source = load_available(&tx, source_id)?;
    let target = load_available(&tx, target_id)?;

    let source_profiles = VoiceProfilesRepo::list_by_person(&tx, source_id)?;
    let moved_profile_ids: Vec<String> = source_profiles
        .iter()
        .map(|profile| profile.id.clone())
        .collect();
    let moved_profiles = source_profiles.len();

    VoiceProfilesRepo::reassign_person(&tx, source_id, target_id)?;
    let moved_clusters = MeetingSpeakersRepo::reassign_person(&tx, source_id, target_id, at)?;
    NameVisibilityRepo::move_person(&tx, source_id, target_id)?;

    let mut target_name = target.display_name.clone();
    let mut aliases = target.aliases.clone();
    let mut adopted_name = None;

    if let Some(source_name) = source.display_name.as_deref() {
        match target_name.as_deref() {
            None => {
                target_name = Some(source_name.to_string());
                adopted_name = Some(source_name.to_string());
            }
            Some(name) if name.to_lowercase() == source_name.to_lowercase() => {}
            Some(_) => {
                if push_alias(&mut aliases, source_name) {
                    adopted_name = Some(source_name.to_string());
                }
            }
        }
    }
    for alias in &source.aliases {
        push_alias(&mut aliases, alias);
    }

    PeopleRepo::update(
        &tx,
        target_id,
        target_name.as_deref(),
        &aliases,
        target.notes.as_deref(),
        target.color.as_deref(),
    )?;

    // The source becomes a tombstone: all personal fields are cleared and the
    // ID stays reserved. Tombstones that already point at it are left alone.
    PeopleRepo::update(&tx, source_id, None, &[], None, None)?;
    PeopleRepo::set_merged_into(&tx, source_id, target_id)?;

    let rejected_profiles = enforce_profile_limit(&tx, target_id, at)?;

    HistoryRepo::append(
        &tx,
        &SpeakerLinkEventDraft {
            at: at.to_string(),
            action: HistoryAction::MergePeople,
            actor: HistoryActor::User,
            meeting_speaker_id: None,
            person_id: Some(target_id.to_string()),
            payload: json!({
                "source_person_id": source_id,
                "target_person_id": target_id,
                "moved_profile_ids": moved_profile_ids,
                "adopted_name": adopted_name,
            }),
        },
    )?;

    tx.commit().map_err(DbError::from)?;
    Ok(MergeSummary {
        adopted_name,
        moved_profiles,
        moved_clusters,
        rejected_profiles,
    })
}

fn delete_in(conn: &mut Connection, person_id: &str, at: &str) -> IdentityResult<DeleteSummary> {
    let tx = conn.transaction().map_err(DbError::from)?;
    load_available(&tx, person_id)?;

    let profiles_deleted = VoiceProfilesRepo::delete_by_person(&tx, person_id)?;
    let clusters_depersonalized = MeetingSpeakersRepo::depersonalize_by_person(&tx, person_id, at)?;
    NameVisibilityRepo::delete_by_person(&tx, person_id)?;
    PeopleRepo::soft_delete(&tx, person_id, at)?;

    HistoryRepo::append(
        &tx,
        &SpeakerLinkEventDraft {
            at: at.to_string(),
            action: HistoryAction::PersonDelete,
            actor: HistoryActor::User,
            meeting_speaker_id: None,
            person_id: Some(person_id.to_string()),
            payload: json!({
                "profiles_deleted": profiles_deleted,
                "clusters_depersonalized": clusters_depersonalized,
            }),
        },
    )?;

    tx.commit().map_err(DbError::from)?;
    Ok(DeleteSummary {
        profiles_deleted,
        clusters_depersonalized,
    })
}

fn add_profile_in(
    conn: &mut Connection,
    meeting_id: &str,
    local_label: &str,
    at: &str,
) -> IdentityResult<ProfileAddOutcome> {
    let tx = conn.transaction().map_err(DbError::from)?;

    let cluster = MeetingSpeakersRepo::get_by_label(&tx, meeting_id, local_label)?
        .ok_or(IdentityError::ClusterNotFound)?;
    let person_id = match (&cluster.status, cluster.person_id.as_deref()) {
        (SpeakerStatus::Auto | SpeakerStatus::Confirmed | SpeakerStatus::New, Some(person_id)) => {
            person_id.to_string()
        }
        _ => return Err(IdentityError::ProfileNotEligible),
    };
    load_available(&tx, &person_id)?;

    let recorded = HistoryRepo::profile_created_speaker_ids(&tx, meeting_id)?;
    if recorded.contains(&cluster.id) {
        return Err(IdentityError::ProfileAlreadyRecorded);
    }

    let settings = SettingsRepo::identity_settings(&tx)?;
    let cluster_model = EmbeddingModel {
        model: cluster.model.clone(),
        version: cluster.model_version.clone(),
        dim: cluster.dim,
    };
    let active_model = SettingsRepo::active_model(&tx)?.ok_or(IdentityError::ProfileNotEligible)?;
    if active_model != cluster_model {
        return Err(IdentityError::ProfileNotEligible);
    }
    if cluster.speech_ms < settings.min_speech_profile_ms {
        return Err(IdentityError::ProfileNotEligible);
    }
    if cluster.quality < settings.quality_profile_min {
        return Err(IdentityError::ProfileNotEligible);
    }
    if !has_positive_norm(&cluster.embedding) {
        return Err(IdentityError::ProfileNotEligible);
    }

    let compatible = VoiceProfilesRepo::list_active_by_model(
        &tx,
        &cluster.model,
        &cluster.model_version,
        cluster.dim,
    )?;
    let mut best_score = 0.0_f64;
    for profile in compatible
        .iter()
        .filter(|profile| profile.person_id == person_id)
    {
        let score = cosine(&cluster.embedding, &profile.embedding)?.clamp(0.0, 1.0);
        if score > best_score {
            best_score = score;
        }
    }
    if best_score >= settings.score_auto {
        return Err(IdentityError::ProfileNotEligible);
    }

    let stored = VoiceProfilesRepo::create_in(
        &tx,
        &NewVoiceProfile {
            person_id: person_id.clone(),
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

    HistoryRepo::append(
        &tx,
        &SpeakerLinkEventDraft {
            at: at.to_string(),
            action: HistoryAction::ProfileCreate,
            actor: HistoryActor::User,
            meeting_speaker_id: Some(cluster.id.clone()),
            person_id: Some(person_id.clone()),
            payload: json!({
                "profile_id": stored.id,
                "person_id": person_id,
                "speech_ms": cluster.speech_ms,
                "quality": cluster.quality,
                "samples": cluster.samples,
                "source": "user",
            }),
        },
    )?;

    let rejected = enforce_profile_limit(&tx, &person_id, at)?;
    let archived_profile_id = rejected
        .iter()
        .find(|profile_id| **profile_id == stored.id)
        .cloned();
    let active = archived_profile_id.is_none();

    tx.commit().map_err(DbError::from)?;
    Ok(ProfileAddOutcome {
        profile_id: stored.id,
        active,
        archived_profile_id,
    })
}

/// Keep at most `max_profiles_per_person` active profiles. The weakest by
/// `quality * speech_ms` become `rejected`; tie-break is the ascending ID.
fn enforce_profile_limit(
    conn: &Connection,
    person_id: &str,
    at: &str,
) -> IdentityResult<Vec<String>> {
    let settings = SettingsRepo::identity_settings(conn)?;
    let limit = usize::try_from(settings.max_profiles_per_person.max(0)).unwrap_or(0);

    let mut active: Vec<VoiceProfile> = VoiceProfilesRepo::list_by_person(conn, person_id)?
        .into_iter()
        .filter(|profile| profile.status == ProfileStatus::Active)
        .collect();
    if active.len() <= limit {
        return Ok(Vec::new());
    }

    active.sort_by(|left, right| {
        let left_score = left.quality * left.speech_ms as f64;
        let right_score = right.quality * right.speech_ms as f64;
        right_score
            .total_cmp(&left_score)
            .then_with(|| left.id.cmp(&right.id))
    });

    let mut rejected = Vec::new();
    for profile in active.into_iter().skip(limit) {
        VoiceProfilesRepo::set_status(conn, &profile.id, ProfileStatus::Rejected, Some(at))?;
        HistoryRepo::append(
            conn,
            &SpeakerLinkEventDraft {
                at: at.to_string(),
                action: HistoryAction::ProfileReject,
                actor: HistoryActor::User,
                meeting_speaker_id: None,
                person_id: Some(person_id.to_string()),
                payload: json!({
                    "profile_id": profile.id,
                    "person_id": person_id,
                    "reason": "profile_limit",
                    "quality": profile.quality,
                    "speech_ms": profile.speech_ms,
                }),
            },
        )?;
        rejected.push(profile.id);
    }
    Ok(rejected)
}

fn load_available(conn: &Connection, person_id: &str) -> IdentityResult<Person> {
    let person = PeopleRepo::get(conn, person_id)?.ok_or(IdentityError::PersonUnavailable)?;
    if person.deleted_at.is_some() || person.merged_into.is_some() {
        return Err(IdentityError::PersonUnavailable);
    }
    Ok(person)
}

fn validate_person_id(person_id: &str) -> IdentityResult<()> {
    let valid = person_id.len() >= 8
        && person_id.starts_with("spk_")
        && person_id[4..]
            .chars()
            .all(|character| character.is_ascii_digit());
    if !valid {
        return Err(IdentityError::PersonNotFound);
    }
    Ok(())
}

fn validate_at(at: &str) -> IdentityResult<()> {
    if at.trim().is_empty() {
        return Err(IdentityError::invalid("timestamp is required"));
    }
    Ok(())
}

fn clean_name(raw: Option<&str>) -> IdentityResult<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let cleaned: String = raw.chars().filter(|ch| !ch.is_control()).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_NAME_CHARS {
        return Err(IdentityError::InvalidName);
    }
    Ok(Some(trimmed.to_string()))
}

fn clean_aliases(raw: &[String]) -> IdentityResult<Vec<String>> {
    if raw.len() > MAX_ALIASES {
        return Err(IdentityError::InvalidAlias);
    }
    let mut cleaned = Vec::with_capacity(raw.len());
    let mut seen = Vec::with_capacity(raw.len());
    for alias in raw {
        let value: String = alias.chars().filter(|ch| !ch.is_control()).collect();
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed.chars().count() > MAX_ALIAS_CHARS {
            return Err(IdentityError::InvalidAlias);
        }
        let key = trimmed.to_lowercase();
        if seen.contains(&key) {
            return Err(IdentityError::InvalidAlias);
        }
        seen.push(key);
        cleaned.push(trimmed.to_string());
    }
    Ok(cleaned)
}

fn clean_notes(raw: Option<&str>) -> IdentityResult<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let cleaned: String = raw
        .chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_NOTES_CHARS {
        return Err(IdentityError::InvalidNotes);
    }
    Ok(Some(trimmed.to_string()))
}

fn clean_color(raw: Option<&str>) -> IdentityResult<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let mut chars = trimmed.chars();
    let valid = chars.next() == Some('#')
        && trimmed.len() == 7
        && chars.all(|character| character.is_ascii_hexdigit());
    if !valid {
        return Err(IdentityError::InvalidColor);
    }
    Ok(Some(trimmed.to_ascii_uppercase()))
}

/// Append an alias when it is usable and not already present (case-insensitive).
fn push_alias(aliases: &mut Vec<String>, candidate: &str) -> bool {
    if aliases.len() >= MAX_ALIASES {
        return false;
    }
    let cleaned: String = candidate.chars().filter(|ch| !ch.is_control()).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_ALIAS_CHARS {
        return false;
    }
    let key = trimmed.to_lowercase();
    if aliases.iter().any(|alias| alias.to_lowercase() == key) {
        return false;
    }
    aliases.push(trimmed.to_string());
    true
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
    fn names_aliases_notes_and_colors_are_cleaned() {
        assert_eq!(
            clean_name(Some("  Person A\u{0}  ")).expect("name"),
            Some("Person A".to_string())
        );
        assert_eq!(clean_name(Some("   ")).expect("empty"), None);
        assert!(clean_name(Some(&"x".repeat(201))).is_err());

        assert_eq!(
            clean_aliases(&["  Alpha  ".to_string()]).expect("alias"),
            vec!["Alpha".to_string()]
        );
        assert!(clean_aliases(&["".to_string()]).is_err());
        assert!(clean_aliases(&["Alpha".to_string(), "alpha".to_string()]).is_err());
        assert!(clean_aliases(&vec!["x".to_string(); 33]).is_err());

        assert_eq!(
            clean_notes(Some(" line 1\nline 2\tend ")).expect("notes"),
            Some("line 1\nline 2\tend".to_string())
        );
        assert!(clean_notes(Some(&"x".repeat(4_001))).is_err());

        assert_eq!(
            clean_color(Some("#a1b2c3")).expect("color"),
            Some("#A1B2C3".to_string())
        );
        assert_eq!(clean_color(Some(" ")).expect("empty color"), None);
        assert!(clean_color(Some("#12345")).is_err());
        assert!(clean_color(Some("red")).is_err());
    }

    #[test]
    fn person_ids_use_the_spk_prefix() {
        assert!(validate_person_id("spk_0001").is_ok());
        assert!(validate_person_id("spk_01").is_err());
        assert!(validate_person_id("person_0001").is_err());
        assert!(validate_person_id("spk_00x1").is_err());
    }

    #[test]
    fn aliases_are_capped_and_deduplicated() {
        let mut aliases = vec!["Person A".to_string()];
        assert!(!push_alias(&mut aliases, "person a"));
        assert!(push_alias(&mut aliases, " Person B "));
        assert_eq!(
            aliases,
            vec!["Person A".to_string(), "Person B".to_string()]
        );
        assert!(!push_alias(&mut aliases, "   "));

        let mut full: Vec<String> = (0..MAX_ALIASES).map(|index| format!("A{index}")).collect();
        assert!(!push_alias(&mut full, "Overflow"));
        assert_eq!(full.len(), MAX_ALIASES);
    }

    use crate::db::meeting_speakers::NewMeetingSpeaker;
    use crate::db::meeting_speakers::SpeakerLinkUpdate;
    use crate::db::meetings::NewMeeting;
    use crate::db::models::{LinkSource, MeetingStatus, TimeRange};
    use crate::db::people::NewPerson;
    use crate::db::profiles::ProfileCounts;
    use crate::db::segments::{NewSegment, SegmentsRepo};

    const MODEL: &str = "synthetic-model";
    const VERSION: &str = "1";
    const AT: &str = "2026-12-05T00:00:00Z";
    const MEETING_A: &str = "meeting_01";
    const MEETING_B: &str = "meeting_02";

    fn database() -> Database {
        Database::open_in_memory().expect("open database")
    }

    fn add_meeting(db: &Database, id: &str, started_at: &str) {
        db.with_conn(|conn| {
            MeetingsRepo::create(
                conn,
                &NewMeeting {
                    id: id.to_string(),
                    title: Some(format!("Synthetic {id}")),
                    started_at: started_at.to_string(),
                    duration_ms: 60_000,
                    status: MeetingStatus::Ready,
                    language: Some("en".to_string()),
                    asr_provider: None,
                    asr_model: None,
                    audio_path: None,
                    audio_delete_after: None,
                },
            )
        })
        .expect("meeting");
    }

    fn add_person(db: &Database, name: Option<&str>, aliases: &[&str]) -> Person {
        db.with_conn(|conn| {
            PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: name.map(str::to_string),
                    aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )
        })
        .expect("person")
    }

    fn add_profile(
        db: &Database,
        person_id: &str,
        score: f64,
        speech_ms: i64,
        quality: f64,
        status: ProfileStatus,
    ) -> VoiceProfile {
        db.with_conn(|conn| {
            VoiceProfilesRepo::create(
                conn,
                &NewVoiceProfile {
                    person_id: person_id.to_string(),
                    embedding: vec![score as f32, (1.0 - score * score).sqrt() as f32],
                    model: MODEL.to_string(),
                    model_version: VERSION.to_string(),
                    source_meeting_id: Some(MEETING_A.to_string()),
                    speech_ms,
                    samples: 4,
                    quality,
                    status,
                    created_at: AT.to_string(),
                    rejected_at: (status == ProfileStatus::Rejected).then(|| AT.to_string()),
                },
            )
        })
        .expect("profile")
    }

    fn add_cluster(
        db: &Database,
        meeting_id: &str,
        label: &str,
        score: f64,
        speech_ms: i64,
        quality: f64,
    ) -> MeetingSpeaker {
        db.with_conn(|conn| {
            MeetingSpeakersRepo::create(
                conn,
                &NewMeetingSpeaker {
                    meeting_id: meeting_id.to_string(),
                    local_label: label.to_string(),
                    turns: vec![TimeRange {
                        start_ms: 0,
                        end_ms: speech_ms.max(1),
                    }],
                    speech_ms,
                    samples: 4,
                    embedding: vec![score as f32, (1.0 - score * score).sqrt() as f32],
                    model: MODEL.to_string(),
                    model_version: VERSION.to_string(),
                    quality,
                    created_at: AT.to_string(),
                    exclusive_turns: Vec::new(),
                    active_turns: Vec::new(),
                },
            )
        })
        .expect("cluster")
    }

    fn link_cluster(
        db: &Database,
        cluster_id: &str,
        person_id: &str,
        status: SpeakerStatus,
        profile_id: Option<&str>,
    ) {
        let source = if status == SpeakerStatus::Auto {
            LinkSource::Auto
        } else {
            LinkSource::User
        };
        db.with_conn(|conn| {
            MeetingSpeakersRepo::update_link_in(
                conn,
                cluster_id,
                &SpeakerLinkUpdate {
                    profile_id: profile_id.map(str::to_string),
                    person_id: Some(person_id.to_string()),
                    confidence: Some(0.9),
                    runner_up: None,
                    margin: None,
                    candidates: Vec::new(),
                    status,
                    link_source: Some(source),
                    updated_at: AT.to_string(),
                },
                None,
            )
        })
        .expect("link cluster");
    }

    fn activate_model(db: &Database) {
        db.with_conn(|conn| {
            SettingsRepo::set_active_model_in(
                conn,
                Some(&EmbeddingModel {
                    model: MODEL.to_string(),
                    version: VERSION.to_string(),
                    dim: 2,
                }),
            )
        })
        .expect("active model");
    }

    #[test]
    fn search_finds_names_and_aliases_and_hides_tombstones() {
        let db = database();
        let alpha = add_person(&db, Some("Person A"), &["Альфа"]);
        let beta = add_person(&db, Some("Person B"), &[]);
        let hidden = add_person(&db, None, &[]);
        db.with_conn(|conn| {
            PeopleRepo::set_merged_into(conn, &hidden.id, &alpha.id)?;
            PeopleRepo::soft_delete(conn, &beta.id, AT)?;
            Ok(())
        })
        .expect("tombstones");

        let results = search_people(&db, "person", 200).expect("search");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, alpha.id);

        let results = search_people(&db, "альфа", 200).expect("cyrillic alias");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, alpha.id);

        let results = search_people(&db, "  PERSON a  ", 200).expect("case");
        assert_eq!(results.len(), 1);
        assert_eq!(search_people(&db, "", 1).expect("limit").len(), 1);
    }

    #[test]
    fn update_cleans_fields_and_writes_only_real_renames() {
        let db = database();
        let person = add_person(&db, Some("Person A"), &["Alpha"]);

        update_person(
            &db,
            &person.id,
            &PersonUpdate {
                display_name: Some("  Person B\u{0}  ".to_string()),
                aliases: vec!["  Beta  ".to_string()],
                notes: Some(" line 1\nline 2\tend ".to_string()),
                color: Some("#a1b2c3".to_string()),
                name_scope: None,
            },
            AT,
        )
        .expect("update");

        let detail = get_person(&db, &person.id).expect("detail");
        assert_eq!(detail.person.display_name.as_deref(), Some("Person B"));
        assert_eq!(detail.person.aliases, vec!["Beta".to_string()]);
        assert_eq!(detail.person.notes.as_deref(), Some("line 1\nline 2\tend"));
        assert_eq!(detail.person.color.as_deref(), Some("#A1B2C3"));

        let history = db
            .with_conn(|conn| HistoryRepo::list_recent(conn, 10))
            .expect("history");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].action, HistoryAction::Rename);
        assert!(history[0].meeting_speaker_id.is_none());
        assert_eq!(
            history[0].payload["old_name"],
            serde_json::json!("Person A")
        );
        assert_eq!(
            history[0].payload["new_name"],
            serde_json::json!("Person B")
        );

        // The same name and non-name fields write no history.
        update_person(
            &db,
            &person.id,
            &PersonUpdate {
                display_name: Some("Person B".to_string()),
                aliases: vec!["Gamma".to_string()],
                notes: None,
                color: None,
                name_scope: None,
            },
            AT,
        )
        .expect("same name");
        assert_eq!(
            db.with_conn(|conn| HistoryRepo::count(conn))
                .expect("count"),
            1
        );

        let error = update_person(
            &db,
            &person.id,
            &PersonUpdate {
                display_name: None,
                aliases: vec!["".to_string()],
                notes: None,
                color: None,
                name_scope: None,
            },
            AT,
        )
        .expect_err("empty alias");
        assert!(matches!(error, IdentityError::InvalidAlias));
        assert!(matches!(
            update_person(
                &db,
                &person.id,
                &PersonUpdate {
                    display_name: None,
                    aliases: vec![],
                    notes: None,
                    color: Some("red".to_string()),
                    name_scope: None,
                },
                AT,
            )
            .expect_err("color"),
            IdentityError::InvalidColor
        ));
        assert!(matches!(
            update_person(
                &db,
                &person.id,
                &PersonUpdate {
                    display_name: None,
                    aliases: vec![],
                    notes: Some("x".repeat(4_001)),
                    color: None,
                    name_scope: None,
                },
                AT,
            )
            .expect_err("notes"),
            IdentityError::InvalidNotes
        ));

        update_person(
            &db,
            &person.id,
            &PersonUpdate {
                display_name: None,
                aliases: vec![],
                notes: None,
                color: None,
                name_scope: None,
            },
            AT,
        )
        .expect("clear");
        let detail = get_person(&db, &person.id).expect("detail");
        assert!(detail.person.display_name.is_none());
    }

    #[test]
    fn name_scope_hides_current_meetings_and_show_all_restores_them() {
        let db = database();
        add_meeting(&db, MEETING_A, "2026-12-05T10:00:00Z");
        add_meeting(&db, MEETING_B, "2026-12-05T09:00:00Z");
        let person = add_person(&db, Some("Person A"), &[]);
        let first = add_cluster(&db, MEETING_A, "SPK_00", 0.9, 60_000, 0.9);
        let second = add_cluster(&db, MEETING_B, "SPK_00", 0.9, 60_000, 0.9);
        link_cluster(&db, &first.id, &person.id, SpeakerStatus::Confirmed, None);
        link_cluster(&db, &second.id, &person.id, SpeakerStatus::Confirmed, None);

        update_person(
            &db,
            &person.id,
            &PersonUpdate {
                display_name: Some("Person B".to_string()),
                aliases: Vec::new(),
                notes: None,
                color: None,
                name_scope: Some(NameScope::Future),
            },
            AT,
        )
        .expect("rename for future meetings");

        let hidden: Vec<String> = db
            .with_conn(|conn| NameVisibilityRepo::hidden_meeting_ids(conn, &person.id))
            .expect("hidden");
        assert_eq!(hidden, vec![MEETING_A.to_string(), MEETING_B.to_string()]);

        // A meeting added later has no hidden row and shows the name.
        add_meeting(&db, "meeting_03", "2026-12-05T08:00:00Z");
        let visible = db
            .with_conn(|conn| NameVisibilityRepo::is_hidden(conn, "meeting_03", &person.id))
            .expect("visibility");
        assert!(!visible);

        let history = db
            .with_conn(|conn| HistoryRepo::list_recent(conn, 10))
            .expect("history");
        let rename = history
            .iter()
            .find(|event| event.action == HistoryAction::Rename)
            .expect("rename event");
        assert_eq!(rename.payload["name_scope"], json!("future"));
        assert_eq!(rename.payload["hidden_meetings"], json!(2));

        // "Show everywhere" without changing the name still writes audit.
        update_person(
            &db,
            &person.id,
            &PersonUpdate {
                display_name: Some("Person B".to_string()),
                aliases: Vec::new(),
                notes: None,
                color: None,
                name_scope: Some(NameScope::All),
            },
            AT,
        )
        .expect("show everywhere");
        let hidden: Vec<String> = db
            .with_conn(|conn| NameVisibilityRepo::hidden_meeting_ids(conn, &person.id))
            .expect("hidden");
        assert!(hidden.is_empty());

        let history = db
            .with_conn(|conn| HistoryRepo::list_recent(conn, 10))
            .expect("history");
        let show = history
            .iter()
            .find(|event| {
                event.action == HistoryAction::Rename && event.payload["name_scope"] == json!("all")
            })
            .expect("show event");
        assert_eq!(show.payload["old_name"], json!("Person B"));
        assert_eq!(show.payload["new_name"], json!("Person B"));
        assert_eq!(show.payload["hidden_meetings"], json!(2));
    }

    #[test]
    fn merge_moves_visibility_and_delete_removes_it() {
        let db = database();
        add_meeting(&db, MEETING_A, "2026-12-05T10:00:00Z");
        let source = add_person(&db, Some("Person A"), &[]);
        let target = add_person(&db, Some("Person B"), &[]);
        let cluster = add_cluster(&db, MEETING_A, "SPK_00", 0.9, 60_000, 0.9);
        link_cluster(&db, &cluster.id, &source.id, SpeakerStatus::Confirmed, None);
        db.with_conn(|conn| NameVisibilityRepo::hide_in_all_meetings(conn, &source.id, AT))
            .expect("hide");

        merge_people(&db, &source.id, &target.id, AT).expect("merge");
        let hidden = db
            .with_conn(|conn| NameVisibilityRepo::is_hidden(conn, MEETING_A, &target.id))
            .expect("moved");
        assert!(hidden);
        assert_eq!(
            db.with_conn(|conn| NameVisibilityRepo::count(conn, &source.id))
                .expect("source rows"),
            0
        );

        delete_person(&db, &target.id, AT).expect("delete");
        assert_eq!(
            db.with_conn(|conn| NameVisibilityRepo::count(conn, &target.id))
                .expect("target rows"),
            0
        );
    }

    #[test]
    fn merge_moves_profiles_and_clusters_and_applies_name_rules() {
        let db = database();
        add_meeting(&db, MEETING_A, "2026-12-05T10:00:00Z");
        add_meeting(&db, MEETING_B, "2026-12-05T09:00:00Z");

        let target = add_person(&db, None, &["Alpha"]);
        let source = add_person(&db, Some("Person B"), &["Beta"]);
        let moved_active = add_profile(&db, &source.id, 0.5, 60_000, 0.9, ProfileStatus::Active);
        let moved_stale = add_profile(&db, &source.id, 0.5, 60_000, 0.9, ProfileStatus::Stale);
        let moved_rejected =
            add_profile(&db, &source.id, 0.5, 60_000, 0.9, ProfileStatus::Rejected);
        let first = add_cluster(&db, MEETING_A, "SPK_00", 0.9, 60_000, 0.9);
        let second = add_cluster(&db, MEETING_B, "SPK_00", 0.9, 60_000, 0.9);
        link_cluster(
            &db,
            &first.id,
            &source.id,
            SpeakerStatus::Confirmed,
            Some(&moved_active.id),
        );
        link_cluster(&db, &second.id, &source.id, SpeakerStatus::New, None);

        let summary = merge_people(&db, &source.id, &target.id, AT).expect("merge");
        assert_eq!(summary.moved_profiles, 3);
        assert_eq!(summary.moved_clusters, 2);
        assert_eq!(summary.adopted_name.as_deref(), Some("Person B"));

        let target_detail = get_person(&db, &target.id).expect("target");
        assert_eq!(
            target_detail.person.display_name.as_deref(),
            Some("Person B")
        );
        assert_eq!(
            target_detail.person.aliases,
            vec!["Alpha".to_string(), "Beta".to_string()]
        );
        assert_eq!(target_detail.profiles.len(), 3);
        let statuses: Vec<ProfileStatus> = target_detail
            .profiles
            .iter()
            .map(|profile| profile.status)
            .collect();
        assert!(statuses.contains(&ProfileStatus::Active));
        assert!(statuses.contains(&ProfileStatus::Stale));
        assert!(statuses.contains(&ProfileStatus::Rejected));
        assert_eq!(target_detail.appearances.len(), 2);
        let moved_ids: Vec<&str> = target_detail
            .profiles
            .iter()
            .map(|profile| profile.id.as_str())
            .collect();
        assert!(moved_ids.contains(&moved_active.id.as_str()));
        assert!(moved_ids.contains(&moved_stale.id.as_str()));
        assert!(moved_ids.contains(&moved_rejected.id.as_str()));

        let source = db
            .with_conn(|conn| PeopleRepo::get(conn, &source.id))
            .expect("source")
            .expect("row");
        assert_eq!(source.merged_into.as_deref(), Some(target.id.as_str()));
        assert!(source.display_name.is_none());
        assert!(source.aliases.is_empty());

        let history = db
            .with_conn(|conn| HistoryRepo::list_recent(conn, 10))
            .expect("history");
        let merge = history
            .iter()
            .find(|event| event.action == HistoryAction::MergePeople)
            .expect("merge event");
        assert_eq!(merge.person_id.as_deref(), Some(target.id.as_str()));
        assert_eq!(
            merge.payload["moved_profile_ids"].as_array().map(Vec::len),
            Some(3)
        );
        assert_eq!(merge.payload["adopted_name"], serde_json::json!("Person B"));
        assert!(merge.payload.get("moved_cluster_ids").is_none());

        assert!(matches!(
            merge_people(&db, &target.id, &target.id, AT).expect_err("same"),
            IdentityError::SamePerson
        ));
        assert!(matches!(
            merge_people(&db, &source.id, &target.id, AT).expect_err("merged source"),
            IdentityError::PersonUnavailable
        ));
    }

    #[test]
    fn merge_keeps_aliases_within_the_limit() {
        let db = database();
        let target = add_person(&db, Some("Person A"), &["Alpha"]);
        let source = add_person(&db, Some("Person B"), &["Beta"]);

        let summary = merge_people(&db, &source.id, &target.id, AT).expect("merge");
        assert_eq!(summary.adopted_name.as_deref(), Some("Person B"));
        let detail = get_person(&db, &target.id).expect("detail");
        assert_eq!(
            detail.person.aliases,
            vec![
                "Alpha".to_string(),
                "Person B".to_string(),
                "Beta".to_string()
            ]
        );

        let full_target = add_person(&db, Some("Person C"), &[]);
        let aliases: Vec<String> = (0..MAX_ALIASES).map(|index| format!("A{index}")).collect();
        db.with_conn(|conn| {
            PeopleRepo::update(
                conn,
                &full_target.id,
                Some("Person C"),
                &aliases,
                None,
                None,
            )
        })
        .expect("fill aliases");
        let full_source = add_person(&db, Some("Person D"), &["Extra"]);
        let summary = merge_people(&db, &full_source.id, &full_target.id, AT).expect("full merge");
        assert!(summary.adopted_name.is_none());
        let detail = get_person(&db, &full_target.id).expect("detail");
        assert_eq!(detail.person.aliases.len(), MAX_ALIASES);
        assert_eq!(detail.person.display_name.as_deref(), Some("Person C"));

        // Same display names add no alias.
        let same_target = add_person(&db, Some("Person E"), &[]);
        let same_source = add_person(&db, Some("person e"), &[]);
        let summary = merge_people(&db, &same_source.id, &same_target.id, AT).expect("same names");
        assert!(summary.adopted_name.is_none());
        let detail = get_person(&db, &same_target.id).expect("detail");
        assert!(detail.person.aliases.is_empty());
    }

    #[test]
    fn merge_enforces_the_active_profile_limit() {
        let db = database();
        add_meeting(&db, MEETING_A, "2026-12-05T10:00:00Z");
        db.with_conn(|conn| {
            let mut settings = SettingsRepo::identity_settings(conn)?;
            settings.max_profiles_per_person = 2;
            SettingsRepo::set_identity_settings(conn, &settings)
        })
        .expect("settings");

        let target = add_person(&db, Some("Person A"), &[]);
        let source = add_person(&db, Some("Person B"), &[]);
        let strong = add_profile(&db, &target.id, 0.5, 120_000, 0.9, ProfileStatus::Active);
        let medium = add_profile(&db, &target.id, 0.5, 60_000, 0.9, ProfileStatus::Active);
        let weak = add_profile(&db, &source.id, 0.5, 30_000, 0.6, ProfileStatus::Active);

        let summary = merge_people(&db, &source.id, &target.id, AT).expect("merge");
        assert_eq!(summary.rejected_profiles, vec![weak.id.clone()]);

        let detail = get_person(&db, &target.id).expect("detail");
        let active: Vec<&str> = detail
            .profiles
            .iter()
            .filter(|profile| profile.status == ProfileStatus::Active)
            .map(|profile| profile.id.as_str())
            .collect();
        assert!(active.contains(&strong.id.as_str()));
        assert!(active.contains(&medium.id.as_str()));
        assert!(!active.contains(&weak.id.as_str()));

        let history = db
            .with_conn(|conn| HistoryRepo::list_recent(conn, 20))
            .expect("history");
        assert!(history.iter().any(|event| {
            event.action == HistoryAction::ProfileReject
                && event.payload["reason"] == serde_json::json!("profile_limit")
        }));
    }

    #[test]
    fn counts_group_profiles_and_meetings_by_person() {
        let db = database();
        add_meeting(&db, MEETING_A, "2026-12-05T10:00:00Z");
        let person = add_person(&db, Some("Person A"), &[]);
        add_profile(&db, &person.id, 0.5, 60_000, 0.9, ProfileStatus::Active);
        add_profile(&db, &person.id, 0.5, 60_000, 0.9, ProfileStatus::Stale);
        let first = add_cluster(&db, MEETING_A, "SPK_00", 0.9, 60_000, 0.9);
        let second = add_cluster(&db, MEETING_A, "SPK_01", 0.8, 60_000, 0.9);
        link_cluster(&db, &first.id, &person.id, SpeakerStatus::Confirmed, None);
        link_cluster(&db, &second.id, &person.id, SpeakerStatus::Confirmed, None);

        let summaries = search_people(&db, "", 200).expect("list");
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].active_profiles, 1);
        assert_eq!(summaries[0].total_profiles, 2);
        assert_eq!(summaries[0].meetings, 1);
        let counts: BTreeMap<String, ProfileCounts> = db
            .with_conn(|conn| VoiceProfilesRepo::counts_by_person(conn))
            .expect("counts");
        assert_eq!(counts[&person.id].total, 2);
    }

    #[test]
    fn delete_removes_profiles_and_depersonalizes_active_clusters() {
        let db = database();
        add_meeting(&db, MEETING_A, "2026-12-05T10:00:00Z");
        let person = add_person(&db, Some("Person A"), &["Alpha"]);
        add_profile(&db, &person.id, 0.5, 60_000, 0.9, ProfileStatus::Active);
        let active = add_cluster(&db, MEETING_A, "SPK_00", 0.9, 60_000, 0.9);
        let superseded = add_cluster(&db, MEETING_A, "SPK_01", 0.9, 60_000, 0.9);
        link_cluster(&db, &active.id, &person.id, SpeakerStatus::Confirmed, None);
        link_cluster(
            &db,
            &superseded.id,
            &person.id,
            SpeakerStatus::Confirmed,
            None,
        );
        db.with_conn(|conn| {
            SegmentsRepo::replace_for_meeting(
                conn,
                MEETING_A,
                &[NewSegment {
                    start_ms: 0,
                    end_ms: 1_000,
                    local_label: "SPK_00".to_string(),
                    text: "Synthetic text".to_string(),
                    words: Vec::new(),
                    speakers: Vec::new(),
                }],
            )?;
            MeetingSpeakersRepo::set_superseded(
                conn,
                &superseded.id,
                &["ms_9999".to_string()],
                AT,
                &SpeakerLinkEventDraft {
                    at: AT.to_string(),
                    action: HistoryAction::MergeClusters,
                    actor: HistoryActor::User,
                    meeting_speaker_id: Some(superseded.id.clone()),
                    person_id: None,
                    payload: json!({ "synthetic": true }),
                },
            )?;
            Ok(())
        })
        .expect("segments");

        let summary = delete_person(&db, &person.id, AT).expect("delete");
        assert_eq!(summary.profiles_deleted, 1);
        assert_eq!(summary.clusters_depersonalized, 1);

        let stored = db
            .with_conn(|conn| PeopleRepo::get(conn, &person.id))
            .expect("person")
            .expect("row");
        assert!(stored.deleted_at.is_some());
        assert!(stored.display_name.is_none());
        assert!(stored.aliases.is_empty());

        let clusters = db
            .with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, MEETING_A))
            .expect("clusters");
        let active = clusters
            .iter()
            .find(|cluster| cluster.local_label == "SPK_00")
            .expect("active");
        assert_eq!(active.status, SpeakerStatus::Unknown);
        assert!(active.person_id.is_none());
        assert!(active.profile_id.is_none());
        assert!(active.candidates.is_empty());
        let superseded = clusters
            .iter()
            .find(|cluster| cluster.local_label == "SPK_01")
            .expect("superseded");
        assert_eq!(superseded.status, SpeakerStatus::Superseded);

        let segments = db
            .with_conn(|conn| SegmentsRepo::list_by_meeting(conn, MEETING_A))
            .expect("segments");
        assert_eq!(segments.len(), 1);
        let profiles = db
            .with_conn(|conn| VoiceProfilesRepo::list_by_person(conn, &person.id))
            .expect("profiles");
        assert!(profiles.is_empty());

        let history = db
            .with_conn(|conn| HistoryRepo::list_recent(conn, 20))
            .expect("history");
        let delete = history
            .iter()
            .find(|event| event.action == HistoryAction::PersonDelete)
            .expect("delete event");
        assert_eq!(delete.payload["profiles_deleted"], serde_json::json!(1));
        assert_eq!(
            delete.payload["clusters_depersonalized"],
            serde_json::json!(1)
        );
        assert!(delete.payload.get("display_name").is_none());

        assert!(matches!(
            delete_person(&db, &person.id, AT).expect_err("second delete"),
            IdentityError::PersonUnavailable
        ));
    }

    #[test]
    fn add_profile_requires_gates_and_is_idempotent() {
        let db = database();
        add_meeting(&db, MEETING_A, "2026-12-05T10:00:00Z");
        activate_model(&db);
        let person = add_person(&db, Some("Person A"), &[]);
        let weak = add_profile(&db, &person.id, 0.4, 60_000, 0.9, ProfileStatus::Active);
        let cluster = add_cluster(&db, MEETING_A, "SPK_00", 0.95, 60_000, 0.9);
        link_cluster(
            &db,
            &cluster.id,
            &person.id,
            SpeakerStatus::Confirmed,
            Some(&weak.id),
        );

        let outcome = add_profile_for_cluster(&db, MEETING_A, "SPK_00", AT).expect("add");
        assert!(outcome.active);
        assert!(outcome.archived_profile_id.is_none());
        let stored = db
            .with_conn(|conn| VoiceProfilesRepo::list_by_person(conn, &person.id))
            .expect("profiles");
        assert_eq!(stored.len(), 2);
        assert!(
            stored
                .iter()
                .any(|profile| profile.id == outcome.profile_id)
        );
        let cluster = db
            .with_conn(|conn| MeetingSpeakersRepo::get_by_label(conn, MEETING_A, "SPK_00"))
            .expect("cluster")
            .expect("row");
        assert_eq!(cluster.profile_id.as_deref(), Some(weak.id.as_str()));

        let history = db
            .with_conn(|conn| HistoryRepo::list_recent(conn, 20))
            .expect("history");
        assert!(history.iter().any(|event| {
            event.action == HistoryAction::ProfileCreate
                && event.payload["profile_id"] == serde_json::json!(outcome.profile_id)
                && event.payload["source"] == serde_json::json!("user")
        }));

        assert!(matches!(
            add_profile_for_cluster(&db, MEETING_A, "SPK_00", AT).expect_err("second"),
            IdentityError::ProfileAlreadyRecorded
        ));
        assert_eq!(
            db.with_conn(|conn| VoiceProfilesRepo::list_by_person(conn, &person.id))
                .expect("profiles")
                .len(),
            2
        );
    }

    #[test]
    fn add_profile_rejects_unlinked_unknown_low_quality_and_similarity() {
        let db = database();
        add_meeting(&db, MEETING_A, "2026-12-05T10:00:00Z");
        activate_model(&db);

        let _unknown = add_person(&db, Some("Person A"), &[]);
        let cluster = add_cluster(&db, MEETING_A, "SPK_00", 0.9, 60_000, 0.9);
        assert!(matches!(
            add_profile_for_cluster(&db, MEETING_A, "SPK_00", AT).expect_err("unknown"),
            IdentityError::ProfileNotEligible
        ));

        db.with_conn(|conn| {
            MeetingSpeakersRepo::update_link_in(
                conn,
                &cluster.id,
                &SpeakerLinkUpdate {
                    profile_id: None,
                    person_id: None,
                    confidence: Some(0.75),
                    runner_up: None,
                    margin: None,
                    candidates: Vec::new(),
                    status: SpeakerStatus::NeedsReview,
                    link_source: None,
                    updated_at: AT.to_string(),
                },
                None,
            )
        })
        .expect("review");
        assert!(matches!(
            add_profile_for_cluster(&db, MEETING_A, "SPK_00", AT).expect_err("review"),
            IdentityError::ProfileNotEligible
        ));

        let person = add_person(&db, Some("Person B"), &[]);
        add_profile(&db, &person.id, 0.99, 60_000, 0.9, ProfileStatus::Active);
        let similar = add_cluster(&db, MEETING_A, "SPK_01", 0.99, 60_000, 0.9);
        link_cluster(&db, &similar.id, &person.id, SpeakerStatus::Confirmed, None);
        assert!(matches!(
            add_profile_for_cluster(&db, MEETING_A, "SPK_01", AT).expect_err("similar"),
            IdentityError::ProfileNotEligible
        ));

        let low = add_person(&db, Some("Person C"), &[]);
        let short = add_cluster(&db, MEETING_A, "SPK_02", 0.5, 1_000, 0.9);
        link_cluster(&db, &short.id, &low.id, SpeakerStatus::Confirmed, None);
        assert!(matches!(
            add_profile_for_cluster(&db, MEETING_A, "SPK_02", AT).expect_err("short"),
            IdentityError::ProfileNotEligible
        ));
        let weak = add_cluster(&db, MEETING_A, "SPK_03", 0.5, 60_000, 0.2);
        link_cluster(&db, &weak.id, &low.id, SpeakerStatus::Confirmed, None);
        assert!(matches!(
            add_profile_for_cluster(&db, MEETING_A, "SPK_03", AT).expect_err("quality"),
            IdentityError::ProfileNotEligible
        ));
    }

    #[test]
    fn add_profile_can_be_archived_by_the_limit() {
        let db = database();
        add_meeting(&db, MEETING_A, "2026-12-05T10:00:00Z");
        activate_model(&db);
        db.with_conn(|conn| {
            let mut settings = SettingsRepo::identity_settings(conn)?;
            settings.max_profiles_per_person = 1;
            SettingsRepo::set_identity_settings(conn, &settings)
        })
        .expect("settings");

        let person = add_person(&db, Some("Person A"), &[]);
        let strong = add_profile(&db, &person.id, 0.0, 120_000, 0.9, ProfileStatus::Active);
        let cluster = add_cluster(&db, MEETING_A, "SPK_00", 0.9, 30_000, 0.6);
        link_cluster(
            &db,
            &cluster.id,
            &person.id,
            SpeakerStatus::Confirmed,
            Some(&strong.id),
        );

        let outcome = add_profile_for_cluster(&db, MEETING_A, "SPK_00", AT).expect("add");
        assert!(!outcome.active);
        assert_eq!(
            outcome.archived_profile_id.as_deref(),
            Some(outcome.profile_id.as_str())
        );
        let history = db
            .with_conn(|conn| HistoryRepo::list_recent(conn, 20))
            .expect("history");
        assert!(history.iter().any(|event| {
            event.action == HistoryAction::ProfileReject
                && event.payload["profile_id"] == serde_json::json!(outcome.profile_id)
                && event.payload["reason"] == serde_json::json!("profile_limit")
        }));
        assert_eq!(
            db.with_conn(|conn| VoiceProfilesRepo::list_by_person(conn, &person.id))
                .expect("profiles")
                .iter()
                .filter(|profile| profile.status == ProfileStatus::Active)
                .count(),
            1
        );
    }
}
