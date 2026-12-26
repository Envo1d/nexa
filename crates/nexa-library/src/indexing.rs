//! Media indexing for the active-mode catalog.
//!
//! Covers discovery, technical extraction, batching and missing-file
//! reconciliation. Shell and filesystem work never run inside a write
//! transaction, and an incomplete traversal never marks unseen records as
//! missing.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rusqlite::{
    Connection, OpenFlags, OptionalExtension, TransactionBehavior, params, params_from_iter,
};

use nexa_media::media_metadata::{self, MediaKind};
use nexa_platform::config::{Config, Paths};

/// A Shell property handler is third-party code that may never return for a
/// damaged or unavailable file. One such file must not stall the whole scan.
const METADATA_TIMEOUT: Duration = Duration::from_secs(30);

/// Extraction slower than this is logged, to identify scans that look stuck.
const SLOW_METADATA: Duration = Duration::from_secs(5);

/// Runs the shared Shell extractor on a fresh thread. `media_metadata` needs a
/// single-threaded COM apartment, but GPUI's background executor runs on Windows
/// thread-pool workers that are already in the multithreaded apartment, where
/// `CoInitializeEx` returns `RPC_E_CHANGED_MODE` and every file would fail
/// extraction.
pub(crate) fn query_metadata(
    path: &Path,
    kind: MediaKind,
) -> Result<media_metadata::MediaMetadata, media_metadata::MetadataError> {
    let path = path.to_path_buf();

    run_bounded(METADATA_TIMEOUT, move || {
        media_metadata::query_media_metadata(&path, kind)
    })
}

/// Waits for the worker at most `timeout`. A blocked Shell call cannot be
/// cancelled safely, so an overdue worker is detached and its result discarded.
fn run_bounded<T: Send + 'static>(
    timeout: Duration,
    work: impl FnOnce() -> Result<T, media_metadata::MetadataError> + Send + 'static,
) -> Result<T, media_metadata::MetadataError> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let started = Instant::now();

    let worker = thread::Builder::new()
        .name("nexa-media-metadata".into())
        .spawn(move || {
            // The receiver is gone only after a timeout.
            let _ = sender.send(work());
        })
        .map_err(|error| {
            tracing::error!(%error, "Metadata worker thread could not start");
            media_metadata::MetadataError::File(error)
        })?;

    match receiver.recv_timeout(timeout) {
        Ok(result) => {
            let elapsed = started.elapsed();

            if elapsed >= SLOW_METADATA {
                tracing::warn!(
                    operation = "media_metadata",
                    elapsed_ms = elapsed.as_millis() as u64,
                    "Slow metadata extraction"
                );
            }

            result
        }
        Err(RecvTimeoutError::Timeout) => {
            tracing::warn!(
                operation = "media_metadata",
                timeout_ms = timeout.as_millis() as u64,
                "Metadata extraction timed out; file marked failed"
            );

            Err(media_metadata::MetadataError::TimedOut)
        }
        Err(RecvTimeoutError::Disconnected) => match worker.join() {
            Err(panic) => std::panic::resume_unwind(panic),
            Ok(()) => unreachable!("metadata worker exited without a result"),
        },
    }
}

const BATCH: usize = 64;
/// Files extracted at once. More would mostly make a hard drive seek.
const MAX_EXTRACTORS: usize = 4;
pub(crate) const EXTRACTOR_VERSION: i64 = 1;
const MAX_DEPTH: usize = 256;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Library,
    Stage,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Stage => "stage",
        }
    }

    pub fn configured_root(self, config: &Config) -> Option<&str> {
        match self {
            Self::Library => config.library_path.as_deref(),
            Self::Stage => config.staging_path.as_deref(),
        }
    }

    fn missing_root_message(self) -> &'static str {
        match self {
            Self::Library => "Save a Library directory in Settings first",
            Self::Stage => "Save a Stage directory in Settings first",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ScanStatus {
    pub running: bool,
    pub scanned: u64,
    pub extracted: u64,
    pub errors: u64,
    pub message: String,
}

#[derive(Clone)]
struct Discovered {
    path: PathBuf,
    relative: String,
    extension: String,
    kind: MediaKind,
    size: i64,
    modified: Option<i64>,
    created: Option<i64>,
    revision: String,
}

struct Prepared {
    file: Discovered,
    metadata: Option<media_metadata::MediaMetadata>,
    failed: bool,
}

struct Scan<'a> {
    connection: &'a mut Connection,
    source: i64,
    marker: i64,
    status: ScanStatus,
    traversal_errors: u64,
}

/// Indexes one source and reports committed-batch progress to the caller.
pub fn scan_with_progress(
    paths: &Paths,
    config: &Config,
    kind: SourceKind,
    mut report: impl FnMut(&ScanStatus),
) -> Result<ScanStatus, String> {
    let root = kind
        .configured_root(config)
        .ok_or_else(|| kind.missing_root_message().to_owned())?;

    if !paths.database.is_file() {
        return Err(format!(
            "Catalog database not found: {}",
            paths.database.display()
        ));
    }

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

    tracing::info!(source_kind = kind.as_str(), root, "Media scan started");

    let root = checked_root(Path::new(root), kind, config)?;
    let excluded = (kind == SourceKind::Library)
        .then_some(config.staging_path.as_deref())
        .flatten()
        .map(|value| {
            Path::new(value)
                .canonicalize()
                .unwrap_or_else(|_| PathBuf::from(value))
        });

    scan_source(
        &mut connection,
        root,
        kind,
        excluded.as_deref(),
        paths,
        &mut report,
    )
}

fn scan_source(
    connection: &mut Connection,
    root: PathBuf,
    kind: SourceKind,
    excluded: Option<&Path>,
    paths: &Paths,
    report: &mut dyn FnMut(&ScanStatus),
) -> Result<ScanStatus, String> {
    let previous: Option<i64> = connection
        .query_row("SELECT max(last_seen_at) FROM media", [], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    let marker = now().max(previous.unwrap_or(0).saturating_add(1));

    let source = activate_source(connection, &root, marker, kind)?;

    let mut scan = Scan {
        connection,
        source,
        marker,
        status: ScanStatus {
            running: true,
            message: format!("Scanning {}…", kind.as_str()),
            ..Default::default()
        },
        traversal_errors: 0,
    };

    let mut buffer = Vec::with_capacity(BATCH);

    report(&scan.status);
    walk(&mut scan, &root, &root, excluded, 0, &mut buffer, report)?;

    if !buffer.is_empty() {
        flush(&mut scan, &mut buffer, report)?;
    }

    let complete = scan.traversal_errors == 0;
    reconcile(
        scan.connection,
        source,
        marker,
        complete,
        scan.traversal_errors,
    )?;

    let mut status = scan.status;
    status.running = false;
    status.message = if complete {
        format!("{} scan complete", kind.as_str())
    } else {
        "Incomplete scan; unseen files preserved".into()
    };

    tracing::info!(
        source_kind = kind.as_str(),
        scanned = status.scanned,
        extracted = status.extracted,
        errors = status.errors,
        database = %paths.database.display(),
        "Media scan completed"
    );

    report(&status);

    Ok(status)
}

fn checked_root(root: &Path, kind: SourceKind, config: &Config) -> Result<PathBuf, String> {
    if !root.is_absolute() {
        return Err("Media directory must be absolute".into());
    }

    if !std::fs::metadata(root)
        .map_err(|_| "Media directory is unavailable")?
        .is_dir()
    {
        return Err("Media path is not a directory".into());
    }

    std::fs::read_dir(root).map_err(|_| "Media directory cannot be read")?;

    if kind == SourceKind::Library
        && let Some(staging) = config.staging_path.as_deref()
    {
        let staging = Path::new(staging)
            .canonicalize()
            .unwrap_or_else(|_| PathBuf::from(staging));
        let library = root
            .canonicalize()
            .map_err(|_| "Media directory is unavailable")?;

        if library.starts_with(&staging) {
            return Err("Roots must differ and Library must not be inside Stage".into());
        }
    }

    Ok(root.components().collect())
}

/// Activates the Library source used by disk synchronization.
pub(crate) fn activate_library_source(
    connection: &mut Connection,
    root: &Path,
) -> Result<i64, String> {
    activate_source(connection, root, now(), SourceKind::Library)
}

fn activate_source(
    connection: &mut Connection,
    root: &Path,
    marker: i64,
    kind: SourceKind,
) -> Result<i64, String> {
    let root = root.to_str().ok_or("Invalid Unicode media root")?;
    let kind_name = kind.as_str();

    let other_roots: Vec<String> = {
        let mut statement = connection
            .prepare("SELECT root_path FROM sources WHERE is_active=1 AND kind<>?")
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([kind_name], |row| row.get::<_, String>(0))
            .map_err(|error| error.to_string())?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?
    };

    let candidate = PathBuf::from(root);
    let candidate = candidate.canonicalize().unwrap_or(candidate);

    for other in other_roots {
        let other = PathBuf::from(&other);
        let other = other.canonicalize().unwrap_or(other);
        let library = kind == SourceKind::Library;

        if candidate == other
            || (library && candidate.starts_with(&other))
            || (!library && other.starts_with(&candidate))
        {
            return Err("Roots must differ and Library must not be inside Stage".into());
        }
    }

    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;

    let existing: Option<(i64, String)> = transaction
        .query_row(
            "SELECT id, kind FROM sources WHERE path_key = ?",
            [root],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| error.to_string())?;

    if existing.as_ref().is_some_and(|(_, kind)| kind != kind_name) {
        return Err("Root already belongs to another source kind".into());
    }

    transaction
        .execute(
            "UPDATE sources SET is_active = 0 WHERE kind = ?",
            [kind_name],
        )
        .map_err(|error| error.to_string())?;

    let id = if let Some((id, _)) = existing {
        transaction
            .execute("UPDATE sources SET is_active = 1 WHERE id = ?", [id])
            .map_err(|error| error.to_string())?;
        id
    } else {
        transaction
            .query_row(
                concat!(
                    "INSERT INTO sources(kind,root_path,path_key,created_at) ",
                    "VALUES(?,?,?,?) RETURNING id",
                ),
                params![kind_name, root, root, marker],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?
    };

    transaction.commit().map_err(|error| error.to_string())?;

    Ok(id)
}

fn walk(
    scan: &mut Scan<'_>,
    root: &Path,
    directory: &Path,
    excluded: Option<&Path>,
    depth: usize,
    buffer: &mut Vec<Discovered>,
    report: &mut dyn FnMut(&ScanStatus),
) -> Result<(), String> {
    if excluded.is_some_and(|path| {
        directory
            .canonicalize()
            .unwrap_or_else(|_| directory.to_path_buf())
            .starts_with(path)
    }) {
        tracing::debug!("Configured Stage subtree excluded from Library traversal");

        return Ok(());
    }

    if depth > MAX_DEPTH {
        scan.status.errors += 1;
        scan.traversal_errors += 1;

        return Ok(());
    }

    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => {
            scan.status.errors += 1;
            scan.traversal_errors += 1;

            return Ok(());
        }
    };

    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                scan.status.errors += 1;
                scan.traversal_errors += 1;
                continue;
            }
        };

        let file_type = match entry.file_type() {
            Ok(value) => value,
            Err(_) => {
                scan.status.errors += 1;
                scan.traversal_errors += 1;
                continue;
            }
        };

        // Do not follow symlinks/junctions outside the source or into cycles.
        if file_type.is_symlink() {
            continue;
        }

        if file_type.is_dir() {
            walk(
                scan,
                root,
                &entry.path(),
                excluded,
                depth + 1,
                buffer,
                report,
            )?;
        } else if file_type.is_file() {
            match discover(entry.path(), root) {
                Ok(Some(file)) => buffer.push(file),
                Ok(None) => {}
                Err(_) => {
                    scan.status.errors += 1;
                    scan.traversal_errors += 1;
                }
            }

            if buffer.len() == BATCH {
                flush(scan, buffer, report)?;
            }
        }
    }

    Ok(())
}

fn flush(
    scan: &mut Scan<'_>,
    buffer: &mut Vec<Discovered>,
    report: &mut dyn FnMut(&ScanStatus),
) -> Result<(), String> {
    let files = std::mem::take(buffer);
    let count = files.len() as u64;
    let before = scan.status.errors;
    let prepared = prepare(scan.connection, scan.source, files, &mut scan.status)?;

    if prepared.len() as u64 != count {
        scan.traversal_errors += scan.status.errors - before;
    }

    save_batch(scan.connection, scan.source, scan.marker, prepared)?;
    scan.status.scanned += count;

    tracing::debug!(batch_files = count, "Media batch committed");
    report(&scan.status);

    Ok(())
}

fn discover(path: PathBuf, root: &Path) -> Result<Option<Discovered>, String> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let Some(kind) = kind_for_extension(&extension) else {
        return Ok(None);
    };

    let info =
        std::fs::symlink_metadata(&path).map_err(|_| "Cannot inspect media file".to_string())?;

    if !info.file_type().is_file() {
        return Err("Media is no longer a regular file".into());
    }

    let modified = info
        .modified()
        .map_err(|_| "Cannot read file revision".to_string())?;

    let relative = path
        .strip_prefix(root)
        .map_err(|_| "File escaped source root".to_string())?
        .to_str()
        .ok_or("Invalid Unicode path")?
        .to_owned();

    let revision = format!("{}:{modified:?}", info.len());

    Ok(Some(Discovered {
        relative,
        extension,
        kind,
        size: i64::try_from(info.len()).map_err(|_| "File size exceeds database range")?,
        modified: timestamp(modified),
        created: info.created().ok().and_then(timestamp),
        revision,
        path,
    }))
}

pub(crate) fn kind_for_extension(extension: &str) -> Option<MediaKind> {
    match extension {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "avif" | "heic"
        | "heif" => Some(MediaKind::Image),
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpeg" | "mpg" => {
            Some(MediaKind::Video)
        }
        _ => None,
    }
}

fn prepare(
    connection: &Connection,
    source: i64,
    files: Vec<Discovered>,
    status: &mut ScanStatus,
) -> Result<Vec<Prepared>, String> {
    if files.is_empty() {
        return Ok(Vec::new());
    }

    let stored = stored_revisions(connection, source, &files)?;
    let retired = retired_versions(connection, source, &files)?;
    let mut prepared = Vec::with_capacity(files.len());

    let mut kept = Vec::with_capacity(files.len());

    for file in files {
        if retired.contains(&(file.relative.clone(), file.revision.clone())) {
            tracing::debug!(
                source_id = source,
                "Retained replaced version skipped during scan"
            );
            continue;
        }

        let unchanged = stored
            .get(&file.relative)
            .is_some_and(|(revision, version, state)| {
                revision.as_deref() == Some(&file.revision)
                    && *version == EXTRACTOR_VERSION
                    && state == "ready"
            });

        kept.push((file, unchanged));
    }

    let changed: Vec<&Discovered> = kept
        .iter()
        .filter(|(_, unchanged)| !unchanged)
        .map(|(file, _)| file)
        .collect();
    let mut extractions =
        parallel_map(&changed, extractor_count(), |file| extract(file)).into_iter();

    for (file, unchanged) in kept {
        if unchanged {
            prepared.push(Prepared {
                file,
                metadata: None,
                failed: false,
            });
            continue;
        }

        let Some(Extraction::Stable(metadata)) = extractions.next() else {
            status.errors += 1;
            tracing::warn!("Changing media file deferred to next scan");
            continue;
        };
        let failed = metadata.is_none();

        status.extracted += 1;

        if failed {
            status.errors += 1;
        }

        prepared.push(Prepared {
            file,
            metadata,
            failed,
        });
    }

    Ok(prepared)
}

enum Extraction {
    /// The file did not change while it was read; `None` marks a failure.
    Stable(Option<media_metadata::MediaMetadata>),
    Changing,
}

fn extract(file: &Discovered) -> Extraction {
    let result = query_metadata(&file.path, file.kind);
    let stable = discover(
        file.path.clone(),
        file.path.parent().unwrap_or(Path::new("")),
    )
    .ok()
    .flatten()
    .is_some_and(|current| current.revision == file.revision);

    if stable {
        Extraction::Stable(result.ok())
    } else {
        Extraction::Changing
    }
}

fn extractor_count() -> usize {
    thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_EXTRACTORS)
}

/// Applies `work` to every item on up to `workers` threads, the calling one
/// included, and returns the results in item order.
fn parallel_map<T: Sync, R: Send>(
    items: &[T],
    workers: usize,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let run = || {
        let mut done = Vec::new();

        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else {
                return done;
            };

            done.push((index, work(item)));
        }
    };

    let mut results = thread::scope(|scope| {
        // A helper that cannot start only leaves more items to the others.
        let helpers: Vec<_> = (1..workers.min(items.len()))
            .filter_map(|_| {
                thread::Builder::new()
                    .name("nexa-media-extractor".into())
                    .spawn_scoped(scope, run)
                    .inspect_err(|error| {
                        tracing::warn!(%error, "Extraction helper could not start");
                    })
                    .ok()
            })
            .collect();
        let mut results = run();

        for helper in helpers {
            match helper.join() {
                Ok(done) => results.extend(done),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }

        results
    });
    results.sort_unstable_by_key(|(index, _)| *index);

    results.into_iter().map(|(_, result)| result).collect()
}

type StoredRevisions = HashMap<String, (Option<String>, i64, String)>;

fn stored_revisions(
    connection: &Connection,
    source: i64,
    files: &[Discovered],
) -> Result<StoredRevisions, String> {
    let placeholders = vec!["?"; files.len()].join(",");
    let sql = format!(
        concat!(
            "SELECT path_key,file_revision,metadata_version,metadata_state ",
            "FROM media WHERE source_id=? AND path_key IN ({})",
        ),
        placeholders
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(
            params_from_iter(
                std::iter::once(rusqlite::types::Value::Integer(source)).chain(
                    files
                        .iter()
                        .map(|file| rusqlite::types::Value::Text(file.relative.clone())),
                ),
            ),
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    (
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                    ),
                ))
            },
        )
        .map_err(|error| error.to_string())?;

    let mut stored = HashMap::new();

    for row in rows {
        let (path, value) = row.map_err(|error| error.to_string())?;
        stored.insert(path, value);
    }

    Ok(stored)
}

fn retired_versions(
    connection: &Connection,
    source: i64,
    files: &[Discovered],
) -> Result<HashSet<(String, String)>, String> {
    let placeholders = vec!["?"; files.len()].join(",");
    let sql = format!(
        concat!(
            "SELECT old_relative,old_revision FROM media_replacements ",
            "WHERE committed=1 AND delete_old=0 AND backup_root IS NULL ",
            "AND old_source=? AND old_relative IN ({})",
        ),
        placeholders
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(
            params_from_iter(
                std::iter::once(rusqlite::types::Value::Integer(source)).chain(
                    files
                        .iter()
                        .map(|file| rusqlite::types::Value::Text(file.relative.clone())),
                ),
            ),
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .map_err(|error| error.to_string())?;

    let mut retired = HashSet::new();

    for row in rows {
        retired.insert(row.map_err(|error| error.to_string())?);
    }

    Ok(retired)
}

fn save_batch(
    connection: &mut Connection,
    source: i64,
    scan: i64,
    batch: Vec<Prepared>,
) -> Result<(), String> {
    if batch.is_empty() {
        return Ok(());
    }

    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    let library: bool = transaction
        .query_row(
            "SELECT kind='library' FROM sources WHERE id=?",
            [source],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;

    let mut recovered_titles = 0;

    for Prepared {
        file,
        metadata,
        failed,
    } in batch
    {
        let changed = metadata.is_some() || failed;
        let filename = file
            .path
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or("Invalid filename")?;
        let width = metadata
            .as_ref()
            .and_then(|value| value.width)
            .map(i64::from);
        let height = metadata
            .as_ref()
            .and_then(|value| value.height)
            .map(i64::from);

        let id: i64 = transaction
            .query_row(
                concat!(
                    "INSERT INTO media(source_id,relative_path,original_filename,path_key,kind,",
                    "extension,size_bytes,file_modified_at,file_created_at,file_revision,",
                    "metadata_version,metadata_state,width,height,last_seen_at,created_at,",
                    "updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) ",
                    "ON CONFLICT(source_id,path_key) DO UPDATE SET ",
                    "availability='present',size_bytes=excluded.size_bytes,",
                    "file_modified_at=excluded.file_modified_at,",
                    "file_created_at=excluded.file_created_at,",
                    "file_revision=excluded.file_revision,",
                    "metadata_version=excluded.metadata_version,",
                    "metadata_state=CASE WHEN ? THEN excluded.metadata_state ",
                    "ELSE media.metadata_state END,",
                    "width=CASE WHEN ? THEN excluded.width ELSE media.width END,",
                    "height=CASE WHEN ? THEN excluded.height ELSE media.height END,",
                    "last_seen_at=excluded.last_seen_at,updated_at=excluded.updated_at ",
                    "RETURNING id",
                ),
                params![
                    source,
                    file.relative,
                    filename,
                    file.relative,
                    if file.kind == MediaKind::Video {
                        "video"
                    } else {
                        "image"
                    },
                    file.extension,
                    file.size,
                    file.modified,
                    file.created,
                    file.revision,
                    EXTRACTOR_VERSION,
                    if failed { "failed" } else { "ready" },
                    width,
                    height,
                    scan,
                    scan,
                    scan,
                    changed,
                    changed,
                    changed,
                ],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?;

        if file.kind == MediaKind::Video && changed {
            let value = metadata.unwrap_or_default();

            transaction
                .execute(
                    concat!(
                        "INSERT INTO video_metadata(media_id,duration_ms,fps_num,fps_den,",
                        "codec,bitrate_bps) VALUES(?,?,?,?,?,?) ",
                        "ON CONFLICT(media_id) DO UPDATE SET ",
                        "duration_ms=excluded.duration_ms,fps_num=excluded.fps_num,",
                        "fps_den=excluded.fps_den,codec=excluded.codec,",
                        "bitrate_bps=excluded.bitrate_bps",
                    ),
                    params![
                        id,
                        value.duration_ms.and_then(|v| i64::try_from(v).ok()),
                        value.frame_rate.map(|v| i64::from(v.numerator)),
                        value.frame_rate.map(|v| i64::from(v.denominator)),
                        value.codec,
                        value.bitrate_bps.map(i64::from),
                    ],
                )
                .map_err(|error| error.to_string())?;
        }

        // Backfill on every Library scan, including unchanged/failed extraction.
        if library
            && file.kind == MediaKind::Video
            && let Some(title) = video_title_from_filename(filename)
        {
            recovered_titles += transaction
                .execute(
                    concat!(
                        "INSERT INTO video_metadata(media_id,title) VALUES(?,?) ",
                        "ON CONFLICT(media_id) DO UPDATE SET title=excluded.title ",
                        "WHERE video_metadata.title IS NULL OR ",
                        "trim(video_metadata.title,char(9)||char(10)||char(13)||' ')=''",
                    ),
                    params![id, title],
                )
                .map_err(|error| error.to_string())?;
        }

        transaction
            .execute(
                concat!(
                    "UPDATE media SET stage_search_key=? ",
                    "WHERE id=? AND stage_search_key IS NULL",
                ),
                params![
                    nexa_util::naming::name_key(&file.path.to_string_lossy().replace('\\', "/")),
                    id
                ],
            )
            .map_err(|error| error.to_string())?;
    }

    transaction.commit().map_err(|error| error.to_string())?;

    if recovered_titles > 0 {
        tracing::info!(
            source_id = source,
            recovered_titles,
            "Missing Library video titles recovered from structured filenames"
        );
    }

    Ok(())
}

fn reconcile(
    connection: &mut Connection,
    source: i64,
    marker: i64,
    complete: bool,
    errors: u64,
) -> Result<bool, String> {
    if !complete || errors != 0 {
        return Ok(false);
    }

    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    transaction
        .execute(
            concat!(
                "UPDATE media SET availability='missing',updated_at=? ",
                "WHERE source_id=? AND last_seen_at<>?",
            ),
            params![marker, source, marker],
        )
        .map_err(|error| error.to_string())?;
    transaction
        .execute(
            "UPDATE sources SET last_successful_scan_at=? WHERE id=?",
            params![marker, source],
        )
        .map_err(|error| error.to_string())?;
    transaction.commit().map_err(|error| error.to_string())?;

    Ok(true)
}

pub(crate) fn video_title_from_filename(filename: &str) -> Option<&str> {
    let stem = Path::new(filename).file_stem()?.to_str()?.trim();
    let artist_start = stem.rfind(" [")?;
    let (name, attribution) = stem.split_at(artist_start);
    let (artist, suffix) = attribution.strip_prefix(" [")?.split_once(']')?;

    if artist.trim().is_empty() || artist.contains(['[', ']']) {
        return None;
    }

    let suffix = suffix.trim();

    if !suffix.is_empty() {
        let index = suffix.strip_prefix("- ")?;

        if index.is_empty()
            || !index.bytes().all(|b| b.is_ascii_digit())
            || index.parse::<u64>().ok()? == 0
        {
            return None;
        }
    }

    let (characters, title) = name.split_once(" - ")?;
    let title = title.trim();

    if characters.trim().is_empty() || title.is_empty() {
        return None;
    }

    Some(title)
}

fn now() -> i64 {
    timestamp(SystemTime::now()).unwrap_or(0)
}

fn timestamp(time: SystemTime) -> Option<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(value) => i64::try_from(value.as_millis()).ok(),
        Err(error) => i64::try_from(error.duration().as_millis())
            .ok()
            .map(|value| -value),
    }
}

#[cfg(test)]
mod tests;
