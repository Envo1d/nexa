//! Generation-protected search checkpoints and saved-result restoration.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use rusqlite::{OptionalExtension, params};

use super::{File, cache, fingerprints, queries};
use crate::{
    catalog_db,
    config::{Config, Paths},
};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    pub(crate) total: usize,
    pub(crate) processed: usize,
    pub(crate) checked: usize,
    pub(crate) skipped: usize,
    pub(crate) visual_unavailable: usize,
    pub(crate) reused: usize,
    pub(crate) hashed: usize,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Pair {
    pub(crate) left_id: String,
    pub(crate) right_id: String,
    pub(crate) left_hash: String,
    pub(crate) right_hash: String,
    pub(crate) exact: bool,
    pub(crate) distance: u32,
}

pub(crate) struct Checkpoint {
    pub(crate) scope: String,
    pub(crate) generation: i64,
    pub(crate) status: String,
    pub(crate) report: Report,
    pub(crate) pairs: Vec<Pair>,
}

#[derive(Clone)]
pub(crate) struct SavedSearch {
    pub(crate) updated_at: i64,
    pub(crate) status: String,
    pub(crate) report: Report,
}

pub(crate) struct Loaded {
    pub(crate) saved: Option<SavedSearch>,
    pub(crate) files: Vec<File>,
    pub(crate) pairs: Vec<Pair>,
    pub(crate) rejections: Vec<(String, String)>,
    pub(crate) stale: usize,
}

pub(crate) fn scope(settings: &Config) -> Result<String, String> {
    serde_json::to_string(&(&settings.library_path, &settings.staging_path))
        .map_err(|error| error.to_string())
}

pub(super) fn begin(paths: &Paths, scope: &str, total: usize) -> Result<i64, String> {
    let report = serde_json::to_string(&Report {
        total,
        ..Report::default()
    })
    .map_err(|error| error.to_string())?;
    let connection = catalog_db::open_write(paths)?;

    connection
        .query_row(
            concat!(
                "INSERT INTO duplicate_searches(scope,generation,algorithm_version,updated_at,",
                "status,report_json,pairs_json) VALUES(?,1,?,?,'partial',?,'[]') ",
                "ON CONFLICT(scope) DO UPDATE SET generation=generation+1,",
                "algorithm_version=excluded.algorithm_version,updated_at=excluded.updated_at,",
                "status='partial',report_json=excluded.report_json RETURNING generation",
            ),
            params![scope, cache::VERSION, super::now(), report],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())
}

/// Persists one bounded checkpoint atomically; stale generations are rejected.
pub(crate) fn save(paths: &Paths, settings: &Config, checkpoint: Checkpoint) -> Result<(), String> {
    if checkpoint.scope != scope(settings)? {
        return Err(
            crate::i18n::text("Настроенные папки изменились; запустите поиск заново").to_owned(),
        );
    }

    let valid_status = matches!(
        checkpoint.status.as_str(),
        "partial" | "complete" | "stopped" | "limited" | "failed"
    );

    if !valid_status || checkpoint.generation <= 0 || checkpoint.pairs.len() > super::PAIR_LIMIT {
        return Err(crate::i18n::text("Некорректная точка сохранения поиска").to_owned());
    }

    for pair in &checkpoint.pairs {
        let valid_ids = [&pair.left_id, &pair.right_id]
            .iter()
            .all(|id| id.parse::<i64>().is_ok_and(|id| id > 0));
        let valid_hashes = [&pair.left_hash, &pair.right_hash]
            .iter()
            .all(|hash| valid_hash(hash));

        if !valid_ids
            || !valid_hashes
            || pair.left_id == pair.right_id
            || pair.distance > 8
            || pair.exact && pair.distance != 0
            || pair.exact != (pair.left_hash == pair.right_hash)
        {
            return Err(crate::i18n::text("Некорректная сохранённая пара дублей").to_owned());
        }
    }

    let _guard = crate::operations::lock()?;
    let connection = catalog_db::open_write(paths)?;
    let updated = connection
        .execute(
            concat!(
                "UPDATE duplicate_searches SET updated_at=?,status=?,report_json=?,pairs_json=? ",
                "WHERE scope=? AND generation=? AND algorithm_version=?",
            ),
            params![
                super::now(),
                checkpoint.status,
                serde_json::to_string(&checkpoint.report).map_err(|error| error.to_string())?,
                serde_json::to_string(&checkpoint.pairs).map_err(|error| error.to_string())?,
                checkpoint.scope,
                checkpoint.generation,
                cache::VERSION,
            ],
        )
        .map_err(|error| error.to_string())?;

    if updated == 0 {
        return Err(
            crate::i18n::text("Новый поиск заменил эту сессию; повторите сохранение").to_owned(),
        );
    }

    tracing::debug!(
        operation = "duplicate_search",
        status = checkpoint.status,
        pairs = checkpoint.pairs.len(),
        "Duplicate search checkpoint saved"
    );

    Ok(())
}

pub(crate) fn load_saved(paths: &Paths, settings: &Config) -> Result<Loaded, String> {
    let _guard = crate::operations::lock()?;
    let connection = catalog_db::open_read(paths)?;
    let mut rejection_statement = connection
        .prepare("SELECT left_hash,right_hash FROM duplicate_rejections")
        .map_err(|error| error.to_string())?;
    let rejections = rejection_statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    drop(rejection_statement);

    let row = connection
        .query_row(
            concat!(
                "SELECT updated_at,status,report_json,pairs_json FROM duplicate_searches ",
                "WHERE scope=? AND algorithm_version=?",
            ),
            params![scope(settings)?, cache::VERSION],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|error| error.to_string())?;

    let Some((updated_at, status, report, pairs)) = row else {
        return Ok(Loaded {
            saved: None,
            files: Vec::new(),
            pairs: Vec::new(),
            rejections,
            stale: 0,
        });
    };
    let saved = SavedSearch {
        updated_at,
        status,
        report: serde_json::from_str(&report).map_err(|error| error.to_string())?,
    };
    let pairs: Vec<Pair> = serde_json::from_str(&pairs).map_err(|error| error.to_string())?;

    if pairs.len() > super::PAIR_LIMIT {
        return Err(crate::i18n::text("Сохранённый поиск превышает предел результатов").to_owned());
    }

    let ids = pairs
        .iter()
        .flat_map(|pair| [&pair.left_id, &pair.right_id])
        .cloned()
        .collect::<HashSet<_>>();
    let mut work = Vec::new();

    for id in ids {
        let numeric_id = id
            .parse::<i64>()
            .map_err(|_| crate::i18n::text("Некорректный ID сохранённого файла").to_owned())?;
        let row = load_row(&connection, numeric_id)?;
        let Some(row) = row else {
            continue;
        };
        let main = queries::is_main(&row, settings);

        if !main && !queries::is_stage(&row, settings) {
            continue;
        }

        let Some(cached) = cache::get(&connection, numeric_id)? else {
            continue;
        };

        if cached.algorithm_version != cache::VERSION || cached.kind != row.kind {
            continue;
        }

        work.push((
            id,
            queries::file(&connection, &row, main)?,
            PathBuf::from(&row.root_path),
            row.relative_path.clone(),
            row.file_revision.clone(),
            cached,
        ));
    }

    drop(connection);

    let mut files = HashMap::new();

    for (id, mut file, root, relative, revision, cached) in work {
        let valid = fingerprints::current_revision(&root, &relative, revision.as_deref())
            .is_ok_and(|revision| revision == cached.revision);

        if valid {
            file.sha256 = cached.sha256;
            file.visual = cached.visual;
            files.insert(id, file);
        }
    }

    let original_count = pairs.len();
    let pairs = pairs
        .into_iter()
        .filter(|pair| {
            let (Some(left), Some(right)) = (files.get(&pair.left_id), files.get(&pair.right_id))
            else {
                return false;
            };
            let hashes_match = pair.left_hash == left.sha256 && pair.right_hash == right.sha256;
            let rejected = rejections.iter().any(|(a, b)| {
                (a == &left.sha256 && b == &right.sha256)
                    || (b == &left.sha256 && a == &right.sha256)
            });

            hashes_match
                && valid_comparison(pair, left, right)
                && pair.exact == (left.sha256 == right.sha256)
                && (pair.exact || !rejected)
        })
        .collect::<Vec<_>>();

    Ok(Loaded {
        stale: original_count - pairs.len(),
        saved: Some(saved),
        files: files.into_values().collect(),
        pairs,
        rejections,
    })
}

fn load_row(connection: &rusqlite::Connection, id: i64) -> Result<Option<queries::Record>, String> {
    connection
        .query_row(
            &format!(
                "{} WHERE m.id=? AND m.availability='present'",
                queries::CURSOR_SELECT
            ),
            [id],
            queries::Record::read,
        )
        .optional()
        .map_err(|error| error.to_string())
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn valid_comparison(pair: &Pair, left: &File, right: &File) -> bool {
    if pair.exact {
        return pair.distance == 0;
    }

    if left.entry.video || right.entry.video {
        return false;
    }

    let (Some((left_width, left_height)), Some((right_width, right_height))) = (
        left.entry.details.resolution,
        right.entry.details.resolution,
    ) else {
        return false;
    };

    if left_height == 0 || right_height == 0 || right_width == 0 {
        return false;
    }

    let ratio = f64::from(left_width)
        / f64::from(left_height)
        / (f64::from(right_width) / f64::from(right_height));
    let Some((left_visual, right_visual)) = left
        .visual
        .as_deref()
        .zip(right.visual.as_deref())
        .and_then(|(left, right)| {
            Some((
                u64::from_str_radix(left, 16).ok()?,
                u64::from_str_radix(right, 16).ok()?,
            ))
        })
    else {
        return false;
    };
    let distance = (left_visual ^ right_visual).count_ones();

    (0.85..=1.0 / 0.85).contains(&ratio) && distance <= 8 && distance == pair.distance
}
