use crate::db::Database;
use crate::db::history::HistoryRepo;
use crate::db::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker, SpeakerLinkUpdate};
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{
    Candidate as DbCandidate, EmbeddingModel, HistoryAction, HistoryActor, IdentitySettings,
    LinkSource, MeetingSpeaker, MeetingStatus, ProfileStatus, SpeakerStatus, TimeRange,
    VoiceProfile,
};
use crate::db::people::{NewPerson, PeopleRepo};
use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
use crate::db::settings::SettingsRepo;
use crate::diarize::{Cluster, Diarization, DiarizationModel, DiarizationStats, Turn};

use super::manual::{
    assign_existing_person, create_person_for_cluster, mark_unknown, rename_linked_person,
    search_people_for_cluster,
};
use super::matching::{Candidate, MatchDecision, MatchReason, MatchResult, match_cluster};
use super::math::{cosine, round6};
use super::registry::{RegistrationSummary, reconcile_unknown_clusters, register_diarization};

const AT: &str = "2026-12-04T00:00:00Z";
const MODEL: &str = "synthetic-model";
const VERSION: &str = "1";

fn active_model() -> EmbeddingModel {
    EmbeddingModel {
        model: MODEL.to_string(),
        version: VERSION.to_string(),
        dim: 2,
    }
}

/// A 2D vector whose cosine with `[1, 0]` equals `score`.
fn embedding_for(score: f64) -> Vec<f32> {
    let score = score.clamp(0.0, 1.0);
    vec![score as f32, (1.0 - score * score).sqrt() as f32]
}

fn profile(
    id: &str,
    person_id: &str,
    score: f64,
    speech_ms: i64,
    quality: f64,
    status: ProfileStatus,
) -> VoiceProfile {
    VoiceProfile {
        id: id.to_string(),
        person_id: person_id.to_string(),
        embedding: embedding_for(score),
        dim: 2,
        model: MODEL.to_string(),
        model_version: VERSION.to_string(),
        source_meeting_id: Some("meeting_00".to_string()),
        speech_ms,
        samples: 4,
        quality,
        status,
        created_at: AT.to_string(),
        rejected_at: None,
    }
}

fn sample_cluster(speech_ms: i64, quality: f64) -> MeetingSpeaker {
    MeetingSpeaker {
        id: "ms_0001".to_string(),
        meeting_id: "meeting_01".to_string(),
        local_label: "SPK_00".to_string(),
        turns: vec![TimeRange {
            start_ms: 0,
            end_ms: speech_ms.max(1),
        }],
        speech_ms,
        samples: 4,
        embedding: vec![1.0, 0.0],
        dim: 2,
        model: MODEL.to_string(),
        model_version: VERSION.to_string(),
        quality,
        profile_id: None,
        person_id: None,
        confidence: None,
        runner_up: None,
        margin: None,
        candidates: Vec::new(),
        status: SpeakerStatus::Unknown,
        link_source: None,
        superseded_by: Vec::new(),
        created_at: AT.to_string(),
        updated_at: None,
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
    }
}

fn assert_close(value: Option<f64>, expected: f64) {
    let value = value.expect("score");
    assert!(
        (value - expected).abs() < 1e-6,
        "expected {expected}, got {value}"
    );
}

#[test]
fn auto_new_and_thresholds_follow_the_contract() {
    let settings = IdentitySettings::default();
    let active = active_model();
    let cluster = sample_cluster(130_000, 0.90);

    let profiles = vec![
        profile(
            "vp_0001",
            "spk_0001",
            0.807,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
        profile(
            "vp_0002",
            "spk_0002",
            0.20,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
    ];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::Auto);
    assert_eq!(result.person_id.as_deref(), Some("spk_0001"));
    assert_eq!(result.profile_id.as_deref(), Some("vp_0001"));
    assert_close(result.score, 0.807);
    assert_close(result.runner_up, 0.20);
    assert!(result.margin.expect("margin") >= settings.margin_auto);

    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.770,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::BelowAutoThreshold]);
    assert_close(result.score, 0.770);

    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.663,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::New);
    assert_eq!(result.reasons, vec![MatchReason::NoCandidate]);
    assert!(result.auto_profile_allowed);
    assert!(result.candidates.is_empty());
    assert!(result.score.is_none());
}

#[test]
fn profile_length_gates_auto_matching() {
    let settings = IdentitySettings::default();
    let active = active_model();
    let cluster = sample_cluster(130_000, 0.90);

    let short = profile(
        "vp_0001",
        "spk_0001",
        0.807,
        58_000,
        0.90,
        ProfileStatus::Active,
    );
    let result = match_cluster(&cluster, &[short], &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::ProfileShortForAuto]);

    let long = profile(
        "vp_0001",
        "spk_0001",
        0.807,
        121_000,
        0.90,
        ProfileStatus::Active,
    );
    let result = match_cluster(&cluster, &[long], &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::Auto);
}

#[test]
fn low_margin_blocks_auto_and_single_person_does_not() {
    let settings = IdentitySettings::default();
    let active = active_model();
    let cluster = sample_cluster(130_000, 0.90);

    let profiles = vec![
        profile(
            "vp_0001",
            "spk_0001",
            0.85,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
        profile(
            "vp_0002",
            "spk_0002",
            0.80,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
    ];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::LowMargin]);
    assert_close(result.margin, 0.05);

    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.85,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::Auto);
    assert!(result.runner_up.is_none());
    assert!(result.margin.is_none());
}

#[test]
fn unknown_label_never_matches_even_with_a_perfect_profile() {
    let settings = IdentitySettings::default();
    let active = active_model();
    let mut cluster = sample_cluster(40_000, 0.0);
    cluster.local_label = crate::diarize::UNKNOWN_LABEL.to_string();
    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        1.0,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];

    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::Unknown);
    assert_eq!(result.reasons, vec![MatchReason::UnknownLabel]);
    assert!(result.person_id.is_none());
    assert!(result.profile_id.is_none());
    assert!(result.score.is_none());
    assert!(result.candidates.is_empty());
    assert!(!result.auto_profile_allowed);
}

#[test]
fn short_clusters_never_produce_candidates() {
    let settings = IdentitySettings::default();
    let active = active_model();

    let too_short = sample_cluster(8_000, 0.90);
    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.90,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&too_short, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::Unknown);
    assert_eq!(result.reasons, vec![MatchReason::ClusterTooShort]);
    assert!(result.candidates.is_empty());
    assert!(result.score.is_none());

    let review = sample_cluster(20_000, 0.90);
    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.75,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&review, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::ClusterShortForAuto]);
    assert_eq!(result.candidates.len(), 1);

    let unknown = sample_cluster(20_000, 0.90);
    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.40,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&unknown, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::New);
    assert_eq!(result.reasons, vec![MatchReason::ClusterShortForAuto]);
    assert!(result.candidates.is_empty());
    assert!(result.auto_profile_allowed);
}

#[test]
fn reconcile_promotes_an_unknown_cluster_from_ten_seconds() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    db.with_conn(|conn| SettingsRepo::set_active_model_in(conn, Some(&active_model())))
        .expect("active model");
    let cluster = store_cluster(&db, "SPK_03", vec![1.0, 0.0], 25_000, 0.9, 2);
    link_cluster(
        &db,
        &cluster,
        SpeakerStatus::Unknown,
        None,
        None,
        Vec::new(),
    );

    let changed = reconcile_unknown_clusters(&db, "meeting_01", AT).expect("reconcile");
    assert_eq!(changed, 1);
    db.with_conn(|conn| {
        let stored =
            MeetingSpeakersRepo::get_by_label(conn, "meeting_01", "SPK_03")?.expect("cluster");
        assert_eq!(stored.status, SpeakerStatus::New);
        assert!(stored.person_id.is_some());
        assert!(stored.profile_id.is_some());
        assert_eq!(PeopleRepo::list(conn, false)?.len(), 1);
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 1);
        Ok(())
    })
    .expect("inspect");

    assert_eq!(
        reconcile_unknown_clusters(&db, "meeting_01", AT).expect("idempotent"),
        0
    );
}

#[test]
fn stale_profiles_block_new_people() {
    let settings = IdentitySettings::default();
    let active = active_model();
    let cluster = sample_cluster(130_000, 0.90);

    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.90,
        130_000,
        0.90,
        ProfileStatus::Stale,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::StaleProfilesExist]);
    assert!(result.candidates.is_empty());

    let profiles = vec![
        profile(
            "vp_0001",
            "spk_0001",
            0.663,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
        profile(
            "vp_0002",
            "spk_0002",
            0.50,
            130_000,
            0.90,
            ProfileStatus::Stale,
        ),
    ];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::StaleProfilesExist]);
}

#[test]
fn foreign_embedding_model_is_not_matched() {
    let settings = IdentitySettings::default();
    let active = active_model();
    let mut cluster = sample_cluster(130_000, 0.90);
    cluster.model_version = "0".to_string();

    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.90,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::ClusterModelMismatch]);
    assert!(result.candidates.is_empty());
    assert!(result.score.is_none());

    let mut short = sample_cluster(20_000, 0.90);
    short.model_version = "0".to_string();
    let result = match_cluster(&short, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::ClusterModelMismatch]);
}

#[test]
fn candidates_are_top_n_one_per_person_and_deterministic() {
    let settings = IdentitySettings::default();
    let active = active_model();
    let cluster = sample_cluster(130_000, 0.90);

    let profiles = vec![
        profile(
            "vp_0005",
            "spk_0005",
            0.90,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
        profile(
            "vp_0004",
            "spk_0004",
            0.80,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
        profile(
            "vp_0003",
            "spk_0003",
            0.75,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
        profile(
            "vp_0002",
            "spk_0002",
            0.72,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
        profile(
            "vp_0001",
            "spk_0001",
            0.71,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
    ];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    let ids: Vec<&str> = result
        .candidates
        .iter()
        .map(|candidate| candidate.person_id.as_str())
        .collect();
    assert_eq!(ids, vec!["spk_0005", "spk_0004", "spk_0003"]);
    assert!((result.candidates[0].score - 0.90).abs() < 1e-6);

    let profiles = vec![
        profile(
            "vp_0005",
            "spk_0001",
            0.85,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
        profile(
            "vp_0002",
            "spk_0001",
            0.85,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
        profile(
            "vp_0003",
            "spk_0002",
            0.85,
            130_000,
            0.90,
            ProfileStatus::Active,
        ),
    ];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.candidates.len(), 2);
    assert_eq!(result.candidates[0].person_id, "spk_0001");
    assert_eq!(result.candidates[0].profile_id, "vp_0002");
    assert_eq!(result.candidates[1].person_id, "spk_0002");
}

#[test]
fn numeric_boundaries_are_inclusive_or_exclusive_as_documented() {
    let settings = IdentitySettings::default();
    let active = active_model();
    let cluster = sample_cluster(130_000, 0.90);

    // Scores are compared on f32-derived cosines; use a hair above the exact
    // decimal boundary so the test targets the inclusive side of the rule.
    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.800_001,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::Auto);

    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.700_001,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::BelowAutoThreshold]);
    assert_eq!(result.candidates.len(), 1);

    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.600_001,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::New);
    assert_eq!(result.reasons, vec![MatchReason::NoCandidate]);

    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.800_001,
        130_000,
        0.60,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::Auto);

    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.800_001,
        130_000,
        0.55,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::ProfileLowQuality]);

    let mut low_cluster_quality = sample_cluster(130_000, 0.55);
    low_cluster_quality.embedding = vec![1.0, 0.0];
    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.90,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&low_cluster_quality, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::LowQualityForAuto]);

    let mut low_quality = sample_cluster(130_000, 0.54);
    low_quality.embedding = vec![1.0, 0.0];
    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.90,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&low_quality, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::LowQuality]);
}

#[test]
fn unknown_label_is_unknown_and_never_a_review_case() {
    let settings = IdentitySettings::default();
    let active = active_model();
    let mut cluster = sample_cluster(40_000, 0.0);
    cluster.local_label = "SPK_UNKNOWN".to_string();
    cluster.embedding = vec![0.0, 0.0];
    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.90,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(result.decision, MatchDecision::Unknown);
    assert_eq!(result.reasons, vec![MatchReason::UnknownLabel]);
    assert!(result.candidates.is_empty());
    assert!(result.score.is_none());
}

#[test]
fn matching_does_not_mutate_inputs_or_leak_embeddings() {
    let settings = IdentitySettings::default();
    let active = active_model();
    let cluster = sample_cluster(130_000, 0.90);
    let profiles = vec![profile(
        "vp_0001",
        "spk_0001",
        0.807,
        130_000,
        0.90,
        ProfileStatus::Active,
    )];
    let cluster_before = cluster.clone();
    let profiles_before = profiles.clone();

    let result = match_cluster(&cluster, &profiles, &settings, &active).expect("match");
    assert_eq!(cluster, cluster_before);
    assert_eq!(profiles, profiles_before);

    let debug = format!("{result:?}");
    assert!(!debug.contains("embedding"));

    let mut invalid = cluster;
    invalid.embedding = vec![0.0, 0.0];
    let error = match_cluster(&invalid, &profiles, &settings, &active).expect_err("zero norm");
    let message = error.to_string();
    assert!(!message.contains("0.807"));
    assert!(!message.contains("0.0, 0.0"));
}

#[test]
fn cosine_and_round6_helpers_are_available() {
    let score =
        cosine(&[1.0, 0.0], &[0.807, (1.0_f32 - 0.807_f32 * 0.807).sqrt()]).expect("cosine");
    assert!((score - 0.807).abs() < 1e-5);
    assert_eq!(round6(0.123_456_7), 0.123_457);
}

fn meeting(id: &str) -> NewMeeting {
    NewMeeting {
        id: id.to_string(),
        title: Some("Synthetic sync".to_string()),
        started_at: AT.to_string(),
        duration_ms: 180_000,
        status: MeetingStatus::Imported,
        language: Some("en".to_string()),
        asr_provider: None,
        asr_model: None,
        audio_path: None,
        audio_delete_after: None,
    }
}

fn diarize_cluster(
    label: &str,
    speech_ms: i64,
    quality: f64,
    embedding: Vec<f32>,
    samples: i64,
) -> Cluster {
    let dim = embedding.len();
    Cluster {
        local_label: label.to_string(),
        turns: vec![TimeRange {
            start_ms: 0,
            end_ms: speech_ms.max(1),
        }],
        speech_ms,
        embedding,
        dim,
        quality,
        samples,
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
    }
}

fn diarization(clusters: Vec<Cluster>) -> Diarization {
    let turns = clusters
        .iter()
        .flat_map(|cluster| {
            cluster.turns.iter().map(|turn| Turn {
                start_ms: turn.start_ms,
                end_ms: turn.end_ms,
                local_label: cluster.local_label.clone(),
            })
        })
        .collect();
    Diarization {
        duration_ms: 180_000,
        turns,
        clusters,
        model: DiarizationModel {
            segmentation_model: "synthetic-segmentation".to_string(),
            embedding_model: MODEL.to_string(),
            model_version: VERSION.to_string(),
            dim: 2,
        },
        stats: DiarizationStats {
            duration_ms: 180_000,
            segments: 4,
            clusters: 1,
            segmentation_ms: 0,
            clustering_ms: 0,
            total_ms: 0,
        },
    }
}

fn create_meeting(db: &Database, id: &str) {
    db.with_conn(|conn| MeetingsRepo::create(conn, &meeting(id)).map(|_| ()))
        .expect("meeting");
}

#[test]
fn first_meeting_creates_a_person_profile_and_history() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let diarization = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.90,
        vec![1.0, 0.0],
        5,
    )]);

    let summary = register_diarization(&db, "meeting_01", &diarization, AT).expect("register");
    assert_eq!(
        summary,
        RegistrationSummary {
            clusters: 1,
            auto: 0,
            new_people: 1,
            needs_review: 0,
            unknown: 0,
        }
    );

    db.with_conn(|conn| {
        let people = PeopleRepo::list(conn, false)?;
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].id, "spk_0001");
        assert!(people[0].display_name.is_none());

        let profiles = VoiceProfilesRepo::list_all(conn)?;
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, "vp_0001");
        assert_eq!(profiles[0].person_id, "spk_0001");
        assert_eq!(profiles[0].samples, 5);
        assert_eq!(profiles[0].speech_ms, 130_000);

        let clusters = MeetingSpeakersRepo::list_by_meeting(conn, "meeting_01")?;
        assert_eq!(clusters.len(), 1);
        let cluster = &clusters[0];
        assert_eq!(cluster.status, SpeakerStatus::New);
        assert_eq!(cluster.link_source, Some(LinkSource::Auto));
        assert_eq!(cluster.person_id.as_deref(), Some("spk_0001"));
        assert_eq!(cluster.profile_id.as_deref(), Some("vp_0001"));
        assert!(cluster.confidence.is_none());

        let events = HistoryRepo::list_by_meeting_speaker(conn, &cluster.id, 10)?;
        let actions: Vec<HistoryAction> = events.iter().map(|event| event.action).collect();
        assert_eq!(
            actions,
            vec![HistoryAction::NewPerson, HistoryAction::ProfileCreate]
        );
        assert!(events.iter().all(|event| event.actor == HistoryActor::Auto));

        assert_eq!(
            SettingsRepo::active_model(conn)?,
            Some(EmbeddingModel {
                model: MODEL.to_string(),
                version: VERSION.to_string(),
                dim: 2,
            })
        );
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn medium_cluster_without_a_candidate_creates_a_profile() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let first = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.90,
        vec![1.0, 0.0],
        4,
    )]);
    register_diarization(&db, "meeting_01", &first, AT).expect("first");

    create_meeting(&db, "meeting_02");
    let second = diarization(vec![diarize_cluster(
        "SPK_00",
        60_000,
        0.90,
        vec![0.0, 1.0],
        3,
    )]);
    let summary = register_diarization(&db, "meeting_02", &second, AT).expect("register");
    assert_eq!(summary.new_people, 1);
    assert_eq!(summary.needs_review, 0);

    db.with_conn(|conn| {
        let people = PeopleRepo::list(conn, false)?;
        assert_eq!(people.len(), 2);
        assert_eq!(people[1].id, "spk_0002");
        assert!(people[1].display_name.is_none());
        assert_eq!(
            VoiceProfilesRepo::list_all(conn)?.len(),
            2,
            "a cluster from 10 s must create a profile"
        );
        let clusters = MeetingSpeakersRepo::list_by_meeting(conn, "meeting_02")?;
        assert_eq!(clusters[0].status, SpeakerStatus::New);
        assert_eq!(clusters[0].person_id.as_deref(), Some("spk_0002"));
        assert!(clusters[0].profile_id.is_some());
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn medium_cluster_with_a_candidate_stays_in_review_without_a_person() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let first = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.90,
        vec![1.0, 0.0],
        4,
    )]);
    register_diarization(&db, "meeting_01", &first, AT).expect("first");

    create_meeting(&db, "meeting_02");
    let second = diarization(vec![diarize_cluster(
        "SPK_00",
        60_000,
        0.90,
        embedding_for(0.75),
        3,
    )]);
    let summary = register_diarization(&db, "meeting_02", &second, AT).expect("register");
    assert_eq!(summary.needs_review, 1);
    assert_eq!(summary.new_people, 0);

    db.with_conn(|conn| {
        assert_eq!(PeopleRepo::list(conn, false)?.len(), 1);
        let clusters = MeetingSpeakersRepo::list_by_meeting(conn, "meeting_02")?;
        assert_eq!(clusters[0].status, SpeakerStatus::NeedsReview);
        assert!(clusters[0].person_id.is_none());
        assert_eq!(clusters[0].candidates.len(), 1);
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn second_meeting_matches_the_same_person() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let first = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.90,
        vec![1.0, 0.0],
        5,
    )]);
    register_diarization(&db, "meeting_01", &first, AT).expect("first");

    create_meeting(&db, "meeting_02");
    let second = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.90,
        vec![1.0, 0.0],
        5,
    )]);
    let summary = register_diarization(&db, "meeting_02", &second, AT).expect("second");
    assert_eq!(summary.auto, 1);
    assert_eq!(summary.new_people, 0);

    db.with_conn(|conn| {
        assert_eq!(PeopleRepo::list(conn, false)?.len(), 1);
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 1);
        let clusters = MeetingSpeakersRepo::list_by_meeting(conn, "meeting_02")?;
        assert_eq!(clusters.len(), 1);
        let cluster = &clusters[0];
        assert_eq!(cluster.status, SpeakerStatus::Auto);
        assert_eq!(cluster.person_id.as_deref(), Some("spk_0001"));
        assert_eq!(cluster.profile_id.as_deref(), Some("vp_0001"));
        assert_close(cluster.confidence, 1.0);

        let events = HistoryRepo::list_by_meeting_speaker(conn, &cluster.id, 10)?;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, HistoryAction::Match);
        assert_eq!(events[0].actor, HistoryActor::Auto);
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn live_registry_links_a_second_cluster_of_the_same_meeting() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let diarization = diarization(vec![
        diarize_cluster("SPK_00", 130_000, 0.90, vec![1.0, 0.0], 4),
        diarize_cluster("SPK_01", 130_000, 0.90, vec![1.0, 0.0], 6),
    ]);

    let summary = register_diarization(&db, "meeting_01", &diarization, AT).expect("register");
    assert_eq!(summary.new_people, 1);
    assert_eq!(summary.auto, 1);

    db.with_conn(|conn| {
        assert_eq!(PeopleRepo::list(conn, false)?.len(), 1);
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 1);
        let clusters = MeetingSpeakersRepo::list_by_meeting(conn, "meeting_01")?;
        assert_eq!(clusters.len(), 2);
        assert_eq!(clusters[0].status, SpeakerStatus::New);
        assert_eq!(clusters[1].status, SpeakerStatus::Auto);
        assert_eq!(clusters[1].person_id.as_deref(), Some("spk_0001"));
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn different_centroids_create_different_people() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let diarization = diarization(vec![
        diarize_cluster("SPK_00", 130_000, 0.90, vec![1.0, 0.0], 4),
        diarize_cluster("SPK_01", 130_000, 0.90, vec![0.0, 1.0], 4),
    ]);

    let summary = register_diarization(&db, "meeting_01", &diarization, AT).expect("register");
    assert_eq!(summary.new_people, 2);
    db.with_conn(|conn| {
        let people = PeopleRepo::list(conn, false)?;
        assert_eq!(people.len(), 2);
        assert_eq!(people[0].id, "spk_0001");
        assert_eq!(people[1].id, "spk_0002");
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn short_cluster_is_unknown_and_writes_no_history() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let diarization = diarization(vec![diarize_cluster(
        "SPK_00",
        8_000,
        0.90,
        vec![1.0, 0.0],
        2,
    )]);

    let summary = register_diarization(&db, "meeting_01", &diarization, AT).expect("register");
    assert_eq!(summary.unknown, 1);
    db.with_conn(|conn| {
        assert_eq!(PeopleRepo::list(conn, false)?.len(), 0);
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 0);
        assert_eq!(HistoryRepo::count(conn)?, 0);
        let clusters = MeetingSpeakersRepo::list_by_meeting(conn, "meeting_01")?;
        assert_eq!(clusters[0].status, SpeakerStatus::Unknown);
        assert!(clusters[0].confidence.is_none());
        assert!(clusters[0].candidates.is_empty());
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn unknown_bucket_without_a_centroid_is_registered_without_a_profile() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let diarization = diarization(vec![diarize_cluster(
        "SPK_UNKNOWN",
        40_000,
        0.0,
        vec![0.0, 0.0],
        0,
    )]);

    let summary = register_diarization(&db, "meeting_01", &diarization, AT).expect("register");
    assert_eq!(summary.unknown, 1);
    db.with_conn(|conn| {
        assert_eq!(PeopleRepo::list(conn, false)?.len(), 0);
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 0);
        let clusters = MeetingSpeakersRepo::list_by_meeting(conn, "meeting_01")?;
        assert_eq!(clusters[0].status, SpeakerStatus::Unknown);
        assert!(clusters[0].confidence.is_none());
        assert!(clusters[0].candidates.is_empty());
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn stale_profile_requires_review_and_blocks_auto_new() {
    let db = Database::open_in_memory().expect("open");
    db.with_conn(|conn| {
        MeetingsRepo::create(conn, &meeting("meeting_00"))?;
        let person = PeopleRepo::create(
            conn,
            &NewPerson {
                display_name: None,
                aliases: Vec::new(),
                notes: None,
                color: None,
                created_at: AT.to_string(),
            },
        )?;
        let profile = VoiceProfilesRepo::create(
            conn,
            &NewVoiceProfile {
                person_id: person.id.clone(),
                embedding: vec![1.0, 0.0],
                model: MODEL.to_string(),
                model_version: VERSION.to_string(),
                source_meeting_id: Some("meeting_00".to_string()),
                speech_ms: 130_000,
                samples: 4,
                quality: 0.90,
                status: ProfileStatus::Active,
                created_at: AT.to_string(),
                rejected_at: None,
            },
        )?;
        VoiceProfilesRepo::set_status(conn, &profile.id, ProfileStatus::Stale, None)?;
        SettingsRepo::set_active_model(conn, Some(&active_model()))?;
        Ok(())
    })
    .expect("seed registry");

    create_meeting(&db, "meeting_01");
    let diarization = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.90,
        vec![1.0, 0.0],
        4,
    )]);
    let summary = register_diarization(&db, "meeting_01", &diarization, AT).expect("register");
    assert_eq!(summary.needs_review, 1);
    assert_eq!(summary.new_people, 0);

    db.with_conn(|conn| {
        assert_eq!(PeopleRepo::list(conn, false)?.len(), 1);
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 1);
        let clusters = MeetingSpeakersRepo::list_by_meeting(conn, "meeting_01")?;
        assert_eq!(clusters[0].status, SpeakerStatus::NeedsReview);
        assert!(clusters[0].person_id.is_none());
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn foreign_model_registration_goes_to_review() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let first = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.90,
        vec![1.0, 0.0],
        4,
    )]);
    register_diarization(&db, "meeting_01", &first, AT).expect("first");

    create_meeting(&db, "meeting_02");
    let mut foreign = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.90,
        vec![1.0, 0.0],
        4,
    )]);
    foreign.model.model_version = "0".to_string();
    let summary = register_diarization(&db, "meeting_02", &foreign, AT).expect("register");
    assert_eq!(summary.needs_review, 1);
    assert_eq!(summary.new_people, 0);

    db.with_conn(|conn| {
        assert_eq!(PeopleRepo::list(conn, false)?.len(), 1);
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 1);
        let clusters = MeetingSpeakersRepo::list_by_meeting(conn, "meeting_02")?;
        assert_eq!(clusters[0].status, SpeakerStatus::NeedsReview);
        assert!(clusters[0].candidates.is_empty());
        assert!(clusters[0].confidence.is_none());
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn active_model_is_initialised_once() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let diarization = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.90,
        vec![1.0, 0.0],
        4,
    )]);
    register_diarization(&db, "meeting_01", &diarization, AT).expect("first");
    let first_model = db
        .with_conn(|conn| SettingsRepo::active_model(conn))
        .expect("read model");

    create_meeting(&db, "meeting_02");
    register_diarization(&db, "meeting_02", &diarization, AT).expect("second");
    let second_model = db
        .with_conn(|conn| SettingsRepo::active_model(conn))
        .expect("read model");
    assert_eq!(first_model, second_model);
}

#[test]
fn re_registering_a_meeting_is_rejected() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let diarization = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.90,
        vec![1.0, 0.0],
        4,
    )]);
    register_diarization(&db, "meeting_01", &diarization, AT).expect("first");
    let error = register_diarization(&db, "meeting_01", &diarization, AT)
        .expect_err("second registration must fail");
    assert!(matches!(
        error,
        super::error::IdentityError::MeetingAlreadyRegistered
    ));
}

#[test]
fn a_failure_in_the_second_cluster_rolls_back_everything() {
    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let diarization = diarization(vec![
        diarize_cluster("SPK_00", 130_000, 0.90, vec![1.0, 0.0], 4),
        diarize_cluster("SPK_01", 130_000, 0.90, vec![0.0, 0.0], 4),
    ]);

    let error = register_diarization(&db, "meeting_01", &diarization, AT)
        .expect_err("zero centroid must fail");
    assert!(matches!(error, super::error::IdentityError::InvalidData(_)));

    db.with_conn(|conn| {
        assert!(MeetingSpeakersRepo::list_by_meeting(conn, "meeting_01")?.is_empty());
        assert!(PeopleRepo::list(conn, true)?.is_empty());
        assert!(VoiceProfilesRepo::list_all(conn)?.is_empty());
        assert_eq!(HistoryRepo::count(conn)?, 0);
        assert!(SettingsRepo::active_model(conn)?.is_none());
        Ok(())
    })
    .expect("inspect rollback");
}

#[test]
fn matching_result_types_are_public_and_have_no_embedding_fields() {
    let candidate = Candidate {
        person_id: "spk_0001".to_string(),
        profile_id: "vp_0001".to_string(),
        score: 0.9,
    };
    let result = MatchResult {
        decision: MatchDecision::NeedsReview,
        person_id: None,
        profile_id: None,
        score: Some(0.9),
        runner_up: None,
        margin: None,
        candidates: vec![candidate],
        reasons: vec![MatchReason::BelowAutoThreshold],
        auto_profile_allowed: false,
    };
    let debug = format!("{result:?}");
    assert!(!debug.contains("embedding"));
}

// ---------------------------------------------------------------------------
// Manual decisions (TASK-016)
// ---------------------------------------------------------------------------

fn store_person(db: &Database, name: &str, aliases: &[&str]) -> String {
    db.with_conn(|conn| {
        PeopleRepo::create(
            conn,
            &NewPerson {
                display_name: Some(name.to_string()),
                aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
                notes: Some("Synthetic note".to_string()),
                color: Some("#112233".to_string()),
                created_at: AT.to_string(),
            },
        )
        .map(|person| person.id)
    })
    .expect("person")
}

fn store_profile(db: &Database, person_id: &str, embedding: Vec<f32>, speech_ms: i64) {
    db.with_conn(|conn| {
        VoiceProfilesRepo::create(
            conn,
            &NewVoiceProfile {
                person_id: person_id.to_string(),
                embedding,
                model: MODEL.to_string(),
                model_version: VERSION.to_string(),
                source_meeting_id: Some("meeting_01".to_string()),
                speech_ms,
                samples: 4,
                quality: 0.9,
                status: ProfileStatus::Active,
                created_at: AT.to_string(),
                rejected_at: None,
            },
        )
        .map(|_| ())
    })
    .expect("profile");
}

fn store_cluster(
    db: &Database,
    label: &str,
    embedding: Vec<f32>,
    speech_ms: i64,
    quality: f64,
    samples: i64,
) -> String {
    db.with_conn(|conn| {
        MeetingSpeakersRepo::create(
            conn,
            &NewMeetingSpeaker {
                meeting_id: "meeting_01".to_string(),
                local_label: label.to_string(),
                turns: vec![TimeRange {
                    start_ms: 0,
                    end_ms: speech_ms.max(1),
                }],
                speech_ms,
                samples,
                embedding,
                model: MODEL.to_string(),
                model_version: VERSION.to_string(),
                quality,
                created_at: AT.to_string(),
                exclusive_turns: Vec::new(),
                active_turns: Vec::new(),
            },
        )
        .map(|cluster| cluster.id)
    })
    .expect("cluster")
}

fn link_cluster(
    db: &Database,
    id: &str,
    status: SpeakerStatus,
    person_id: Option<&str>,
    profile_id: Option<&str>,
    candidates: Vec<DbCandidate>,
) {
    let source = match status {
        SpeakerStatus::Auto => Some(LinkSource::Auto),
        SpeakerStatus::Confirmed | SpeakerStatus::New => Some(LinkSource::User),
        _ => None,
    };
    db.with_conn(|conn| {
        MeetingSpeakersRepo::update_link_in(
            conn,
            id,
            &SpeakerLinkUpdate {
                profile_id: profile_id.map(str::to_string),
                person_id: person_id.map(str::to_string),
                confidence: Some(0.75),
                runner_up: Some(0.6),
                margin: Some(0.15),
                candidates,
                status,
                link_source: source,
                updated_at: AT.to_string(),
            },
            None,
        )
        .map(|_| ())
    })
    .expect("link");
}

fn seed_meeting(db: &Database) {
    create_meeting(db, "meeting_01");
}

#[test]
fn assign_confirms_review_and_writes_user_history() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    let person = store_person(&db, "Person A", &[]);
    store_profile(&db, &person, vec![1.0, 0.0], 130_000);
    let cluster = store_cluster(&db, "SPK_00", vec![0.8, 0.6], 130_000, 0.9, 4);
    link_cluster(
        &db,
        &cluster,
        SpeakerStatus::NeedsReview,
        None,
        None,
        vec![DbCandidate {
            person_id: person.clone(),
            profile_id: "vp_0001".to_string(),
            score: 0.9,
        }],
    );

    assign_existing_person(&db, "meeting_01", "SPK_00", &person, AT).expect("assign");

    db.with_conn(|conn| {
        let stored =
            MeetingSpeakersRepo::get_by_label(conn, "meeting_01", "SPK_00")?.expect("cluster");
        assert_eq!(stored.status, SpeakerStatus::Confirmed);
        assert_eq!(stored.link_source, Some(LinkSource::User));
        assert_eq!(stored.person_id.as_deref(), Some(person.as_str()));
        assert_eq!(stored.profile_id.as_deref(), Some("vp_0001"));
        assert!((stored.confidence.expect("confidence") - 0.8).abs() < 1e-6);
        assert!(stored.candidates.is_empty());
        assert!(stored.runner_up.is_none());
        assert!(stored.margin.is_none());

        let events = HistoryRepo::list_by_meeting_speaker(conn, &stored.id, 10)?;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, HistoryAction::Match);
        assert_eq!(events[0].actor, HistoryActor::User);
        assert_eq!(events[0].payload["source"], "user");
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn assign_confirms_auto_and_is_idempotent_for_confirmed() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    let person = store_person(&db, "Person A", &[]);
    store_profile(&db, &person, vec![1.0, 0.0], 130_000);
    let cluster = store_cluster(&db, "SPK_00", vec![1.0, 0.0], 130_000, 0.9, 4);
    link_cluster(
        &db,
        &cluster,
        SpeakerStatus::Auto,
        Some(&person),
        Some("vp_0001"),
        Vec::new(),
    );

    assign_existing_person(&db, "meeting_01", "SPK_00", &person, AT).expect("confirm auto");
    db.with_conn(|conn| {
        let stored =
            MeetingSpeakersRepo::get_by_label(conn, "meeting_01", "SPK_00")?.expect("cluster");
        assert_eq!(stored.status, SpeakerStatus::Confirmed);
        assert_eq!(HistoryRepo::count(conn)?, 1);
        Ok(())
    })
    .expect("inspect");

    assign_existing_person(&db, "meeting_01", "SPK_00", &person, AT).expect("idempotent");
    db.with_conn(|conn| {
        assert_eq!(HistoryRepo::count(conn)?, 1);
        Ok(())
    })
    .expect("inspect idempotent");
}

#[test]
fn assign_rejects_missing_profile_and_unavailable_person() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    let person = store_person(&db, "Person A", &[]);
    let cluster = store_cluster(&db, "SPK_00", vec![1.0, 0.0], 130_000, 0.9, 4);
    link_cluster(
        &db,
        &cluster,
        SpeakerStatus::NeedsReview,
        None,
        None,
        Vec::new(),
    );

    let error =
        assign_existing_person(&db, "meeting_01", "SPK_00", &person, AT).expect_err("no profile");
    assert!(matches!(
        error,
        super::error::IdentityError::ProfileUnavailable
    ));
    db.with_conn(|conn| {
        let stored =
            MeetingSpeakersRepo::get_by_label(conn, "meeting_01", "SPK_00")?.expect("cluster");
        assert_eq!(stored.status, SpeakerStatus::NeedsReview);
        Ok(())
    })
    .expect("unchanged");

    store_profile(&db, &person, vec![1.0, 0.0], 130_000);
    db.with_conn(|conn| PeopleRepo::soft_delete(conn, &person, AT))
        .expect("delete");
    let error =
        assign_existing_person(&db, "meeting_01", "SPK_00", &person, AT).expect_err("deleted");
    assert!(matches!(
        error,
        super::error::IdentityError::PersonUnavailable
    ));
}

#[test]
fn create_person_writes_profile_and_history_by_gates() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    let cluster = store_cluster(&db, "SPK_00", vec![1.0, 0.0], 130_000, 0.9, 7);
    link_cluster(
        &db,
        &cluster,
        SpeakerStatus::NeedsReview,
        None,
        None,
        Vec::new(),
    );

    create_person_for_cluster(&db, "meeting_01", "SPK_00", Some("Person A"), AT)
        .expect("create with profile");

    db.with_conn(|conn| {
        let people = PeopleRepo::list(conn, false)?;
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].display_name.as_deref(), Some("Person A"));
        let profiles = VoiceProfilesRepo::list_all(conn)?;
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].samples, 7);
        assert_eq!(profiles[0].source_meeting_id.as_deref(), Some("meeting_01"));
        let stored =
            MeetingSpeakersRepo::get_by_label(conn, "meeting_01", "SPK_00")?.expect("cluster");
        assert_eq!(stored.status, SpeakerStatus::New);
        assert_eq!(stored.link_source, Some(LinkSource::User));
        assert_eq!(stored.profile_id.as_deref(), Some(profiles[0].id.as_str()));
        let events = HistoryRepo::list_by_meeting_speaker(conn, &stored.id, 10)?;
        let actions: Vec<HistoryAction> = events.iter().map(|event| event.action).collect();
        assert_eq!(
            actions,
            vec![HistoryAction::NewPerson, HistoryAction::ProfileCreate]
        );
        assert!(events.iter().all(|event| event.actor == HistoryActor::User));
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn create_person_skips_profile_when_speech_or_quality_is_low() {
    for (speech_ms, quality, expected) in [
        (20_000, 0.9, true),
        (5_000, 0.9, false),
        (130_000, 0.5, false),
    ] {
        let db = Database::open_in_memory().expect("open");
        seed_meeting(&db);
        let cluster = store_cluster(&db, "SPK_00", vec![1.0, 0.0], speech_ms, quality, 3);
        link_cluster(
            &db,
            &cluster,
            SpeakerStatus::NeedsReview,
            None,
            None,
            Vec::new(),
        );

        create_person_for_cluster(&db, "meeting_01", "SPK_00", None, AT).expect("create");
        db.with_conn(|conn| {
            let profiles = VoiceProfilesRepo::list_all(conn)?;
            assert_eq!(!profiles.is_empty(), expected);
            let stored =
                MeetingSpeakersRepo::get_by_label(conn, "meeting_01", "SPK_00")?.expect("cluster");
            assert_eq!(stored.profile_id.is_some(), expected);
            let events = HistoryRepo::list_by_meeting_speaker(conn, &stored.id, 10)?;
            assert_eq!(events.len(), if expected { 2 } else { 1 });
            assert_eq!(events[0].action, HistoryAction::NewPerson);
            assert!(events[0].actor == HistoryActor::User);
            if expected {
                assert_eq!(events[1].action, HistoryAction::ProfileCreate);
            }
            let people = PeopleRepo::list(conn, false)?;
            assert!(people[0].display_name.is_none());
            Ok(())
        })
        .expect("inspect");
    }
}

#[test]
fn create_person_cleans_the_name() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    let cluster = store_cluster(&db, "SPK_00", vec![1.0, 0.0], 20_000, 0.9, 1);
    link_cluster(
        &db,
        &cluster,
        SpeakerStatus::Unknown,
        None,
        None,
        Vec::new(),
    );

    create_person_for_cluster(&db, "meeting_01", "SPK_00", Some("\u{1} Person A \n"), AT)
        .expect("create");
    db.with_conn(|conn| {
        let people = PeopleRepo::list(conn, false)?;
        assert_eq!(people[0].display_name.as_deref(), Some("Person A"));
        Ok(())
    })
    .expect("inspect");
}

#[test]
fn rename_keeps_status_fields_and_history() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    let cluster = store_cluster(&db, "SPK_00", vec![1.0, 0.0], 20_000, 0.9, 1);
    link_cluster(
        &db,
        &cluster,
        SpeakerStatus::NeedsReview,
        None,
        None,
        Vec::new(),
    );
    create_person_for_cluster(&db, "meeting_01", "SPK_00", Some("Person A"), AT).expect("create");
    db.with_conn(|conn| {
        let person = PeopleRepo::list(conn, false)?.remove(0);
        PeopleRepo::update(
            conn,
            &person.id,
            Some("Person A"),
            &["Alias".to_string()],
            Some("Synthetic note"),
            Some("#112233"),
        )
        .map(|_| ())
    })
    .expect("seed editable fields");

    rename_linked_person(&db, "meeting_01", "SPK_00", "Person B", AT).expect("rename");
    db.with_conn(|conn| {
        let people = PeopleRepo::list(conn, false)?;
        assert_eq!(people[0].display_name.as_deref(), Some("Person B"));
        assert_eq!(people[0].aliases, vec!["Alias".to_string()]);
        assert_eq!(people[0].notes.as_deref(), Some("Synthetic note"));
        assert_eq!(people[0].color.as_deref(), Some("#112233"));
        let stored =
            MeetingSpeakersRepo::get_by_label(conn, "meeting_01", "SPK_00")?.expect("cluster");
        assert_eq!(stored.status, SpeakerStatus::New);
        let events = HistoryRepo::list_by_meeting_speaker(conn, &stored.id, 10)?;
        assert_eq!(events.last().expect("rename").action, HistoryAction::Rename);
        assert_eq!(
            events.last().expect("rename").payload["old_name"],
            "Person A"
        );
        assert_eq!(
            events.last().expect("rename").payload["new_name"],
            "Person B"
        );
        Ok(())
    })
    .expect("inspect");

    let empty =
        rename_linked_person(&db, "meeting_01", "SPK_00", "  ", AT).expect_err("empty name");
    assert!(matches!(empty, super::error::IdentityError::InvalidName));
}

#[test]
fn mark_unknown_clears_candidates_without_history() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    let person = store_person(&db, "Person A", &[]);
    let cluster = store_cluster(&db, "SPK_00", vec![1.0, 0.0], 20_000, 0.9, 1);
    link_cluster(
        &db,
        &cluster,
        SpeakerStatus::NeedsReview,
        None,
        None,
        vec![DbCandidate {
            person_id: person.clone(),
            profile_id: "vp_0001".to_string(),
            score: 0.75,
        }],
    );

    mark_unknown(&db, "meeting_01", "SPK_00", AT).expect("unknown");
    db.with_conn(|conn| {
        let stored =
            MeetingSpeakersRepo::get_by_label(conn, "meeting_01", "SPK_00")?.expect("cluster");
        assert_eq!(stored.status, SpeakerStatus::Unknown);
        assert!(stored.candidates.is_empty());
        assert!(stored.confidence.is_none());
        assert!(stored.runner_up.is_none());
        assert!(stored.margin.is_none());
        assert_eq!(HistoryRepo::count(conn)?, 0);
        Ok(())
    })
    .expect("inspect");

    mark_unknown(&db, "meeting_01", "SPK_00", AT).expect("idempotent");

    store_profile(&db, &person, vec![0.0, 1.0], 130_000);
    let auto = store_cluster(&db, "SPK_01", vec![0.0, 1.0], 130_000, 0.9, 4);
    link_cluster(
        &db,
        &auto,
        SpeakerStatus::Auto,
        Some(&person),
        Some("vp_0001"),
        Vec::new(),
    );
    let error = mark_unknown(&db, "meeting_01", "SPK_01", AT).expect_err("auto");
    assert!(matches!(
        error,
        super::error::IdentityError::ClusterNotAssignable
    ));
}

#[test]
fn search_people_filters_and_sorts_compatible_profiles() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    let person_a = store_person(&db, "Person A", &["Alpha"]);
    let person_b = store_person(&db, "Person B", &[]);
    let person_c = store_person(&db, "Person C", &[]);
    store_profile(&db, &person_a, embedding_for(0.95), 130_000);
    store_profile(&db, &person_b, embedding_for(0.85), 130_000);
    db.with_conn(|conn| {
        VoiceProfilesRepo::create(
            conn,
            &NewVoiceProfile {
                person_id: person_c.clone(),
                embedding: vec![1.0, 0.0],
                model: "other-model".to_string(),
                model_version: VERSION.to_string(),
                source_meeting_id: None,
                speech_ms: 130_000,
                samples: 4,
                quality: 0.9,
                status: ProfileStatus::Active,
                created_at: AT.to_string(),
                rejected_at: None,
            },
        )
        .map(|_| ())
    })
    .expect("foreign profile");
    let cluster = store_cluster(&db, "SPK_00", vec![1.0, 0.0], 130_000, 0.9, 4);

    let all = search_people_for_cluster(&db, "meeting_01", "SPK_00", "", 20).expect("search");
    let ids: Vec<&str> = all.iter().map(|entry| entry.person_id.as_str()).collect();
    assert_eq!(ids, vec![person_a.as_str(), person_b.as_str()]);
    assert!(all[0].score > all[1].score);

    let alpha =
        search_people_for_cluster(&db, "meeting_01", "SPK_00", "alpha", 20).expect("alias search");
    assert_eq!(alpha.len(), 1);
    assert_eq!(alpha[0].person_id, person_a);

    let by_name = search_people_for_cluster(&db, "meeting_01", "SPK_00", "PERSON B", 20)
        .expect("name search");
    assert_eq!(by_name.len(), 1);
    assert_eq!(by_name[0].person_id, person_b);

    let limited = search_people_for_cluster(&db, "meeting_01", "SPK_00", "", 1).expect("limit");
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].person_id, person_a);

    db.with_conn(|conn| PeopleRepo::soft_delete(conn, &person_a, AT))
        .expect("delete");
    let after_delete =
        search_people_for_cluster(&db, "meeting_01", "SPK_00", "", 20).expect("deleted");
    assert_eq!(after_delete.len(), 1);
    assert_eq!(after_delete[0].person_id, person_b);

    let _ = cluster;
}

#[test]
fn search_people_returns_empty_for_zero_centroid() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    let person = store_person(&db, "Person A", &[]);
    store_profile(&db, &person, vec![1.0, 0.0], 130_000);
    store_cluster(&db, "SPK_UNKNOWN", vec![0.0, 0.0], 40_000, 0.0, 0);

    let matches =
        search_people_for_cluster(&db, "meeting_01", "SPK_UNKNOWN", "", 20).expect("search");
    assert!(matches.is_empty());
}

#[test]
fn manual_operations_require_a_known_cluster() {
    let db = Database::open_in_memory().expect("open");
    seed_meeting(&db);
    let error = mark_unknown(&db, "meeting_01", "SPK_99", AT).expect_err("missing");
    assert!(matches!(
        error,
        super::error::IdentityError::ClusterNotFound
    ));
}

#[test]
fn manual_apply_auto_uses_the_same_match_payload_as_registration() {
    use super::apply::apply_auto;

    let db = Database::open_in_memory().expect("open");
    create_meeting(&db, "meeting_01");
    let person_id = store_person(&db, "Person A", &[]);
    store_profile(&db, &person_id, vec![1.0, 0.0], 130_000);
    let profile_id = db
        .with_conn(|conn| VoiceProfilesRepo::list_all(conn))
        .expect("profiles")
        .into_iter()
        .next()
        .expect("profile")
        .id;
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
    .expect("model");

    let diar = diarization(vec![diarize_cluster(
        "SPK_00",
        130_000,
        0.9,
        vec![1.0, 0.0],
        5,
    )]);
    register_diarization(&db, "meeting_01", &diar, AT).expect("register");
    let registered_payload = db
        .with_conn(|conn| HistoryRepo::list_recent(conn, 10))
        .expect("history")
        .into_iter()
        .find(|event| event.action == HistoryAction::Match)
        .expect("registered match")
        .payload;

    create_meeting(&db, "meeting_02");
    let cluster = db
        .with_conn(|conn| {
            MeetingSpeakersRepo::create(
                conn,
                &NewMeetingSpeaker {
                    meeting_id: "meeting_02".to_string(),
                    local_label: "SPK_00".to_string(),
                    turns: vec![TimeRange {
                        start_ms: 0,
                        end_ms: 130_000,
                    }],
                    speech_ms: 130_000,
                    samples: 5,
                    embedding: vec![1.0, 0.0],
                    model: MODEL.to_string(),
                    model_version: VERSION.to_string(),
                    quality: 0.9,
                    created_at: AT.to_string(),
                    exclusive_turns: Vec::new(),
                    active_turns: Vec::new(),
                },
            )
        })
        .expect("cluster");
    let result = MatchResult {
        decision: MatchDecision::Auto,
        person_id: Some(person_id),
        profile_id: Some(profile_id),
        score: Some(1.0),
        runner_up: None,
        margin: None,
        candidates: Vec::new(),
        reasons: Vec::new(),
        auto_profile_allowed: false,
    };
    db.with_conn(|conn| Ok(apply_auto(conn, &cluster, &result, AT)))
        .expect("database")
        .expect("apply");
    let manual_payload = db
        .with_conn(|conn| HistoryRepo::list_by_meeting_speaker(conn, &cluster.id, 10))
        .expect("history")
        .into_iter()
        .find(|event| event.action == HistoryAction::Match)
        .expect("manual match")
        .payload;

    assert_eq!(registered_payload, manual_payload);
}
