//! Building speaker segments from assigned words or fallback ASR segments.

use std::collections::BTreeMap;

use crate::asr::{AsrSegment, Transcription};
use crate::db::models::{Segment, Word, WordSpeaker};
use crate::diarize::{Diarization, Turn};

use super::assign::{assign_all_segments, assign_all_words};
use super::error::AlignResult;
use super::{
    AlignedSegment, Alignment, AlignmentSource, AlignmentStats, MIN_WORD_CONFIDENCE,
    SEGMENT_PAUSE_MS, SpeakerAttribution,
};

/// Align word timestamps and build segments.
pub fn align_words(words: &[Word], turns: &[Turn]) -> AlignResult<Alignment> {
    if words.is_empty() {
        return Ok(empty_alignment(AlignmentSource::Words));
    }

    let labels = assign_all_words(words, turns)?;
    let mut segments = Vec::new();
    let mut current: Option<AlignedSegment> = None;
    let mut text_parts: Vec<String> = Vec::new();
    let mut previous_end_ms = 0;

    for (word, label) in words.iter().zip(labels.iter()) {
        let Some(label) = label else {
            continue;
        };
        let starts_new = match &current {
            None => true,
            Some(segment) => {
                segment.local_label != *label || word.start_ms - previous_end_ms > SEGMENT_PAUSE_MS
            }
        };
        if starts_new {
            if let Some(mut segment) = current.take() {
                finish_segment(&mut segment, &mut text_parts);
                segments.push(segment);
            }
            current = Some(AlignedSegment {
                start_ms: word.start_ms,
                end_ms: word.end_ms,
                local_label: label.clone(),
                text: String::new(),
                words: Vec::new(),
                speakers: vec![WordSpeaker {
                    local_label: label.clone(),
                    similarity: None,
                }],
                overlap: false,
            });
        }

        if let Some(segment) = current.as_mut() {
            segment.end_ms = segment.end_ms.max(word.end_ms);
            segment.words.push(word.clone());
            text_parts.push(word.text.trim().to_string());
        }
        previous_end_ms = word.end_ms;
    }

    if let Some(mut segment) = current.take() {
        finish_segment(&mut segment, &mut text_parts);
        segments.push(segment);
    }

    let assigned_items = labels.iter().filter(|label| label.is_some()).count();
    let stats = AlignmentStats {
        source: AlignmentSource::Words,
        input_items: words.len(),
        assigned_items,
        dropped_items: words.len() - assigned_items,
        segments: segments.len(),
    };
    Ok(Alignment { segments, stats })
}

/// Build one segment per provider `AsrSegment` when word timestamps are absent.
pub fn align_asr_segments(segments: &[AsrSegment], turns: &[Turn]) -> AlignResult<Alignment> {
    if segments.is_empty() {
        return Ok(empty_alignment(AlignmentSource::AsrSegments));
    }

    let labels = assign_all_segments(segments, turns)?;
    let mut aligned = Vec::new();
    let mut assigned_items = 0;
    for (segment, label) in segments.iter().zip(labels.iter()) {
        let Some(label) = label else {
            continue;
        };
        assigned_items += 1;
        let end_ms = if segment.end_ms <= segment.start_ms {
            segment.start_ms.saturating_add(1)
        } else {
            segment.end_ms
        };
        aligned.push(AlignedSegment {
            start_ms: segment.start_ms,
            end_ms,
            local_label: label.clone(),
            text: segment.text.trim().to_string(),
            words: Vec::new(),
            speakers: vec![WordSpeaker {
                local_label: label.clone(),
                similarity: None,
            }],
            overlap: false,
        });
    }

    let stats = AlignmentStats {
        source: AlignmentSource::AsrSegments,
        input_items: segments.len(),
        assigned_items,
        dropped_items: segments.len() - assigned_items,
        segments: aligned.len(),
    };
    Ok(Alignment {
        segments: aligned,
        stats,
    })
}

/// Choose the alignment source from the transcription data.
pub fn align_transcription(
    transcription: &Transcription,
    diarization: &Diarization,
) -> AlignResult<Alignment> {
    if !transcription.words.is_empty() {
        return align_words(&transcription.words, &diarization.turns);
    }
    if !transcription.segments.is_empty() {
        return align_asr_segments(&transcription.segments, &diarization.turns);
    }
    if transcription.text.trim().is_empty() {
        return Ok(empty_alignment(AlignmentSource::Empty));
    }
    Err(super::AlignError::NoTimedContent)
}

/// Align words and attribute every word to the speakers active at its interval.
///
/// The primary turn assignment is still used as a fallback when short-window
/// attribution is missing (pre-UX-003 meetings). A change of the speaker set,
/// not just the primary label, starts a new segment; a pause of at most
/// [`SEGMENT_PAUSE_MS`] keeps one speaker's words together.
pub fn align_transcription_attributed(
    transcription: &Transcription,
    diarization: &Diarization,
    speakers: &[SpeakerAttribution],
) -> AlignResult<Alignment> {
    if !transcription.words.is_empty() {
        return align_words_attributed(&transcription.words, &diarization.turns, speakers);
    }
    if !transcription.segments.is_empty() {
        return align_asr_segments_attributed(
            &transcription.segments,
            &diarization.turns,
            speakers,
        );
    }
    if transcription.text.trim().is_empty() {
        return Ok(empty_alignment(AlignmentSource::Empty));
    }
    Err(super::AlignError::NoTimedContent)
}

fn align_words_attributed(
    words: &[Word],
    turns: &[Turn],
    speakers: &[SpeakerAttribution],
) -> AlignResult<Alignment> {
    let primary = assign_all_words(words, turns)?;
    let mut segments = Vec::new();
    let mut current: Option<AlignedSegment> = None;
    let mut previous_end_ms = 0;

    for (word, primary_label) in words.iter().zip(primary.iter()) {
        let word_speakers = attribution_for(
            word.start_ms,
            word.end_ms,
            primary_label.as_deref(),
            speakers,
        );
        if word_speakers.is_empty() {
            continue;
        }
        let labels: Vec<String> = word_speakers
            .iter()
            .map(|speaker| speaker.local_label.clone())
            .collect();
        let starts_new = match &current {
            None => true,
            Some(segment) => {
                let current_labels: Vec<&str> = segment
                    .speakers
                    .iter()
                    .map(|s| s.local_label.as_str())
                    .collect();
                let next_labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                current_labels != next_labels || word.start_ms - previous_end_ms > SEGMENT_PAUSE_MS
            }
        };
        if starts_new {
            if let Some(mut segment) = current.take() {
                finish_attributed(&mut segment);
                segments.push(segment);
            }
            current = Some(AlignedSegment {
                start_ms: word.start_ms,
                end_ms: word.end_ms,
                local_label: labels[0].clone(),
                text: String::new(),
                words: Vec::new(),
                speakers: word_speakers.clone(),
                overlap: word_speakers.len() > 1,
            });
        }

        if let Some(segment) = current.as_mut() {
            segment.end_ms = segment.end_ms.max(word.end_ms);
            let mut attributed = word.clone();
            attributed.speakers = word_speakers;
            segment.words.push(attributed);
            segment.speakers = merge_word_speakers(&segment.speakers, &segment.words);
            segment.overlap = segment.speakers.len() > 1;
        }
        previous_end_ms = word.end_ms;
    }

    if let Some(mut segment) = current.take() {
        finish_attributed(&mut segment);
        segments.push(segment);
    }

    let assigned_items = segments.iter().map(|segment| segment.words.len()).sum();
    let stats = AlignmentStats {
        source: AlignmentSource::Words,
        input_items: words.len(),
        assigned_items,
        dropped_items: words.len() - assigned_items,
        segments: segments.len(),
    };
    Ok(Alignment { segments, stats })
}

fn align_asr_segments_attributed(
    segments: &[AsrSegment],
    turns: &[Turn],
    speakers: &[SpeakerAttribution],
) -> AlignResult<Alignment> {
    let labels = assign_all_segments(segments, turns)?;
    let mut aligned = Vec::new();
    let mut assigned_items = 0;
    for (segment, label) in segments.iter().zip(labels.iter()) {
        let Some(label) = label else {
            continue;
        };
        assigned_items += 1;
        let end_ms = if segment.end_ms <= segment.start_ms {
            segment.start_ms.saturating_add(1)
        } else {
            segment.end_ms
        };
        let attributed = attribution_for(segment.start_ms, end_ms, Some(label), speakers);
        let attributed = if attributed.is_empty() {
            vec![WordSpeaker {
                local_label: label.clone(),
                similarity: None,
            }]
        } else {
            attributed
        };
        aligned.push(AlignedSegment {
            start_ms: segment.start_ms,
            end_ms,
            local_label: label.clone(),
            text: segment.text.trim().to_string(),
            words: Vec::new(),
            overlap: attributed.len() > 1,
            speakers: attributed,
        });
    }

    let stats = AlignmentStats {
        source: AlignmentSource::AsrSegments,
        input_items: segments.len(),
        assigned_items,
        dropped_items: segments.len() - assigned_items,
        segments: aligned.len(),
    };
    Ok(Alignment {
        segments: aligned,
        stats,
    })
}

/// Rebuild attribution of already persisted segments after a lazy backfill.
///
/// Text and words are not rewritten; segments with words are re-grouped by the
/// new short-window attribution, provider segments without words keep their
/// text and receive the attribution of their interval.
pub fn reattribute_segments(
    segments: &[Segment],
    turns: &[Turn],
    speakers: &[SpeakerAttribution],
) -> AlignResult<Alignment> {
    let mut rebuilt = Vec::new();
    let mut word_based = false;
    for segment in segments {
        if segment.words.is_empty() {
            let asr = AsrSegment {
                start_ms: segment.start_ms,
                end_ms: segment.end_ms,
                text: segment.text.clone(),
            };
            let mut aligned = align_asr_segments_attributed(&[asr], turns, speakers)?;
            rebuilt.append(&mut aligned.segments);
        } else {
            word_based = true;
            let mut aligned = align_words_attributed(&segment.words, turns, speakers)?;
            rebuilt.append(&mut aligned.segments);
        }
    }
    rebuilt.sort_by(|left, right| {
        left.start_ms
            .cmp(&right.start_ms)
            .then_with(|| left.end_ms.cmp(&right.end_ms))
            .then_with(|| left.local_label.cmp(&right.local_label))
    });
    let input_items = segments
        .iter()
        .map(|segment| {
            if segment.words.is_empty() {
                1
            } else {
                segment.words.len()
            }
        })
        .sum();
    let assigned_items = rebuilt
        .iter()
        .map(|segment| {
            if segment.words.is_empty() {
                1
            } else {
                segment.words.len()
            }
        })
        .sum();
    Ok(Alignment {
        stats: AlignmentStats {
            source: if word_based {
                AlignmentSource::Words
            } else {
                AlignmentSource::AsrSegments
            },
            input_items,
            assigned_items,
            dropped_items: input_items.saturating_sub(assigned_items),
            segments: rebuilt.len(),
        },
        segments: rebuilt,
    })
}

/// Speakers whose active ranges intersect a timed unit, deduplicated by label
/// and ordered deterministically. A unit without short-window attribution
/// falls back to its primary turn.
fn attribution_for(
    start_ms: i64,
    end_ms: i64,
    primary_label: Option<&str>,
    speakers: &[SpeakerAttribution],
) -> Vec<WordSpeaker> {
    let mut found: Vec<WordSpeaker> = speakers
        .iter()
        .filter(|speaker| {
            speaker
                .active_turns
                .iter()
                .any(|range| range.start_ms < end_ms && start_ms < range.end_ms)
        })
        .map(|speaker| WordSpeaker {
            local_label: speaker.local_label.clone(),
            similarity: speaker.similarity,
        })
        .collect();

    if found.is_empty()
        && let Some(primary_label) = primary_label
    {
        let similarity = speakers
            .iter()
            .find(|speaker| speaker.local_label == primary_label)
            .and_then(|speaker| speaker.similarity);
        found.push(WordSpeaker {
            local_label: primary_label.to_string(),
            similarity,
        });
    }

    found.sort_by(|left, right| left.local_label.cmp(&right.local_label));
    found.dedup_by(|left, right| left.local_label == right.local_label);
    found
}

fn merge_word_speakers(current: &[WordSpeaker], words: &[Word]) -> Vec<WordSpeaker> {
    let mut merged: BTreeMap<String, Option<f64>> = BTreeMap::new();
    for speaker in current {
        merged
            .entry(speaker.local_label.clone())
            .or_insert(speaker.similarity);
    }
    for word in words {
        for speaker in &word.speakers {
            match merged.get_mut(&speaker.local_label) {
                None => {
                    merged.insert(speaker.local_label.clone(), speaker.similarity);
                }
                Some(existing) => {
                    *existing = minimum_similarity(*existing, speaker.similarity);
                }
            }
        }
    }
    merged
        .into_iter()
        .map(|(local_label, similarity)| WordSpeaker {
            local_label,
            similarity,
        })
        .collect()
}

fn minimum_similarity(left: Option<f64>, right: Option<f64>) -> Option<f64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

/// Finish a segment: join its text, drop unreliable text, and recompute the
/// speaker list from the final word set.
fn finish_attributed(segment: &mut AlignedSegment) {
    let reliable = segment.words.iter().any(|word| {
        word.confidence
            .is_none_or(|confidence| confidence >= MIN_WORD_CONFIDENCE)
    });
    segment.text = if reliable {
        segment
            .words
            .iter()
            .map(|word| word.text.trim())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        String::new()
    };
    segment.speakers = merge_word_speakers(&[], &segment.words);
    segment.overlap = segment.speakers.len() > 1;
    if let Some(first) = segment.speakers.first()
        && segment.local_label.is_empty()
    {
        segment.local_label = first.local_label.clone();
    }
    if segment.end_ms <= segment.start_ms {
        segment.end_ms = segment.start_ms.saturating_add(1);
    }
}

fn finish_segment(segment: &mut AlignedSegment, text_parts: &mut Vec<String>) {
    segment.text = std::mem::take(text_parts).join(" ");
    if segment.end_ms <= segment.start_ms {
        segment.end_ms = segment.start_ms.saturating_add(1);
    }
}

fn empty_alignment(source: AlignmentSource) -> Alignment {
    Alignment {
        segments: Vec::new(),
        stats: AlignmentStats {
            source,
            input_items: 0,
            assigned_items: 0,
            dropped_items: 0,
            segments: 0,
        },
    }
}
