use crate::asr::{AsrSegment, Transcription};
use crate::db::Database;
use crate::db::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker};
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{MeetingStatus, TimeRange, Word};
use crate::db::segments::SegmentsRepo;
use crate::diarize::{Diarization, DiarizationModel, DiarizationStats, Turn};

use super::*;

const AT: &str = "2026-12-05T00:00:00Z";
const MEETING: &str = "meeting_01";
const MODEL: &str = "synthetic-model";
const VERSION: &str = "1";

fn word(text: &str, start_ms: i64, end_ms: i64) -> Word {
    Word {
        text: text.to_string(),
        start_ms,
        end_ms,
        confidence: Some(0.9),
        speakers: Vec::new(),
    }
}

fn turn(local_label: &str, start_ms: i64, end_ms: i64) -> Turn {
    Turn {
        start_ms,
        end_ms,
        local_label: local_label.to_string(),
    }
}

fn asr_segment(text: &str, start_ms: i64, end_ms: i64) -> AsrSegment {
    AsrSegment {
        start_ms,
        end_ms,
        text: text.to_string(),
    }
}

fn diarization(turns: Vec<Turn>) -> Diarization {
    Diarization {
        duration_ms: 0,
        turns,
        clusters: Vec::new(),
        model: DiarizationModel {
            segmentation_model: "synthetic-segmentation".to_string(),
            embedding_model: "synthetic-embedding".to_string(),
            model_version: VERSION.to_string(),
            dim: 2,
        },
        stats: DiarizationStats {
            duration_ms: 0,
            segments: 0,
            clusters: 0,
            segmentation_ms: 0,
            clustering_ms: 0,
            total_ms: 0,
        },
    }
}

fn transcription(text: &str, words: Vec<Word>, segments: Vec<AsrSegment>) -> Transcription {
    Transcription {
        text: text.to_string(),
        language: None,
        duration_ms: None,
        words,
        segments,
        provider: "synthetic".to_string(),
        model: "synthetic".to_string(),
        word_timestamps: false,
    }
}

fn labels(alignment: &Alignment) -> Vec<&str> {
    alignment
        .segments
        .iter()
        .map(|segment| segment.local_label.as_str())
        .collect()
}

// ---------------------------------------------------------------------------
// Assignment
// ---------------------------------------------------------------------------

#[test]
fn word_inside_turn_is_assigned() {
    let assignments =
        assign_words_to_turns(&[word("hello", 100, 900)], &[turn("SPK_00", 0, 1_000)])
            .expect("align");
    assert_eq!(
        assignments,
        vec![WordAssignment {
            word_index: 0,
            local_label: "SPK_00".to_string(),
        }]
    );
}

#[test]
fn larger_overlap_wins() {
    let assignments = assign_words_to_turns(
        &[word("word", 900, 1_100)],
        &[turn("SPK_00", 0, 1_000), turn("SPK_01", 800, 3_000)],
    )
    .expect("align");
    assert_eq!(assignments[0].local_label, "SPK_01");
}

#[test]
fn equal_overlap_prefers_earlier_start() {
    let assignments = assign_words_to_turns(
        &[word("word", 400, 1_100)],
        &[turn("SPK_00", 0, 1_000), turn("SPK_01", 500, 1_500)],
    )
    .expect("align");
    assert_eq!(assignments[0].local_label, "SPK_00");
}

#[test]
fn equal_overlap_and_start_prefers_smaller_label() {
    let assignments = assign_words_to_turns(
        &[word("word", 100, 900)],
        &[turn("SPK_01", 0, 1_000), turn("SPK_00", 0, 1_000)],
    )
    .expect("align");
    assert_eq!(assignments[0].local_label, "SPK_00");
}

#[test]
fn snap_uses_the_gap_boundary_inclusively() {
    let turns = [turn("SPK_00", 1_000, 2_000)];
    let assignments = assign_words_to_turns(&[word("edge", 0, 0)], &turns).expect("align");
    assert_eq!(assignments[0].local_label, "SPK_00");

    let assignments = assign_words_to_turns(&[word("near", 0, 1)], &turns).expect("align");
    assert_eq!(assignments[0].local_label, "SPK_00");
}

#[test]
fn snap_gap_over_the_limit_is_dropped() {
    let words = [word("far", 0, 0)];
    let turns = [turn("SPK_00", 1_001, 2_000)];
    assert!(
        assign_words_to_turns(&words, &turns)
            .expect("align")
            .is_empty()
    );

    let alignment = align_words(&words, &turns).expect("align");
    assert!(alignment.segments.is_empty());
    assert_eq!(alignment.stats.dropped_items, 1);
    assert_eq!(alignment.stats.assigned_items, 0);
}

#[test]
fn snap_prefers_the_older_turn_with_the_larger_end() {
    // The first turn ends much later than the second one, so it is still the
    // closest candidate after both were skipped by the moving window.
    let assignments = assign_words_to_turns(
        &[word("word", 1_500, 1_500)],
        &[turn("SPK_00", 0, 1_000), turn("SPK_01", 100, 200)],
    )
    .expect("align");
    assert_eq!(assignments[0].local_label, "SPK_00");
}

#[test]
fn zero_length_word_inside_a_turn_is_snapped() {
    let alignment =
        align_words(&[word("zero", 500, 500)], &[turn("SPK_00", 0, 1_000)]).expect("align");
    assert_eq!(labels(&alignment), vec!["SPK_00"]);
    assert_eq!(alignment.segments[0].start_ms, 500);
    assert_eq!(alignment.segments[0].end_ms, 501);
}

#[test]
fn unsorted_words_are_rejected() {
    let result = assign_words_to_turns(
        &[word("second", 200, 300), word("first", 100, 150)],
        &[turn("SPK_00", 0, 1_000)],
    );
    assert!(matches!(result, Err(AlignError::WordsNotSorted)));
}

#[test]
fn unsorted_segments_are_rejected() {
    let result = align_asr_segments(
        &[
            asr_segment("second", 200, 300),
            asr_segment("first", 100, 150),
        ],
        &[turn("SPK_00", 0, 1_000)],
    );
    assert!(matches!(result, Err(AlignError::SegmentsNotSorted)));
}

#[test]
fn unsorted_turns_are_rejected() {
    let result = assign_words_to_turns(
        &[word("word", 10, 20)],
        &[turn("SPK_00", 200, 300), turn("SPK_01", 100, 150)],
    );
    assert!(matches!(result, Err(AlignError::TurnsNotSorted)));
}

#[test]
fn invalid_words_are_rejected() {
    let turns = [turn("SPK_00", 0, 1_000)];
    for bad in [word("word", 10, 5), word("word", -1, 5), word("   ", 0, 5)] {
        let result = assign_words_to_turns(&[bad], &turns);
        assert!(matches!(result, Err(AlignError::InvalidWord(0))));
    }
}

#[test]
fn invalid_segments_are_rejected() {
    let turns = [turn("SPK_00", 0, 1_000)];
    for bad in [
        asr_segment("segment", 10, 5),
        asr_segment("segment", -1, 5),
        asr_segment("   ", 0, 5),
    ] {
        let result = align_asr_segments(&[bad], &turns);
        assert!(matches!(result, Err(AlignError::InvalidSegment(0))));
    }
}

#[test]
fn invalid_turns_are_rejected() {
    let words = [word("word", 0, 10)];
    for bad in [
        turn("SPK_00", 10, 10),
        turn("SPK_00", 20, 10),
        turn("", 0, 10),
        turn("bad label", 0, 10),
    ] {
        let result = assign_words_to_turns(&words, &[bad]);
        assert!(matches!(result, Err(AlignError::InvalidTurn(0))));
    }
}

#[test]
fn words_without_turns_are_rejected() {
    let result = assign_words_to_turns(&[word("word", 0, 10)], &[]);
    assert!(matches!(result, Err(AlignError::NoTurns)));
}

#[test]
fn assignments_keep_the_original_word_index() {
    let assignments = assign_words_to_turns(
        &[word("far", 0, 0), word("near", 3_100, 3_200)],
        &[turn("SPK_00", 3_000, 4_000)],
    )
    .expect("align");
    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0].word_index, 1);
}

// ---------------------------------------------------------------------------
// Segment building
// ---------------------------------------------------------------------------

#[test]
fn pause_at_the_threshold_stays_in_one_segment() {
    let alignment = align_words(
        &[word("one", 0, 100), word("two", 800, 900)],
        &[turn("SPK_00", 0, 3_000)],
    )
    .expect("align");
    assert_eq!(alignment.segments.len(), 1);
    assert_eq!(alignment.segments[0].text, "one two");
}

#[test]
fn pause_over_the_threshold_starts_a_new_segment() {
    let alignment = align_words(
        &[word("one", 0, 100), word("two", 801, 900)],
        &[turn("SPK_00", 0, 3_000)],
    )
    .expect("align");
    assert_eq!(alignment.segments.len(), 2);
    assert_eq!(labels(&alignment), vec!["SPK_00", "SPK_00"]);
}

#[test]
fn speaker_change_splits_even_without_a_pause() {
    let alignment = align_words(
        &[word("one", 0, 100), word("two", 150, 250)],
        &[turn("SPK_00", 0, 150), turn("SPK_01", 150, 300)],
    )
    .expect("align");
    assert_eq!(alignment.segments.len(), 2);
    assert_eq!(labels(&alignment), vec!["SPK_00", "SPK_01"]);
}

#[test]
fn changing_turn_with_the_same_label_does_not_split() {
    let alignment = align_words(
        &[word("one", 100, 200), word("two", 700, 800)],
        &[turn("SPK_00", 0, 1_000), turn("SPK_00", 1_000, 2_000)],
    )
    .expect("align");
    assert_eq!(alignment.segments.len(), 1);
    assert_eq!(alignment.segments[0].text, "one two");
}

fn attribution(label: &str, similarity: f64, ranges: &[(i64, i64)]) -> SpeakerAttribution {
    SpeakerAttribution {
        local_label: label.to_string(),
        similarity: Some(similarity),
        active_turns: ranges
            .iter()
            .map(|(start_ms, end_ms)| TimeRange {
                start_ms: *start_ms,
                end_ms: *end_ms,
            })
            .collect(),
    }
}

#[test]
fn simultaneous_speakers_make_one_overlap_segment() {
    let words = vec![word("both", 100, 300), word("here", 300, 500)];
    let diarization = diarization(vec![turn("SPK_00", 0, 1_000)]);
    let speakers = vec![
        attribution("SPK_00", 0.93, &[(0, 1_000)]),
        attribution("SPK_01", 0.76, &[(0, 600)]),
    ];
    let alignment = align_transcription_attributed(
        &transcription("both here", words, Vec::new()),
        &diarization,
        &speakers,
    )
    .expect("align");

    assert_eq!(alignment.segments.len(), 1);
    let segment = &alignment.segments[0];
    assert_eq!(segment.speakers.len(), 2);
    assert!(segment.overlap);
    assert!(segment.words.iter().all(|word| word.speakers.len() == 2));
}

#[test]
fn overlap_start_splits_a_segment_even_without_a_pause() {
    let words = vec![word("only", 100, 300), word("both", 400, 600)];
    let diarization = diarization(vec![turn("SPK_00", 0, 1_000)]);
    let speakers = vec![
        attribution("SPK_00", 0.93, &[(0, 1_000)]),
        attribution("SPK_01", 0.76, &[(400, 1_000)]),
    ];
    let alignment = align_transcription_attributed(
        &transcription("only both", words, Vec::new()),
        &diarization,
        &speakers,
    )
    .expect("align");

    assert_eq!(alignment.segments.len(), 2);
    assert_eq!(alignment.segments[0].speakers.len(), 1);
    assert_eq!(alignment.segments[1].speakers.len(), 2);
    assert!(!alignment.segments[0].overlap);
    assert!(alignment.segments[1].overlap);
}

#[test]
fn low_confidence_words_produce_no_text() {
    let mut unreliable = word("noise", 100, 400);
    unreliable.confidence = Some(0.1);
    let diarization = diarization(vec![turn("SPK_00", 0, 1_000)]);
    let speakers = vec![attribution("SPK_00", 0.93, &[(0, 1_000)])];
    let alignment = align_transcription_attributed(
        &transcription("noise", vec![unreliable], Vec::new()),
        &diarization,
        &speakers,
    )
    .expect("align");

    assert_eq!(alignment.segments.len(), 1);
    assert!(alignment.segments[0].text.is_empty());
}

#[test]
fn reattribution_splits_a_persisted_segment_at_overlap() {
    let segment = persisted_segment(
        "SPK_00",
        0,
        1_000,
        "one two",
        vec![word("one", 100, 200), word("two", 400, 600)],
    );
    let turns = [turn("SPK_00", 0, 1_000)];
    let speakers = vec![
        attribution("SPK_00", 0.93, &[(0, 1_000)]),
        attribution("SPK_01", 0.76, &[(400, 1_000)]),
    ];
    let alignment = reattribute_segments(&[segment], &turns, &speakers).expect("reattribute");
    assert_eq!(alignment.segments.len(), 2);
    assert_eq!(alignment.segments[0].speakers.len(), 1);
    assert_eq!(alignment.segments[1].speakers.len(), 2);
    assert!(alignment.segments[1].overlap);
}

#[test]
fn three_interleaved_speakers_build_ordered_segments() {
    let alignment = align_words(
        &[
            word("alpha", 100, 200),
            word("beta", 1_100, 1_200),
            word("gamma", 2_100, 2_200),
        ],
        &[
            turn("SPK_00", 0, 1_000),
            turn("SPK_01", 1_000, 2_000),
            turn("SPK_02", 2_000, 3_000),
        ],
    )
    .expect("align");
    assert_eq!(labels(&alignment), vec!["SPK_00", "SPK_01", "SPK_02"]);
    assert_eq!(
        alignment
            .segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha", "beta", "gamma"]
    );
    assert_eq!(alignment.stats.segments, 3);
}

#[test]
fn text_words_and_confidence_are_preserved() {
    let words = vec![
        word(" hello ", 0, 100),
        Word {
            text: "world ".to_string(),
            start_ms: 100,
            end_ms: 200,
            confidence: None,
            speakers: Vec::new(),
        },
        Word {
            text: " bravo ".to_string(),
            start_ms: 200,
            end_ms: 300,
            confidence: Some(1.0),
            speakers: Vec::new(),
        },
    ];
    let alignment = align_words(&words, &[turn("SPK_00", 0, 1_000)]).expect("align");
    assert_eq!(alignment.segments[0].text, "hello world bravo");
    assert_eq!(alignment.segments[0].words, words);
}

#[test]
fn end_ms_is_the_maximum_word_end() {
    let alignment = align_words(
        &[
            word("one", 0, 100),
            word("two", 200, 700),
            word("three", 300, 400),
        ],
        &[turn("SPK_00", 0, 1_000)],
    )
    .expect("align");
    assert_eq!(alignment.segments[0].end_ms, 700);
}

#[test]
fn zero_length_segment_is_extended_by_one_millisecond() {
    let alignment =
        align_words(&[word("zero", 500, 500)], &[turn("SPK_00", 0, 1_000)]).expect("align");
    assert_eq!(alignment.segments[0].start_ms, 500);
    assert_eq!(alignment.segments[0].end_ms, 501);
}

#[test]
fn inputs_are_not_mutated() {
    let words = vec![word("one", 0, 100), word("two", 1_700, 1_800)];
    let turns = vec![turn("SPK_00", 0, 3_000)];
    let words_before = words.clone();
    let turns_before = turns.clone();

    let _ = align_words(&words, &turns).expect("align");
    let _ = assign_words_to_turns(&words, &turns).expect("align");

    assert_eq!(words, words_before);
    assert_eq!(turns, turns_before);
}

// ---------------------------------------------------------------------------
// Fallback ASR segments
// ---------------------------------------------------------------------------

#[test]
fn segments_are_used_when_words_are_absent() {
    let transcription = transcription(
        "ignored aggregate text",
        Vec::new(),
        vec![asr_segment(" one ", 0, 500), asr_segment("two", 600, 900)],
    );
    let alignment =
        align_transcription(&transcription, &diarization(vec![turn("SPK_00", 0, 1_000)]))
            .expect("align");
    assert_eq!(alignment.stats.source, AlignmentSource::AsrSegments);
    assert_eq!(alignment.segments.len(), 2);
    assert!(
        alignment
            .segments
            .iter()
            .all(|segment| segment.words.is_empty())
    );
    assert_eq!(alignment.segments[0].text, "one");
    assert_eq!(alignment.segments[1].text, "two");
}

#[test]
fn fallback_segment_goes_to_the_larger_overlap() {
    let alignment = align_asr_segments(
        &[asr_segment("segment", 900, 1_100)],
        &[turn("SPK_00", 0, 1_000), turn("SPK_01", 800, 3_000)],
    )
    .expect("align");
    assert_eq!(labels(&alignment), vec!["SPK_01"]);
}

#[test]
fn fallback_segment_snaps_within_the_gap_boundary() {
    let alignment = align_asr_segments(
        &[asr_segment("edge", 0, 0)],
        &[turn("SPK_00", 1_000, 2_000)],
    )
    .expect("align");
    assert_eq!(labels(&alignment), vec!["SPK_00"]);
    assert_eq!(alignment.segments[0].end_ms, 1);
}

#[test]
fn fallback_segment_far_from_turns_is_dropped() {
    let alignment =
        align_asr_segments(&[asr_segment("far", 0, 0)], &[turn("SPK_00", 1_001, 2_000)])
            .expect("align");
    assert!(alignment.segments.is_empty());
    assert_eq!(alignment.stats.source, AlignmentSource::AsrSegments);
    assert_eq!(alignment.stats.input_items, 1);
    assert_eq!(alignment.stats.assigned_items, 0);
    assert_eq!(alignment.stats.dropped_items, 1);
}

#[test]
fn words_win_over_provider_segments() {
    let transcription = transcription(
        "words",
        vec![word("word", 100, 200)],
        vec![asr_segment("segment", 300, 400)],
    );
    let alignment =
        align_transcription(&transcription, &diarization(vec![turn("SPK_00", 0, 1_000)]))
            .expect("align");
    assert_eq!(alignment.stats.source, AlignmentSource::Words);
    assert_eq!(alignment.stats.input_items, 1);
    assert_eq!(alignment.segments.len(), 1);
    assert_eq!(alignment.segments[0].words.len(), 1);
}

#[test]
fn text_without_timings_is_rejected() {
    let transcription = transcription("only text", Vec::new(), Vec::new());
    let result = align_transcription(&transcription, &diarization(Vec::new()));
    assert!(matches!(result, Err(AlignError::NoTimedContent)));
}

#[test]
fn fully_empty_input_gives_an_empty_alignment() {
    let transcription = transcription("   ", Vec::new(), Vec::new());
    let alignment = align_transcription(&transcription, &diarization(Vec::new())).expect("align");
    assert_eq!(alignment.stats.source, AlignmentSource::Empty);
    assert_eq!(alignment.stats.input_items, 0);
    assert_eq!(alignment.stats.assigned_items, 0);
    assert_eq!(alignment.stats.dropped_items, 0);
    assert_eq!(alignment.stats.segments, 0);
    assert!(alignment.segments.is_empty());
}

#[test]
fn empty_words_and_segments_keep_their_source() {
    let words_alignment = align_words(&[], &[]).expect("align");
    assert_eq!(words_alignment.stats.source, AlignmentSource::Words);
    assert_eq!(words_alignment.stats.input_items, 0);

    let segments_alignment = align_asr_segments(&[], &[]).expect("align");
    assert_eq!(
        segments_alignment.stats.source,
        AlignmentSource::AsrSegments
    );
    assert_eq!(segments_alignment.stats.input_items, 0);
}

// ---------------------------------------------------------------------------
// Persistence
// ---------------------------------------------------------------------------

fn new_meeting() -> NewMeeting {
    NewMeeting {
        id: MEETING.to_string(),
        title: Some("Synthetic sync".to_string()),
        started_at: AT.to_string(),
        duration_ms: 60_000,
        status: MeetingStatus::Imported,
        language: Some("en".to_string()),
        asr_provider: None,
        asr_model: None,
        audio_path: None,
        audio_delete_after: None,
    }
}

fn new_cluster(local_label: &str, index: i64) -> NewMeetingSpeaker {
    NewMeetingSpeaker {
        meeting_id: MEETING.to_string(),
        local_label: local_label.to_string(),
        turns: vec![TimeRange {
            start_ms: index * 1_000,
            end_ms: index * 1_000 + 500,
        }],
        speech_ms: 500,
        samples: 1,
        embedding: vec![1.0, 0.0],
        model: MODEL.to_string(),
        model_version: VERSION.to_string(),
        quality: 0.9,
        created_at: AT.to_string(),
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
    }
}

fn setup_db(labels: &[&str]) -> Database {
    let db = Database::open_in_memory().expect("open");
    db.with_conn(|conn| {
        MeetingsRepo::create(conn, &new_meeting())?;
        for (index, label) in labels.iter().enumerate() {
            MeetingSpeakersRepo::create(conn, &new_cluster(label, index as i64))?;
        }
        Ok(())
    })
    .expect("setup");
    db
}

fn aligned(label: &str, start_ms: i64, end_ms: i64, text: &str) -> AlignedSegment {
    AlignedSegment {
        start_ms,
        end_ms,
        local_label: label.to_string(),
        text: text.to_string(),
        words: vec![word(text, start_ms, end_ms)],
        speakers: vec![crate::db::models::WordSpeaker {
            local_label: label.to_string(),
            similarity: None,
        }],
        overlap: false,
    }
}

fn alignment_of(segments: Vec<AlignedSegment>) -> Alignment {
    Alignment {
        stats: AlignmentStats {
            source: AlignmentSource::Words,
            input_items: segments.len(),
            assigned_items: segments.len(),
            dropped_items: 0,
            segments: segments.len(),
        },
        segments,
    }
}

fn list_segments(db: &Database) -> Vec<crate::db::models::Segment> {
    db.with_conn(|conn| SegmentsRepo::list_by_meeting(conn, MEETING))
        .expect("list")
}

#[test]
fn alignment_is_persisted_in_order() {
    let db = setup_db(&["SPK_00", "SPK_01"]);
    let alignment = alignment_of(vec![
        aligned("SPK_00", 0, 500, "hello"),
        aligned("SPK_01", 600, 900, "world"),
    ]);

    let written = persist_alignment(&db, MEETING, &alignment).expect("persist");
    assert_eq!(written, 2);

    let stored = list_segments(&db);
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].meeting_id, MEETING);
    assert_eq!(stored[0].start_ms, 0);
    assert_eq!(stored[0].end_ms, 500);
    assert_eq!(stored[0].local_label, "SPK_00");
    assert_eq!(stored[0].text, "hello");
    assert_eq!(stored[0].words, alignment.segments[0].words);
    assert_eq!(stored[1].local_label, "SPK_01");
}

#[test]
fn repeated_persist_replaces_previous_segments() {
    let db = setup_db(&["SPK_00"]);
    persist_alignment(
        &db,
        MEETING,
        &alignment_of(vec![aligned("SPK_00", 0, 100, "first")]),
    )
    .expect("first");

    persist_alignment(
        &db,
        MEETING,
        &alignment_of(vec![
            aligned("SPK_00", 0, 100, "second"),
            aligned("SPK_00", 200, 300, "third"),
        ]),
    )
    .expect("second");

    let stored = list_segments(&db);
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].text, "second");
    assert_eq!(stored[1].text, "third");
}

#[test]
fn empty_alignment_clears_previous_segments() {
    let db = setup_db(&["SPK_00"]);
    persist_alignment(
        &db,
        MEETING,
        &alignment_of(vec![aligned("SPK_00", 0, 100, "first")]),
    )
    .expect("first");

    let written =
        persist_alignment(&db, MEETING, &alignment_of(Vec::new())).expect("empty persist");
    assert_eq!(written, 0);
    assert!(list_segments(&db).is_empty());
}

#[test]
fn unknown_meeting_is_rejected_without_changing_segments() {
    let db = setup_db(&["SPK_00"]);
    persist_alignment(
        &db,
        MEETING,
        &alignment_of(vec![aligned("SPK_00", 0, 100, "keep")]),
    )
    .expect("first");

    let result = persist_alignment(
        &db,
        "meeting_missing",
        &alignment_of(vec![aligned("SPK_00", 0, 100, "other")]),
    );
    assert!(matches!(result, Err(AlignError::MeetingNotFound)));
    assert_eq!(list_segments(&db)[0].text, "keep");
}

#[test]
fn unregistered_label_is_rejected_without_touching_segments() {
    let db = setup_db(&["SPK_00"]);
    persist_alignment(
        &db,
        MEETING,
        &alignment_of(vec![aligned("SPK_00", 0, 100, "keep")]),
    )
    .expect("first");

    let result = persist_alignment(
        &db,
        MEETING,
        &alignment_of(vec![aligned("SPK_99", 0, 100, "new")]),
    );
    assert!(matches!(result, Err(AlignError::UnregisteredLabel(label)) if label == "SPK_99"));
    let stored = list_segments(&db);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].text, "keep");
}

#[test]
fn failed_insert_rolls_back_the_whole_replacement() {
    let db = setup_db(&["SPK_00"]);
    persist_alignment(
        &db,
        MEETING,
        &alignment_of(vec![aligned("SPK_00", 0, 100, "keep")]),
    )
    .expect("first");

    db.with_conn(|conn| {
        conn.execute_batch(
            "CREATE TRIGGER fail_segments
             BEFORE INSERT ON segments
             WHEN NEW.text = 'rollback'
             BEGIN
                 SELECT RAISE(ABORT, 'forced failure');
             END;",
        )?;
        Ok(())
    })
    .expect("trigger");

    let result = persist_alignment(
        &db,
        MEETING,
        &alignment_of(vec![aligned("SPK_00", 0, 100, "rollback")]),
    );
    assert!(matches!(result, Err(AlignError::Db(_))));

    let stored = list_segments(&db);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].text, "keep");
}

#[test]
fn debug_and_errors_do_not_leak_transcript_text() {
    let alignment = alignment_of(vec![aligned(
        "SPK_00",
        0,
        100,
        "Sensitive synthetic transcript",
    )]);

    let segment_debug = format!("{:?}", alignment.segments[0]);
    assert!(!segment_debug.contains("Sensitive"));
    assert!(segment_debug.contains("text_len"));

    let alignment_debug = format!("{alignment:?}");
    assert!(!alignment_debug.contains("Sensitive"));
    assert!(alignment_debug.contains("stats"));

    let index_error = format!("{}", AlignError::InvalidWord(3));
    assert!(!index_error.contains("Sensitive"));
    assert!(index_error.contains('3'));

    let label_error = format!("{}", AlignError::UnregisteredLabel("SPK_99".to_string()));
    assert!(label_error.contains("SPK_99"));
    assert!(!label_error.contains("Sensitive"));
}

fn persisted_segment(
    local_label: &str,
    start_ms: i64,
    end_ms: i64,
    text: &str,
    words: Vec<Word>,
) -> crate::db::models::Segment {
    crate::db::models::Segment {
        id: 0,
        meeting_id: MEETING.to_string(),
        start_ms,
        end_ms,
        local_label: local_label.to_string(),
        text: text.to_string(),
        words,
        speakers: Vec::new(),
    }
}

#[test]
fn reassign_segments_splits_words_at_a_new_cluster_boundary() {
    let segment = persisted_segment(
        "SPK_00",
        9_000,
        11_000,
        "left right",
        vec![word("left", 9_000, 9_800), word("right", 10_200, 11_000)],
    );
    let turns = [turn("SPK_10", 0, 10_000), turn("SPK_11", 10_000, 20_000)];
    let rebuilt = reassign_segments(&[segment], &turns).expect("reassign");
    assert_eq!(rebuilt.len(), 2);
    assert_eq!(rebuilt[0].local_label, "SPK_10");
    assert_eq!(rebuilt[0].text, "left");
    assert_eq!(rebuilt[1].local_label, "SPK_11");
    assert_eq!(rebuilt[1].text, "right");
    assert_eq!(rebuilt[0].start_ms, 9_000);
    assert_eq!(rebuilt[1].end_ms, 11_000);
}

#[test]
fn reassign_segments_keeps_a_fallback_segment_whole() {
    let segment = persisted_segment("SPK_00", 8_000, 13_000, "Synthetic text", Vec::new());
    let turns = [turn("SPK_10", 0, 10_000), turn("SPK_11", 10_000, 20_000)];
    let rebuilt = reassign_segments(&[segment], &turns).expect("reassign");
    assert_eq!(rebuilt.len(), 1);
    assert_eq!(rebuilt[0].local_label, "SPK_11");
    assert_eq!(rebuilt[0].text, "Synthetic text");
    assert_eq!(rebuilt[0].start_ms, 8_000);
    assert_eq!(rebuilt[0].end_ms, 13_000);
}

#[test]
fn reassign_segments_splits_on_a_long_pause() {
    let segment = persisted_segment(
        "SPK_00",
        0,
        5_000,
        "first second",
        vec![word("first", 0, 500), word("second", 3_000, 3_500)],
    );
    let turns = [turn("SPK_10", 0, 10_000)];
    let rebuilt = reassign_segments(&[segment], &turns).expect("reassign");
    assert_eq!(rebuilt.len(), 2);
    assert_eq!(rebuilt[0].text, "first");
    assert_eq!(rebuilt[1].text, "second");
}
