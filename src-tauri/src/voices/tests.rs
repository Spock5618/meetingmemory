//! Voice-example tests: synthetic WAV only, no real voices, models or PII.

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use crate::db::Database;
use crate::db::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker, SpeakerLinkUpdate};
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{LinkSource, MeetingSpeaker, MeetingStatus, SpeakerStatus, TimeRange};
use crate::db::people::{NewPerson, PeopleRepo};

use super::create::should_replace;
use super::manifest::{
    MANIFEST_VERSION, VoiceExample, VoiceExampleCategory, VoiceExamplesManifest, new_example_id,
};
use super::select::{
    Candidate, best_candidates, blocked_intervals, category_for_quality, clean_window,
    clean_window_with_blocks,
};
use super::{
    create_for_meeting, ensure_for_person, example_path, example_source, load_manifest,
    merge_people_dirs, prune_meeting_clusters, remove_person_dir, save_manifest, slice_wav,
    validate_person_id,
};

const AT: &str = "2026-12-10T00:00:00Z";
const PERSON: &str = "spk_0001";

fn write_wav(path: &Path, ms: i64) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("audio dir");
    }
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).expect("wav");
    for index in 0..(ms * 16_000 / 1_000) {
        let value = ((index as f32 * 0.01).sin() * 800.0) as i16;
        writer.write_sample(value).expect("sample");
    }
    writer.finalize().expect("finalize");
}

fn cluster(
    id: &str,
    label: &str,
    turns: &[(i64, i64)],
    quality: f64,
    person: Option<&str>,
    profile: Option<&str>,
) -> MeetingSpeaker {
    let turns: Vec<TimeRange> = turns
        .iter()
        .map(|(start, end)| TimeRange {
            start_ms: *start,
            end_ms: *end,
        })
        .collect();
    let speech_ms = turns.iter().map(|turn| turn.end_ms - turn.start_ms).sum();
    MeetingSpeaker {
        id: id.to_string(),
        meeting_id: "meeting_01".to_string(),
        local_label: label.to_string(),
        turns,
        speech_ms,
        samples: 1,
        embedding: vec![1.0, 0.0],
        dim: 2,
        model: "synthetic".to_string(),
        model_version: "1".to_string(),
        quality,
        profile_id: profile.map(str::to_string),
        person_id: person.map(str::to_string),
        confidence: None,
        runner_up: None,
        margin: None,
        candidates: Vec::new(),
        status: SpeakerStatus::New,
        link_source: Some(LinkSource::User),
        superseded_by: Vec::new(),
        created_at: AT.to_string(),
        updated_at: None,
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
    }
}

fn example(
    id: &str,
    category: VoiceExampleCategory,
    profile: Option<&str>,
    quality: f64,
    duration_ms: i64,
) -> VoiceExample {
    VoiceExample {
        id: id.to_string(),
        category,
        file: format!("{id}.wav"),
        source_meeting_id: "meeting_01".to_string(),
        source_cluster_id: "ms_0001".to_string(),
        source_profile_id: profile.map(str::to_string),
        model: "synthetic".to_string(),
        model_version: "1".to_string(),
        quality,
        duration_ms,
        created_at: AT.to_string(),
        source_start_ms: None,
        source_end_ms: None,
    }
}

fn candidate(category: VoiceExampleCategory, profile: Option<&str>, quality: f64) -> Candidate {
    Candidate {
        meeting_id: "meeting_01".to_string(),
        cluster_id: "ms_0001".to_string(),
        person_id: PERSON.to_string(),
        profile_id: profile.map(str::to_string),
        category,
        quality,
        start_ms: 0,
        end_ms: 4_000,
        model: "synthetic".to_string(),
        model_version: "1".to_string(),
    }
}

fn create_person(db: &Database, name: &str) -> String {
    db.with_conn(|conn| {
        PeopleRepo::create(
            conn,
            &NewPerson {
                display_name: Some(name.to_string()),
                aliases: Vec::new(),
                notes: None,
                color: None,
                created_at: AT.to_string(),
            },
        )
    })
    .expect("person")
    .id
}

fn create_meeting(db: &Database, id: &str, audio: Option<&Path>) {
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &NewMeeting {
                id: id.to_string(),
                title: Some("Synthetic".to_string()),
                started_at: AT.to_string(),
                duration_ms: 60_000,
                status: MeetingStatus::Ready,
                language: Some("en".to_string()),
                asr_provider: None,
                asr_model: None,
                audio_path: audio.map(|path| path.to_string_lossy().into_owned()),
                audio_delete_after: None,
            },
        )
        .map(|_| ())
    })
    .expect("meeting");
}

fn add_cluster(
    db: &Database,
    meeting_id: &str,
    label: &str,
    turns: &[(i64, i64)],
    quality: f64,
    person: &str,
) -> String {
    db.with_conn(|conn| {
        let turns: Vec<TimeRange> = turns
            .iter()
            .map(|(start, end)| TimeRange {
                start_ms: *start,
                end_ms: *end,
            })
            .collect();
        let speech_ms = turns.iter().map(|turn| turn.end_ms - turn.start_ms).sum();
        let created = MeetingSpeakersRepo::create_in(
            conn,
            &NewMeetingSpeaker {
                meeting_id: meeting_id.to_string(),
                local_label: label.to_string(),
                turns,
                speech_ms,
                samples: 1,
                embedding: vec![1.0, 0.0],
                model: "synthetic".to_string(),
                model_version: "1".to_string(),
                quality,
                created_at: AT.to_string(),
                exclusive_turns: Vec::new(),
                active_turns: Vec::new(),
            },
        )?;
        MeetingSpeakersRepo::update_link_in(
            conn,
            &created.id,
            &SpeakerLinkUpdate {
                profile_id: None,
                person_id: Some(person.to_string()),
                confidence: None,
                runner_up: None,
                margin: None,
                candidates: Vec::new(),
                status: SpeakerStatus::New,
                link_source: Some(LinkSource::User),
                updated_at: AT.to_string(),
            },
            None,
        )?;
        Ok(created.id)
    })
    .expect("cluster")
}

#[test]
fn clean_window_avoids_segments_with_a_second_speaker() {
    let mut target = cluster("ms_0001", "SPK_00", &[(0, 10_000)], 0.9, None, None);
    target.exclusive_turns = vec![TimeRange {
        start_ms: 0,
        end_ms: 10_000,
    }];
    let segments = vec![crate::db::models::Segment {
        id: 1,
        meeting_id: "meeting_01".to_string(),
        start_ms: 5_000,
        end_ms: 6_000,
        local_label: "SPK_00".to_string(),
        text: "угу".to_string(),
        words: Vec::new(),
        speakers: vec![
            crate::db::models::WordSpeaker {
                local_label: "SPK_00".to_string(),
                similarity: None,
            },
            crate::db::models::WordSpeaker {
                local_label: "SPK_UNKNOWN".to_string(),
                similarity: None,
            },
        ],
    }];
    let blocked = blocked_intervals(&segments);
    assert_eq!(blocked.len(), 1);
    assert_eq!(
        clean_window_with_blocks(&target, std::slice::from_ref(&target), &blocked),
        Some((1_000, 5_000))
    );
}

#[test]
fn clean_window_excludes_overlap_and_crops_long_speech() {
    let target = cluster("ms_0001", "SPK_00", &[(0, 12_000)], 0.9, None, None);
    let other = cluster("ms_0002", "SPK_01", &[(0, 2_000)], 0.9, None, None);
    // 10 s clean, centred 8 s crop.
    assert_eq!(
        clean_window(&target, &[target.clone(), other]),
        Some((3_000, 11_000))
    );

    let long = cluster("ms_0003", "SPK_00", &[(0, 20_000)], 0.9, None, None);
    assert_eq!(
        clean_window(&long, std::slice::from_ref(&long)),
        Some((6_000, 14_000))
    );

    let short = cluster("ms_0004", "SPK_00", &[(0, 2_000)], 0.9, None, None);
    assert_eq!(clean_window(&short, std::slice::from_ref(&short)), None);

    let chopped = cluster("ms_0005", "SPK_00", &[(0, 10_000)], 0.9, None, None);
    let left = cluster("ms_0006", "SPK_01", &[(0, 4_000)], 0.9, None, None);
    let right = cluster("ms_0007", "SPK_02", &[(6_000, 10_000)], 0.9, None, None);
    assert_eq!(
        clean_window(&chopped, &[chopped.clone(), left, right]),
        None
    );
}

#[test]
fn quality_categories_follow_the_agreed_thresholds() {
    assert_eq!(
        category_for_quality(0.75),
        Some(VoiceExampleCategory::Excellent)
    );
    assert_eq!(
        category_for_quality(0.7499),
        Some(VoiceExampleCategory::Good)
    );
    assert_eq!(category_for_quality(0.55), Some(VoiceExampleCategory::Good));
    assert_eq!(
        category_for_quality(0.5499),
        Some(VoiceExampleCategory::Poor)
    );
    assert_eq!(category_for_quality(1.1), None);
    assert_eq!(category_for_quality(f64::NAN), None);
}

#[test]
fn best_candidates_keep_one_window_per_category() {
    let first = cluster("ms_0001", "SPK_00", &[(0, 5_000)], 0.80, Some(PERSON), None);
    let second = cluster(
        "ms_0002",
        "SPK_00",
        &[(20_000, 26_000)],
        0.90,
        Some(PERSON),
        None,
    );
    let candidates = best_candidates(&[first.clone(), second], &[first]);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].cluster_id, "ms_0002");
    assert_eq!(candidates[0].category, VoiceExampleCategory::Excellent);
}

#[test]
fn replacement_prefers_a_new_profile_then_quality_then_length() {
    let current = example(
        "vex_00000000000000000000000000000001",
        VoiceExampleCategory::Good,
        Some("vp_0001"),
        0.90,
        5_000,
    );
    let mut manifest = VoiceExamplesManifest {
        version: MANIFEST_VERSION,
        examples: vec![
            example(
                "vex_00000000000000000000000000000002",
                VoiceExampleCategory::Excellent,
                Some("vp_0001"),
                0.90,
                5_000,
            ),
            current.clone(),
        ],
    };

    // A new microphone wins even with lower quality.
    assert!(should_replace(
        &candidate(VoiceExampleCategory::Good, Some("vp_0002"), 0.60),
        &current,
        &manifest
    ));
    // The same microphone does not win by being "new".
    assert!(!should_replace(
        &candidate(VoiceExampleCategory::Good, Some("vp_0001"), 0.60),
        &current,
        &manifest
    ));
    // Without other examples, quality decides.
    manifest.examples = vec![current.clone()];
    assert!(should_replace(
        &candidate(VoiceExampleCategory::Good, Some("vp_0001"), 0.95),
        &current,
        &manifest
    ));
    assert!(!should_replace(
        &candidate(VoiceExampleCategory::Good, Some("vp_0002"), 0.90),
        &current,
        &manifest
    ));
    // Equal quality: longer fragment wins.
    assert!(should_replace(
        &Candidate {
            end_ms: 5_500,
            ..candidate(VoiceExampleCategory::Good, Some("vp_0001"), 0.90)
        },
        &current,
        &manifest
    ));
}

#[test]
fn manifest_round_trip_and_limits_categories() {
    let directory = TempDir::new().expect("tempdir");
    let good = example(
        new_example_id().as_str(),
        VoiceExampleCategory::Good,
        None,
        0.60,
        4_000,
    );
    let poor = example(
        new_example_id().as_str(),
        VoiceExampleCategory::Poor,
        None,
        0.40,
        4_000,
    );
    let manifest = VoiceExamplesManifest {
        version: MANIFEST_VERSION,
        examples: vec![good, poor],
    };
    save_manifest(directory.path(), PERSON, &manifest).expect("save");
    let loaded = load_manifest(directory.path(), PERSON).expect("load");
    assert_eq!(loaded.examples.len(), 2);

    // A second example in the same category replaces the first.
    let replacement = example(
        new_example_id().as_str(),
        VoiceExampleCategory::Good,
        None,
        0.74,
        6_000,
    );
    let mut manifest = loaded;
    manifest.put(replacement);
    save_manifest(directory.path(), PERSON, &manifest).expect("save");
    let loaded = load_manifest(directory.path(), PERSON).expect("load");
    assert_eq!(loaded.examples.len(), 2);
    assert_eq!(loaded.examples[0].category, VoiceExampleCategory::Good);
    assert_eq!(loaded.examples[0].quality, 0.74);
}

#[test]
fn slicing_writes_a_valid_synthetic_wav() {
    let directory = TempDir::new().expect("tempdir");
    let input = directory.path().join("input.wav");
    let output = directory.path().join("output.wav");
    write_wav(&input, 20_000);
    slice_wav(&input, 4_000, 12_000, &output).expect("slice");
    let reader = hound::WavReader::open(&output).expect("read");
    assert_eq!(reader.spec().channels, 1);
    assert_eq!(reader.spec().sample_rate, 16_000);
    assert_eq!(reader.duration(), 8_000 * 16_000 / 1_000);
}

#[test]
fn person_and_example_paths_reject_unsafe_values() {
    let directory = TempDir::new().expect("tempdir");
    assert!(validate_person_id("../spk_0001").is_err());
    assert!(validate_person_id("spk_1").is_err());
    assert!(validate_person_id("spk_0001").is_ok());

    let loaded = example(
        "vex_00000000000000000000000000000001",
        VoiceExampleCategory::Poor,
        None,
        0.2,
        3_000,
    );
    assert!(example_path(directory.path(), "../bad", &loaded).is_err());

    // A directory and a symlink are not playable files.
    let dir = super::person_dir(directory.path(), PERSON).expect("dir");
    fs::create_dir_all(&dir).expect("create");
    assert_eq!(
        example_path(directory.path(), PERSON, &loaded).expect("path"),
        None
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = directory.path().join("outside.wav");
        fs::write(&outside, b"not audio").expect("outside");
        symlink(&outside, dir.join(loaded.file_name())).expect("symlink");
        assert_eq!(
            example_path(directory.path(), PERSON, &loaded).expect("path"),
            None
        );
    }
}

#[test]
fn broken_manifest_and_symlinked_person_dir_are_safe() {
    let directory = TempDir::new().expect("tempdir");
    let dir = super::person_dir(directory.path(), PERSON).expect("dir");
    fs::create_dir_all(&dir).expect("create");
    fs::write(super::manifest_path(&dir), b"not json").expect("write");
    assert!(load_manifest(directory.path(), PERSON).is_err());

    let other = TempDir::new().expect("other");
    let person_dir = other.path().join(PERSON);
    fs::create_dir_all(&person_dir).expect("person dir");
    let voices = super::voices_root(directory.path());
    fs::create_dir_all(&voices).expect("voices");
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        fs::remove_dir_all(voices.join(PERSON)).expect("remove real dir");
        symlink(&person_dir, voices.join(PERSON)).expect("symlink");
        assert!(load_manifest(directory.path(), PERSON).is_err());
    }
}

#[test]
fn ensure_is_idempotent_and_skips_meetings_without_audio() {
    let directory = TempDir::new().expect("tempdir");
    let db = Database::open_in_memory().expect("db");
    let person = create_person(&db, "Person A");

    let no_audio = directory.path().join("missing.wav");
    create_meeting(&db, "meeting_01", Some(&no_audio));
    add_cluster(&db, "meeting_01", "SPK_00", &[(0, 10_000)], 0.80, &person);

    let audio = directory.path().join("audio").join("meeting_02.wav");
    write_wav(&audio, 20_000);
    create_meeting(&db, "meeting_02", Some(&audio));
    add_cluster(&db, "meeting_02", "SPK_01", &[(0, 10_000)], 0.60, &person);

    let created = ensure_for_person(&db, directory.path(), &person, AT).expect("ensure");
    assert_eq!(created, 1);
    let manifest = load_manifest(directory.path(), &person).expect("manifest");
    assert_eq!(manifest.examples.len(), 1);
    assert_eq!(manifest.examples[0].category, VoiceExampleCategory::Good);
    assert_eq!(manifest.examples[0].source_meeting_id, "meeting_02");
    assert!(manifest.examples[0].duration_ms >= 3_000);

    let again = ensure_for_person(&db, directory.path(), &person, AT).expect("ensure again");
    assert_eq!(again, 0);
    assert_eq!(
        load_manifest(directory.path(), &person)
            .unwrap()
            .examples
            .len(),
        1
    );
}

#[test]
fn pipeline_creation_replaces_examples_of_one_meeting() {
    let directory = TempDir::new().expect("tempdir");
    let db = Database::open_in_memory().expect("db");
    let person = create_person(&db, "Person A");
    let audio = directory.path().join("audio").join("meeting_01.wav");
    write_wav(&audio, 20_000);
    create_meeting(&db, "meeting_01", Some(&audio));
    add_cluster(&db, "meeting_01", "SPK_00", &[(0, 10_000)], 0.80, &person);

    let created =
        create_for_meeting(&db, directory.path(), "meeting_01", AT, &audio).expect("create");
    assert_eq!(created, 1);
    let manifest = load_manifest(directory.path(), &person).expect("manifest");
    assert_eq!(manifest.examples.len(), 1);
    let first_id = manifest.examples[0].id.clone();

    let created =
        create_for_meeting(&db, directory.path(), "meeting_01", AT, &audio).expect("recreate");
    assert_eq!(created, 1);
    let manifest = load_manifest(directory.path(), &person).expect("manifest");
    assert_eq!(manifest.examples.len(), 1);
    assert_ne!(manifest.examples[0].id, first_id);
    let old_path = super::person_dir(directory.path(), &person)
        .expect("dir")
        .join(format!("{first_id}.wav"));
    assert!(!old_path.exists());
}

#[test]
fn cluster_edits_prune_only_touched_examples() {
    let directory = TempDir::new().expect("tempdir");
    let db = Database::open_in_memory().expect("db");
    let person = create_person(&db, "Person A");
    create_meeting(&db, "meeting_01", None);
    let _cluster_id = add_cluster(&db, "meeting_01", "SPK_00", &[(0, 10_000)], 0.80, &person);

    let mut kept = example(
        new_example_id().as_str(),
        VoiceExampleCategory::Good,
        None,
        0.60,
        4_000,
    );
    kept.duration_ms = 4_000;
    let mut obsolete = example(
        new_example_id().as_str(),
        VoiceExampleCategory::Poor,
        None,
        0.40,
        4_000,
    );
    obsolete.source_cluster_id = "ms_9999".to_string();
    let manifest = VoiceExamplesManifest {
        version: MANIFEST_VERSION,
        examples: vec![kept.clone(), obsolete.clone()],
    };
    save_manifest(directory.path(), &person, &manifest).expect("save");
    let dir = super::person_dir(directory.path(), &person).expect("dir");
    fs::write(dir.join(kept.file_name()), b"kept").expect("kept file");
    fs::write(dir.join(obsolete.file_name()), b"obsolete").expect("obsolete file");

    let removed = prune_meeting_clusters(&db, directory.path(), "meeting_01").expect("prune");
    assert_eq!(removed, 1);
    let manifest = load_manifest(directory.path(), &person).expect("manifest");
    assert_eq!(manifest.examples.len(), 1);
    assert_eq!(manifest.examples[0].id, kept.id);
    assert!(dir.join(kept.file_name()).exists());
    assert!(!dir.join(obsolete.file_name()).exists());
}

#[test]
fn merging_people_moves_examples_and_keeps_one_per_category() {
    let directory = TempDir::new().expect("tempdir");
    let source = "spk_0001";
    let target = "spk_0002";

    let source_good = example(
        new_example_id().as_str(),
        VoiceExampleCategory::Good,
        None,
        0.60,
        4_000,
    );
    let source_poor = example(
        new_example_id().as_str(),
        VoiceExampleCategory::Poor,
        None,
        0.40,
        4_000,
    );
    let target_good = example(
        new_example_id().as_str(),
        VoiceExampleCategory::Good,
        None,
        0.70,
        5_000,
    );
    save_manifest(
        directory.path(),
        source,
        &VoiceExamplesManifest {
            version: MANIFEST_VERSION,
            examples: vec![source_good.clone(), source_poor.clone()],
        },
    )
    .expect("source manifest");
    save_manifest(
        directory.path(),
        target,
        &VoiceExamplesManifest {
            version: MANIFEST_VERSION,
            examples: vec![target_good.clone()],
        },
    )
    .expect("target manifest");

    for (person, example) in [
        (source, &source_good),
        (source, &source_poor),
        (target, &target_good),
    ] {
        let dir = super::person_dir(directory.path(), person).expect("dir");
        fs::write(dir.join(example.file_name()), b"wav").expect("file");
    }

    let kept = merge_people_dirs(directory.path(), source, target).expect("merge");
    assert_eq!(kept, 2);
    let manifest = load_manifest(directory.path(), target).expect("manifest");
    assert_eq!(manifest.examples.len(), 2);
    let good = manifest
        .example_for(VoiceExampleCategory::Good)
        .expect("good");
    assert_eq!(good.id, target_good.id);
    assert!(manifest.example_for(VoiceExampleCategory::Poor).is_some());
    assert!(
        !super::person_dir(directory.path(), source)
            .expect("source dir")
            .exists()
    );
}

#[test]
fn deleting_a_person_and_example_source_round_trip() {
    let directory = TempDir::new().expect("tempdir");
    let person = PERSON;
    let stored = example(
        new_example_id().as_str(),
        VoiceExampleCategory::Excellent,
        None,
        0.80,
        4_000,
    );
    save_manifest(
        directory.path(),
        person,
        &VoiceExamplesManifest {
            version: MANIFEST_VERSION,
            examples: vec![stored.clone()],
        },
    )
    .expect("save");
    let dir = super::person_dir(directory.path(), person).expect("dir");
    fs::write(dir.join(stored.file_name()), b"wav").expect("file");

    let source = example_source(directory.path(), person, &stored.id)
        .expect("source")
        .expect("present");
    assert!(source.is_file());
    assert!(
        example_source(
            directory.path(),
            person,
            "vex_00000000000000000000000000000000"
        )
        .expect("missing")
        .is_none()
    );

    remove_person_dir(directory.path(), person).expect("remove");
    assert!(!dir.exists());
    assert!(
        load_manifest(directory.path(), person)
            .expect("default")
            .examples
            .is_empty()
    );
}

#[test]
fn retention_does_not_touch_voices() {
    let directory = TempDir::new().expect("tempdir");
    let db = Database::open_in_memory().expect("db");
    let audio = directory.path().join("audio");
    fs::create_dir_all(&audio).expect("audio");
    let voices = super::voices_root(directory.path());
    let person = PERSON;
    let stored = example(
        new_example_id().as_str(),
        VoiceExampleCategory::Excellent,
        None,
        0.80,
        4_000,
    );
    save_manifest(
        directory.path(),
        person,
        &VoiceExamplesManifest {
            version: MANIFEST_VERSION,
            examples: vec![stored.clone()],
        },
    )
    .expect("save");
    let file = super::person_dir(directory.path(), person)
        .expect("dir")
        .join(stored.file_name());
    fs::write(&file, b"wav").expect("file");

    crate::retention::cleanup(&db, &audio, AT).expect("cleanup");
    assert!(file.exists());
    assert!(voices.exists());
}
