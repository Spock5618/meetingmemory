//! Pure cluster matching against the voice registry.
//!
//! The order of checks follows `docs/core-identity.md` §3.2 exactly. The
//! function only reads its inputs and returns a decision; the registry applies
//! it in one transaction.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::db::codec::validate_local_label;
use crate::db::models::{
    EmbeddingModel, IdentitySettings, MeetingSpeaker, ProfileStatus, VoiceProfile,
};
use crate::diarize::UNKNOWN_LABEL;

use super::error::{IdentityError, IdentityResult};
use super::math::cosine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchDecision {
    Auto,
    NeedsReview,
    New,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchReason {
    ClusterTooShort,
    ClusterShortForAuto,
    LowQuality,
    LowQualityForAuto,
    NoCandidate,
    BelowAutoThreshold,
    LowMargin,
    ProfileShortForAuto,
    ProfileLowQuality,
    EmptyRegistry,
    StaleProfilesExist,
    ClusterModelMismatch,
    UnknownLabel,
}

/// One suggested person for `needs_review`.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub person_id: String,
    pub profile_id: String,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchResult {
    pub decision: MatchDecision,
    pub person_id: Option<String>,
    pub profile_id: Option<String>,
    pub score: Option<f64>,
    pub runner_up: Option<f64>,
    pub margin: Option<f64>,
    pub candidates: Vec<Candidate>,
    pub reasons: Vec<MatchReason>,
    pub auto_profile_allowed: bool,
}

/// Match a meeting cluster against every profile, including `stale` and
/// `rejected` ones. Only `active` profiles with the same model triple are
/// scored; stale profiles still block automatic new-person creation.
pub fn match_cluster(
    cluster: &MeetingSpeaker,
    profiles: &[VoiceProfile],
    settings: &IdentitySettings,
    active_model: &EmbeddingModel,
) -> IdentityResult<MatchResult> {
    validate_settings(settings)?;
    validate_active_model(active_model)?;
    validate_cluster(cluster)?;

    // `SPK_UNKNOWN` is an aggregate of short/noisy fragments, not a voice.
    // It must never produce a candidate, confidence or profile, even when its
    // aggregated speech exceeds the profile threshold.
    if cluster.local_label == UNKNOWN_LABEL {
        return Ok(MatchResult {
            decision: MatchDecision::Unknown,
            person_id: None,
            profile_id: None,
            score: None,
            runner_up: None,
            margin: None,
            candidates: Vec::new(),
            reasons: vec![MatchReason::UnknownLabel],
            auto_profile_allowed: false,
        });
    }

    for profile in profiles {
        validate_profile(profile)?;
    }

    let active: Vec<&VoiceProfile> = profiles
        .iter()
        .filter(|profile| profile.status == ProfileStatus::Active)
        .collect();
    let compatible: Vec<&VoiceProfile> = active
        .iter()
        .copied()
        .filter(|profile| same_triple(profile, cluster))
        .collect();
    let stale_exists = profiles
        .iter()
        .any(|profile| profile.status == ProfileStatus::Stale);

    let ordered = score_compatible(cluster, &compatible)?;
    let score = ordered.first().map(|candidate| candidate.score);
    let runner_up = ordered.get(1).map(|candidate| candidate.score);
    let margin = match (score, runner_up) {
        (Some(score), Some(runner_up)) => Some((score - runner_up).max(0.0)),
        _ => None,
    };
    let review_candidates: Vec<Candidate> = ordered
        .iter()
        .filter(|candidate| candidate.score >= settings.score_review)
        .take(usize::try_from(settings.top_candidates).unwrap_or(0))
        .cloned()
        .collect();
    let best_profile = ordered.first().and_then(|candidate| {
        compatible
            .iter()
            .find(|profile| profile.id == candidate.profile_id)
            .copied()
    });

    let empty = |decision: MatchDecision, reasons: Vec<MatchReason>, auto_profile_allowed: bool| {
        MatchResult {
            decision,
            person_id: None,
            profile_id: None,
            score: None,
            runner_up: None,
            margin: None,
            candidates: Vec::new(),
            reasons,
            auto_profile_allowed,
        }
    };
    let reviewed = |reasons: Vec<MatchReason>| MatchResult {
        decision: MatchDecision::NeedsReview,
        person_id: None,
        profile_id: None,
        score,
        runner_up,
        margin,
        candidates: review_candidates.clone(),
        reasons,
        auto_profile_allowed: false,
    };

    if cluster.speech_ms < settings.min_speech_match_ms {
        return Ok(empty(
            MatchDecision::Unknown,
            vec![MatchReason::ClusterTooShort],
            false,
        ));
    }

    if !same_model(cluster, active_model) {
        return Ok(if cluster.speech_ms < settings.min_speech_profile_ms {
            empty(
                MatchDecision::Unknown,
                vec![MatchReason::ClusterModelMismatch],
                false,
            )
        } else {
            empty(
                MatchDecision::NeedsReview,
                vec![MatchReason::ClusterModelMismatch],
                false,
            )
        });
    }

    if cluster.quality < settings.quality_profile_min {
        return Ok(if cluster.speech_ms < settings.min_speech_profile_ms {
            empty(MatchDecision::Unknown, vec![MatchReason::LowQuality], false)
        } else if let Some(score) = score
            && score >= settings.score_review
        {
            reviewed(vec![MatchReason::LowQuality])
        } else if stale_exists {
            empty(
                MatchDecision::NeedsReview,
                vec![MatchReason::StaleProfilesExist],
                false,
            )
        } else if !active.is_empty() && compatible.is_empty() {
            empty(
                MatchDecision::NeedsReview,
                vec![MatchReason::ClusterModelMismatch],
                false,
            )
        } else {
            empty(MatchDecision::New, vec![MatchReason::LowQuality], false)
        });
    }

    if cluster.speech_ms < settings.min_speech_profile_ms {
        return Ok(match score {
            Some(score) if score >= settings.score_review => {
                reviewed(vec![MatchReason::ClusterShortForAuto])
            }
            _ => empty(
                MatchDecision::Unknown,
                vec![MatchReason::ClusterShortForAuto],
                false,
            ),
        });
    }

    if cluster.speech_ms < settings.min_speech_auto_ms {
        if let Some(score) = score
            && score >= settings.score_review
        {
            return Ok(reviewed(vec![MatchReason::ClusterShortForAuto]));
        }
        if stale_exists {
            return Ok(empty(
                MatchDecision::NeedsReview,
                vec![MatchReason::StaleProfilesExist],
                false,
            ));
        }
        if !active.is_empty() && compatible.is_empty() {
            return Ok(empty(
                MatchDecision::NeedsReview,
                vec![MatchReason::ClusterModelMismatch],
                false,
            ));
        }
        return Ok(empty(
            MatchDecision::New,
            vec![MatchReason::ClusterShortForAuto],
            cluster.quality >= settings.quality_profile_min,
        ));
    }

    if cluster.quality < settings.quality_auto_min {
        if let Some(score) = score
            && score >= settings.score_review
        {
            return Ok(reviewed(vec![MatchReason::LowQualityForAuto]));
        }
        if stale_exists {
            return Ok(empty(
                MatchDecision::NeedsReview,
                vec![MatchReason::StaleProfilesExist],
                false,
            ));
        }
        if !active.is_empty() && compatible.is_empty() {
            return Ok(empty(
                MatchDecision::NeedsReview,
                vec![MatchReason::ClusterModelMismatch],
                false,
            ));
        }
        return Ok(empty(
            MatchDecision::New,
            vec![MatchReason::LowQualityForAuto],
            false,
        ));
    }

    if !active.is_empty() && compatible.is_empty() {
        return Ok(empty(
            MatchDecision::NeedsReview,
            vec![MatchReason::ClusterModelMismatch],
            false,
        ));
    }

    if compatible.is_empty() {
        return Ok(if stale_exists {
            empty(
                MatchDecision::NeedsReview,
                vec![MatchReason::StaleProfilesExist],
                false,
            )
        } else {
            empty(MatchDecision::New, vec![MatchReason::EmptyRegistry], true)
        });
    }

    if let Some(score) = score
        && score >= settings.score_auto
    {
        let Some(best_profile) = best_profile else {
            return Ok(empty(
                MatchDecision::NeedsReview,
                vec![MatchReason::NoCandidate],
                false,
            ));
        };
        if let Some(margin) = margin
            && margin < settings.margin_auto
        {
            return Ok(reviewed(vec![MatchReason::LowMargin]));
        }
        if best_profile.speech_ms < settings.min_speech_auto_ms {
            return Ok(reviewed(vec![MatchReason::ProfileShortForAuto]));
        }
        if best_profile.quality < settings.quality_auto_min {
            return Ok(reviewed(vec![MatchReason::ProfileLowQuality]));
        }
        return Ok(MatchResult {
            decision: MatchDecision::Auto,
            person_id: Some(best_profile.person_id.clone()),
            profile_id: Some(best_profile.id.clone()),
            score: Some(score),
            runner_up,
            margin,
            candidates: review_candidates,
            reasons: Vec::new(),
            auto_profile_allowed: false,
        });
    }

    if stale_exists {
        return Ok(reviewed(vec![MatchReason::StaleProfilesExist]));
    }

    if let Some(score) = score
        && score >= settings.score_review
    {
        return Ok(reviewed(vec![MatchReason::BelowAutoThreshold]));
    }

    Ok(empty(
        MatchDecision::New,
        vec![MatchReason::NoCandidate],
        cluster.speech_ms >= settings.min_speech_profile_ms
            && cluster.quality >= settings.quality_profile_min,
    ))
}

fn validate_settings(settings: &IdentitySettings) -> IdentityResult<()> {
    settings
        .validate()
        .map_err(|error| IdentityError::invalid(error.to_string()))
}

fn validate_active_model(model: &EmbeddingModel) -> IdentityResult<()> {
    if model.model.trim().is_empty() || model.version.trim().is_empty() {
        return Err(IdentityError::invalid(
            "active embedding model and version are required",
        ));
    }
    if !(1..=4096).contains(&model.dim) {
        return Err(IdentityError::invalid(
            "active embedding dimension is out of range",
        ));
    }
    Ok(())
}

fn validate_cluster(cluster: &MeetingSpeaker) -> IdentityResult<()> {
    validate_local_label(&cluster.local_label)
        .map_err(|error| IdentityError::invalid(error.to_string()))?;
    if cluster.model.trim().is_empty() || cluster.model_version.trim().is_empty() {
        return Err(IdentityError::invalid(
            "cluster model and model_version are required",
        ));
    }
    // `SPK_UNKNOWN` has no reliable voice centroid when every short mixed
    // segment was dropped; a zero vector is a legitimate "no comparison" case.
    validate_dim_and_embedding(
        cluster.dim,
        &cluster.embedding,
        cluster.local_label != UNKNOWN_LABEL,
    )?;
    if !cluster.quality.is_finite() || !(0.0..=1.0).contains(&cluster.quality) {
        return Err(IdentityError::invalid("cluster quality must be in [0, 1]"));
    }
    if cluster.speech_ms < 0 {
        return Err(IdentityError::invalid(
            "cluster speech_ms must be non-negative",
        ));
    }
    if cluster.turns.is_empty() {
        return Err(IdentityError::invalid("cluster requires at least one turn"));
    }
    let mut previous_start = -1;
    for turn in &cluster.turns {
        if turn.start_ms < 0 || turn.end_ms <= turn.start_ms {
            return Err(IdentityError::invalid(
                "turn ranges must satisfy 0 <= start < end",
            ));
        }
        if turn.start_ms < previous_start {
            return Err(IdentityError::invalid("turns must be sorted by start_ms"));
        }
        previous_start = turn.start_ms;
    }
    Ok(())
}

fn validate_profile(profile: &VoiceProfile) -> IdentityResult<()> {
    if profile.id.trim().is_empty() || profile.person_id.trim().is_empty() {
        return Err(IdentityError::invalid(
            "profile id and person_id are required",
        ));
    }
    if profile.model.trim().is_empty() || profile.model_version.trim().is_empty() {
        return Err(IdentityError::invalid(
            "profile model and model_version are required",
        ));
    }
    validate_dim_and_embedding(profile.dim, &profile.embedding, true)?;
    if profile.speech_ms < 0 || profile.samples < 0 {
        return Err(IdentityError::invalid(
            "profile speech_ms and samples must be non-negative",
        ));
    }
    if !profile.quality.is_finite() || !(0.0..=1.0).contains(&profile.quality) {
        return Err(IdentityError::invalid("profile quality must be in [0, 1]"));
    }
    Ok(())
}

fn validate_dim_and_embedding(
    dim: i64,
    embedding: &[f32],
    require_positive_norm: bool,
) -> IdentityResult<()> {
    if !(1..=4096).contains(&dim) {
        return Err(IdentityError::invalid(
            "embedding dimension is out of range",
        ));
    }
    let expected = i64::try_from(embedding.len())
        .map_err(|_| IdentityError::invalid("embedding length does not fit i64"))?;
    if expected != dim {
        return Err(IdentityError::invalid(
            "embedding length does not match dim",
        ));
    }
    if !require_positive_norm {
        if embedding.iter().any(|value| !value.is_finite()) {
            return Err(IdentityError::invalid(
                "embedding contains non-finite values",
            ));
        }
        return Ok(());
    }
    super::math::l2_normalize(embedding).map(|_| ())
}

fn same_triple(profile: &VoiceProfile, cluster: &MeetingSpeaker) -> bool {
    profile.model == cluster.model
        && profile.model_version == cluster.model_version
        && profile.dim == cluster.dim
}

fn same_model(cluster: &MeetingSpeaker, active_model: &EmbeddingModel) -> bool {
    cluster.model == active_model.model
        && cluster.model_version == active_model.version
        && cluster.dim == active_model.dim
}

/// Best profile per person, sorted by score descending, then person ID, then
/// profile ID. Scores are stored as similarities in `[0, 1]`; a negative
/// cosine is treated as zero.
fn score_compatible(
    cluster: &MeetingSpeaker,
    compatible: &[&VoiceProfile],
) -> IdentityResult<Vec<Candidate>> {
    let norm_sq: f64 = cluster
        .embedding
        .iter()
        .map(|value| {
            let value = f64::from(*value);
            value * value
        })
        .sum();
    if norm_sq <= 0.0 {
        // A zero centroid (possible for `SPK_UNKNOWN`) cannot be compared.
        return Ok(Vec::new());
    }
    let mut best_by_person: BTreeMap<String, Candidate> = BTreeMap::new();
    for profile in compatible {
        let score = cosine(&cluster.embedding, &profile.embedding)?.clamp(0.0, 1.0);
        match best_by_person.get_mut(&profile.person_id) {
            Some(best) => {
                let ordering = score.total_cmp(&best.score);
                if ordering == Ordering::Greater
                    || (ordering == Ordering::Equal && profile.id < best.profile_id)
                {
                    best.profile_id = profile.id.clone();
                    best.score = score;
                }
            }
            None => {
                best_by_person.insert(
                    profile.person_id.clone(),
                    Candidate {
                        person_id: profile.person_id.clone(),
                        profile_id: profile.id.clone(),
                        score,
                    },
                );
            }
        }
    }
    let mut ordered: Vec<Candidate> = best_by_person.into_values().collect();
    ordered.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.person_id.cmp(&right.person_id))
            .then_with(|| left.profile_id.cmp(&right.profile_id))
    });
    Ok(ordered)
}
