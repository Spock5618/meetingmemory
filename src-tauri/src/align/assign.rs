//! Assigning timed units to diarization turns.
//!
//! A word and a fallback ASR segment follow the same rule: choose the turn
//! with the largest positive overlap, break ties by earlier `start_ms`, then
//! by the lexicographically smaller `local_label`, then by input index. A unit
//! without overlap snaps to the nearest turn when the gap is at most
//! `WORD_SNAP_GAP_MS`.
//!
//! Units are sorted by `start_ms`, and turns are sorted by `start_ms`, so the
//! assignment keeps a monotone window instead of comparing every unit with
//! every turn. Overlapping turns widen the window but do not change the
//! documented tie-break.

use std::cmp::Ordering;

use crate::asr::AsrSegment;
use crate::db::codec::validate_local_label;
use crate::db::models::Word;
use crate::diarize::Turn;

use super::error::{AlignError, AlignResult};
use super::{WORD_SNAP_GAP_MS, WordAssignment};

/// Assign every input word, dropping words that are too far from any turn.
pub fn assign_words_to_turns(words: &[Word], turns: &[Turn]) -> AlignResult<Vec<WordAssignment>> {
    let assignments = assign_all_words(words, turns)?;
    Ok(assignments
        .into_iter()
        .enumerate()
        .filter_map(|(word_index, local_label)| {
            local_label.map(|local_label| WordAssignment {
                word_index,
                local_label,
            })
        })
        .collect())
}

pub(crate) fn assign_all_words(words: &[Word], turns: &[Turn]) -> AlignResult<Vec<Option<String>>> {
    if words.is_empty() {
        return Ok(Vec::new());
    }
    validate_words(words)?;
    validate_turns(turns)?;
    if turns.is_empty() {
        return Err(AlignError::NoTurns);
    }
    let mut window = TurnWindow::new(turns);
    Ok(words
        .iter()
        .map(|word| window.assign_item(word.start_ms, word.end_ms).map(label_of))
        .collect())
}

pub(crate) fn assign_all_segments(
    segments: &[AsrSegment],
    turns: &[Turn],
) -> AlignResult<Vec<Option<String>>> {
    if segments.is_empty() {
        return Ok(Vec::new());
    }
    validate_segments(segments)?;
    validate_turns(turns)?;
    if turns.is_empty() {
        return Err(AlignError::NoTurns);
    }
    let mut window = TurnWindow::new(turns);
    Ok(segments
        .iter()
        .map(|segment| {
            window
                .assign_item(segment.start_ms, segment.end_ms)
                .map(label_of)
        })
        .collect())
}

fn label_of(turn: &Turn) -> String {
    turn.local_label.clone()
}

pub(crate) fn validate_words(words: &[Word]) -> AlignResult<()> {
    let mut previous_start = None;
    for (index, word) in words.iter().enumerate() {
        if word.start_ms < 0 || word.end_ms < word.start_ms || word.text.trim().is_empty() {
            return Err(AlignError::InvalidWord(index));
        }
        if let Some(previous) = previous_start
            && word.start_ms < previous
        {
            return Err(AlignError::WordsNotSorted);
        }
        previous_start = Some(word.start_ms);
    }
    Ok(())
}

pub(crate) fn validate_segments(segments: &[AsrSegment]) -> AlignResult<()> {
    let mut previous_start = None;
    for (index, segment) in segments.iter().enumerate() {
        if segment.start_ms < 0
            || segment.end_ms < segment.start_ms
            || segment.text.trim().is_empty()
        {
            return Err(AlignError::InvalidSegment(index));
        }
        if let Some(previous) = previous_start
            && segment.start_ms < previous
        {
            return Err(AlignError::SegmentsNotSorted);
        }
        previous_start = Some(segment.start_ms);
    }
    Ok(())
}

pub(crate) fn validate_turns(turns: &[Turn]) -> AlignResult<()> {
    let mut previous_start = None;
    for (index, turn) in turns.iter().enumerate() {
        if turn.start_ms < 0
            || turn.end_ms <= turn.start_ms
            || validate_local_label(&turn.local_label).is_err()
        {
            return Err(AlignError::InvalidTurn(index));
        }
        if let Some(previous) = previous_start
            && turn.start_ms < previous
        {
            return Err(AlignError::TurnsNotSorted);
        }
        previous_start = Some(turn.start_ms);
    }
    Ok(())
}

/// Monotone window over turns sorted by `start_ms`.
///
/// `cursor` points at the first turn that has not ended before the current
/// unit. Skipped turns are summarized by the best "before" candidate, which is
/// enough because gaps to earlier turns grow with the unit start.
struct TurnWindow<'a> {
    turns: &'a [Turn],
    cursor: usize,
    best_before: Option<(usize, &'a Turn)>,
}

impl<'a> TurnWindow<'a> {
    fn new(turns: &'a [Turn]) -> Self {
        Self {
            turns,
            cursor: 0,
            best_before: None,
        }
    }

    /// Assign one unit to a turn by overlap, then by the documented tie-break,
    /// then by the nearest-turn snap rule.
    fn assign_item(&mut self, start_ms: i64, end_ms: i64) -> Option<&'a Turn> {
        while self.cursor < self.turns.len() && self.turns[self.cursor].end_ms <= start_ms {
            let index = self.cursor;
            let turn = &self.turns[index];
            self.consider_before(index, turn);
            self.cursor += 1;
        }

        // Turns that start before the unit ends can overlap it; turns starting
        // at or after `end_ms` are only snap candidates.
        let window_end = self.turns.partition_point(|turn| turn.start_ms < end_ms);
        let mut best_overlap: Option<(usize, &'a Turn, i64)> = None;
        let mut best_snap: Option<(usize, &'a Turn, i64)> = None;

        for index in self.cursor..window_end {
            let turn = &self.turns[index];
            let overlap = overlap(start_ms, end_ms, turn);
            if overlap > 0 {
                consider_overlap(&mut best_overlap, index, turn, overlap);
            } else {
                consider_snap(&mut best_snap, start_ms, end_ms, index, turn);
                if turn.end_ms <= start_ms {
                    self.consider_before(index, turn);
                }
            }
        }

        if let Some((index, turn)) = self.best_before {
            consider_snap(&mut best_snap, start_ms, end_ms, index, turn);
        }

        if window_end < self.turns.len() {
            let after_start = self.turns[window_end].start_ms;
            for (index, turn) in self.turns.iter().enumerate().skip(window_end) {
                if turn.start_ms != after_start {
                    break;
                }
                consider_snap(&mut best_snap, start_ms, end_ms, index, turn);
            }
        }

        if let Some((_, turn, _)) = best_overlap {
            return Some(turn);
        }
        match best_snap {
            Some((_, turn, key)) if -key <= WORD_SNAP_GAP_MS => Some(turn),
            _ => None,
        }
    }

    /// Track the closest turn ending at or before the current unit start.
    /// Larger `end_ms` always means a smaller gap for every later unit.
    fn consider_before(&mut self, index: usize, turn: &'a Turn) {
        match self.best_before {
            None => self.best_before = Some((index, turn)),
            Some((best_index, best)) => {
                if candidate_is_better(turn.end_ms, turn, index, best.end_ms, best, best_index) {
                    self.best_before = Some((index, turn));
                }
            }
        }
    }
}

fn consider_overlap<'a>(
    best: &mut Option<(usize, &'a Turn, i64)>,
    index: usize,
    turn: &'a Turn,
    overlap: i64,
) {
    match *best {
        None => *best = Some((index, turn, overlap)),
        Some((best_index, best_turn, best_overlap)) => {
            if candidate_is_better(overlap, turn, index, best_overlap, best_turn, best_index) {
                *best = Some((index, turn, overlap));
            }
        }
    }
}

fn consider_snap<'a>(
    best: &mut Option<(usize, &'a Turn, i64)>,
    start_ms: i64,
    end_ms: i64,
    index: usize,
    turn: &'a Turn,
) {
    let key = -gap(start_ms, end_ms, turn);
    match *best {
        None => *best = Some((index, turn, key)),
        Some((best_index, best_turn, best_key)) => {
            if candidate_is_better(key, turn, index, best_key, best_turn, best_index) {
                *best = Some((index, turn, key));
            }
        }
    }
}

fn overlap(start_ms: i64, end_ms: i64, turn: &Turn) -> i64 {
    (end_ms.min(turn.end_ms) - start_ms.max(turn.start_ms)).max(0)
}

fn gap(start_ms: i64, end_ms: i64, turn: &Turn) -> i64 {
    (turn.start_ms - end_ms).max(start_ms - turn.end_ms).max(0)
}

/// Compare candidates by the documented total order: larger primary key,
/// then earlier `start_ms`, then lexicographically smaller label, then index.
fn candidate_is_better(
    key: i64,
    turn: &Turn,
    index: usize,
    best_key: i64,
    best: &Turn,
    best_index: usize,
) -> bool {
    if key != best_key {
        return key > best_key;
    }
    if turn.start_ms != best.start_ms {
        return turn.start_ms < best.start_ms;
    }
    match turn.local_label.cmp(&best.local_label) {
        Ordering::Less => true,
        Ordering::Greater => false,
        Ordering::Equal => index < best_index,
    }
}
