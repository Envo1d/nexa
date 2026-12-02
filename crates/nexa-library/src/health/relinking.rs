use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};

use nexa_platform::config::{Config, Paths};
use nexa_util::naming::name_key;

#[derive(Clone)]
pub struct Proposal {
    pub token: String,
    pub path: String,
    pub consumes_discovery: bool,
}

#[derive(Clone)]
struct Record {
    id: i64,
    relative_path: String,
    kind: String,
    availability: String,
    favorite: i64,
    artist_id: Option<i64>,
    needs_distribution: i64,
    library_assignment: Option<String>,
    naming_order_key: Option<String>,
    title: Option<String>,
    root_path: String,
    source_kind: String,
    tags: Option<String>,
    copyrights: Option<String>,
    characters: Option<String>,
}

struct File {
    path: PathBuf,
    relative: String,
    extension: String,
    kind: String,
    size: i64,
    modified: Option<i64>,
    created: Option<i64>,
    revision: String,
}

struct Prepared {
    source: Record,
    destination: Option<Record>,
    root: PathBuf,
    source_kind: String,
    file: File,
    proposal: Proposal,
}

fn record(connection: &rusqlite::Connection, id: i64) -> Result<Record, String> {
    connection
        .query_row(
            concat!(
                "SELECT m.id,m.relative_path,m.kind,m.availability,m.favorite,m.artist_id,",
                "m.needs_distribution,m.library_assignment,m.naming_order_key,v.title,",
                "s.root_path,s.kind source_kind,",
                "(SELECT group_concat(tag_id,',') FROM (SELECT tag_id FROM media_tags WHERE media_id=m.id ORDER BY tag_id)) tags,",
                "(SELECT group_concat(copyright_id,',') FROM (SELECT copyright_id FROM media_copyrights WHERE media_id=m.id ORDER BY copyright_id)) copyrights,",
                "(SELECT group_concat(character_id,',') FROM (SELECT character_id FROM media_characters WHERE media_id=m.id ORDER BY character_id)) characters ",
                "FROM media m JOIN sources s ON s.id=m.source_id ",
                "LEFT JOIN video_metadata v ON v.media_id=m.id WHERE m.id=?",
            ),
            [id],
            |row| {
                Ok(Record {
                    id: row.get(0)?,
                    relative_path: row.get(1)?,
                    kind: row.get(2)?,
                    availability: row.get(3)?,
                    favorite: row.get(4)?,
                    artist_id: row.get(5)?,
                    needs_distribution: row.get(6)?,
                    library_assignment: row.get(7)?,
                    naming_order_key: row.get(8)?,
                    title: row.get(9)?,
                    root_path: row.get(10)?,
                    source_kind: row.get(11)?,
                    tags: row.get(12)?,
                    copyrights: row.get(13)?,
                    characters: row.get(14)?,
                })
            },
        )
        .optional()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| nexa_util::i18n::text("Запись каталога не найдена").to_owned())
}

fn signature(record: &Record) -> String {
    format!(
        concat!("{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}"),
        record.id,
        record.relative_path,
        record.kind,
        record.availability,
        record.favorite,
        record.artist_id.unwrap_or(-1),
        record.needs_distribution,
        record.library_assignment.as_deref().unwrap_or(""),
        record.naming_order_key.as_deref().unwrap_or(""),
        record.title.as_deref().unwrap_or(""),
        record.root_path,
        record.source_kind,
        record.tags.as_deref().unwrap_or(""),
        record.copyrights.as_deref().unwrap_or(""),
        record.characters.as_deref().unwrap_or(""),
    )
}

fn unannotated(record: &Record) -> bool {
    let inferred = Path::new(&record.relative_path)
        .file_name()
        .and_then(|value| value.to_str())
        .and_then(crate::indexing::video_title_from_filename);
    let automatic_title = record
        .title
        .as_deref()
        .is_none_or(|title| title.is_empty() || Some(title) == inferred);

    record.artist_id.is_none()
        && record.favorite == 0
        && record.needs_distribution == 0
        && record.library_assignment.is_none()
        && record.naming_order_key.is_none()
        && automatic_title
        && [&record.tags, &record.copyrights, &record.characters]
            .iter()
            .all(|value| value.as_deref().is_none_or(str::is_empty))
}

fn ensure_no_journal(
    connection: &rusqlite::Connection,
    id: i64,
    history: bool,
) -> Result<(), String> {
    let pending: bool = connection
        .query_row(
            concat!(
                "SELECT EXISTS(SELECT 1 FROM file_operations WHERE media_id=?) OR ",
                "EXISTS(SELECT 1 FROM media_replacements WHERE (main_id=? OR stage_id=?) AND (? OR finished=0))",
            ),
            params![id, id, id, history],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;

    if pending {
        return Err(nexa_util::i18n::text(
            "У файла есть незавершённая операция или история замены. Устраните конфликт перед привязкой.",
        )
        .into());
    }

    Ok(())
}

fn locate(path: &Path, config: &Config) -> Result<(PathBuf, String, File), String> {
    if !path.is_absolute() {
        return Err("Choose an absolute file path.".into());
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| nexa_util::i18n::text("Выбранный файл недоступен.").to_owned())?;

    for (candidate, kind) in [
        (&config.staging_path, "stage"),
        (&config.library_path, "library"),
    ] {
        if let Some(root) = candidate
            && let Ok(canonical_root) = Path::new(root).canonicalize()
            && let Ok(relative) = canonical.strip_prefix(&canonical_root)
        {
            let root: PathBuf = Path::new(root).components().collect();
            let relative = relative.to_str().ok_or("Invalid Unicode path")?;
            let checked = crate::disk_sync::relative(&root, relative, false)?;
            let file = inspect_file(&checked, &root)?;

            return Ok((root, kind.into(), file));
        }
    }

    let root = canonical
        .parent()
        .ok_or("Invalid selected path")?
        .to_path_buf();
    let relative = canonical
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("Invalid Unicode path")?;
    let checked = crate::disk_sync::relative(&root, relative, false)?;
    let file = inspect_file(&checked, &root)?;

    Ok((root, "external".into(), file))
}

fn inspect_file(path: &Path, root: &Path) -> Result<File, String> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let kind = crate::indexing::kind_for_extension(&extension)
        .ok_or_else(|| nexa_util::i18n::text("Выберите файл того же типа медиа.").to_owned())?;
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|_| nexa_util::i18n::text("Выбранный файл недоступен.").to_owned())?;

    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(nexa_util::i18n::text("Выбранный файл недоступен.").to_owned());
    }

    let relative = path
        .strip_prefix(root)
        .map_err(|_| "File escaped source root".to_string())?
        .to_str()
        .ok_or("Invalid Unicode path")?
        .to_owned();

    Ok(File {
        path: path.to_path_buf(),
        relative,
        extension,
        kind: if kind == nexa_media::media_metadata::MediaKind::Video {
            "video".into()
        } else {
            "image".into()
        },
        size: i64::try_from(metadata.len()).map_err(|error| error.to_string())?,
        modified: metadata.modified().ok().and_then(super::timestamp),
        created: metadata.created().ok().and_then(super::timestamp),
        revision: crate::disk_sync::revision(path)?,
    })
}

fn prepare(paths: &Paths, id: i64, path: &Path, config: &Config) -> Result<Prepared, String> {
    let connection = nexa_catalog::catalog_db::open_read(paths)?;
    let source = record(&connection, id)?;

    if source.availability != "missing" {
        return Err(nexa_util::i18n::text(
            "Запись больше не отмечена отсутствующей. Обновите проверку состояния.",
        )
        .into());
    }

    ensure_no_journal(&connection, id, false)?;
    let old = PathBuf::from(&source.root_path).join(&source.relative_path);
    let (root, mut source_kind, file) = locate(path, config)?;

    match std::fs::symlink_metadata(&old) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Ok(metadata)
            if metadata.is_file()
                && !metadata.file_type().is_symlink()
                && old
                    .canonicalize()
                    .ok()
                    .is_some_and(|old| file.path.canonicalize().ok().as_ref() == Some(&old)) => {}
        _ => {
            return Err(nexa_util::i18n::text(
                "Исходный файл существует или его отсутствие нельзя подтвердить. Привязка отменена.",
            )
            .into());
        }
    }

    if source.kind != file.kind {
        return Err(nexa_util::i18n::text("Выберите файл того же типа медиа.").into());
    }

    if source_kind == "external" {
        source_kind = source.source_kind.clone();
    }

    let target = file
        .path
        .canonicalize()
        .map_err(|_| nexa_util::i18n::text("Выбранный файл недоступен.").to_owned())?;
    let mut cursor: Option<i64> = None;
    let mut destination: Option<Record> = None;

    loop {
        let rows = {
            let mut statement = connection
                .prepare(concat!(
                    "SELECT m.id,s.root_path,m.relative_path FROM media m ",
                    "JOIN sources s ON s.id=m.source_id ",
                    "WHERE (?1 IS NULL OR m.id>?1) AND m.id<>?2 ORDER BY m.id LIMIT 128",
                ))
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map(params![cursor, id], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .map_err(|error| error.to_string())?;
            let mut values = Vec::new();

            for row in rows {
                values.push(row.map_err(|error| error.to_string())?);
            }

            values
        };

        if rows.is_empty() {
            break;
        }

        cursor = rows.last().map(|row| row.0);

        for (target_id, root, relative) in rows {
            let candidate = PathBuf::from(root).join(relative);
            let matches =
                candidate == target || candidate.canonicalize().ok().as_ref() == Some(&target);

            if !matches {
                continue;
            }

            if destination.is_some() {
                return Err(nexa_util::i18n::text(
                    "На этот файл ссылаются несколько записей каталога. Сначала устраните конфликт.",
                )
                .into());
            }

            let candidate = record(&connection, target_id)?;
            ensure_no_journal(&connection, target_id, true)?;

            if !unannotated(&candidate) {
                return Err(nexa_util::i18n::text(
                    "У выбранного файла уже есть разметка в каталоге. Заменить её привязкой нельзя.",
                )
                .into());
            }

            destination = Some(candidate);
        }
    }

    let token = token(&source, destination.as_ref(), &root, &file, config);
    let proposal = Proposal {
        token,
        path: file.path.to_string_lossy().into_owned(),
        consumes_discovery: destination.is_some(),
    };

    Ok(Prepared {
        source,
        destination,
        root,
        source_kind,
        file,
        proposal,
    })
}

fn token(
    source: &Record,
    destination: Option<&Record>,
    root: &Path,
    file: &File,
    config: &Config,
) -> String {
    let value = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        signature(source),
        destination.map(signature).unwrap_or_default(),
        root.display(),
        file.relative,
        file.revision,
        file.size,
        config.library_path.as_deref().unwrap_or(""),
        config.staging_path.as_deref().unwrap_or(""),
        config.sync_structure,
        config.character_separator,
    );
    let digest = Sha256::digest(value.as_bytes());

    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn inspect(
    paths: &Paths,
    config: &Config,
    id: i64,
    path: &Path,
) -> Result<Proposal, String> {
    Ok(prepare(paths, id, path, config)?.proposal)
}

pub(super) fn confirm(
    paths: &Paths,
    config: &Config,
    id: i64,
    path: &Path,
    token: &str,
) -> Result<(), String> {
    let prepared = prepare(paths, id, path, config)?;

    if token != prepared.proposal.token {
        return Err(
            nexa_util::i18n::text("Файл или каталог изменился. Выберите файл заново.").into(),
        );
    }

    let metadata = crate::indexing::query_metadata(
        &prepared.file.path,
        if prepared.file.kind == "video" {
            nexa_media::media_metadata::MediaKind::Video
        } else {
            nexa_media::media_metadata::MediaKind::Image
        },
    )
    .ok();
    let current = inspect_file(&prepared.file.path, &prepared.root)?;

    if current.revision != prepared.file.revision {
        return Err(
            nexa_util::i18n::text("Файл или каталог изменился. Выберите файл заново.").into(),
        );
    }

    // Revalidate after Shell work and before opening a write transaction.
    let current = prepare(paths, id, path, config)?;

    if current.proposal.token != token {
        return Err(
            nexa_util::i18n::text("Файл или каталог изменился. Выберите файл заново.").into(),
        );
    }

    let mut connection = nexa_catalog::catalog_db::open_write(paths)?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")
        .map_err(|error| error.to_string())?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;
    let root_string = prepared
        .root
        .to_str()
        .ok_or("Invalid Unicode path")?
        .to_owned();
    let existing_source: Option<i64> = transaction
        .query_row(
            "SELECT id FROM sources WHERE path_key=?",
            [&root_string],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    let source = if let Some(source) = existing_source {
        source
    } else {
        transaction
            .query_row(
                concat!(
                    "INSERT INTO sources(kind,root_path,path_key,is_active,created_at) ",
                    "VALUES(?,?,?,0,?) RETURNING id",
                ),
                params![
                    prepared.source_kind,
                    root_string,
                    root_string,
                    super::now_ms()
                ],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?
    };

    if let Some(destination) = &prepared.destination {
        transaction
            .execute("DELETE FROM media WHERE id=?", [destination.id])
            .map_err(|error| error.to_string())?;
    }

    let was_main = prepared.source.library_assignment.is_some()
        || (prepared.source.source_kind == "library" && prepared.source.needs_distribution == 0);
    let assignment = if was_main {
        config
            .library_path
            .as_ref()
            .map(|root| {
                Path::new(root)
                    .components()
                    .collect::<PathBuf>()
                    .to_string_lossy()
                    .into_owned()
            })
            .or(prepared.source.library_assignment.clone())
            .or(Some(prepared.source.root_path.clone()))
    } else {
        None
    };
    let queued = !was_main || prepared.source.needs_distribution != 0;
    let ready = metadata.is_some();
    let file = &prepared.file;
    let key = name_key(&file.path.to_string_lossy().replace('\\', "/"));

    transaction
        .execute(
            concat!(
                "UPDATE media SET source_id=?,relative_path=?,path_key=?,extension=?,",
                "availability='present',size_bytes=?,file_modified_at=?,file_created_at=?,",
                "file_revision=?,metadata_version=?,metadata_state=?,width=?,height=?,",
                "stage_search_key=?,library_assignment=?,needs_distribution=?,",
                "last_seen_at=?,updated_at=? WHERE id=?",
            ),
            params![
                source,
                file.relative,
                file.relative,
                file.extension,
                file.size,
                file.modified,
                file.created,
                file.revision,
                crate::indexing::EXTRACTOR_VERSION,
                if ready { "ready" } else { "failed" },
                metadata
                    .as_ref()
                    .and_then(|value| value.width)
                    .map(i64::from),
                metadata
                    .as_ref()
                    .and_then(|value| value.height)
                    .map(i64::from),
                key,
                assignment,
                queued,
                super::now_ms(),
                super::now_ms(),
                id
            ],
        )
        .map_err(|error| error.to_string())?;

    if file.kind == "video" {
        let metadata = metadata.unwrap_or_default();
        transaction
            .execute(
                concat!(
                    "INSERT INTO video_metadata(media_id,duration_ms,fps_num,fps_den,codec,bitrate_bps) ",
                    "VALUES(?,?,?,?,?,?) ON CONFLICT(media_id) DO UPDATE SET ",
                    "duration_ms=excluded.duration_ms,fps_num=excluded.fps_num,",
                    "fps_den=excluded.fps_den,codec=excluded.codec,bitrate_bps=excluded.bitrate_bps",
                ),
                params![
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
    tracing::info!(
        operation = "health_relink",
        media_id = id,
        "File link restored; catalog identity preserved"
    );

    Ok(())
}
