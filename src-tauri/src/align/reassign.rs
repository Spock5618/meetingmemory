//! Re-labelling already persisted segments after a cluster split.
//!
//! Split keeps the transcript text untouched and only changes speaker labels.
//! When word timestamps are available, words are assigned to the new turns and
//! grouped into contiguous sub-segments by label change and pause. A fallback
//! segment without words cannot be cut textually, so it is assigned to the
//! range with the largest overlap as a whole.

use crate::asr::AsrSegment;
use crate::db::models::{Segment, Word, WordSpeaker};
use crate::db::segments::NewSegment;
use crate::diarize::Turn;

use super::SEGMENT_PAUSE_MS;
use super::assign::{assign_all_segments, assign_all_words};
use super::error::{AlignError, AlignResult};

/// Rebuild `NewSegment`s for the input segments against a new turn layout.
///
/// The caller passes only the segments of the cluster being split and turns
/// that cover every one of them with new local labels.
pub fn reassign_segments(segments: &[Segment], turns: &[Turn]) -> AlignResult<Vec<NewSegment>> {
    if turns.is_empty() {
        return Err(AlignError::NoTurns);
    }

    let mut rebuilt = Vec::new();
    for segment in segments {
        if segment.words.is_empty() {
            reassign_fallback(segment, turns, &mut rebuilt)?;
        } else {
            reassign_words(segment, turns, &mut rebuilt)?;
        }
    }

    rebuilt.sort_by(|left, right| {
        left.start_ms
            .cmp(&right.start_ms)
            .then(left.end_ms.cmp(&right.end_ms))
            .then(left.local_label.cmp(&right.local_label))
    });
    Ok(rebuilt)
}

fn reassign_words(
    segment: &Segment,
    turns: &[Turn],
    rebuilt: &mut Vec<NewSegment>,
) -> AlignResult<()> {
    let labels = assign_all_words(&segment.words, turns)?;
    let mut current: Option<NewSegment> = None;
    let mut previous_end_ms = 0;

    for (word, label) in segment.words.iter().zip(labels.iter()) {
        let Some(label) = label else {
            continue;
        };
        let mut word = word.clone();
        // Split changes speaker labels; keep only the label this word now
        // belongs to so per-word attribution never points to a retired cluster.
        word.speakers = vec![WordSpeaker {
            local_label: label.clone(),
            similarity: word.speakers.first().and_then(|speaker| speaker.similarity),
        }];
        let starts_new = match &current {
            None => true,
            Some(part) => {
                part.local_label != *label || word.start_ms - previous_end_ms > SEGMENT_PAUSE_MS
            }
        };
        if starts_new {
            if let Some(part) = current.take() {
                rebuilt.push(finish_part(part));
            }
            current = Some(NewSegment {
                start_ms: word.start_ms,
                end_ms: word.end_ms,
                local_label: label.clone(),
                text: String::new(),
                words: Vec::new(),
                speakers: word.speakers.clone(),
            });
        }
        let word_end_ms = word.end_ms;
        if let Some(part) = current.as_mut() {
            part.end_ms = part.end_ms.max(word_end_ms);
            part.words.push(word);
        }
        previous_end_ms = word_end_ms;
    }

    if let Some(part) = current.take() {
        rebuilt.push(finish_part(part));
    }
    Ok(())
}

fn reassign_fallback(
    segment: &Segment,
    turns: &[Turn],
    rebuilt: &mut Vec<NewSegment>,
) -> AlignResult<()> {
    let candidate = AsrSegment {
        start_ms: segment.start_ms,
        end_ms: segment.end_ms,
        text: segment.text.clone(),
    };
    let labels = assign_all_segments(std::slice::from_ref(&candidate), turns)?;
    let Some(Some(label)) = labels.first() else {
        return Ok(());
    };
    let end_ms = if segment.end_ms <= segment.start_ms {
        segment.start_ms.saturating_add(1)
    } else {
        segment.end_ms
    };
    rebuilt.push(NewSegment {
        start_ms: segment.start_ms,
        end_ms,
        local_label: label.clone(),
        text: segment.text.clone(),
        words: Vec::new(),
        speakers: vec![WordSpeaker {
            local_label: label.clone(),
            similarity: segment
                .speakers
                .first()
                .and_then(|speaker| speaker.similarity),
        }],
    });
    Ok(())
}

fn finish_part(mut part: NewSegment) -> NewSegment {
    part.text = join_words(&part.words);
    let mut labels: Vec<String> = part
        .words
        .iter()
        .flat_map(|word| {
            word.speakers
                .iter()
                .map(|speaker| speaker.local_label.clone())
        })
        .collect();
    labels.sort();
    labels.dedup();
    part.speakers = labels
        .into_iter()
        .map(|local_label| WordSpeaker {
            local_label,
            similarity: None,
        })
        .collect();
    if part.end_ms <= part.start_ms {
        part.end_ms = part.start_ms.saturating_add(1);
    }
    part
}

fn join_words(words: &[Word]) -> String {
    words
        .iter()
        .map(|word| word.text.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
