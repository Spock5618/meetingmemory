pub(crate) mod apply;
pub mod clusters;
pub mod error;
pub mod manual;
pub mod matching;
pub mod math;
pub mod migration;
pub mod people;
pub mod registry;

#[cfg(test)]
mod tests;

pub use clusters::{
    MAX_MERGE_CLUSTERS, MAX_SPLIT_CLUSTERS, MIN_SPLIT_RANGE_MS, MergeClustersOutcome, SplitOutcome,
    SplitPlan, UnmatchOutcome, apply_split, merge_clusters, prepare_split, unmatch_cluster,
};
pub use error::{IdentityError, IdentityResult};
pub use matching::{Candidate, MatchDecision, MatchReason, MatchResult, match_cluster};
pub use registry::{RegistrationSummary, reconcile_unknown_clusters, register_diarization};
