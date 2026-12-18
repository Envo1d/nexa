//! Library files at or above the Large files thresholds, and the marks of files
//! whose size the user accepted (`large_file_acceptances`). Media files and
//! their catalog rows are never changed here.

use rusqlite::{TransactionBehavior, params, params_from_iter, types::Value};

use super::{
    Base, MEDIA_FROM, MEDIA_SELECT, Relations, map_media_row, open_read, open_write, root_key,
    stage_prefix,
};
use crate::catalog::Entry;
use nexa_platform::config::{Config, LargeFilePrefs, Paths};

/// The most files one listing holds; the largest files come first.
pub const LARGE_FILE_LIMIT: usize = 2_000;

/// One Library file above its threshold.
#[derive(Clone)]
pub struct LargeFile {
    pub entry: Entry,
    /// Size on disk in bytes.
    pub size: u64,
    /// The media row, under which the file's acceptance is stored.
    pub id: i64,
    /// The user accepted this file in exactly its present state.
    pub accepted: bool,
}

#[derive(Default)]
pub struct LargeFiles {
    /// Largest first, accepted and pending files together.
    pub files: Vec<LargeFile>,
    /// More files qualify than the listing holds.
    pub truncated: bool,
}

/// Lists the present Library files whose size reaches the video or photo
/// threshold, largest first.
pub fn large_files(
    paths: &Paths,
    config: &Config,
    prefs: LargeFilePrefs,
) -> Result<LargeFiles, String> {
    let Some(root) = root_key(config.library_path.as_deref()) else {
        return Ok(LargeFiles::default());
    };

    let connection = open_read(paths)?;
    let staging_prefix = config.staging_path.as_deref().and_then(stage_prefix);
    let base = Base::new(&root, staging_prefix.as_deref(), false);
    let mut values = base.values.clone();
    values.push(Value::Integer(
        i64::try_from(prefs.video_bytes()).unwrap_or(i64::MAX),
    ));
    let video = values.len();
    values.push(Value::Integer(
        i64::try_from(prefs.photo_bytes()).unwrap_or(i64::MAX),
    ));
    let photo = values.len();
    // One row more than the limit tells whether the listing was cut.
    values.push(Value::Integer(LARGE_FILE_LIMIT as i64 + 1));
    let limit = values.len();
    let filter = format!(
        concat!(
            " AND m.size_bytes IS NOT NULL",
            " AND m.size_bytes >= CASE WHEN m.kind='video' THEN ?{} ELSE ?{} END",
            " ORDER BY m.size_bytes DESC,m.id ASC LIMIT ?{}",
        ),
        video, photo, limit,
    );
    let sql = format!(
        concat!(
            "{select},(l.media_id IS NOT NULL AND l.size_bytes=m.size_bytes ",
            "AND l.file_modified_at IS m.file_modified_at) accepted",
            "{from}LEFT JOIN large_file_acceptances l ON l.media_id=m.id ",
            "{base}{filter}",
        ),
        select = MEDIA_SELECT.trim_end(),
        from = MEDIA_FROM,
        base = base.sql,
        filter = filter,
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let mut rows = statement
        .query_map(params_from_iter(values.iter()), |row| {
            Ok((map_media_row(row)?, row.get::<_, bool>("accepted")?))
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    let truncated = rows.len() > LARGE_FILE_LIMIT;
    rows.truncate(LARGE_FILE_LIMIT);

    let (rows, accepted): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    let relations = Relations::for_rows(&connection, &rows)?;
    let files = rows
        .iter()
        .zip(accepted)
        .map(|(row, accepted)| {
            let entry = row.to_entry(&relations, false);
            let size = row
                .size_bytes
                .and_then(|value| u64::try_from(value).ok())
                .unwrap_or_default();

            LargeFile {
                entry,
                size,
                id: row.id,
                accepted,
            }
        })
        .collect();

    Ok(LargeFiles { files, truncated })
}

/// Accepts the size the catalog holds for each file now. Either every file is
/// marked or none is. Returns the number of files marked.
pub fn accept_large_files(paths: &Paths, ids: &[i64]) -> Result<usize, String> {
    change_marks(
        paths,
        ids,
        true,
        concat!(
            "INSERT INTO large_file_acceptances(media_id,size_bytes,file_modified_at,accepted_at) ",
            "SELECT id,size_bytes,file_modified_at,CAST(unixepoch('subsec')*1000 AS INTEGER) ",
            "FROM media WHERE id=?1 AND availability='present' AND size_bytes IS NOT NULL ",
            "ON CONFLICT(media_id) DO UPDATE SET size_bytes=excluded.size_bytes,",
            "file_modified_at=excluded.file_modified_at,accepted_at=excluded.accepted_at",
        ),
    )
}

/// Returns files to the list by removing their marks, all or none.
pub fn restore_large_files(paths: &Paths, ids: &[i64]) -> Result<usize, String> {
    change_marks(
        paths,
        ids,
        false,
        "DELETE FROM large_file_acceptances WHERE media_id=?1",
    )
}

#[tracing::instrument(skip(paths, ids, sql), fields(files = ids.len()))]
fn change_marks(paths: &Paths, ids: &[i64], accepted: bool, sql: &str) -> Result<usize, String> {
    let mut connection = open_write(paths)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;

    {
        let mut present = transaction
            .prepare("SELECT 1 FROM media WHERE id=?1 AND availability='present'")
            .map_err(|error| error.to_string())?;
        let mut change = transaction
            .prepare(sql)
            .map_err(|error| error.to_string())?;

        for id in ids {
            let listed = present
                .exists(params![id])
                .map_err(|error| error.to_string())?;
            if !listed {
                return Err(nexa_util::i18n::text("Запись каталога не найдена").into());
            }

            let changed = change
                .execute(params![id])
                .map_err(|error| error.to_string())?;
            if accepted && changed != 1 {
                return Err(nexa_util::i18n::text("Запись каталога не найдена").into());
            }
        }
    }

    transaction.commit().map_err(|error| error.to_string())?;
    tracing::info!("Large file marks committed");

    Ok(ids.len())
}

#[cfg(test)]
mod tests;
