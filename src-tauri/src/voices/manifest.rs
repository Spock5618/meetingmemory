//! Versioned JSON manifest for a person's voice examples.

use serde::{Deserialize, Serialize};

/// Current manifest format. A future format adds a version instead of editing
/// this one in place.
pub const MANIFEST_VERSION: u32 = 1;

/// Perceptual quality bucket derived from the cluster's `quality` (mean
/// cosine), not chosen by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceExampleCategory {
    Excellent,
    Good,
    Poor,
}

impl VoiceExampleCategory {
    /// Manifest order: the best category first.
    pub const fn order(self) -> u8 {
        match self {
            Self::Excellent => 0,
            Self::Good => 1,
            Self::Poor => 2,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Excellent => "excellent",
            Self::Good => "good",
            Self::Poor => "poor",
        }
    }
}

/// One stored example. It illustrates the voice but does not replace a voice
/// profile: embeddings stay in `voice_profiles`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceExample {
    /// `vex_<hex>`; also the WAV file stem.
    pub id: String,
    pub category: VoiceExampleCategory,
    /// Relative file name inside the person directory, always `<id>.wav`.
    pub file: String,
    pub source_meeting_id: String,
    pub source_cluster_id: String,
    pub source_profile_id: Option<String>,
    pub model: String,
    pub model_version: String,
    pub quality: f64,
    pub duration_ms: i64,
    pub created_at: String,
    /// Source range inside the meeting. `None` for examples written before
    /// UX-003; such examples are refreshed once when audio is available.
    #[serde(default)]
    pub source_start_ms: Option<i64>,
    #[serde(default)]
    pub source_end_ms: Option<i64>,
}

impl VoiceExample {
    /// Structural validation used on load and before every write. Anything
    /// that could escape the person directory is rejected.
    pub fn is_safe(&self) -> bool {
        valid_example_id(&self.id)
            && self.file == format!("{}.wav", self.id)
            && super::valid_meeting_id(&self.source_meeting_id)
            && valid_cluster_id(&self.source_cluster_id)
            && self
                .source_profile_id
                .as_deref()
                .is_none_or(valid_profile_id)
            && !self.model.trim().is_empty()
            && !self.model_version.trim().is_empty()
            && self.quality.is_finite()
            && (0.0..=1.0).contains(&self.quality)
            && (super::EXAMPLE_MIN_MS..=super::EXAMPLE_MAX_MS).contains(&self.duration_ms)
            && !self.created_at.trim().is_empty()
            && match (self.source_start_ms, self.source_end_ms) {
                (None, None) => true,
                (Some(start), Some(end)) => {
                    start >= 0 && end > start && end - start == self.duration_ms
                }
                _ => false,
            }
    }

    /// Local playback file name; always derived from the validated ID.
    pub fn file_name(&self) -> String {
        format!("{}.wav", self.id)
    }
}

/// Versioned list stored in `manifest.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceExamplesManifest {
    pub version: u32,
    #[serde(default)]
    pub examples: Vec<VoiceExample>,
}

impl Default for VoiceExamplesManifest {
    fn default() -> Self {
        Self {
            version: MANIFEST_VERSION,
            examples: Vec::new(),
        }
    }
}

impl VoiceExamplesManifest {
    pub fn example_for(&self, category: VoiceExampleCategory) -> Option<&VoiceExample> {
        self.examples
            .iter()
            .find(|example| example.category == category)
    }

    pub fn remove(&mut self, id: &str) -> Option<VoiceExample> {
        let index = self.examples.iter().position(|example| example.id == id)?;
        Some(self.examples.remove(index))
    }

    /// Replace one category with a candidate, returning the previous example.
    pub fn put(&mut self, example: VoiceExample) -> Option<VoiceExample> {
        let previous = self
            .examples
            .iter()
            .position(|current| current.category == example.category)
            .map(|index| self.examples.remove(index));
        self.examples.push(example);
        self.examples
            .sort_by_key(|example| example.category.order());
        previous
    }

    pub fn profile_ids(&self, exclude_id: Option<&str>) -> Vec<Option<String>> {
        self.examples
            .iter()
            .filter(|example| Some(example.id.as_str()) != exclude_id)
            .map(|example| example.source_profile_id.clone())
            .collect()
    }
}

pub fn new_example_id() -> String {
    format!("vex_{}", uuid::Uuid::new_v4().simple())
}

fn valid_example_id(value: &str) -> bool {
    let Some(hex) = value.strip_prefix("vex_") else {
        return false;
    };
    hex.len() == 32 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_cluster_id(value: &str) -> bool {
    match value.strip_prefix("ms_") {
        Some(digits) => digits.len() >= 4 && digits.bytes().all(|byte| byte.is_ascii_digit()),
        None => false,
    }
}

fn valid_profile_id(value: &str) -> bool {
    match value.strip_prefix("vp_") {
        Some(digits) => digits.len() >= 4 && digits.bytes().all(|byte| byte.is_ascii_digit()),
        None => false,
    }
}
