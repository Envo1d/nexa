//! Orders selected Library files by file date inside their managed naming
//! groups. Only the selected files exchange index slots; every other file of a
//! group keeps its number.

use std::{collections::HashSet, path::Path};

use rusqlite::{OptionalExtension, params};

use super::{order_root, planning, recover_catalog};
use nexa_platform::config::{Config, Paths};
use nexa_util::naming::name_key;

/// Which stored file date decides the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateField {
    Modified,
    Created,
}

/// Which end of the date range gets the lowest number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateDirection {
    OldestFirst,
    NewestFirst,
}

/// One file of a managed group, in the group's current index order.
#[derive(Clone, Debug)]
pub struct DateOrderFile {
    pub id: i64,
    pub filename: String,
    pub kind: String,
    /// Milliseconds since the Unix epoch, as stored in the catalog.
    pub modified: Option<i64>,
    pub created: Option<i64>,
    pub selected: bool,
}

impl DateOrderFile {
    fn date(&self, field: DateField) -> Option<i64> {
        match field {
            DateField::Modified => self.modified,
            DateField::Created => self.created,
        }
    }
}

/// A complete managed group that holds at least two selected files.
#[derive(Clone, Debug)]
pub struct DateOrderGroup {
    pub key: String,
    pub label: String,
    pub files: Vec<DateOrderFile>,
}

impl DateOrderGroup {
    pub fn selected_count(&self) -> usize {
        self.files.iter().filter(|file| file.selected).count()
    }

    pub fn expected_ids(&self) -> Vec<i64> {
        self.files.iter().map(|file| file.id).collect()
    }

    /// The full group order after the selected files are sorted by date into
    /// the slots they occupy now. Files without that date go last among the
    /// selected ones; equal dates keep their current relative order.
    pub fn plan(&self, field: DateField, direction: DateDirection) -> Vec<i64> {
        let slots: Vec<usize> = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| file.selected)
            .map(|(index, _)| index)
            .collect();
        let mut chosen: Vec<&DateOrderFile> = slots.iter().map(|&slot| &self.files[slot]).collect();

        chosen.sort_by_key(|file| {
            let date = file.date(field).map(|value| match direction {
                DateDirection::OldestFirst => value,
                DateDirection::NewestFirst => value.saturating_neg(),
            });

            (date.is_none(), date)
        });

        let mut ids = self.expected_ids();

        for (&slot, file) in slots.iter().zip(chosen) {
            ids[slot] = file.id;
        }

        ids
    }
}

/// Loads every managed group that contains at least two of `ids`.
pub fn date_order_groups(
    paths: &Paths,
    config: &Config,
    ids: &[i64],
) -> Result<Vec<DateOrderGroup>, String> {
    recover_catalog(paths)?;

    let root = order_root(config)?;
    let connection = nexa_catalog::catalog_db::open_write(paths)?;
    let wanted: HashSet<i64> = ids.iter().copied().collect();
    let mut result = Vec::new();

    for (key, group) in planning::grouped_targets(&connection, &root, config)? {
        let selected = group
            .iter()
            .filter(|target| wanted.contains(&target.id))
            .count();

        if selected < 2 {
            continue;
        }

        let label = group
            .first()
            .map(|target| target.label.clone())
            .unwrap_or_default();
        let mut files = Vec::with_capacity(group.len());

        for target in &group {
            let dates = connection
                .query_row(
                    "SELECT file_modified_at,file_created_at FROM media WHERE id=?",
                    params![target.id],
                    |row| Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, Option<i64>>(1)?)),
                )
                .optional()
                .map_err(|error| error.to_string())?
                .unwrap_or((None, None));
            let filename = Path::new(&target.current_relative)
                .file_name()
                .and_then(|value| value.to_str())
                .ok_or_else(|| nexa_util::i18n::text("Некорректное имя медиафайла").to_owned())?
                .to_owned();

            files.push(DateOrderFile {
                id: target.id,
                filename,
                kind: target.kind.clone(),
                modified: dates.0,
                created: dates.1,
                selected: wanted.contains(&target.id),
            });
        }

        result.push(DateOrderGroup { key, label, files });
    }

    result.sort_by_cached_key(|group| name_key(&group.label));

    tracing::debug!(groups = result.len(), "Date order groups loaded");

    Ok(result)
}
