//! Building speaker segments from assigned words or fallback ASR segments.

use crate::asr::{AsrSegment, Transcription};
use crate::db::models::Word;
use crate::diarize::{Diarization, Turn};

use super::assign::{assign_all_segments, assign_all_words};
use super::error::AlignResult;
use super::{AlignedSegment, Alignment, AlignmentSource, AlignmentStats, SEGMENT_PAUSE_MS};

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
