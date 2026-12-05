//! Applying a pure matching decision to a stored cluster.
//!
//! These helpers are shared by automatic registration and manual merge/split.
//! They write only the cluster link and, for `auto`, the `match` history event;
//! they never create people or profiles. `new` remains registration-only
//! (`registry::apply_new`), because it is the single place allowed to create a
//! person automatically.

use rusqlite::Connection;
use serde_json::json;

use crate::db::meeting_speakers::{MeetingSpeakersRepo, SpeakerLinkUpdate};
use crate::db::models::{
    Candidate as DbCandidate, HistoryAction, HistoryActor, LinkSource, MeetingSpeaker,
    SpeakerLinkEventDraft, SpeakerStatus,
};

use super::error::{IdentityError, IdentityResult};
use super::matching::{Candidate, MatchResult};
use super::math::round6;

/// Apply an `auto` decision, including the audit `match` event.
pub(crate) fn apply_auto(
    conn: &Connection,
    cluster: &MeetingSpeaker,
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

/// Apply a `needs_review` decision. Writes no history.
pub(crate) fn apply_review(
    conn: &Connection,
    cluster: &MeetingSpeaker,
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

/// Apply an `unknown` decision. Writes no history.
pub(crate) fn apply_unknown(
    conn: &Connection,
    cluster: &MeetingSpeaker,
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

pub(crate) fn to_db_candidates(candidates: &[Candidate]) -> Vec<DbCandidate> {
    candidates
        .iter()
        .map(|candidate| DbCandidate {
            person_id: candidate.person_id.clone(),
            profile_id: candidate.profile_id.clone(),
            score: round6(candidate.score),
        })
        .collect()
}
