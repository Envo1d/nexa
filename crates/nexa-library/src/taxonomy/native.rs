//! Durable active-mode dictionary operations.
//!
//! Mirrors the reference taxonomy facade and editing transaction: reads list
//! every dictionary entry with its linked-file count; renames use the shared
//! Unicode name key; character reassignment and deletion run inside a single
//! immediate transaction and roll back as a whole. No original file is touched.

use std::path::PathBuf;

use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use unicode_normalization::UnicodeNormalization;

use nexa_catalog::catalog_db;
use nexa_platform::config::Paths;
use nexa_util::naming::name_key;

use super::{Catalog, Category, Record};

/// Loads the complete dictionary snapshot from the active-mode catalog.
pub fn load(paths: &Paths) -> Result<Catalog, String> {
    let connection = catalog_db::open_read(paths)?;
    let mut records = Vec::new();

    for category in Category::ALL {
        records.extend(entries(&connection, category)?);
    }

    Ok(Catalog::native(records))
}

fn entries(connection: &Connection, category: Category) -> Result<Vec<Record>, String> {
    let sql = format!(
        concat!(
            "SELECT d.id, d.name, ",
            "{} copyright, ",
            "(SELECT count(*) FROM media m WHERE {}) count ",
            "FROM {} d ORDER BY d.name_key, d.id",
        ),
        if matches!(category, Category::Character) {
            "(SELECT name FROM copyrights WHERE id = d.copyright_id)"
        } else {
            "NULL"
        },
        category.relation(),
        category.table(),
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok(Record {
                id: row.get(0)?,
                category,
                name: row.get(1)?,
                copyright: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                count: row.get::<_, i64>(3)? as usize,
            })
        })
        .map_err(|error| error.to_string())?;

    rows.map(|row| row.map_err(|error| error.to_string()))
        .collect()
}

/// Renames one dictionary entry by stable ID.
pub fn rename(paths: &Paths, category: Category, id: i64, name: &str) -> Result<(), String> {
    let name = clean_name(name)?;
    let connection = open_write(paths)?;
    let sql = format!(
        "UPDATE {} SET name = ?, name_key = ? WHERE id = ?",
        category.table(),
    );
    let changed = connection
        .execute(&sql, params![name, name_key(&name), id])
        .map_err(unique_error)?;

    if changed == 0 {
        return Err("Эта запись больше не существует. Обновите список.".into());
    }

    Ok(())
}

/// Reassigns a copyright-qualified character and keeps every other file link.
pub fn update_character(
    paths: &Paths,
    id: i64,
    name: &str,
    copyright_id: i64,
) -> Result<u64, String> {
    let name = clean_name(name)?;
    let mut connection = open_write(paths)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;

    let affected = update_in(&transaction, id, &name, copyright_id)
        .map_err(unique_error_with_character_context)?;

    transaction.commit().map_err(|error| error.to_string())?;

    Ok(affected)
}

fn update_in(
    transaction: &Transaction<'_>,
    id: i64,
    name: &str,
    copyright_id: i64,
) -> rusqlite::Result<u64> {
    // Validate both identities before touching any association.
    let old_copyright: i64 = transaction.query_row(
        "SELECT copyright_id FROM characters WHERE id = ?",
        [id],
        |row| row.get(0),
    )?;

    transaction.query_row(
        "SELECT id FROM copyrights WHERE id = ?",
        [copyright_id],
        |row| row.get::<_, i64>(0),
    )?;

    let media_ids: Vec<i64> = if old_copyright != copyright_id {
        let mut statement = transaction
            .prepare("DELETE FROM media_characters WHERE character_id = ? RETURNING media_id")?;
        let rows = statement.query_map([id], |row| row.get(0))?;

        rows.collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    transaction.execute(
        concat!(
            "UPDATE characters SET name = ?, name_key = ?, copyright_id = ? ",
            "WHERE id = ?",
        ),
        params![name, name_key(name), copyright_id, id],
    )?;

    // Restore qualified links only after the parent identity has changed.
    for media_id in &media_ids {
        transaction.execute(
            "INSERT OR IGNORE INTO media_copyrights(media_id, copyright_id) VALUES (?, ?)",
            params![media_id, copyright_id],
        )?;
        transaction.execute(
            concat!(
                "INSERT INTO media_characters(media_id, character_id, copyright_id) ",
                "VALUES (?, ?, ?)",
            ),
            params![media_id, id, copyright_id],
        )?;

        // Cleanup is local to this file and the character's previous copyright.
        transaction.execute(
            concat!(
                "DELETE FROM media_copyrights WHERE media_id = ? AND copyright_id = ? ",
                "AND NOT EXISTS (SELECT 1 FROM media_characters ",
                "WHERE media_id = ? AND copyright_id = ?)",
            ),
            params![media_id, old_copyright, media_id, old_copyright],
        )?;
    }

    transaction
        .execute(
            concat!(
                "UPDATE media SET updated_at = CAST(unixepoch('subsec') * 1000 AS INTEGER) ",
                "WHERE id IN (SELECT media_id FROM media_characters WHERE character_id = ?)",
            ),
            [id],
        )
        .map(|updated| updated as u64)
}

/// Deletes one dictionary entry and returns the number of files queued for
/// redistribution. Copyright and artist deletion queue linked Library files;
/// tag and character deletion only remove their links.
pub fn delete(paths: &Paths, category: Category, id: i64) -> Result<u64, String> {
    let mut connection = open_write(paths)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;

    let queued = delete_in(&transaction, category, id).map_err(|error| error.to_string())?;
    delete_row(&transaction, category, id).map_err(|error| error.to_string())?;
    transaction.commit().map_err(|error| error.to_string())?;

    Ok(queued)
}

fn delete_in(transaction: &Transaction<'_>, category: Category, id: i64) -> rusqlite::Result<u64> {
    match category {
        Category::Copyright => {
            let count = transaction.execute(
                concat!(
                    "UPDATE media SET needs_distribution = 1, updated_at = ",
                    "CAST(unixepoch('subsec') * 1000 AS INTEGER) ",
                    "WHERE id IN (SELECT media_id FROM media_copyrights ",
                    "WHERE copyright_id = ?)",
                ),
                [id],
            )? as u64;

            // Removing copyright links cascades only their character links.
            transaction.execute("DELETE FROM media_copyrights WHERE copyright_id = ?", [id])?;
            transaction.execute("DELETE FROM characters WHERE copyright_id = ?", [id])?;

            Ok(count)
        }
        Category::Artist => {
            let count = transaction.execute(
                concat!(
                    "UPDATE media SET needs_distribution = 1, artist_id = NULL, ",
                    "updated_at = CAST(unixepoch('subsec') * 1000 AS INTEGER) ",
                    "WHERE artist_id = ?",
                ),
                [id],
            )? as u64;

            Ok(count)
        }
        Category::Character => {
            transaction.execute("DELETE FROM media_characters WHERE character_id = ?", [id])?;

            Ok(0)
        }
        Category::Tag => {
            transaction.execute("DELETE FROM media_tags WHERE tag_id = ?", [id])?;

            Ok(0)
        }
    }
}

/// Moves every file link of `source` to `target` and removes `source`, in one
/// transaction. Characters merge only inside one copyright; merging copyrights
/// also merges their same-named characters.
pub fn merge(paths: &Paths, category: Category, source: i64, target: i64) -> Result<(), String> {
    if source == target {
        return Err("Выберите другую запись.".into());
    }

    let mut connection = open_write(paths)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;

    for id in [source, target] {
        let sql = format!("SELECT count(*) FROM {} WHERE id = ?", category.table());
        let found: i64 = transaction
            .query_row(&sql, [id], |row| row.get(0))
            .map_err(|error| error.to_string())?;

        if found == 0 {
            return Err("Эта запись больше не существует. Обновите список.".into());
        }
    }
    if category == Category::Character {
        let same_copyright: bool = transaction
            .query_row(
                concat!(
                    "SELECT (SELECT copyright_id FROM characters WHERE id = ?) = ",
                    "(SELECT copyright_id FROM characters WHERE id = ?)",
                ),
                [source, target],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?;

        if !same_copyright {
            return Err("Объединить можно персонажей одного произведения.".into());
        }
    }

    merge_in(&transaction, category, source, target).map_err(|error| error.to_string())?;
    delete_row(&transaction, category, source).map_err(|error| error.to_string())?;
    transaction.commit().map_err(|error| error.to_string())?;

    Ok(())
}

fn merge_in(
    transaction: &Transaction<'_>,
    category: Category,
    source: i64,
    target: i64,
) -> rusqlite::Result<()> {
    let linked = match category {
        Category::Copyright => {
            "id IN (SELECT media_id FROM media_copyrights WHERE copyright_id = ?)"
        }
        Category::Artist => "artist_id = ?",
        Category::Character => {
            "id IN (SELECT media_id FROM media_characters WHERE character_id = ?)"
        }
        Category::Tag => "id IN (SELECT media_id FROM media_tags WHERE tag_id = ?)",
    };
    transaction.execute(
        &format!(
            concat!(
                "UPDATE media SET updated_at = CAST(unixepoch('subsec') * 1000 AS INTEGER) ",
                "WHERE {}",
            ),
            linked
        ),
        [source],
    )?;

    match category {
        Category::Artist => {
            transaction.execute(
                "UPDATE media SET artist_id = ? WHERE artist_id = ?",
                [target, source],
            )?;
        }
        Category::Tag => {
            transaction.execute(
                concat!(
                    "INSERT OR IGNORE INTO media_tags(media_id, tag_id) ",
                    "SELECT media_id, ? FROM media_tags WHERE tag_id = ?",
                ),
                [target, source],
            )?;
            transaction.execute("DELETE FROM media_tags WHERE tag_id = ?", [source])?;
        }
        Category::Character => merge_character(transaction, source, target)?,
        Category::Copyright => merge_copyright(transaction, source, target)?,
    }

    Ok(())
}

fn merge_character(
    transaction: &Transaction<'_>,
    source: i64,
    target: i64,
) -> rusqlite::Result<()> {
    // The target's copyright link must exist before the character link.
    transaction.execute(
        concat!(
            "INSERT OR IGNORE INTO media_copyrights(media_id, copyright_id) ",
            "SELECT l.media_id, c.copyright_id FROM media_characters l ",
            "JOIN characters c ON c.id = ? WHERE l.character_id = ?",
        ),
        [target, source],
    )?;
    transaction.execute(
        concat!(
            "INSERT OR IGNORE INTO media_characters(media_id, character_id, copyright_id) ",
            "SELECT l.media_id, c.id, c.copyright_id FROM media_characters l ",
            "JOIN characters c ON c.id = ? WHERE l.character_id = ?",
        ),
        [target, source],
    )?;
    transaction.execute(
        "DELETE FROM media_characters WHERE character_id = ?",
        [source],
    )?;

    Ok(())
}

fn merge_copyright(
    transaction: &Transaction<'_>,
    source: i64,
    target: i64,
) -> rusqlite::Result<()> {
    let characters: Vec<(i64, String, Option<i64>)> = {
        let mut statement = transaction.prepare(concat!(
            "SELECT c.id, c.name, (SELECT t.id FROM characters t ",
            "WHERE t.copyright_id = ? AND t.name_key = c.name_key) ",
            "FROM characters c WHERE c.copyright_id = ?",
        ))?;
        let rows = statement.query_map([target, source], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;

        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };

    for (character, name, twin) in characters {
        match twin {
            Some(twin) => {
                merge_character(transaction, character, twin)?;
                delete_row(transaction, Category::Character, character)?;
            }
            None => {
                update_in(transaction, character, &name, target)?;
            }
        }
    }

    transaction.execute(
        concat!(
            "INSERT OR IGNORE INTO media_copyrights(media_id, copyright_id) ",
            "SELECT media_id, ? FROM media_copyrights WHERE copyright_id = ?",
        ),
        [target, source],
    )?;
    transaction.execute(
        "DELETE FROM media_copyrights WHERE copyright_id = ?",
        [source],
    )?;

    Ok(())
}

/// A few files linked to one entry, newest first, for its preview strip.
pub fn linked_files(
    paths: &Paths,
    category: Category,
    id: i64,
    limit: usize,
) -> Result<Vec<PathBuf>, String> {
    let connection = catalog_db::open_read(paths)?;
    let sql = format!(
        concat!(
            "SELECT s.root_path, m.relative_path FROM {} d ",
            "JOIN media m ON {} JOIN sources s ON s.id = m.source_id ",
            "WHERE d.id = ? AND m.availability = 'present' ",
            "ORDER BY m.created_at DESC, m.id DESC LIMIT ?",
        ),
        category.table(),
        category.relation(),
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params![id, limit as i64], |row| {
            Ok(PathBuf::from(row.get::<_, String>(0)?).join(row.get::<_, String>(1)?))
        })
        .map_err(|error| error.to_string())?;

    rows.map(|row| row.map_err(|error| error.to_string()))
        .collect()
}

fn delete_row(
    transaction: &Transaction<'_>,
    category: Category,
    id: i64,
) -> rusqlite::Result<usize> {
    transaction.execute(
        &format!("DELETE FROM {} WHERE id = ?", category.table()),
        [id],
    )
}

fn clean_name(value: &str) -> Result<String, String> {
    let value: String = value.trim().nfc().collect();

    if value.is_empty() || value.chars().any(char::is_control) {
        return Err("Введите непустое имя без управляющих символов.".into());
    }

    Ok(value)
}

fn open_write(paths: &Paths) -> Result<Connection, String> {
    let connection = catalog_db::open_write(paths)?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")
        .map_err(|error| error.to_string())?;

    Ok(connection)
}

fn unique_error(error: rusqlite::Error) -> String {
    if error.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
        "Такое имя уже существует в справочнике.".into()
    } else {
        error.to_string()
    }
}

fn unique_error_with_character_context(error: rusqlite::Error) -> String {
    if error.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
        "Этот персонаж уже существует в произведении.".into()
    } else if matches!(error, rusqlite::Error::QueryReturnedNoRows) {
        "Персонаж или произведение больше не существует. Обновите список.".into()
    } else {
        error.to_string()
    }
}
