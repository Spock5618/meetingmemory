//! Explicit embedding-model migration.
//!
//! Changing `active_model` is never silent: the registry owner must preview the
//! operation, and the migration marks old profiles stale, recomputes what it
//! can from retained audio, and records every step in the append-only history.
//! `segments` and `meeting_speakers` are never rewritten.

use std::path::Path;

use rusqlite::Connection;
use serde_json::json;
use thiserror::Error;

use crate::db::Database;
use crate::db::DbError;
use crate::db::history::HistoryRepo;
use crate::db::jobs::JobsRepo;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::MeetingsRepo;
use crate::db::models::{
    EmbeddingModel, HistoryAction, HistoryActor, MeetingSpeaker, ProfileStatus,
    SpeakerLinkEventDraft, SpeakerStatus, TimeRange, VoiceProfile,
};
use crate::db::profiles::VoiceProfilesRepo;
use crate::db::settings::SettingsRepo;
use crate::diarize::{Diarizer, RangeEmbedding};

/// Errors of the migration workflow. Messages never contain embeddings or
/// paths.
#[derive(Debug, Error)]
pub enum MigrationError {
    #[error("the target model is already active")]
    AlreadyActive,
    #[error("processing is active or another migration is running")]
    Busy,
    #[error("the target model is unavailable")]
    TargetUnavailable,
    #[error("the target model is not installed")]
    TargetNotInstalled,
    #[error("the target model is incompatible")]
    Incompatible,
    #[error("embedding inference failed")]
    Inference,
    #[error("invalid migration input")]
    InvalidInput,
    #[error(transparent)]
    Db(#[from] DbError),
}

/// Minimum interface needed to recompute profile embeddings. `Diarizer`
/// implements it; tests use a deterministic synthetic implementation.
pub trait EmbeddingRecomputer {
    fn embedding_dim(&self) -> usize;
    fn embed_ranges(
        &self,
        wav: &Path,
        ranges: &[Vec<TimeRange>],
    ) -> Result<Vec<RangeEmbedding>, String>;
}

impl EmbeddingRecomputer for Diarizer {
    fn embedding_dim(&self) -> usize {
        Diarizer::embedding_dim(self).unwrap_or(0)
    }

    fn embed_ranges(
        &self,
        wav: &Path,
        ranges: &[Vec<TimeRange>],
    ) -> Result<Vec<RangeEmbedding>, String> {
        Diarizer::embed_ranges(self, wav, ranges).map_err(|_| "inference failed".to_string())
    }
}

/// Safe preview shown before a migration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationPreview {
    pub from: Option<EmbeddingModel>,
    pub to: EmbeddingModel,
    pub stale: i64,
    pub reembeddable: i64,
    pub without_audio: i64,
    pub active_jobs: i64,
}

/// Result of one migration run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    pub from: Option<EmbeddingModel>,
    pub to: EmbeddingModel,
    pub stale: i64,
    pub reembedded: i64,
    pub archived: i64,
    pub skipped: i64,
    pub failed: i64,
}

struct SourceInfo {
    cluster: MeetingSpeaker,
    audio_path: Option<String>,
}

impl SourceInfo {
    fn audio_available(&self) -> bool {
        self.audio_path
            .as_deref()
            .is_some_and(|path| Path::new(path).is_file())
    }
}

/// Preview what a migration to `target` would do.
pub fn preview(db: &Database, target: &EmbeddingModel) -> Result<MigrationPreview, MigrationError> {
    Ok(db.with_conn(|conn| preview_in(conn, target))?)
}

/// Mark the target active and recompute stale profiles from retained audio.
pub fn migrate(
    db: &Database,
    embedder: &dyn EmbeddingRecomputer,
    target: &EmbeddingModel,
    archive_missing_audio: bool,
    now: &str,
) -> Result<MigrationReport, MigrationError> {
    if now.trim().is_empty() {
        return Err(MigrationError::InvalidInput);
    }
    let expected = usize::try_from(target.dim).map_err(|_| MigrationError::Incompatible)?;
    if embedder.embedding_dim() != expected {
        return Err(MigrationError::Incompatible);
    }
    db.with_conn(|conn| {
        Ok(migrate_in(
            conn,
            embedder,
            target,
            archive_missing_audio,
            now,
        ))
    })?
}

fn preview_in(conn: &Connection, target: &EmbeddingModel) -> Result<MigrationPreview, DbError> {
    let from = SettingsRepo::active_model(conn)?;
    let profiles = VoiceProfilesRepo::list_all(conn)?;
    let mut stale = 0;
    let mut reembeddable = 0;
    let mut without_audio = 0;
    for profile in profiles
        .iter()
        .filter(|profile| profile.status != ProfileStatus::Rejected)
        .filter(|profile| !matches_target(profile, target))
    {
        if profile.status == ProfileStatus::Active || profile.status == ProfileStatus::Stale {
            stale += 1;
        }
        match source_info(conn, profile)? {
            Some(info) if info.audio_available() => reembeddable += 1,
            _ => without_audio += 1,
        }
    }
    Ok(MigrationPreview {
        from,
        to: target.clone(),
        stale,
        reembeddable,
        without_audio,
        active_jobs: JobsRepo::count_active(conn)?,
    })
}

fn migrate_in(
    conn: &mut Connection,
    embedder: &dyn EmbeddingRecomputer,
    target: &EmbeddingModel,
    archive_missing_audio: bool,
    now: &str,
) -> Result<MigrationReport, MigrationError> {
    let preview = preview_in(conn, target)?;
    if preview.active_jobs > 0 {
        return Err(MigrationError::Busy);
    }
    let from = preview.from.clone();
    let expected = usize::try_from(target.dim).map_err(|_| MigrationError::Incompatible)?;
    if from.as_ref() == Some(target) && preview.stale == 0 {
        return Err(MigrationError::AlreadyActive);
    }

    let profiles = VoiceProfilesRepo::list_all(conn)?;
    let stale_candidates: Vec<VoiceProfile> = profiles
        .into_iter()
        .filter(|profile| profile.status != ProfileStatus::Rejected)
        .filter(|profile| !matches_target(profile, target))
        .collect();

    let tx = conn.transaction().map_err(DbError::from)?;
    SettingsRepo::set_active_model_in(&tx, Some(target))?;
    for profile in &stale_candidates {
        if profile.status == ProfileStatus::Active {
            VoiceProfilesRepo::set_status(&tx, &profile.id, ProfileStatus::Stale, None)?;
            let source = HistoryRepo::profile_source(&tx, &profile.id)?;
            HistoryRepo::append(
                &tx,
                &SpeakerLinkEventDraft {
                    at: now.to_string(),
                    action: HistoryAction::ProfileStale,
                    actor: HistoryActor::Migration,
                    meeting_speaker_id: source
                        .as_ref()
                        .and_then(|source| source.meeting_speaker_id.clone()),
                    person_id: Some(profile.person_id.clone()),
                    payload: json!({
                        "profile_id": profile.id,
                        "from": {
                            "model": profile.model,
                            "version": profile.model_version,
                            "dim": profile.dim,
                        },
                        "to": {
                            "model": target.model,
                            "version": target.version,
                            "dim": target.dim,
                        },
                    }),
                },
            )?;
        }
    }
    HistoryRepo::append(
        &tx,
        &SpeakerLinkEventDraft {
            at: now.to_string(),
            action: HistoryAction::ModelMigration,
            actor: HistoryActor::Migration,
            meeting_speaker_id: None,
            person_id: None,
            payload: json!({
                "phase": "begin",
                "from": from.as_ref().map(model_json),
                "to": model_json(target),
                "stale": preview.stale,
            }),
        },
    )?;
    tx.commit().map_err(DbError::from)?;

    let mut report = MigrationReport {
        from: from.clone(),
        to: target.clone(),
        stale: preview.stale,
        reembedded: 0,
        archived: 0,
        skipped: 0,
        failed: 0,
    };

    let stale_profiles: Vec<VoiceProfile> = VoiceProfilesRepo::list_all(conn)?
        .into_iter()
        .filter(|profile| profile.status == ProfileStatus::Stale)
        .collect();

    for profile in stale_profiles {
        if matches_target(&profile, target) {
            VoiceProfilesRepo::set_status(conn, &profile.id, ProfileStatus::Active, None)?;
            report.reembedded += 1;
            continue;
        }
        let source = match source_info(conn, &profile)? {
            Some(source) if source.cluster.status != SpeakerStatus::Superseded => source,
            _ => {
                report.skipped += 1;
                continue;
            }
        };

        if !source.audio_available() {
            if archive_missing_audio {
                VoiceProfilesRepo::set_status(
                    conn,
                    &profile.id,
                    ProfileStatus::Rejected,
                    Some(now),
                )?;
                HistoryRepo::append(
                    conn,
                    &SpeakerLinkEventDraft {
                        at: now.to_string(),
                        action: HistoryAction::ProfileReject,
                        actor: HistoryActor::Migration,
                        meeting_speaker_id: Some(source.cluster.id.clone()),
                        person_id: Some(profile.person_id.clone()),
                        payload: json!({
                            "profile_id": profile.id,
                            "reason": "audio_deleted",
                        }),
                    },
                )?;
                report.archived += 1;
            } else {
                report.skipped += 1;
            }
            continue;
        }

        let wav = Path::new(source.audio_path.as_deref().unwrap_or_default());
        let ranges = vec![source.cluster.turns.clone()];
        let embeddings = match embedder.embed_ranges(wav, &ranges) {
            Ok(embeddings) => embeddings,
            Err(_) => {
                report.failed += 1;
                continue;
            }
        };
        let Some(embedding) = embeddings.into_iter().next() else {
            report.failed += 1;
            continue;
        };
        if embedding.dim != expected {
            report.failed += 1;
            continue;
        }
        VoiceProfilesRepo::reembed(
            conn,
            &profile.id,
            &embedding.embedding,
            &target.model,
            &target.version,
            source.cluster.speech_ms,
            embedding.samples,
            embedding.quality,
        )?;
        HistoryRepo::append(
            conn,
            &SpeakerLinkEventDraft {
                at: now.to_string(),
                action: HistoryAction::ModelMigration,
                actor: HistoryActor::Migration,
                meeting_speaker_id: Some(source.cluster.id.clone()),
                person_id: Some(profile.person_id.clone()),
                payload: json!({
                    "phase": "profile",
                    "profile_id": profile.id,
                    "from": {
                        "model": profile.model,
                        "version": profile.model_version,
                        "dim": profile.dim,
                    },
                    "to": model_json(target),
                    "speech_ms": source.cluster.speech_ms,
                    "samples": embedding.samples,
                    "quality": embedding.quality,
                }),
            },
        )?;
        report.reembedded += 1;
    }

    HistoryRepo::append(
        conn,
        &SpeakerLinkEventDraft {
            at: now.to_string(),
            action: HistoryAction::ModelMigration,
            actor: HistoryActor::Migration,
            meeting_speaker_id: None,
            person_id: None,
            payload: json!({
                "phase": "end",
                "from": from.map(|model| model_json(&model)),
                "to": model_json(target),
                "stale": report.stale,
                "reembedded": report.reembedded,
                "archived": report.archived,
                "skipped": report.skipped,
                "failed": report.failed,
            }),
        },
    )?;

    Ok(report)
}

fn source_info(conn: &Connection, profile: &VoiceProfile) -> Result<Option<SourceInfo>, DbError> {
    let Some(source) = HistoryRepo::profile_source(conn, &profile.id)? else {
        return Ok(None);
    };
    let Some(cluster_id) = source.meeting_speaker_id else {
        return Ok(None);
    };
    let Some(cluster) = MeetingSpeakersRepo::get(conn, &cluster_id)? else {
        return Ok(None);
    };
    let Some(meeting) = MeetingsRepo::get(conn, &cluster.meeting_id)? else {
        return Ok(None);
    };
    Ok(Some(SourceInfo {
        cluster,
        audio_path: meeting.audio_path,
    }))
}

fn matches_target(profile: &VoiceProfile, target: &EmbeddingModel) -> bool {
    profile.model == target.model
        && profile.model_version == target.version
        && profile.dim == target.dim
}

fn model_json(model: &EmbeddingModel) -> serde_json::Value {
    json!({
        "model": model.model,
        "version": model.version,
        "dim": model.dim,
    })
}

#[cfg(test)]
mod tests;
