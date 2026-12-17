//! Validated input types for settings commands.
//!
//! The command layer deserializes `camelCase` JSON into these types; the
//! settings layer validates and persists them.

use serde::Deserialize;

use crate::db::models::IdentitySettings;

/// Editable ASR fields. An empty `api_key` means "keep the stored key".
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrSettingsInput {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_api_key: bool,
    #[serde(default)]
    pub consent: bool,
}

/// Editable folder export preferences.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSettingsInput {
    #[serde(default)]
    pub dir: Option<String>,
    #[serde(default)]
    pub auto: bool,
    #[serde(default)]
    pub locale: String,
}

/// Editable identity thresholds.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentitySettingsInput {
    pub score_auto: f64,
    pub margin_auto: f64,
    pub score_review: f64,
    pub min_speech_auto_ms: i64,
    pub min_speech_profile_ms: i64,
    pub min_speech_match_ms: i64,
    pub quality_profile_min: f64,
    pub quality_auto_min: f64,
    pub max_profiles_per_person: i64,
    pub top_candidates: i64,
}

impl From<IdentitySettingsInput> for IdentitySettings {
    fn from(input: IdentitySettingsInput) -> Self {
        Self {
            score_auto: input.score_auto,
            margin_auto: input.margin_auto,
            score_review: input.score_review,
            min_speech_auto_ms: input.min_speech_auto_ms,
            min_speech_profile_ms: input.min_speech_profile_ms,
            min_speech_match_ms: input.min_speech_match_ms,
            quality_profile_min: input.quality_profile_min,
            quality_auto_min: input.quality_auto_min,
            max_profiles_per_person: input.max_profiles_per_person,
            top_candidates: input.top_candidates,
        }
    }
}
