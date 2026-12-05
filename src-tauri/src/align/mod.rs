//! Word-to-turn alignment for meeting transcripts.
//!
//! The module assigns every timed ASR unit to exactly one diarization turn,
//! builds contiguous speaker segments, and persists them in one transaction.
//! It does not call ASR or diarization and does not match speakers.

mod assign;
mod build;
mod error;
mod persist;
mod reassign;

#[cfg(test)]
mod tests;

use std::fmt;

pub use assign::assign_words_to_turns;
pub use build::{align_asr_segments, align_transcription, align_words};
pub use error::{AlignError, AlignResult};
pub use persist::persist_alignment;
pub use reassign::reassign_segments;

use crate::db::models::Word;

/// A pause longer than this starts a new aligned segment.
pub const SEGMENT_PAUSE_MS: i64 = 1_500;
/// A word without overlap snaps to the nearest turn within this gap.
pub const WORD_SNAP_GAP_MS: i64 = 1_000;

/// Which timed input produced an alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignmentSource {
    Words,
    AsrSegments,
    Empty,
}

/// One assigned word: its index in the input slice and the chosen turn label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordAssignment {
    pub word_index: usize,
    pub local_label: String,
}

/// A contiguous speaker segment ready for `segments`.
///
/// `Debug` prints lengths instead of the transcript text.
#[derive(Clone, PartialEq)]
pub struct AlignedSegment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub local_label: String,
    pub text: String,
    pub words: Vec<Word>,
}

impl fmt::Debug for AlignedSegment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AlignedSegment")
            .field("start_ms", &self.start_ms)
            .field("end_ms", &self.end_ms)
            .field("local_label", &self.local_label)
            .field("text_len", &self.text.len())
            .field("words", &self.words.len())
            .finish()
    }
}

/// Counters describing how the input was turned into segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlignmentStats {
    pub source: AlignmentSource,
    pub input_items: usize,
    pub assigned_items: usize,
    pub dropped_items: usize,
    pub segments: usize,
}

/// The complete alignment result for one meeting.
///
/// `Debug` prints statistics only.
#[derive(Clone, PartialEq)]
pub struct Alignment {
    pub segments: Vec<AlignedSegment>,
    pub stats: AlignmentStats,
}

impl fmt::Debug for Alignment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Alignment")
            .field("stats", &self.stats)
            .finish()
    }
}
