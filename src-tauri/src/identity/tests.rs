use crate::db::Database;
use crate::db::history::HistoryRepo;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{
    EmbeddingModel, HistoryAction, HistoryActor, IdentitySettings, LinkSource, MeetingSpeaker,
    MeetingStatus, ProfileStatus, SpeakerStatus, TimeRange, VoiceProfile,
};
use crate::db::people::{NewPerson, PeopleRepo};
use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
use crate::db::settings::SettingsRepo;
use crate::diarize::{Cluster, Diarization, DiarizationModel, DiarizationStats, Turn};

use super::matching::{Candidate, MatchDecision, MatchReason, MatchResult, match_cluster};
use super::math::{cosine, round6};
use super::registry::{RegistrationSummary, register_diarization};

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
    assert_eq!(result.decision, MatchDecision::Unknown);
    assert_eq!(result.reasons, vec![MatchReason::ClusterShortForAuto]);
    assert!(result.candidates.is_empty());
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
    assert_eq!(result.decision, MatchDecision::Unknown);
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
fn zero_unknown_centroid_is_a_review_case_not_an_error() {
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
    assert_eq!(result.decision, MatchDecision::NeedsReview);
    assert_eq!(result.reasons, vec![MatchReason::LowQuality]);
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
    assert_eq!(summary.needs_review, 1);
    db.with_conn(|conn| {
        assert_eq!(PeopleRepo::list(conn, false)?.len(), 0);
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 0);
        let clusters = MeetingSpeakersRepo::list_by_meeting(conn, "meeting_01")?;
        assert_eq!(clusters[0].status, SpeakerStatus::NeedsReview);
        assert!(clusters[0].confidence.is_none());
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
