use thiserror::Error;

use crate::db::DbError;

/// Errors raised by the word-alignment layer.
///
/// Messages carry indexes and local labels only. Transcript text, word text,
/// absolute paths and personal data never enter an error.
#[derive(Debug, Error)]
pub enum AlignError {
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("meeting not found")]
    MeetingNotFound,
    #[error("there are no diarization turns to align against")]
    NoTurns,
    #[error("the transcription has text but no timed words or segments")]
    NoTimedContent,
    #[error("words are not sorted by start_ms")]
    WordsNotSorted,
    #[error("ASR segments are not sorted by start_ms")]
    SegmentsNotSorted,
    #[error("diarization turns are not sorted by start_ms")]
    TurnsNotSorted,
    #[error("invalid word at index {0}")]
    InvalidWord(usize),
    #[error("invalid ASR segment at index {0}")]
    InvalidSegment(usize),
    #[error("invalid diarization turn at index {0}")]
    InvalidTurn(usize),
    #[error("local label is not registered for the meeting: {0}")]
    UnregisteredLabel(String),
}

pub type AlignResult<T> = Result<T, AlignError>;
