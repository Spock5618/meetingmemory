//! Export errors safe to log and map to a stable UI code.
//!
//! Variants never carry transcript text, speaker names, embeddings, absolute
//! paths, or raw I/O messages. `Inconsistent` keeps only a static reason for
//! the log.

use std::fmt;

use crate::db::DbError;

#[derive(Debug)]
pub enum ExportError {
    MeetingNotFound,
    MeetingBusy,
    MeetingNotReady,
    Inconsistent(&'static str),
    InvalidDirectory,
    WriteFailed,
    Db(DbError),
}

pub type ExportResult<T> = Result<T, ExportError>;

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MeetingNotFound => write!(f, "meeting not found"),
            Self::MeetingBusy => write!(f, "meeting has an active job"),
            Self::MeetingNotReady => write!(f, "meeting is not ready"),
            Self::Inconsistent(reason) => write!(f, "export inconsistent: {reason}"),
            Self::InvalidDirectory => write!(f, "export directory is invalid"),
            Self::WriteFailed => write!(f, "export files could not be written"),
            Self::Db(_) => write!(f, "database error"),
        }
    }
}

impl std::error::Error for ExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(error) => Some(error),
            _ => None,
        }
    }
}

impl From<DbError> for ExportError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}
