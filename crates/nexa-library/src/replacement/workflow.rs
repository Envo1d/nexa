//! Journaled adoption, conservative file cleanup and restart recovery.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

use super::{Report, Request, is_main, is_stage, record, root, token};
use crate::disk_sync;
use nexa_catalog::catalog_db;
use nexa_platform::config::Config;
use nexa_platform::config::Paths;
use nexa_util::naming::name_key;

#[derive(Clone)]
pub(crate) struct Operation {
    id: i64,
    main_id: i64,
    stage_id: i64,
    old_source: i64,
    old_root: String,
    old_relative: String,
    old_revision: String,
    new_source: i64,
    new_root: String,
    new_relative: String,
    new_revision: String,
    library_root: String,
    backup_root: Option<String>,
    committed: i64,
    delete_old: i64,
}

impl Operation {
    pub(super) fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            main_id: row.get("main_id")?,
            stage_id: row.get("stage_id")?,
            old_source: row.get("old_source")?,
            old_root: row.get("old_root")?,
            old_relative: row.get("old_relative")?,
            old_revision: row.get("old_revision")?,
            new_source: row.get("new_source")?,
            new_root: row.get("new_root")?,
            new_relative: row.get("new_relative")?,
            new_revision: row.get("new_revision")?,
            library_root: row.get("library_root")?,
            backup_root: row.get("backup_root")?,
            committed: row.get("committed")?,
            delete_old: row.get("delete_old")?,
        })
    }
}

pub(super) fn backup(op: &Operation) -> Option<PathBuf> {
    op.backup_root.as_ref().map(|path| {
        Path::new(path).join(format!(
            "replacement-{}.{}",
            op.id,
            Path::new(&op.old_relative)
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
        ))
    })
}

fn verified(root: &str, relative: &str, expected: &str) -> Result<PathBuf, String> {
    let path = disk_sync::relative(Path::new(root), relative, false)?;

    if disk_sync::revision(&path)? != expected {
        return Err(nexa_util::i18n::text("Файл изменился. Повторите операцию.").to_owned());
    }

    Ok(path)
}

pub(super) fn preserve(op: &Operation) -> Result<(), String> {
    let incoming = verified(&op.new_root, &op.new_relative, &op.new_revision)?;
    let old = verified(&op.old_root, &op.old_relative, &op.old_revision)?;

    if old.canonicalize().map_err(|error| error.to_string())?
        == incoming.canonicalize().map_err(|error| error.to_string())?
    {
        return Err(nexa_util::i18n::text("Нельзя заменить файл самим собой").to_owned());
    }

    if let Some(backup) = backup(op) {
        let parent = backup.parent().ok_or("Invalid backup directory")?;
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;

        if backup.exists() {
            let metadata = fs::symlink_metadata(&backup).map_err(|error| error.to_string())?;

            if !metadata.is_file()
                || metadata.file_type().is_symlink()
                || !disk_sync::equal_files(&old, &backup)?
            {
                return Err(nexa_util::i18n::text(
                    "Конфликт резервной копии при замене; оригиналы сохранены",
                )
                .to_owned());
            }
        } else {
            let mut temporary =
                tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
            std::io::copy(
                &mut fs::File::open(&old).map_err(|error| error.to_string())?,
                &mut temporary,
            )
            .map_err(|error| error.to_string())?;
            temporary.flush().map_err(|error| error.to_string())?;
            temporary
                .as_file()
                .set_times(
                    fs::FileTimes::new().set_modified(
                        fs::metadata(&old)
                            .map_err(|error| error.to_string())?
                            .modified()
                            .map_err(|error| error.to_string())?,
                    ),
                )
                .map_err(|error| error.to_string())?;
            temporary
                .as_file()
                .sync_all()
                .map_err(|error| error.to_string())?;
            temporary
                .persist_noclobber(&backup)
                .map_err(|error| error.to_string())?;
        }

        if disk_sync::revision(&old)? != op.old_revision || !disk_sync::equal_files(&old, &backup)?
        {
            return Err(nexa_util::i18n::text(
                "Старый файл изменился при резервном копировании; все копии сохранены",
            )
            .to_owned());
        }
    }

    verified(&op.new_root, &op.new_relative, &op.new_revision)?;

    Ok(())
}

pub(super) fn finish(connection: &mut Connection, mut op: Operation) -> Result<Report, String> {
    if op.committed == 0 {
        preserve(&op)?;

        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| error.to_string())?;

        for (id, source, relative, revision) in [
            (
                op.main_id,
                op.old_source,
                &op.old_relative,
                &op.old_revision,
            ),
            (
                op.stage_id,
                op.new_source,
                &op.new_relative,
                &op.new_revision,
            ),
        ] {
            let valid: bool = transaction
                .query_row(
                    concat!(
                        "SELECT EXISTS(SELECT 1 FROM media WHERE id=? AND source_id=? AND ",
                        "relative_path=? AND file_revision=? AND availability='present')",
                    ),
                    params![id, source, relative, revision],
                    |row| row.get(0),
                )
                .map_err(|error| error.to_string())?;

            if !valid {
                return Err(nexa_util::i18n::text(
                    "Записи замены изменились; для восстановления требуются исходные записи",
                )
                .to_owned());
            }
        }

        let incoming = record(&transaction, op.stage_id)?;
        let video = transaction
            .query_row(
                "SELECT * FROM video_metadata WHERE media_id=?",
                [op.stage_id],
                |row| {
                    Ok((
                        row.get::<_, Option<i64>>("duration_ms")?,
                        row.get::<_, Option<i64>>("fps_num")?,
                        row.get::<_, Option<i64>>("fps_den")?,
                        row.get::<_, Option<String>>("codec")?,
                        row.get::<_, Option<i64>>("bitrate_bps")?,
                    ))
                },
            )
            .optional()
            .map_err(|error| error.to_string())?;
        let target = record(&transaction, op.main_id)?;

        if incoming.kind != target.kind {
            return Err(
                nexa_util::i18n::text("Для замены требуется тот же тип медиафайла").to_owned(),
            );
        }

        transaction
            .execute("DELETE FROM media WHERE id=?", [op.stage_id])
            .map_err(|error| error.to_string())?;
        transaction
            .execute(
                concat!(
                    "UPDATE media SET source_id=?,relative_path=?,path_key=?,",
                    "library_assignment=?,file_revision=?,extension=?,size_bytes=?,width=?,height=?,",
                    "file_modified_at=?,file_created_at=?,metadata_state=?,metadata_version=?,",
                    "stage_search_key=?,last_seen_at=?,needs_distribution=0,",
                    "updated_at=CAST(unixepoch('subsec')*1000 AS INTEGER) WHERE id=?",
                ),
                params![
                    op.new_source,
                    op.new_relative,
                    op.new_relative,
                    op.library_root,
                    op.new_revision,
                    incoming.extension,
                    incoming.size_bytes,
                    incoming.width,
                    incoming.height,
                    incoming.file_modified_at,
                    incoming.file_created_at,
                    incoming.metadata_state,
                    incoming.metadata_version,
                    name_key(
                        &Path::new(&op.new_root)
                            .join(&op.new_relative)
                            .to_string_lossy()
                            .replace('\\', "/")
                    ),
                    incoming.last_seen_at,
                    op.main_id,
                ],
            )
            .map_err(|error| error.to_string())?;

        if incoming.kind == "video" {
            transaction
                .execute(
                    concat!(
                        "INSERT INTO video_metadata(media_id,duration_ms,fps_num,fps_den,codec,",
                        "bitrate_bps) VALUES(?,?,?,?,?,?) ON CONFLICT(media_id) DO UPDATE SET ",
                        "duration_ms=excluded.duration_ms,fps_num=excluded.fps_num,",
                        "fps_den=excluded.fps_den,codec=excluded.codec,",
                        "bitrate_bps=excluded.bitrate_bps",
                    ),
                    params![
                        op.main_id,
                        video.as_ref().and_then(|row| row.0),
                        video.as_ref().and_then(|row| row.1),
                        video.as_ref().and_then(|row| row.2),
                        video.as_ref().and_then(|row| row.3.as_deref()),
                        video.as_ref().and_then(|row| row.4),
                    ],
                )
                .map_err(|error| error.to_string())?;
        }

        transaction
            .execute(
                "UPDATE media_replacements SET committed=1 WHERE id=?",
                [op.id],
            )
            .map_err(|error| error.to_string())?;
        transaction.commit().map_err(|error| error.to_string())?;
        op.committed = 1;

        tracing::info!(
            operation_id = op.id,
            media_id = op.main_id,
            "Replacement identity committed"
        );
    }

    if op.delete_old != 0 {
        let adopted = record(connection, op.main_id)?;

        if adopted.source_id != op.new_source
            || adopted.relative_path != op.new_relative
            || adopted.file_revision.as_deref() != Some(&op.new_revision)
        {
            return Err(nexa_util::i18n::text(
                "Библиотека изменилась перед очисткой замены; старые файлы сохранены",
            )
            .to_owned());
        }

        delete_old_files(&op)?;
    } else if op.backup_root.is_some() {
        let backup = backup(&op).ok_or("Missing backup")?;
        let metadata = fs::symlink_metadata(&backup).map_err(|error| error.to_string())?;

        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || disk_sync::revision(&backup)? != op.old_revision
        {
            return Err(nexa_util::i18n::text(
                "Резервная копия замены изменилась; старый файл сохранён",
            )
            .to_owned());
        }

        let old = Path::new(&op.old_root).join(&op.old_relative);

        if old.try_exists().map_err(|error| error.to_string())? {
            let old = verified(&op.old_root, &op.old_relative, &op.old_revision)?;

            if !disk_sync::equal_files(&old, &backup)? {
                return Err(nexa_util::i18n::text(
                    "Резервная копия не прошла проверку; старый файл сохранён",
                )
                .to_owned());
            }

            verified(&op.new_root, &op.new_relative, &op.new_revision)?;
            fs::remove_file(old).map_err(|error| error.to_string())?;
        }
    }

    connection
        .execute(
            "UPDATE media_replacements SET finished=1 WHERE id=?",
            [op.id],
        )
        .map_err(|error| error.to_string())?;

    tracing::info!(
        operation_id = op.id,
        old_file_deleted = op.delete_old != 0,
        "Replacement completed"
    );

    Ok(Report {
        old_file_deleted: op.delete_old != 0,
    })
}

/// Missing old/temporary files are valid crash-recovery boundaries. Validate the
/// adopted version before deleting anything, even if the old original is gone.
fn delete_old_files(op: &Operation) -> Result<(), String> {
    let incoming = verified(&op.new_root, &op.new_relative, &op.new_revision)?;
    let old = Path::new(&op.old_root).join(&op.old_relative);
    let temporary = backup(op);

    if old.try_exists().map_err(|error| error.to_string())? {
        let verified_old = verified(&op.old_root, &op.old_relative, &op.old_revision)?;

        if verified_old
            .canonicalize()
            .map_err(|error| error.to_string())?
            == incoming.canonicalize().map_err(|error| error.to_string())?
        {
            return Err(nexa_util::i18n::text(
                "Старый и новый пути указывают на один файл; очистка остановлена",
            )
            .to_owned());
        }

        if let Some(path) = &temporary {
            verify_backup(op, path)?;

            if !disk_sync::equal_files(&verified_old, path)? {
                return Err(
                    nexa_util::i18n::text("Временная резервная копия замены отсутствует или изменилась; очистка остановлена")
                        .to_owned(),
                );
            }
        }

        verified(&op.new_root, &op.new_relative, &op.new_revision)?;
        fs::remove_file(verified_old).map_err(|_| {
            nexa_util::i18n::text(
                "Замена сохранена, но старый файл не удалось удалить. Повторите синхронизацию с диском.",
            )
            .to_owned()
        })?;

        tracing::debug!(operation_id = op.id, "Replaced original deleted");
    }

    if let Some(path) = temporary
        && path.try_exists().map_err(|error| error.to_string())?
    {
        verify_backup(op, &path)?;
        verified(&op.new_root, &op.new_relative, &op.new_revision)?;
        fs::remove_file(path).map_err(|_| {
            nexa_util::i18n::text(
                "Старый файл удалён, но временную резервную копию не удалось удалить. Повторите синхронизацию с диском.",
            )
            .to_owned()
        })?;

        tracing::debug!(operation_id = op.id, "Temporary replacement backup deleted");
    }

    Ok(())
}

fn verify_backup(op: &Operation, path: &Path) -> Result<(), String> {
    let root = op.backup_root.as_ref().ok_or("Missing backup directory")?;
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("Invalid backup filename")?;

    verified(root, name, &op.old_revision)
        .map(|_| ())
        .map_err(|_| {
            nexa_util::i18n::text(
                "Временная резервная копия замены отсутствует или изменилась; очистка остановлена",
            )
            .to_owned()
        })
}

pub(crate) fn recover(connection: &mut Connection) -> Result<(), String> {
    let pending = {
        let mut statement = connection
            .prepare("SELECT * FROM media_replacements WHERE finished=0 ORDER BY id")
            .map_err(|error| error.to_string())?;
        statement
            .query_map([], Operation::read)
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?
    };

    for op in pending {
        tracing::warn!(
            operation_id = op.id,
            "Recovering interrupted media replacement"
        );

        let operation_id = op.id;

        if let Err(error) = finish(connection, op) {
            if abandon_uncommitted(connection, operation_id)? {
                tracing::warn!(
                    operation_id,
                    "Uncommitted replacement abandoned; originals and any backup retained"
                );
            } else {
                return Err(error);
            }
        }
    }

    Ok(())
}

pub(super) fn begin(
    connection: &mut Connection,
    settings: &Config,
    backups: &Path,
    request: Request,
) -> Result<Report, String> {
    let main_id = checked_id(request.main_id)?;
    let stage_id = checked_id(request.stage_id)?;

    if main_id == stage_id {
        return Err(nexa_util::i18n::text("Нельзя заменить файл самим собой").to_owned());
    }

    let main = record(connection, main_id)?;
    let incoming = record(connection, stage_id)?;

    if !is_main(&main, settings) || !is_stage(&incoming, settings) {
        return Err(
            nexa_util::i18n::text("Файлы находятся вне текущей библиотеки или входящих").to_owned(),
        );
    }

    if token(&main) != request.main_token
        || token(&incoming) != request.stage_token
        || settings.sync_structure != request.sync_with_disk
    {
        return Err(nexa_util::i18n::text(
            "Файлы или настройки синхронизации изменились; перезагрузите данные перед заменой",
        )
        .to_owned());
    }

    if main.kind != incoming.kind {
        return Err(nexa_util::i18n::text("Для замены требуется тот же тип медиафайла").to_owned());
    }

    let old_revision = main.file_revision.clone().ok_or_else(|| {
        nexa_util::i18n::text("Перед заменой повторно просканируйте библиотеку").to_owned()
    })?;
    let new_revision = incoming.file_revision.clone().ok_or_else(|| {
        nexa_util::i18n::text("Перед заменой повторно просканируйте входящие").to_owned()
    })?;

    let mut op = Operation {
        id: 0,
        main_id,
        stage_id,
        old_source: main.source_id,
        old_root: main.root_path.clone(),
        old_relative: main.relative_path.clone(),
        old_revision,
        new_source: incoming.source_id,
        new_root: incoming.root_path.clone(),
        new_relative: incoming.relative_path.clone(),
        new_revision,
        library_root: root(settings)?,
        backup_root: settings
            .sync_structure
            .then(|| backups.to_string_lossy().into_owned()),
        committed: 0,
        delete_old: 1,
    };

    // Reject changed bytes/alias paths before creating durable intent.
    let a = verified(&op.old_root, &op.old_relative, &op.old_revision)?;
    let b = verified(&op.new_root, &op.new_relative, &op.new_revision)?;

    if a.canonicalize().map_err(|error| error.to_string())?
        == b.canonicalize().map_err(|error| error.to_string())?
    {
        return Err(nexa_util::i18n::text("Нельзя заменить файл самим собой").to_owned());
    }

    op.id = connection
        .query_row(
            concat!(
                "INSERT INTO media_replacements(main_id,stage_id,old_source,old_root,",
                "old_relative,old_revision,new_source,new_root,new_relative,new_revision,",
                "incoming_filename,library_root,backup_root,delete_old) ",
                "VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,1) RETURNING id",
            ),
            params![
                main_id,
                stage_id,
                op.old_source,
                op.old_root,
                op.old_relative,
                op.old_revision,
                op.new_source,
                op.new_root,
                op.new_relative,
                op.new_revision,
                incoming.original_filename,
                op.library_root,
                op.backup_root,
            ],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;

    let operation_id = op.id;
    let result = finish(connection, op);

    if result.is_err() && abandon_uncommitted(connection, operation_id)? {
        tracing::warn!(
            operation_id,
            "Replacement cancelled before commit; originals retained"
        );
    }

    result
}

fn abandon_uncommitted(connection: &Connection, operation_id: i64) -> Result<bool, String> {
    Ok(connection
        .execute(
            "UPDATE media_replacements SET finished=1 WHERE id=? AND committed=0",
            [operation_id],
        )
        .map_err(|error| error.to_string())?
        == 1)
}

fn checked_id(value: i64) -> Result<i64, String> {
    (value > 0)
        .then_some(value)
        .ok_or_else(|| nexa_util::i18n::text("Некорректный идентификатор медиафайла").to_owned())
}

/// Executes one user-confirmed replacement. The caller owns the catalog
/// operation lock; this function recovers pending intent first and then writes.
pub fn replace(paths: &Paths, settings: &Config, request: Request) -> Result<Report, String> {
    let backups = super::backup(paths);
    let mut connection = catalog_db::open_write(paths)?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")
        .map_err(|error| error.to_string())?;

    recover(&mut connection)?;

    tracing::info!("Media replacement started");

    begin(&mut connection, settings, &backups, request)
}
