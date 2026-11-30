//! Bounded eligible-file inventory before a scan starts.

use crate::{
    catalog_db,
    config::{Config, Paths},
};

use super::{cache, queries, snapshots};

pub(crate) struct Inventory {
    pub(crate) total: usize,
    pub(crate) upper_id: i64,
    pub(crate) scope: String,
    pub(crate) rejections: Vec<(String, String)>,
    pub(crate) generation: i64,
}

pub(crate) fn prepare(paths: &Paths, settings: &Config) -> Result<Inventory, String> {
    let _guard = crate::operations::lock()?;

    crate::disk_sync::recover_catalog(paths)?;
    let connection = catalog_db::open_read(paths)?;
    let scope = snapshots::scope(settings)?;
    let upper_id: i64 = connection
        .query_row("SELECT coalesce(max(id),0) FROM media", [], |row| {
            row.get(0)
        })
        .map_err(|error| error.to_string())?;
    let mut cursor = 0_i64;
    let mut total = 0;

    loop {
        let rows = {
            let mut statement = connection
                .prepare(&format!(
                    "{} WHERE m.availability='present' AND m.id>?1 AND m.id<=?2 ORDER BY m.id LIMIT 500",
                    queries::CURSOR_SELECT
                ))
                .map_err(|error| error.to_string())?;
            statement
                .query_map(rusqlite::params![cursor, upper_id], queries::Record::read)
                .map_err(|error| error.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?
        };

        if rows.is_empty() {
            break;
        }

        for row in rows {
            cursor = row.id;

            if queries::is_main(&row, settings) || queries::is_stage(&row, settings) {
                total += 1;
            }
        }
    }

    let rejections = {
        let mut statement = connection
            .prepare(
                "SELECT left_hash,right_hash FROM duplicate_rejections ORDER BY left_hash,right_hash",
            )
            .map_err(|error| error.to_string())?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?
    };

    drop(connection);

    let generation = snapshots::begin(paths, &scope, total)?;

    tracing::info!(
        operation = "duplicate_scan",
        total,
        rejections = rejections.len(),
        algorithm_version = cache::VERSION,
        "Duplicate scan inventory completed"
    );

    Ok(Inventory {
        generation,
        total,
        upper_id,
        scope,
        rejections,
    })
}
