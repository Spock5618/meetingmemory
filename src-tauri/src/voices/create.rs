//! Creation, lazy backfill and lifecycle of voice examples.
//!
//! All operations are best-effort at the pipeline boundary: a failed slice or
//! manifest write never changes the meeting status. Errors bubble up here so
//! the caller can log a stable code without paths or PII.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::db::Database;
use crate::db::codec::validate_meeting_id;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::MeetingsRepo;
use crate::db::models::{MeetingSpeaker, SpeakerStatus};

use super::error::{VoiceExamplesError, VoiceExamplesResult};
use super::manifest::{
    MANIFEST_VERSION, VoiceExample, VoiceExampleCategory, VoiceExamplesManifest, new_example_id,
};
use super::select::{Candidate, best_candidates};
use super::wav::slice_wav;
use super::{
    ensure_person_dir, example_path, load_manifest, person_dir, remove_person_dir, save_manifest,
    validate_person_id, voices_root,
};

/// Create or refresh examples of one processed meeting for every linked person.
///
/// Called by the pipeline after alignment and before `ready`. Old examples
/// sourced from this meeting are replaced only when at least one new fragment
/// was written; on failure the old examples stay.
pub fn create_for_meeting(
    db: &Database,
    base_dir: &Path,
    meeting_id: &str,
    at: &str,
    audio: &Path,
) -> VoiceExamplesResult<usize> {
    validate_meeting_id(meeting_id).map_err(|_| VoiceExamplesError::InvalidMeetingId)?;

    let all = db.with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, meeting_id))?;
    let live: Vec<MeetingSpeaker> = all
        .into_iter()
        .filter(|cluster| cluster.status != SpeakerStatus::Superseded)
        .collect();

    let mut by_person: BTreeMap<String, Vec<MeetingSpeaker>> = BTreeMap::new();
    for cluster in &live {
        if let Some(person_id) = cluster.person_id.as_deref() {
            by_person
                .entry(person_id.to_string())
                .or_default()
                .push(cluster.clone());
        }
    }

    let mut written = 0;
    for (person_id, clusters) in by_person {
        if validate_person_id(&person_id).is_err() {
            continue;
        }
        let candidates = best_candidates(&clusters, &live);
        if candidates.is_empty() {
            continue;
        }
        let current = load_manifest(base_dir, &person_id).unwrap_or_default();
        let old_same_meeting: Vec<VoiceExample> = current
            .examples
            .iter()
            .filter(|example| example.source_meeting_id == meeting_id)
            .cloned()
            .collect();
        let mut next = VoiceExamplesManifest {
            version: MANIFEST_VERSION,
            examples: current
                .examples
                .iter()
                .filter(|example| example.source_meeting_id != meeting_id)
                .cloned()
                .collect(),
        };

        let mut wrote_for_person = false;
        for candidate in candidates {
            if let Some(existing) = next.example_for(candidate.category)
                && !should_replace(&candidate, existing, &next)
            {
                continue;
            }
            match write_example(base_dir, &person_id, &candidate, at, audio) {
                Ok(example) => {
                    next.put(example);
                    wrote_for_person = true;
                    written += 1;
                }
                Err(_) => {
                    // Keep the old example of this category; the pipeline must
                    // not fail because a slice could not be written.
                    continue;
                }
            }
        }

        if !wrote_for_person {
            continue;
        }
        save_manifest(base_dir, &person_id, &next)?;
        for old in old_same_meeting {
            if !next.examples.iter().any(|example| example.id == old.id) {
                remove_example_file(base_dir, &person_id, &old);
            }
        }
    }
    Ok(written)
}

/// Idempotently fill categories that have no example yet from meetings whose
/// normalized audio still exists. Meetings without audio are skipped.
pub fn ensure_for_person(
    db: &Database,
    base_dir: &Path,
    person_id: &str,
    at: &str,
) -> VoiceExamplesResult<usize> {
    validate_person_id(person_id)?;
    let clusters =
        db.with_conn(|conn| MeetingSpeakersRepo::list_by_person(conn, person_id, false))?;
    if clusters.is_empty() {
        return Ok(0);
    }

    let mut manifest = load_manifest(base_dir, person_id).unwrap_or_default();
    let mut missing: BTreeSet<VoiceExampleCategory> = [
        VoiceExampleCategory::Excellent,
        VoiceExampleCategory::Good,
        VoiceExampleCategory::Poor,
    ]
    .into_iter()
    .filter(|category| manifest.example_for(*category).is_none())
    .collect();
    if missing.is_empty() {
        return Ok(0);
    }

    let mut by_meeting: BTreeMap<String, Vec<MeetingSpeaker>> = BTreeMap::new();
    for cluster in clusters {
        by_meeting
            .entry(cluster.meeting_id.clone())
            .or_default()
            .push(cluster);
    }

    let mut candidates: Vec<(Candidate, PathBuf)> = Vec::new();
    for (meeting_id, person_clusters) in by_meeting {
        let Some(audio) = meeting_audio(db, &meeting_id)? else {
            continue;
        };
        let all = db.with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, &meeting_id))?;
        let live: Vec<MeetingSpeaker> = all
            .into_iter()
            .filter(|cluster| cluster.status != SpeakerStatus::Superseded)
            .collect();
        for candidate in best_candidates(&person_clusters, &live) {
            if missing.contains(&candidate.category) {
                candidates.push((candidate, audio.clone()));
            }
        }
    }

    let mut written = 0;
    for category in [
        VoiceExampleCategory::Excellent,
        VoiceExampleCategory::Good,
        VoiceExampleCategory::Poor,
    ] {
        if !missing.contains(&category) {
            continue;
        }
        let mut pool: Vec<&(Candidate, PathBuf)> = candidates
            .iter()
            .filter(|(candidate, _)| candidate.category == category)
            .collect();
        pool.sort_by(|left, right| {
            let left_novel = profile_is_novel(&left.0.profile_id, &manifest, None);
            let right_novel = profile_is_novel(&right.0.profile_id, &manifest, None);
            right_novel
                .cmp(&left_novel)
                .then_with(|| right.0.quality.total_cmp(&left.0.quality))
                .then_with(|| right.0.duration_ms().cmp(&left.0.duration_ms()))
                .then_with(|| left.0.cluster_id.cmp(&right.0.cluster_id))
        });
        for (candidate, audio) in pool {
            if let Ok(example) = write_example(base_dir, person_id, candidate, at, audio) {
                manifest.put(example);
                missing.remove(&category);
                written += 1;
                break;
            }
        }
    }

    if written > 0 {
        save_manifest(base_dir, person_id, &manifest)?;
    }
    Ok(written)
}

/// Drop examples whose source cluster was superseded or relinked by a manual
/// merge/split/unmatch. Other meetings and the person stay untouched.
pub fn prune_meeting_clusters(
    db: &Database,
    base_dir: &Path,
    meeting_id: &str,
) -> VoiceExamplesResult<usize> {
    validate_meeting_id(meeting_id).map_err(|_| VoiceExamplesError::InvalidMeetingId)?;
    let all = db.with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, meeting_id))?;
    let live: BTreeSet<String> = all
        .into_iter()
        .filter(|cluster| cluster.status != SpeakerStatus::Superseded)
        .map(|cluster| cluster.id)
        .collect();

    let root = voices_root(base_dir);
    let entries = match fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error.into()),
    };

    let mut removed = 0;
    for entry in entries {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if validate_person_id(&name).is_err() {
            continue;
        }
        let metadata = match fs::symlink_metadata(entry.path()) {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
            continue;
        }
        let Ok(mut manifest) = load_manifest(base_dir, &name) else {
            continue;
        };
        let before = manifest.examples.len();
        let obsolete: Vec<VoiceExample> = manifest
            .examples
            .iter()
            .filter(|example| {
                example.source_meeting_id == meeting_id
                    && !live.contains(&example.source_cluster_id)
            })
            .cloned()
            .collect();
        if obsolete.is_empty() {
            continue;
        }
        for example in &obsolete {
            manifest.remove(&example.id);
        }
        if save_manifest(base_dir, &name, &manifest).is_ok() {
            removed += before - manifest.examples.len();
            for example in obsolete {
                remove_example_file(base_dir, &name, &example);
            }
        }
    }
    Ok(removed)
}

/// Move examples from the merged-away person to the target and enforce the
/// one-example-per-category limit. The source directory is removed.
pub fn merge_people_dirs(
    base_dir: &Path,
    source_person_id: &str,
    target_person_id: &str,
) -> VoiceExamplesResult<usize> {
    validate_person_id(source_person_id)?;
    validate_person_id(target_person_id)?;

    let source_manifest = match load_manifest(base_dir, source_person_id) {
        Ok(manifest) => manifest,
        Err(_) => {
            let _ = remove_person_dir(base_dir, source_person_id);
            return Ok(0);
        }
    };
    let target_manifest = load_manifest(base_dir, target_person_id).unwrap_or_default();

    let target_dir = person_dir(base_dir, target_person_id)?;
    ensure_person_dir(&target_dir)?;

    let mut merged: Vec<VoiceExample> = target_manifest.examples;
    for example in source_manifest.examples {
        if let Some(path) = example_path(base_dir, source_person_id, &example)
            .ok()
            .flatten()
        {
            let destination = target_dir.join(example.file_name());
            if destination.parent() != Some(target_dir.as_path()) {
                continue;
            }
            if fs::rename(&path, &destination).is_err() {
                if fs::copy(&path, &destination).is_err() {
                    continue;
                }
                let _ = fs::remove_file(&path);
            }
            merged.push(example);
        }
    }

    // One example per category: quality first, then duration, then ID.
    let mut by_category: BTreeMap<VoiceExampleCategory, VoiceExample> = BTreeMap::new();
    for example in merged {
        by_category
            .entry(example.category)
            .and_modify(|current| {
                if example.quality.total_cmp(&current.quality).is_gt()
                    || (example.quality == current.quality
                        && example.duration_ms > current.duration_ms)
                {
                    *current = example.clone();
                }
            })
            .or_insert(example);
    }
    let kept: Vec<VoiceExample> = by_category.into_values().collect();
    let kept_ids: BTreeSet<&str> = kept.iter().map(|example| example.id.as_str()).collect();

    // Remove moved files that lost the category comparison.
    if let Ok(entries) = fs::read_dir(&target_dir) {
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let Some(stem) = name.strip_suffix(".wav") else {
                continue;
            };
            if stem.starts_with("vex_") && !kept_ids.contains(stem) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    let manifest = VoiceExamplesManifest {
        version: MANIFEST_VERSION,
        examples: kept,
    };
    save_manifest(base_dir, target_person_id, &manifest)?;
    let _ = remove_person_dir(base_dir, source_person_id);
    Ok(manifest.examples.len())
}

/// Whether a candidate should replace the current example of its category.
///
/// Priority: a source profile that no other example covers, then higher
/// `quality`, then a longer fragment. The source meeting is already excluded
/// by the caller when a meeting is being refreshed.
pub(super) fn should_replace(
    candidate: &Candidate,
    current: &VoiceExample,
    manifest: &VoiceExamplesManifest,
) -> bool {
    let candidate_novel =
        profile_is_novel(&candidate.profile_id, manifest, Some(current.id.as_str()));
    let current_novel = profile_is_novel(
        &current.source_profile_id,
        manifest,
        Some(current.id.as_str()),
    );
    candidate_novel
        .cmp(&current_novel)
        .then_with(|| candidate.quality.total_cmp(&current.quality))
        .then_with(|| candidate.duration_ms().cmp(&current.duration_ms))
        .is_gt()
}

fn profile_is_novel(
    profile_id: &Option<String>,
    manifest: &VoiceExamplesManifest,
    exclude_id: Option<&str>,
) -> bool {
    !manifest
        .profile_ids(exclude_id)
        .iter()
        .any(|existing| existing == profile_id)
}

fn write_example(
    base_dir: &Path,
    person_id: &str,
    candidate: &Candidate,
    at: &str,
    audio: &Path,
) -> VoiceExamplesResult<VoiceExample> {
    let dir = person_dir(base_dir, person_id)?;
    ensure_person_dir(&dir)?;
    let id = new_example_id();
    let temporary = dir.join(format!("{id}.wav.part"));
    slice_wav(audio, candidate.start_ms, candidate.end_ms, &temporary)?;
    let destination = dir.join(format!("{id}.wav"));
    if let Err(error) = fs::rename(&temporary, &destination) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    let example = VoiceExample {
        id,
        category: candidate.category,
        file: String::new(),
        source_meeting_id: candidate.meeting_id.clone(),
        source_cluster_id: candidate.cluster_id.clone(),
        source_profile_id: candidate.profile_id.clone(),
        model: candidate.model.clone(),
        model_version: candidate.model_version.clone(),
        quality: candidate.quality,
        duration_ms: candidate.duration_ms(),
        created_at: at.to_string(),
    };
    let example = VoiceExample {
        file: example.file_name(),
        ..example
    };
    if !example.is_safe() {
        let _ = fs::remove_file(&destination);
        return Err(VoiceExamplesError::InvalidManifest);
    }
    Ok(example)
}

fn remove_example_file(base_dir: &Path, person_id: &str, example: &VoiceExample) {
    if let Ok(Some(path)) = example_path(base_dir, person_id, example) {
        let _ = fs::remove_file(path);
    }
}

fn meeting_audio(db: &Database, meeting_id: &str) -> VoiceExamplesResult<Option<PathBuf>> {
    let meeting = db.with_conn(|conn| MeetingsRepo::get(conn, meeting_id))?;
    let Some(path) = meeting.and_then(|meeting| meeting.audio_path) else {
        return Ok(None);
    };
    let path = PathBuf::from(path);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() && !metadata.file_type().is_symlink() => {
            Ok(Some(path))
        }
        _ => Ok(None),
    }
}
