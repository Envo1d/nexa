//! Resume-safe disk structure synchronization for the active Library catalog.
//!
//! Files are examined and moved only after the catalog agrees on their current
//! revision. Every move journals its intent, publishes without overwriting, then
//! commits the new relative path before deleting the source.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::indexing;
use nexa_platform::config::{Config, Paths};
use nexa_util::naming::name_key;

mod date_order;
mod planning;

pub use date_order::{DateDirection, DateField, DateOrderFile, DateOrderGroup, date_order_groups};
use planning::targets;

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Default)]
pub struct Status {
    pub running: bool,
    pub completed: u64,
    pub total: u64,
}

#[derive(Clone)]
struct Operation {
    media_id: i64,
    source_root: String,
    source_relative: String,
    source_revision: String,
    target_source: i64,
    target_root: String,
    target_relative: String,
}

/// Whether an interrupted move or replacement waits to be finished. Such work
/// must not be postponed.
pub fn recovery_pending(paths: &Paths) -> Result<bool, String> {
    let connection = nexa_catalog::catalog_db::open_read(paths)?;

    connection
        .query_row(
            concat!(
                "SELECT EXISTS(SELECT 1 FROM file_operations) ",
                "OR EXISTS(SELECT 1 FROM media_replacements WHERE finished=0)",
            ),
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())
}

pub fn run(
    paths: &Paths,
    config: &Config,
    mut proceed: impl FnMut() -> bool,
    mut report: impl FnMut(&Status),
) -> Result<Status, String> {
    let mut connection = Connection::open_with_flags(
        &paths.database,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| format!("Cannot open the catalog database: {error}"))?;
    connection
        .busy_timeout(BUSY_TIMEOUT)
        .map_err(|error| error.to_string())?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")
        .map_err(|error| error.to_string())?;

    let mut status = Status {
        running: true,
        ..Default::default()
    };
    report(&status);

    recover(&mut connection)?;
    crate::replacement::recover(&mut connection)?;

    if !config.sync_structure {
        tracing::info!(
            operation = "disk_sync",
            "Disk synchronization skipped: structure synchronization is off"
        );
        status.running = false;
        report(&status);

        return Ok(status);
    }

    let root = config
        .library_path
        .as_ref()
        .ok_or("Choose a Library directory before synchronizing")?;
    let root = Path::new(root)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned();
    let source = indexing::activate_library_source(&mut connection, Path::new(&root))?;
    let plan = targets(&connection, &root, config)?;

    status.total = plan.iter().filter(|entry| needs_move(entry, &root)).count() as u64;
    report(&status);

    execute_plan(
        &mut connection,
        source,
        &root,
        plan,
        &mut proceed,
        |completed| {
            status.completed = completed;

            if completed.is_multiple_of(16) {
                report(&status);
            }
        },
    )?;

    status.running = false;
    report(&status);

    Ok(status)
}

/// Resumes interrupted moves and replacement cleanup without planning new work.
/// What the managed file name and folder are built from.
pub struct Naming<'a> {
    pub video: bool,
    pub characters: &'a [String],
    pub copyright: Option<&'a str>,
    pub artist: &'a str,
    pub title: Option<&'a str>,
    pub fallback: &'a str,
    pub extension: &'a str,
}

/// Where a file with these values would be stored when the library structure
/// is kept in sync, relative to the library folder.
pub fn preview_target(config: &Config, naming: &Naming<'_>) -> Option<String> {
    let (folder, stem, extension) = planning::derive(config, naming).ok()??;

    Some(
        folder
            .join(format!("{stem}.{extension}"))
            .display()
            .to_string(),
    )
}

pub fn recover_catalog(paths: &Paths) -> Result<(), String> {
    let mut connection = Connection::open_with_flags(
        &paths.database,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| format!("Cannot open the catalog database: {error}"))?;
    connection
        .busy_timeout(BUSY_TIMEOUT)
        .map_err(|error| error.to_string())?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")
        .map_err(|error| error.to_string())?;

    recover(&mut connection)?;
    crate::replacement::recover(&mut connection)
}

fn recover(connection: &mut Connection) -> Result<(), String> {
    let mut statement = connection
        .prepare(concat!(
            "SELECT media_id,source_root,source_relative,source_revision,target_source,",
            "target_root,target_relative FROM file_operations ORDER BY media_id",
        ))
        .map_err(|error| error.to_string())?;
    let operations = statement
        .query_map([], |row| {
            Ok(Operation {
                media_id: row.get(0)?,
                source_root: row.get(1)?,
                source_relative: row.get(2)?,
                source_revision: row.get(3)?,
                target_source: row.get(4)?,
                target_root: row.get(5)?,
                target_relative: row.get(6)?,
            })
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    drop(statement);

    for operation in operations {
        tracing::warn!(media_id = operation.media_id, "Recovering interrupted move");
        finish(connection, &operation, true)?;
    }

    Ok(())
}

fn needs_move(entry: &(i64, String, String, String), root: &str) -> bool {
    entry.2 != root || entry.3 != entry.1
}

fn execute_plan(
    connection: &mut Connection,
    source: i64,
    root: &str,
    plan: Vec<(i64, String, String, String)>,
    proceed: &mut impl FnMut() -> bool,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    if !proceed() {
        return Ok(());
    }

    let mut destinations = HashSet::new();
    let mut occupied = HashMap::new();

    for (id, destination, current_root, current_relative) in &plan {
        if !destinations.insert(name_key(destination)) {
            return Err(
                "Generated destination names collide; edit the conflicting metadata".into(),
            );
        }

        if current_root == root {
            occupied.insert(name_key(current_relative), *id);
        }
    }

    for entry @ (id, destination, _, _) in &plan {
        if !needs_move(entry, root) {
            continue;
        }

        let existing: Option<i64> = connection
            .query_row(
                "SELECT id FROM media WHERE source_id=? AND path_key=?",
                params![source, destination],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| error.to_string())?;

        if existing.is_some_and(|other| {
            other != *id && occupied.get(&name_key(destination)) != Some(&other)
        }) {
            return Err(
                "Destination belongs to another indexed record; rescan or resolve the conflict"
                    .into(),
            );
        }

        let destination_key = name_key(destination);
        let exists = relative(Path::new(root), destination, false)?
            .try_exists()
            .map_err(|error| error.to_string())?;

        if exists && !occupied.contains_key(&destination_key) {
            return Err(format!(
                "Destination {} already exists; resolve the conflict and retry. Existing content was preserved",
                plan.iter()
                    .find(|entry| entry.0 == *id)
                    .ok_or("Missing plan entry")?
                    .1
            ));
        }
    }

    let mut positions: HashMap<i64, String> = occupied
        .iter()
        .map(|(path, id)| (*id, path.clone()))
        .collect();
    let mut completed = 0;

    for entry @ (id, destination, _, _) in &plan {
        if !needs_move(entry, root) {
            continue;
        }

        if !proceed() {
            return Ok(());
        }

        let key = name_key(destination);

        if let Some(other) = occupied.get(&key).copied() {
            let owner = plan
                .iter()
                .find(|entry| entry.0 == other)
                .ok_or("Missing destination owner")?;
            let unchanged = other == *id && owner.2 == root && owner.3 == *destination;

            if !unchanged {
                let extension = Path::new(&owner.1)
                    .extension()
                    .and_then(|value| value.to_str())
                    .ok_or("Missing extension")?;
                let neutral = format!(".nexa-sync-{other}.{extension}");
                relocate(connection, other, source, root, &neutral)?;

                if let Some(old) = positions.insert(other, name_key(&neutral)) {
                    occupied.remove(&old);
                }
                occupied.insert(name_key(&neutral), other);
            }
        }

        relocate(connection, *id, source, root, destination)?;

        if let Some(old) = positions.insert(*id, key.clone()) {
            occupied.remove(&old);
        }
        occupied.insert(key, *id);
        completed += 1;
        progress(completed);
    }

    Ok(())
}

fn relocate(
    connection: &mut Connection,
    id: i64,
    target_source: i64,
    root: &str,
    destination: &str,
) -> Result<(), String> {
    let (source_root, source_relative, file_revision): (String, String, Option<String>) = connection
        .query_row(
            concat!(
                "SELECT s.root_path,m.relative_path,m.file_revision FROM media m JOIN sources s ",
                "ON s.id=m.source_id WHERE m.id=?",
            ),
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|error| error.to_string())?;

    if source_root == root && source_relative == destination {
        return Ok(());
    }

    if relative(Path::new(root), destination, false)?
        .try_exists()
        .map_err(|error| error.to_string())?
    {
        return Err("Destination already exists; existing content was preserved".into());
    }

    let expected = revision(&relative(Path::new(&source_root), &source_relative, false)?)?;

    if file_revision.is_some_and(|value| value != expected) {
        return Err("File changed; rescan before synchronization".into());
    }

    connection
        .execute(
            "INSERT INTO file_operations VALUES(?,?,?,?,?,?,?)",
            params![
                id,
                source_root,
                source_relative,
                expected,
                target_source,
                root,
                destination,
            ],
        )
        .map_err(|error| error.to_string())?;

    finish(
        connection,
        &Operation {
            media_id: id,
            source_root,
            source_relative,
            source_revision: expected,
            target_source,
            target_root: root.into(),
            target_relative: destination.into(),
        },
        false,
    )
}

fn finish(
    connection: &mut Connection,
    operation: &Operation,
    recovery: bool,
) -> Result<(), String> {
    let source = relative(
        Path::new(&operation.source_root),
        &operation.source_relative,
        false,
    )?;
    let target = relative(
        Path::new(&operation.target_root),
        &operation.target_relative,
        true,
    )?;

    if source.exists() {
        if revision(&source)? != operation.source_revision {
            return Err("Source changed during synchronization; rescan and retry".into());
        }

        if target.exists() {
            if !recovery || !equal_files(&source, &target)? {
                return Err("Destination already exists; existing content was preserved".into());
            }
        } else if fs::hard_link(&source, &target).is_err() {
            publish_copy(&source, &target)?;
        }

        if revision(&source)? != operation.source_revision || !equal_files(&source, &target)? {
            return Err("File changed while copying; both copies retained".into());
        }
    } else if !recovery {
        return Err("Source file is unavailable".into());
    }

    let destination_revision = revision(&target)?;
    let (current_source, current_relative): (i64, String) = connection
        .query_row(
            "SELECT source_id,relative_path FROM media WHERE id=?",
            [operation.media_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|error| error.to_string())?;

    if !source.exists()
        && (current_source != operation.target_source
            || current_relative != operation.target_relative)
    {
        return Err(
            "Interrupted move requires recovery: source missing before database commit".into(),
        );
    }

    let stage_search_key = name_key(
        &Path::new(&operation.target_root)
            .join(&operation.target_relative)
            .to_string_lossy()
            .replace('\\', "/"),
    );

    connection
        .execute(
            concat!(
                "UPDATE media SET source_id=?,relative_path=?,path_key=?,stage_search_key=?,",
                "file_revision=?,availability='present',updated_at=? WHERE id=?",
            ),
            params![
                operation.target_source,
                operation.target_relative,
                operation.target_relative,
                stage_search_key,
                destination_revision,
                now(),
                operation.media_id,
            ],
        )
        .map_err(|error| error.to_string())?;

    if source.exists() {
        if revision(&source)? != operation.source_revision || !equal_files(&source, &target)? {
            return Err("Source changed before cleanup; copies retained".into());
        }

        fs::remove_file(&source).map_err(|error| error.to_string())?;
        let root = Path::new(&operation.source_root);
        let mut parent = source.parent();

        while let Some(path) = parent {
            if path == root || !path.starts_with(root) || fs::remove_dir(path).is_err() {
                break;
            }
            parent = path.parent();
        }
    }

    connection
        .execute(
            "DELETE FROM file_operations WHERE media_id=?",
            [operation.media_id],
        )
        .map_err(|error| error.to_string())?;

    tracing::debug!(
        media_id = operation.media_id,
        recovery,
        "Managed move committed"
    );

    Ok(())
}

fn publish_copy(source: &Path, target: &Path) -> Result<(), String> {
    let mut temporary =
        tempfile::NamedTempFile::new_in(target.parent().ok_or("Invalid destination")?)
            .map_err(|error| error.to_string())?;
    let mut input = fs::File::open(source).map_err(|error| error.to_string())?;

    std::io::copy(&mut input, &mut temporary).map_err(|error| error.to_string())?;
    temporary.flush().map_err(|error| error.to_string())?;
    temporary
        .as_file()
        .set_times(
            fs::FileTimes::new().set_modified(
                fs::metadata(source)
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
        .persist_noclobber(target)
        .map_err(|error| error.to_string())?;

    Ok(())
}

fn component(value: &str) -> Result<String, String> {
    let value: String = value
        .chars()
        .map(|character| {
            if character.is_control() || "<>:\"/\\|?*".contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect();
    let mut value = value.trim().trim_end_matches(['.', ' ']).to_string();

    if value.is_empty() || value == "." || value == ".." {
        return Err("Filename component is empty".into());
    }

    let base = value.split('.').next().unwrap_or("").to_ascii_uppercase();

    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && matches!(base.as_bytes()[3], b'1'..=b'9'))
    {
        value.insert(0, '_');
    }

    if value.encode_utf16().count() > 240 {
        return Err("Filename component is too long".into());
    }

    Ok(value)
}

pub(crate) fn relative(root: &Path, value: &str, create: bool) -> Result<PathBuf, String> {
    if !root.is_absolute()
        || Path::new(value)
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || value.is_empty()
    {
        return Err("Invalid managed path".into());
    }

    let canonical_root = root
        .canonicalize()
        .map_err(|_| "Library/source directory is unavailable")?;
    let mut current = root.to_path_buf();
    let parts: Vec<_> = Path::new(value).components().collect();

    for (index, part) in parts.iter().enumerate() {
        current.push(part.as_os_str());

        if create && index + 1 < parts.len() && !current.exists() {
            fs::create_dir(&current).map_err(|error| error.to_string())?;
        }

        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink()
                    || !current
                        .canonicalize()
                        .map_err(|error| error.to_string())?
                        .starts_with(&canonical_root)
                {
                    return Err("Managed path crosses a link or source boundary".into());
                }

                if index + 1 < parts.len() && !metadata.is_dir() {
                    return Err("Destination parent is not a directory".into());
                }

                if index + 1 == parts.len() && !metadata.is_file() {
                    return Err("Only regular media files are supported".into());
                }
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && (!create || index + 1 == parts.len()) =>
            {
                return Ok(root.join(value));
            }
            Err(error) => return Err(error.to_string()),
        }
    }

    Ok(current)
}

pub(crate) fn revision(path: &Path) -> Result<String, String> {
    let metadata = fs::metadata(path).map_err(|error| error.to_string())?;

    Ok(format!(
        "{}:{:?}",
        metadata.len(),
        metadata.modified().map_err(|error| error.to_string())?
    ))
}

pub(crate) fn equal_files(a: &Path, b: &Path) -> Result<bool, String> {
    if fs::metadata(a).map_err(|error| error.to_string())?.len()
        != fs::metadata(b).map_err(|error| error.to_string())?.len()
    {
        return Ok(false);
    }

    let mut a = fs::File::open(a).map_err(|error| error.to_string())?;
    let mut b = fs::File::open(b).map_err(|error| error.to_string())?;
    let mut left = [0; 65536];
    let mut right = [0; 65536];

    loop {
        let count = a.read(&mut left).map_err(|error| error.to_string())?;
        b.read_exact(&mut right[..count])
            .map_err(|error| error.to_string())?;

        if left[..count] != right[..count] {
            return Ok(false);
        }

        if count == 0 {
            return Ok(true);
        }
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn distribution_order_key(root: &str) -> Result<String, String> {
    serde_json::to_string(&(root, "distribution")).map_err(|error| error.to_string())
}

fn current_position(target: &planning::Target, root: &str) -> Option<u64> {
    let current = Path::new(&target.current_relative);
    let same_destination = name_key(&target.current_root) == name_key(root)
        && name_key(&current.parent()?.to_string_lossy())
            == name_key(&target.folder.to_string_lossy());

    if !same_destination {
        return None;
    }

    let current_stem = name_key(current.file_stem()?.to_str()?);
    let stem = name_key(&target.stem);

    if current_stem == stem {
        return Some(0);
    }

    let suffix = current_stem.strip_prefix(&format!("{stem} - "))?;
    let canonical_index = !suffix.starts_with('0')
        && !suffix.is_empty()
        && suffix.bytes().all(|byte| byte.is_ascii_digit());

    if !canonical_index {
        return None;
    }

    suffix.parse().ok()
}

/// One Library file in a managed naming group, in its current index order.
pub struct OrderFile {
    pub id: i64,
    pub filename: String,
    pub kind: String,
}

/// A complete managed naming group and its persisted order key.
pub struct OrderGroup {
    pub key: String,
    pub files: Vec<OrderFile>,
}

fn order_root(config: &Config) -> Result<String, String> {
    let root = config
        .library_path
        .as_ref()
        .ok_or_else(|| nexa_util::i18n::text("Библиотека не настроена").to_owned())?;

    Ok(Path::new(root)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned())
}

fn find_order_group(
    connection: &Connection,
    root: &str,
    config: &Config,
    id: i64,
) -> Result<(String, Vec<planning::Target>), String> {
    planning::grouped_targets(connection, root, config)?
        .into_iter()
        .find(|(_, group)| group.iter().any(|file| file.id == id))
        .ok_or_else(|| "File no longer belongs to a managed Library group".into())
}

/// Loads the full managed group that contains `id`, ordered like disk sync names it.
pub fn duplicate_order(paths: &Paths, config: &Config, id: i64) -> Result<OrderGroup, String> {
    recover_catalog(paths)?;

    let root = order_root(config)?;
    let connection = nexa_catalog::catalog_db::open_write(paths)?;
    let (key, group) = find_order_group(&connection, &root, config, id)?;

    tracing::debug!(files = group.len(), "Duplicate order group loaded");

    let files = group
        .into_iter()
        .map(|target| {
            Ok(OrderFile {
                id: target.id,
                filename: Path::new(&target.current_relative)
                    .file_name()
                    .and_then(|value| value.to_str())
                    .ok_or_else(|| nexa_util::i18n::text("Некорректное имя медиафайла").to_owned())?
                    .to_owned(),
                kind: target.kind,
            })
        })
        .collect::<Result<_, String>>()?;

    Ok(OrderGroup { key, files })
}

/// One group's new index order, with the group state it was planned from.
pub struct OrderUpdate {
    pub key: String,
    pub expected_ids: Vec<i64>,
    pub ids: Vec<i64>,
}

/// Persists a new index order after checking that the group is unchanged.
/// Returns whether the order differs from the loaded one.
pub fn save_duplicate_order(
    paths: &Paths,
    config: &Config,
    key: &str,
    expected_ids: &[i64],
    ids: &[i64],
) -> Result<bool, String> {
    save_orders(
        paths,
        config,
        &[OrderUpdate {
            key: key.to_owned(),
            expected_ids: expected_ids.to_vec(),
            ids: ids.to_vec(),
        }],
    )
}

/// Persists new index orders for several groups in one transaction, after
/// checking that every group is unchanged. Returns whether any order differs
/// from the loaded one.
pub fn save_orders(
    paths: &Paths,
    config: &Config,
    updates: &[OrderUpdate],
) -> Result<bool, String> {
    tracing::info!(
        groups = updates.len(),
        files = updates.iter().map(|update| update.ids.len()).sum::<usize>(),
        "Duplicate order save started"
    );
    recover_catalog(paths)?;

    let root = order_root(config)?;
    let mut connection = nexa_catalog::catalog_db::open_write(paths)?;
    let groups = planning::grouped_targets(&connection, &root, config)?;
    let mut seen_keys = HashSet::new();

    for update in updates {
        let anchor = *update
            .expected_ids
            .first()
            .ok_or_else(|| nexa_util::i18n::text("Группа порядка файлов пуста").to_owned())?;
        let (current_key, group) = groups
            .iter()
            .find(|(_, group)| group.iter().any(|file| file.id == anchor))
            .ok_or_else(|| "File no longer belongs to a managed Library group".to_owned())?;
        let current: Vec<i64> = group.iter().map(|file| file.id).collect();
        let members: HashSet<&i64> = update.ids.iter().collect();

        if *current_key != update.key
            || current != update.expected_ids
            || !seen_keys.insert(update.key.as_str())
        {
            return Err(nexa_util::i18n::text(
                "Группа изменилась. Перезагрузите её перед сохранением порядка.",
            )
            .to_owned());
        }

        if update.ids.len() != current.len()
            || members.len() != update.ids.len()
            || !current.iter().all(|id| members.contains(id))
        {
            return Err(nexa_util::i18n::text(
                "Порядок должен содержать каждый файл группы ровно один раз",
            )
            .to_owned());
        }
    }

    let transaction = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;

    for update in updates {
        for (position, id) in update.ids.iter().enumerate() {
            transaction
                .execute(
                    "UPDATE media SET naming_order_key=?,naming_order=?,updated_at=? WHERE id=?",
                    params![update.key, position as i64, now(), id],
                )
                .map_err(|error| error.to_string())?;
        }
    }

    transaction.commit().map_err(|error| error.to_string())?;

    let changed = updates
        .iter()
        .any(|update| update.expected_ids != update.ids);
    tracing::info!(order_changed = changed, "Duplicate order saved");

    Ok(changed)
}

#[cfg(test)]
mod tests;
