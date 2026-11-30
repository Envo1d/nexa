//! Content duplicate discovery over the active-mode catalog.
//!
//! Exact content matches use streamed SHA-256 fingerprints; similar images use a
//! perceptual hash of the cached Shell thumbnail. Fingerprints, search checkpoints
//! and explicit visual-review rejections are persisted in the reference schema-10
//! tables. Complete Stage/Main results are restored without rehashing unchanged
//! files. This module never creates or migrates the catalog.

use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    catalog::Entry,
    catalog_db,
    config::{Config, Paths},
};

mod cache;
mod fingerprints;
mod inventory;
mod matching;
mod queries;
mod review;
mod snapshots;

#[cfg(test)]
mod tests;

pub(crate) use inventory::{Inventory, prepare};
pub(crate) use matching::{MatchPair, Matcher, pair_key};
pub(crate) use review::set_rejection;
pub(crate) use snapshots::{Checkpoint, Loaded, Pair, Report, load_saved, save};

/// Bounded result set and scan limits mirroring the reference.
pub(crate) const PAIR_LIMIT: usize = 1_000;
pub(crate) const FILE_LIMIT: usize = 10_000;
const BATCH_LIMIT: usize = 16;

#[derive(Clone)]
pub(crate) struct File {
    pub(crate) entry: Entry,
    pub(crate) main: bool,
    pub(crate) sha256: String,
    pub(crate) visual: Option<String>,
}

pub(crate) struct Page {
    pub(crate) files: Vec<File>,
    pub(crate) after: String,
    pub(crate) more: bool,
    pub(crate) skipped: usize,
    pub(crate) visual_unavailable: usize,
    pub(crate) processed: usize,
    pub(crate) reused: usize,
    pub(crate) hashed: usize,
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Fingerprints one bounded file batch, reusing unchanged cached observations.
pub(crate) fn batch(
    paths: &Paths,
    settings: &Config,
    after: i64,
    scope: &str,
    upper_id: i64,
) -> Result<Page, String> {
    if after < 0 {
        return Err(crate::i18n::text("Некорректная позиция поиска").to_owned());
    }

    let _guard = crate::operations::lock()?;
    let current_scope = snapshots::scope(settings)?;

    if scope != current_scope {
        return Err(
            crate::i18n::text("Настроенные папки изменились; запустите поиск заново").to_owned(),
        );
    }

    let connection = catalog_db::open_read(paths)?;
    let sql = format!(
        "{} WHERE m.availability='present' AND m.id>?1 AND m.id<=?2 ORDER BY m.id LIMIT {BATCH_LIMIT}",
        queries::CURSOR_SELECT
    );
    let rows = {
        let mut statement = connection
            .prepare(&sql)
            .map_err(|error| error.to_string())?;
        statement
            .query_map(rusqlite::params![after, upper_id], queries::Record::read)
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?
    };
    let more = rows.len() == BATCH_LIMIT;
    let cursor = rows.last().map_or(after, |row| row.id);
    let mut work = Vec::new();

    for row in rows {
        let main = queries::is_main(&row, settings);

        if !main && !queries::is_stage(&row, settings) {
            continue;
        }

        let cached = cache::get(&connection, row.id)?;
        let file = queries::file(&connection, &row, main)?;

        work.push((file, row, cached));
    }

    drop(connection);

    let mut page = Page {
        files: Vec::new(),
        after: cursor.to_string(),
        more,
        skipped: 0,
        visual_unavailable: 0,
        processed: 0,
        reused: 0,
        hashed: 0,
    };
    let mut fingerprints = Vec::new();
    let mut invalid = Vec::new();

    for (mut file, row, cached) in work {
        match cache::resolve(
            row.id,
            PathBuf::from(&row.root_path).as_path(),
            &row.relative_path,
            row.file_revision.as_deref(),
            &row.kind,
            cached,
        ) {
            Ok((fingerprint, reused)) => {
                if row.kind == "image" && fingerprint.visual.is_none() {
                    page.visual_unavailable += 1;
                }

                file.sha256 = fingerprint.sha256.clone();
                file.visual = fingerprint.visual.clone();
                page.files.push(file);
                page.reused += usize::from(reused);
                page.hashed += usize::from(!reused);
                fingerprints.push(fingerprint);
            }
            Err(_) => {
                page.skipped += 1;
                invalid.push(row.id);
            }
        }

        page.processed += 1;
    }

    if page.skipped > 0 || page.visual_unavailable > 0 {
        tracing::warn!(
            operation = "duplicate_scan",
            skipped = page.skipped,
            visual_unavailable = page.visual_unavailable,
            "Some duplicate fingerprints are unavailable"
        );
    }

    let mut connection = catalog_db::open_write(paths)?;
    cache::persist(&mut connection, &fingerprints, &invalid)?;

    Ok(page)
}
