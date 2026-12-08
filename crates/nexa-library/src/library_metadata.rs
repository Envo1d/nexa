//! Catalog-backed metadata saves and Stage distribution.
//!
//! Mirrors the reference `save_library_metadata`/`distribute_files` transactions:
//! one artist, copyright-qualified characters, tags, the optional video title,
//! logical Library assignment and, for Stage distribution, the incoming naming
//! order. Files are never moved here; disk synchronization is requested by the
//! UI after the wizard closes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use unicode_normalization::UnicodeNormalization;

use nexa_catalog::catalog_db;
use nexa_platform::config::{Config, Paths};
use nexa_util::naming::name_key;

mod undo;

pub use undo::{Undo, undo};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub copyrights: Vec<String>,
    pub artists: Vec<String>,
    pub characters: Vec<(String, String)>,
    pub tags: Vec<String>,
    pub video_title: String,
}

/// Saves metadata for Library rows or distributes Stage rows into the Library.
/// A distribution returns the snapshot that can revert it.
pub fn save(
    paths: &Paths,
    config: &Config,
    distribute: bool,
    ids: &[i64],
    draft: &Draft,
) -> Result<Undo, String> {
    if ids.is_empty() || ids.len() > 500 || draft.artists.len() != 1 {
        return Err("Choose exactly one artist and 1-500 files".into());
    }

    let root = config.library_path.as_deref().map(normalize);
    let stage_root = distribute.then(|| config.staging_path.as_deref().map(normalize));
    let root = if distribute {
        Some(root.ok_or("Choose a Library directory before distribution")?)
    } else {
        root
    };

    let mut connection = catalog_db::open_write(paths)?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")
        .map_err(|error| error.to_string())?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;

    let mut snapshot = if distribute {
        undo::capture(&transaction, ids)?
    } else {
        Undo::default()
    };
    save_in(
        &transaction,
        root.as_deref(),
        stage_root.as_ref(),
        ids,
        draft,
    )?;
    undo::seal(&transaction, &mut snapshot)?;

    transaction.commit().map_err(|error| error.to_string())?;
    tracing::info!(
        operation = if distribute {
            "distribution"
        } else {
            "file_metadata"
        },
        files = ids.len(),
        distribute,
        "Metadata saved to the catalog"
    );

    Ok(snapshot)
}

/// Mirrors the reference `save_library_tags` (`viewer: false`) and
/// `save_viewer_annotations` (`viewer: true`) commands: replaces the tag set
/// and/or the favorite flag of one Library or Stage row in one transaction.
pub fn save_annotations(
    paths: &Paths,
    config: &Config,
    library: bool,
    id: i64,
    favorite: Option<bool>,
    tags: Option<&[String]>,
    viewer: bool,
) -> Result<(), String> {
    if favorite.is_none() && tags.is_none() {
        return Err("Choose annotations to save".into());
    }
    if viewer
        && tags
            .is_some_and(|tags| tags.len() > 100 || tags.iter().any(|tag| tag.chars().count() > 24))
    {
        return Err("Use at most 100 tags of up to 24 characters".into());
    }

    let root = if library {
        config.library_path.as_deref()
    } else {
        config.staging_path.as_deref()
    }
    .map(normalize);

    let mut connection = catalog_db::open_write(paths)?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")
        .map_err(|error| error.to_string())?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;

    if library {
        library_kind(&transaction, id, root.as_deref())?;
    } else {
        stage_kind(&transaction, id, root.as_deref())?;
    }
    if let Some(tags) = tags {
        write_tags(&transaction, id, tags)?;
    }
    transaction
        .execute(
            concat!(
                "UPDATE media SET favorite=COALESCE(?,favorite),",
                "updated_at=CAST(strftime('%s','now') AS INTEGER)*1000 WHERE id=?",
            ),
            params![favorite, id],
        )
        .map_err(|error| error.to_string())?;
    transaction.commit().map_err(|error| error.to_string())?;

    tracing::info!(
        operation = if viewer {
            "viewer_annotations"
        } else {
            "library_tags"
        },
        library,
        tags = tags.map(<[String]>::len),
        favorite_changed = favorite.is_some(),
        "Annotations saved to the catalog"
    );

    Ok(())
}

fn save_in(
    transaction: &Transaction<'_>,
    root: Option<&str>,
    stage_root: Option<&Option<String>>,
    ids: &[i64],
    draft: &Draft,
) -> Result<(), String> {
    let incoming_order = match stage_root {
        Some(_) => Some(incoming_order(
            transaction,
            root.ok_or("Library is not configured")?,
        )?),
        None => None,
    };
    let artist = dictionary(transaction, "artists", &draft.artists[0])?;

    for (index, id) in ids.iter().copied().enumerate() {
        let kind = match stage_root {
            Some(stage_root) => stage_kind(transaction, id, stage_root.as_deref())?,
            None => library_kind(transaction, id, root)?,
        };

        if kind == "video" && draft.video_title.trim().is_empty() {
            return Err("Video title is required".into());
        }

        transaction
            .execute("DELETE FROM media_copyrights WHERE media_id=?", [id])
            .map_err(|error| error.to_string())?;

        let mut copyrights = HashMap::new();

        for name in &draft.copyrights {
            let copyright = dictionary(transaction, "copyrights", name)?;
            copyrights.insert(name_key(name.trim()), copyright);
            transaction
                .execute(
                    "INSERT OR IGNORE INTO media_copyrights VALUES(?,?)",
                    params![id, copyright],
                )
                .map_err(|error| error.to_string())?;
        }

        for (character_name, character_copyright) in &draft.characters {
            let copyright = *copyrights
                .get(&name_key(character_copyright.trim()))
                .ok_or("Select the character's copyright")?;
            let name = clean(character_name)?;
            let character: i64 = transaction
                .query_row(
                    concat!(
                        "INSERT INTO characters(copyright_id,name,name_key) VALUES(?,?,?) ",
                        "ON CONFLICT(copyright_id,name_key) DO UPDATE ",
                        "SET name_key=excluded.name_key RETURNING id",
                    ),
                    params![copyright, name, name_key(&name)],
                    |row| row.get(0),
                )
                .map_err(|error| error.to_string())?;
            transaction
                .execute(
                    "INSERT OR IGNORE INTO media_characters VALUES(?,?,?)",
                    params![id, character, copyright],
                )
                .map_err(|error| error.to_string())?;
        }

        write_tags(transaction, id, &draft.tags)?;
        transaction
            .execute(
                concat!(
                    "UPDATE media SET artist_id=?,library_assignment=?,needs_distribution=0,",
                    "updated_at=CAST(strftime('%s','now') AS INTEGER)*1000 WHERE id=?",
                ),
                params![artist, root, id],
            )
            .map_err(|error| error.to_string())?;

        if let Some((key, last)) = &incoming_order {
            let position = last
                .checked_add(index as i64 + 1)
                .ok_or("Distribution order is exhausted")?;
            transaction
                .execute(
                    "UPDATE media SET naming_order_key=?,naming_order=? WHERE id=?",
                    params![key, position, id],
                )
                .map_err(|error| error.to_string())?;
        }

        if kind == "video" {
            transaction
                .execute(
                    concat!(
                        "INSERT INTO video_metadata(media_id,title) VALUES(?,?) ",
                        "ON CONFLICT(media_id) DO UPDATE SET title=excluded.title",
                    ),
                    params![id, draft.video_title.trim()],
                )
                .map_err(|error| error.to_string())?;
        }
    }

    Ok(())
}

fn incoming_order(
    transaction: &Transaction<'_>,
    library_root: &str,
) -> Result<(String, i64), String> {
    let key = crate::disk_sync::distribution_order_key(library_root)?;
    let last: i64 = transaction
        .query_row(
            "SELECT COALESCE(MAX(naming_order),-1) FROM media WHERE naming_order_key=?",
            [&key],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;

    Ok((key, last))
}

fn library_kind(
    transaction: &Transaction<'_>,
    id: i64,
    root: Option<&str>,
) -> Result<String, String> {
    transaction
        .query_row(
            concat!(
                "SELECT m.kind FROM media m JOIN sources s ON s.id=m.source_id ",
                "WHERE m.id=? AND (m.library_assignment=? OR (s.kind='library' AND ",
                "s.path_key=?)) AND m.needs_distribution=0 AND m.availability='present'",
            ),
            params![id, root, root],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "File is outside the current Library".into())
}

fn stage_kind(
    transaction: &Transaction<'_>,
    id: i64,
    stage_root: Option<&str>,
) -> Result<String, String> {
    transaction
        .query_row(
            concat!(
                "SELECT m.kind FROM media m JOIN sources s ON s.id=m.source_id ",
                "WHERE m.id=? AND m.availability='present' AND (m.needs_distribution=1 ",
                "OR (s.kind='stage' AND s.path_key=? AND m.library_assignment IS NULL))",
            ),
            params![id, stage_root],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "File is outside Stage".into())
}

fn write_tags(transaction: &Transaction<'_>, id: i64, tags: &[String]) -> Result<(), String> {
    transaction
        .execute("DELETE FROM media_tags WHERE media_id=?", [id])
        .map_err(|error| error.to_string())?;

    for tag in tags {
        let tag = dictionary(transaction, "tags", tag)?;
        transaction
            .execute(
                "INSERT OR IGNORE INTO media_tags VALUES(?,?)",
                params![id, tag],
            )
            .map_err(|error| error.to_string())?;
    }

    Ok(())
}

fn dictionary(transaction: &Transaction<'_>, table: &str, value: &str) -> Result<i64, String> {
    let name = clean(value)?;
    let sql = format!(
        concat!(
            "INSERT INTO {table}(name,name_key) VALUES(?,?) ",
            "ON CONFLICT(name_key) DO UPDATE SET name_key=excluded.name_key RETURNING id",
        ),
        table = table
    );

    transaction
        .query_row(&sql, params![name, name_key(&name)], |row| row.get(0))
        .map_err(|error| error.to_string())
}

fn clean(value: &str) -> Result<String, String> {
    let value: String = value.trim().nfc().collect();

    if value.is_empty() || value.chars().any(char::is_control) {
        return Err("Metadata names must be nonempty without control characters".into());
    }

    Ok(value)
}

fn normalize(value: &str) -> String {
    Path::new(value)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests;
