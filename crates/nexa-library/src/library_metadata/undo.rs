//! Snapshot taken by a Stage distribution so that it can be reverted while the
//! files have not been moved yet. Only catalog rows are touched.

use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};

use nexa_catalog::catalog_db;
use nexa_platform::config::Paths;

/// Previous catalog state of the distributed files.
#[derive(Default)]
pub struct Undo {
    files: Vec<File>,
}

impl Undo {
    /// Number of files that would return to Stage.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Adds a later batch of the same wizard run.
    pub fn extend(&mut self, other: Self) {
        self.files.extend(other.files);
    }
}

struct File {
    id: i64,
    artist: Option<i64>,
    assignment: Option<String>,
    needs_distribution: i64,
    updated_at: i64,
    order_key: Option<String>,
    order: Option<i64>,
    copyrights: Vec<i64>,
    characters: Vec<(i64, i64)>,
    tags: Vec<i64>,
    /// `None` when the file had no video metadata row.
    video_title: Option<Option<String>>,
    /// Location and assignment written by the distribution; any later move or
    /// edit makes the snapshot stale.
    distributed: Option<Distributed>,
}

#[derive(PartialEq)]
struct Distributed {
    source: i64,
    relative_path: String,
    artist: Option<i64>,
    assignment: Option<String>,
    updated_at: i64,
}

pub(super) fn capture(transaction: &Transaction<'_>, ids: &[i64]) -> Result<Undo, String> {
    let mut files = Vec::with_capacity(ids.len());

    for id in ids.iter().copied() {
        let mut file = transaction
            .query_row(
                concat!(
                    "SELECT artist_id,library_assignment,needs_distribution,updated_at,",
                    "naming_order_key,naming_order FROM media WHERE id=?",
                ),
                [id],
                |row| {
                    Ok(File {
                        id,
                        artist: row.get(0)?,
                        assignment: row.get(1)?,
                        needs_distribution: row.get(2)?,
                        updated_at: row.get(3)?,
                        order_key: row.get(4)?,
                        order: row.get(5)?,
                        copyrights: Vec::new(),
                        characters: Vec::new(),
                        tags: Vec::new(),
                        video_title: None,
                        distributed: None,
                    })
                },
            )
            .map_err(|error| error.to_string())?;

        file.copyrights = links(
            transaction,
            "SELECT copyright_id,0 FROM media_copyrights WHERE media_id=?",
            id,
        )?
        .into_iter()
        .map(|link| link.0)
        .collect();
        file.characters = links(
            transaction,
            "SELECT character_id,copyright_id FROM media_characters WHERE media_id=?",
            id,
        )?;
        file.tags = links(
            transaction,
            "SELECT tag_id,0 FROM media_tags WHERE media_id=?",
            id,
        )?
        .into_iter()
        .map(|link| link.0)
        .collect();
        file.video_title = transaction
            .query_row(
                "SELECT title FROM video_metadata WHERE media_id=?",
                [id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| error.to_string())?;

        files.push(file);
    }

    Ok(Undo { files })
}

/// Records what the distribution wrote, inside the same transaction.
pub(super) fn seal(transaction: &Transaction<'_>, undo: &mut Undo) -> Result<(), String> {
    for file in &mut undo.files {
        file.distributed = distributed(transaction, file.id)?;
    }

    Ok(())
}

/// Returns every file of the snapshot to Stage, or changes nothing when any of
/// them was moved or edited since the distribution.
pub fn undo(paths: &Paths, snapshot: &Undo) -> Result<(), String> {
    let _span = tracing::info_span!("distribution_undo", files = snapshot.len()).entered();
    let mut connection = catalog_db::open_write(paths)?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")
        .map_err(|error| error.to_string())?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;

    for file in &snapshot.files {
        let current = distributed(&transaction, file.id)?;
        if current.is_none() || current != file.distributed {
            return Err("Files changed since distribution".into());
        }
        restore(&transaction, file).map_err(|error| error.to_string())?;
    }

    transaction.commit().map_err(|error| error.to_string())?;
    tracing::info!("Distribution reverted in the catalog");

    Ok(())
}

fn restore(transaction: &Transaction<'_>, file: &File) -> rusqlite::Result<()> {
    // Character links cascade from the copyright links.
    transaction.execute("DELETE FROM media_copyrights WHERE media_id=?", [file.id])?;
    transaction.execute("DELETE FROM media_tags WHERE media_id=?", [file.id])?;

    for copyright in &file.copyrights {
        transaction.execute(
            "INSERT INTO media_copyrights VALUES(?,?)",
            params![file.id, copyright],
        )?;
    }
    for (character, copyright) in &file.characters {
        transaction.execute(
            "INSERT INTO media_characters VALUES(?,?,?)",
            params![file.id, character, copyright],
        )?;
    }
    for tag in &file.tags {
        transaction.execute("INSERT INTO media_tags VALUES(?,?)", params![file.id, tag])?;
    }

    match &file.video_title {
        Some(title) => transaction.execute(
            "UPDATE video_metadata SET title=? WHERE media_id=?",
            params![title, file.id],
        )?,
        None => transaction.execute("DELETE FROM video_metadata WHERE media_id=?", [file.id])?,
    };

    transaction.execute(
        concat!(
            "UPDATE media SET artist_id=?,library_assignment=?,needs_distribution=?,",
            "updated_at=?,naming_order_key=?,naming_order=? WHERE id=?",
        ),
        params![
            file.artist,
            file.assignment,
            file.needs_distribution,
            file.updated_at,
            file.order_key,
            file.order,
            file.id
        ],
    )?;

    Ok(())
}

fn distributed(transaction: &Transaction<'_>, id: i64) -> Result<Option<Distributed>, String> {
    transaction
        .query_row(
            concat!(
                "SELECT source_id,relative_path,artist_id,library_assignment,updated_at ",
                "FROM media WHERE id=?",
            ),
            [id],
            |row| {
                Ok(Distributed {
                    source: row.get(0)?,
                    relative_path: row.get(1)?,
                    artist: row.get(2)?,
                    assignment: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            },
        )
        .optional()
        .map_err(|error| error.to_string())
}

fn links(transaction: &Transaction<'_>, sql: &str, id: i64) -> Result<Vec<(i64, i64)>, String> {
    let mut statement = transaction
        .prepare(sql)
        .map_err(|error| error.to_string())?;

    statement
        .query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))
        .and_then(Iterator::collect)
        .map_err(|error| error.to_string())
}
