//! Catalog diagnostics and explicit repairs; original media is never moved or deleted.
//!
//! Mirrors the reference `health` feature: bounded issue pages for missing files,
//! unfinished operations, session preview failures and incomplete metadata, a
//! bounded filesystem verification pass and confirmed relinking that keeps the
//! original catalog identity and annotations.

mod queries;
mod relinking;
mod verification;

use std::{
    collections::BTreeSet,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use nexa_platform::config::Paths;

pub use queries::{HealthPage, Issue};
pub use relinking::Proposal;
pub use verification::verify;

/// Session-only preview failure for the preview diagnostics category.
#[derive(Clone, serde::Serialize)]
pub(crate) struct PreviewFailure {
    id: i64,
    path: String,
    reason: String,
    attempt: u64,
}

/// Unpersisted diagnostics that the reference keeps in its health state.
#[derive(Clone, Default)]
pub struct Diagnostics {
    previews: Vec<PreviewFailure>,
    roots: BTreeSet<String>,
    next_attempt: u64,
    sync_error: Option<String>,
}

impl Diagnostics {
    pub fn record_preview(&mut self, id: i64, path: String, reason: String) {
        let attempt = self.next_attempt;
        self.next_attempt = self.next_attempt.wrapping_add(1);

        if let Some(entry) = self.previews.iter_mut().find(|entry| entry.id == id) {
            entry.path = path;
            entry.reason = reason;
            entry.attempt = attempt;

            return;
        }

        self.previews.push(PreviewFailure {
            id,
            path,
            reason,
            attempt,
        });

        if self.previews.len() > 1024 {
            let oldest = self
                .previews
                .iter()
                .min_by_key(|entry| entry.attempt)
                .map(|entry| entry.id);

            if let Some(oldest) = oldest {
                self.previews.retain(|entry| entry.id != oldest);
            }
        }
    }

    pub fn clear_preview(&mut self, id: i64) {
        self.previews.retain(|entry| entry.id != id);
    }

    pub fn set_roots(&mut self, roots: BTreeSet<String>) {
        self.roots = roots;
    }

    pub fn set_sync_error(&mut self, error: Option<String>) {
        self.sync_error = error;
    }

    pub fn browse(
        &self,
        paths: &Paths,
        category: &str,
        offset: usize,
    ) -> Result<HealthPage, String> {
        let previews = serde_json::to_string(&self.previews).map_err(|error| error.to_string())?;
        let roots = self.roots.iter().cloned().collect::<Vec<_>>();

        queries::browse(
            paths,
            category,
            offset,
            &previews,
            &roots,
            self.sync_error.as_deref(),
        )
    }
}

pub fn inspect(
    paths: &Paths,
    config: &nexa_platform::config::Config,
    id: i64,
    path: &Path,
) -> Result<Proposal, String> {
    relinking::inspect(paths, config, id, path)
}

pub fn confirm(
    paths: &Paths,
    config: &nexa_platform::config::Config,
    id: i64,
    path: &Path,
    token: &str,
) -> Result<(), String> {
    relinking::confirm(paths, config, id, path, token)
}

/// Re-reads technical properties for several rows. One unreadable or removed
/// file does not stop the others; returns how many could not be processed.
pub fn refresh_metadata_batch(paths: &Paths, ids: &[i64]) -> usize {
    let mut failed = 0;

    for &id in ids {
        if let Err(error) = refresh_metadata(paths, id) {
            tracing::warn!(
                operation = "health_metadata_batch",
                reason = %error,
                "Technical metadata could not be read again"
            );
            failed += 1;
        }
    }

    tracing::info!(
        operation = "health_metadata_batch",
        files = ids.len(),
        failed,
        "Technical metadata batch finished"
    );

    failed
}

/// Reads technical properties again for one catalog row.
pub fn refresh_metadata(paths: &Paths, id: i64) -> Result<(), String> {
    let (root, relative, kind) = {
        let connection = nexa_catalog::catalog_db::open_read(paths)?;
        connection
            .query_row(
                concat!(
                    "SELECT s.root_path,m.relative_path,m.kind FROM media m ",
                    "JOIN sources s ON s.id=m.source_id WHERE m.id=?",
                ),
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .map_err(|error| error.to_string())?
    };
    let root = Path::new(&root).to_path_buf();
    let path = crate::disk_sync::relative(&root, &relative, false)?;
    let metadata = crate::indexing::query_metadata(
        &path,
        if kind == "video" {
            nexa_media::media_metadata::MediaKind::Video
        } else {
            nexa_media::media_metadata::MediaKind::Image
        },
    )
    .ok();
    let revision = crate::disk_sync::revision(&path)?;
    let state = if metadata.is_some() {
        "ready"
    } else {
        "failed"
    };
    let now = now_ms();
    let mut connection = nexa_catalog::catalog_db::open_write(paths)?;
    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    transaction
        .execute(
            concat!(
                "UPDATE media SET width=?,height=?,file_revision=?,metadata_version=?, ",
                "metadata_state=?,updated_at=? WHERE id=?",
            ),
            rusqlite::params![
                metadata
                    .as_ref()
                    .and_then(|value| value.width)
                    .map(i64::from),
                metadata
                    .as_ref()
                    .and_then(|value| value.height)
                    .map(i64::from),
                revision,
                crate::indexing::EXTRACTOR_VERSION,
                state,
                now,
                id
            ],
        )
        .map_err(|error| error.to_string())?;

    if kind == "video" {
        let metadata = metadata.unwrap_or_default();
        transaction
            .execute(
                concat!(
                    "INSERT INTO video_metadata(media_id,duration_ms,fps_num,fps_den,codec,bitrate_bps) ",
                    "VALUES(?,?,?,?,?,?) ON CONFLICT(media_id) DO UPDATE SET ",
                    "duration_ms=excluded.duration_ms,fps_num=excluded.fps_num,",
                    "fps_den=excluded.fps_den,codec=excluded.codec,bitrate_bps=excluded.bitrate_bps",
                ),
                rusqlite::params![
                    id,
                    metadata
                        .duration_ms
                        .and_then(|value| i64::try_from(value).ok()),
                    metadata.frame_rate.map(|rate| rate.numerator),
                    metadata.frame_rate.map(|rate| rate.denominator),
                    metadata.codec,
                    metadata.bitrate_bps
                ],
            )
            .map_err(|error| error.to_string())?;
    }

    transaction.commit().map_err(|error| error.to_string())?;

    if state == "failed" {
        return Err(nexa_util::i18n::text("Технические метаданные по-прежнему недоступны.").into());
    }

    tracing::info!(
        operation = "health_metadata_retry",
        media_id = id,
        "Technical metadata retry completed"
    );

    Ok(())
}

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

pub(super) fn timestamp(value: SystemTime) -> Option<i64> {
    value
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests;
