pub mod error;
pub mod manual;
pub mod matching;
pub mod math;
pub mod people;
pub mod registry;

#[cfg(test)]
mod tests;

pub use error::{IdentityError, IdentityResult};
pub use matching::{Candidate, MatchDecision, MatchReason, MatchResult, match_cluster};
pub use registry::{RegistrationSummary, register_diarization};
