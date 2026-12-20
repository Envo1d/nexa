//! Files of video compression and the decision on a finished result.
//!
//! The encoder writes beside the original under a name no scan picks up. The
//! original is untouched until the user chooses to replace it, and then goes to
//! the Recycle Bin. A journal beside the settings records every job, so an
//! interrupted encode or decision is finished or cleaned up on the next start.
//!
//! No write transaction is held across filesystem work.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use nexa_catalog::catalog_db;
use nexa_media::media_metadata::MediaKind;
use nexa_platform::config::Paths;
use nexa_util::operations;

use crate::{disk_sync, indexing};

const JOURNAL_FILE: &str = "compression.json";
/// Unfinished encoder output.
const PARTIAL_SUFFIX: &str = "nexa-partial";
/// Finished output that waits for the user's decision.
const RESULT_SUFFIX: &str = "nexa-result";

static JOURNAL: Mutex<()> = Mutex::new(());

/// A present video of the catalog, as it was when the job was prepared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub id: i64,
    pub path: PathBuf,
    pub revision: String,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub codec: Option<String>,
    pub fps: Option<(u32, u32)>,
    pub duration_ms: u64,
}

impl Source {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// Technical data of an encoded file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Output {
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub fps: Option<(u32, u32)>,
    pub duration_ms: u64,
    pub codec: String,
    /// The source had subtitles the container could not keep.
    pub lost_subtitles: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Encoding,
    Ready,
    /// The user chose to replace the original with `target`.
    Replacing {
        target: PathBuf,
    },
    /// The user chose to keep both; the result becomes `target`.
    Keeping {
        target: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub source: Source,
    pub partial: PathBuf,
    pub result: PathBuf,
    /// "mp4" or "webm".
    pub extension: String,
    /// "AV1" or "HEVC".
    pub codec_label: String,
    pub output: Output,
    pub state: State,
}

/// Present Library videos among `ids`, in the given order. A file that no
/// longer matches the catalog is reported rather than encoded.
pub fn sources(paths: &Paths, ids: &[i64]) -> Result<Vec<Source>, String> {
    let connection = catalog_db::open_read(paths)?;
    let mut sources = Vec::with_capacity(ids.len());

    for &id in ids {
        let row = connection
            .query_row(
                concat!(
                    "SELECT s.root_path,m.relative_path,m.file_revision,m.width,m.height,",
                    "v.codec,v.fps_num,v.fps_den,v.duration_ms ",
                    "FROM media m JOIN sources s ON s.id=m.source_id ",
                    "LEFT JOIN video_metadata v ON v.media_id=m.id ",
                    "WHERE m.id=?1 AND m.kind='video' AND m.availability='present'",
                ),
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<u32>>(3)?,
                        row.get::<_, Option<u32>>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, Option<u32>>(6)?,
                        row.get::<_, Option<u32>>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                    ))
                },
            )
            .optional()
            .map_err(|error| error.to_string())?;
        let Some((root, relative, stored, width, height, codec, num, den, duration)) = row else {
            continue;
        };

        let path = Path::new(&root).join(relative);
        let revision =
            disk_sync::revision(&path).map_err(|_| message("Файл недоступен на диске"))?;
        if stored.is_some_and(|stored| stored != revision) {
            return Err(message("Файл изменился. Отсканируйте библиотеку заново."));
        }

        let size = fs::metadata(&path)
            .map_err(|_| message("Файл недоступен на диске"))?
            .len();

        sources.push(Source {
            id,
            path,
            revision,
            size,
            width: width.unwrap_or_default(),
            height: height.unwrap_or_default(),
            codec,
            fps: num.zip(den),
            duration_ms: duration
                .and_then(|value| u64::try_from(value).ok())
                .unwrap_or_default(),
        });
    }

    Ok(sources)
}

/// The jobs on record.
pub fn jobs(paths: &Paths) -> Vec<Job> {
    let _guard = journal_lock();

    read(paths)
}

/// Registers an encode of `source` and reserves its file names.
pub fn begin(
    paths: &Paths,
    source: &Source,
    extension: &str,
    codec_label: &str,
) -> Result<Job, String> {
    let _guard = journal_lock();
    let mut jobs = read(paths);
    if jobs.iter().any(|job| job.source.id == source.id) {
        return Err(message("Для этого файла уже есть задача сжатия"));
    }

    let partial = working_path(&source.path, source.id, PARTIAL_SUFFIX);
    let result = working_path(&source.path, source.id, RESULT_SUFFIX);
    let job = Job {
        source: source.clone(),
        partial,
        result,
        extension: extension.to_owned(),
        codec_label: codec_label.to_owned(),
        output: Output::default(),
        state: State::Encoding,
    };
    jobs.push(job.clone());
    write(paths, &jobs)?;

    tracing::info!(
        operation = "compression",
        media_id = source.id,
        "Encode registered"
    );

    Ok(job)
}

/// Publishes the finished encoder output as a result awaiting a decision.
pub fn complete(paths: &Paths, id: i64, mut output: Output) -> Result<Job, String> {
    let _guard = journal_lock();
    let mut jobs = read(paths);
    let job = find(&mut jobs, id)?;

    let size = fs::metadata(&job.partial)
        .map_err(|_| message("Кодировщик не создал файл"))?
        .len();
    if size == 0 {
        return Err(message("Кодировщик не создал файл"));
    }

    output.size = size;
    rename_new(&job.partial, &job.result)?;
    job.output = output;
    job.state = State::Ready;
    let job = job.clone();
    write(paths, &jobs)?;

    tracing::info!(
        operation = "compression",
        media_id = id,
        "Result ready for review"
    );

    Ok(job)
}

/// Drops an unfinished or failed encode and its partial output.
pub fn abandon(paths: &Paths, id: i64) -> Result<(), String> {
    let _guard = journal_lock();
    let mut jobs = read(paths);
    let Some(position) = jobs
        .iter()
        .position(|job| job.source.id == id && job.state == State::Encoding)
    else {
        return Ok(());
    };

    remove_partial(&jobs[position]);
    jobs.remove(position);

    write(paths, &jobs)
}

/// "Delete result": the produced file goes to the Recycle Bin.
pub fn discard(paths: &Paths, id: i64) -> Result<(), String> {
    discard_with(paths, id, crate::media_files::recycle_file)
}

fn discard_with(
    paths: &Paths,
    id: i64,
    recycle: fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let _guard = journal_lock();
    let mut jobs = read(paths);
    let job = find(&mut jobs, id)?;
    if job.state != State::Ready {
        return Err(message("Результат уже обрабатывается"));
    }

    if job.result.exists() {
        recycle(&job.result)?;
    }
    jobs.retain(|job| job.source.id != id);
    write(paths, &jobs)?;

    tracing::info!(operation = "compression", media_id = id, "Result deleted");

    Ok(())
}

/// "Replace original": the original goes to the Recycle Bin, the result takes
/// its place and the catalog row keeps its identity and metadata.
pub fn replace(paths: &Paths, id: i64) -> Result<(), String> {
    decide(paths, id, true, crate::media_files::recycle_file)
}

/// "Keep both": the result joins the Library with the original's metadata.
pub fn keep_both(paths: &Paths, id: i64) -> Result<(), String> {
    decide(paths, id, false, crate::media_files::recycle_file)
}

fn decide(
    paths: &Paths,
    id: i64,
    replace: bool,
    recycle: fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let _operation = operations::lock()?;
    disk_sync::recover_catalog(paths)?;
    let _guard = journal_lock();
    let mut jobs = read(paths);
    let job = find(&mut jobs, id)?;
    if job.state != State::Ready {
        return Err(message("Результат уже обрабатывается"));
    }

    if disk_sync::revision(&job.result).is_err() {
        return Err(message("Файл результата не найден"));
    }

    let connection = catalog_db::open_write(paths)?;
    let row = catalog_row(&connection, id)?;
    // Disk synchronization may have moved the original since the encode.
    let current = Path::new(&row.root).join(&row.relative);
    if disk_sync::revision(&current).ok().as_deref() != Some(job.source.revision.as_str()) {
        return Err(message(
            "Оригинал изменился после сжатия. Удалите результат и сожмите файл заново.",
        ));
    }
    job.source.path = current;

    let tag = (!replace).then_some(job.codec_label.as_str());
    let target = free_target(&connection, &row, &job.source.path, &job.extension, tag)?;
    job.state = if replace {
        State::Replacing { target }
    } else {
        State::Keeping { target }
    };
    let job = job.clone();
    write(paths, &jobs)?;

    match apply(&connection, &job, recycle) {
        Ok(()) => {
            jobs.retain(|job| job.source.id != id);
            write(paths, &jobs)?;
            tracing::info!(
                operation = "compression",
                media_id = id,
                replace,
                "Decision applied"
            );

            Ok(())
        }
        Err(error) => {
            // While the original is in place nothing has to be finished later.
            let untouched = job.source.path.exists() && job.result.exists();
            if untouched {
                find(&mut jobs, id)?.state = State::Ready;
                write(paths, &jobs)?;
            }
            tracing::warn!(
                operation = "compression",
                media_id = id,
                replace,
                untouched,
                "Decision could not be applied"
            );

            Err(error)
        }
    }
}

/// Carries a recorded decision through; safe to repeat.
fn apply(
    connection: &Connection,
    job: &Job,
    recycle: fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let (target, replace) = match &job.state {
        State::Replacing { target } => (target, true),
        State::Keeping { target } => (target, false),
        State::Encoding | State::Ready => return Err("No decision is recorded".into()),
    };

    if job.result.exists() {
        if replace && job.source.path.exists() {
            if disk_sync::revision(&job.source.path)? != job.source.revision {
                return Err(message(
                    "Оригинал изменился после сжатия. Удалите результат и сожмите файл заново.",
                ));
            }
            recycle(&job.source.path)?;
        }
        rename_new(&job.result, target)?;
    }

    if !target.is_file() {
        return Err(message("Файл результата не найден"));
    }

    save_row(connection, job, target, replace)
}

struct Row {
    source_id: i64,
    root: String,
    relative: String,
}

fn catalog_row(connection: &Connection, id: i64) -> Result<Row, String> {
    connection
        .query_row(
            concat!(
                "SELECT m.source_id,s.root_path,m.relative_path FROM media m ",
                "JOIN sources s ON s.id=m.source_id ",
                "WHERE m.id=?1 AND m.availability='present'",
            ),
            [id],
            |row| {
                Ok(Row {
                    source_id: row.get(0)?,
                    root: row.get(1)?,
                    relative: row.get(2)?,
                })
            },
        )
        .optional()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| message("Запись каталога не найдена"))
}

fn relative_of(root: &str, path: &Path) -> Result<String, String> {
    path.strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .map(str::to_owned)
        .ok_or_else(|| "The result left its source folder".into())
}

/// A name for the result that neither the folder nor the catalog holds:
/// `name.mp4` when replacing, `name (AV1).mp4` when keeping both.
fn free_target(
    connection: &Connection,
    row: &Row,
    original: &Path,
    extension: &str,
    tag: Option<&str>,
) -> Result<PathBuf, String> {
    let stem = original
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or("Invalid filename")?;

    for number in 1..1000 {
        let name = match (tag, number) {
            (None, 1) => format!("{stem}.{extension}"),
            (None, _) => format!("{stem} ({number}).{extension}"),
            (Some(tag), 1) => format!("{stem} ({tag}).{extension}"),
            (Some(tag), _) => format!("{stem} ({tag} {number}).{extension}"),
        };
        let candidate = original.with_file_name(name);
        // Replacing may reuse the original's own name: it leaves first.
        if tag.is_none() && candidate == original {
            return Ok(candidate);
        }

        let relative = relative_of(&row.root, &candidate)?;
        let taken: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM media WHERE source_id=?1 AND path_key=?2)",
                params![row.source_id, relative],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?;
        if !taken && !candidate.exists() {
            return Ok(candidate);
        }
    }

    Err(message("Не удалось подобрать имя для результата"))
}

/// Writes the catalog record of the published result. Metadata is read again
/// by the Shell; values FFmpeg reported fill what the Shell does not know.
fn save_row(
    connection: &Connection,
    job: &Job,
    target: &Path,
    replace: bool,
) -> Result<(), String> {
    let id = job.source.id;
    let info = fs::metadata(target).map_err(|error| error.to_string())?;
    let revision = disk_sync::revision(target)?;
    let shell = indexing::query_metadata(target, MediaKind::Video).unwrap_or_default();
    let output = &job.output;

    let width = shell.width.unwrap_or(output.width);
    let height = shell.height.unwrap_or(output.height);
    let duration = shell.duration_ms.unwrap_or(output.duration_ms);
    let rate = shell
        .frame_rate
        .map(|rate| (rate.numerator, rate.denominator))
        .or(output.fps);
    let codec = shell.codec.unwrap_or_else(|| output.codec.clone());
    let bitrate = shell.bitrate_bps.map(i64::from);
    let millis = |time: std::io::Result<std::time::SystemTime>| {
        time.ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|time| i64::try_from(time.as_millis()).ok())
    };
    let size = i64::try_from(info.len()).map_err(|_| "File size exceeds database range")?;

    let row = catalog_row(connection, id)?;
    let relative = relative_of(&row.root, target)?;
    let transaction =
        rusqlite::Transaction::new_unchecked(connection, TransactionBehavior::Immediate)
            .map_err(|error| error.to_string())?;

    // A repeated decision finds its row already written.
    let existing: Option<i64> = transaction
        .query_row(
            "SELECT id FROM media WHERE source_id=?1 AND path_key=?2",
            params![row.source_id, relative],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;

    let written = if replace {
        id
    } else if let Some(existing) = existing.filter(|&existing| existing != id) {
        existing
    } else {
        transaction
            .execute(
                concat!(
                    "INSERT INTO media(source_id,artist_id,relative_path,original_filename,",
                    "path_key,kind,extension,favorite,library_assignment,needs_distribution,",
                    "last_seen_at,created_at,updated_at) ",
                    "SELECT source_id,artist_id,?2,?3,?2,kind,?4,favorite,library_assignment,0,",
                    "last_seen_at,CAST(unixepoch('subsec')*1000 AS INTEGER),",
                    "CAST(unixepoch('subsec')*1000 AS INTEGER) FROM media WHERE id=?1",
                ),
                params![
                    id,
                    relative,
                    target.file_name().and_then(|name| name.to_str()),
                    job.extension,
                ],
            )
            .map_err(|error| error.to_string())?;
        let copy = transaction.last_insert_rowid();

        for (table, column) in [
            ("media_copyrights", "copyright_id"),
            ("media_tags", "tag_id"),
            ("media_characters", "character_id"),
        ] {
            copy_links(&transaction, table, column, id, copy)?;
        }
        transaction
            .execute(
                concat!(
                    "INSERT INTO video_metadata(media_id,title) ",
                    "SELECT ?2,title FROM video_metadata WHERE media_id=?1",
                ),
                params![id, copy],
            )
            .map_err(|error| error.to_string())?;
        copy
    };

    transaction
        .execute(
            concat!(
                "UPDATE media SET relative_path=?2,path_key=?2,extension=?3,size_bytes=?4,",
                "width=?5,height=?6,file_modified_at=?7,file_created_at=?8,file_revision=?9,",
                "metadata_state='ready',metadata_version=?10,availability='present',",
                "updated_at=CAST(unixepoch('subsec')*1000 AS INTEGER) WHERE id=?1",
            ),
            params![
                written,
                relative,
                job.extension,
                size,
                (width > 0).then_some(width),
                (height > 0).then_some(height),
                millis(info.modified()),
                millis(info.created()),
                revision,
                indexing::EXTRACTOR_VERSION,
            ],
        )
        .map_err(|error| error.to_string())?;
    transaction
        .execute(
            concat!(
                "INSERT INTO video_metadata(media_id,duration_ms,fps_num,fps_den,codec,",
                "bitrate_bps) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(media_id) DO UPDATE SET ",
                "duration_ms=excluded.duration_ms,fps_num=excluded.fps_num,",
                "fps_den=excluded.fps_den,codec=excluded.codec,bitrate_bps=excluded.bitrate_bps",
            ),
            params![
                written,
                i64::try_from(duration).ok().filter(|&value| value > 0),
                rate.map(|rate| rate.0)
                    .filter(|_| rate.is_some_and(|r| r.0 > 0 && r.1 > 0)),
                rate.map(|rate| rate.1)
                    .filter(|_| rate.is_some_and(|r| r.0 > 0 && r.1 > 0)),
                Some(codec.trim()).filter(|codec| !codec.is_empty()),
                bitrate.filter(|&value| value > 0),
            ],
        )
        .map_err(|error| error.to_string())?;

    transaction.commit().map_err(|error| error.to_string())
}

fn copy_links(
    connection: &Connection,
    table: &str,
    column: &str,
    from: i64,
    to: i64,
) -> Result<(), String> {
    let sql = format!(
        "INSERT INTO {table}(media_id,{column}) SELECT ?2,{column} FROM {table} WHERE media_id=?1"
    );

    connection
        .execute(&sql, params![from, to])
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Cleans up after an earlier run: partial output is removed, interrupted
/// decisions are finished, and results still awaiting a decision are returned.
pub fn recover(paths: &Paths) -> Result<Vec<Job>, String> {
    recover_with(paths, crate::media_files::recycle_file)
}

fn recover_with(
    paths: &Paths,
    recycle: fn(&Path) -> Result<(), String>,
) -> Result<Vec<Job>, String> {
    if !journal_path(paths).is_file() {
        return Ok(Vec::new());
    }

    let _operation = operations::lock()?;
    let _guard = journal_lock();
    let mut remaining = Vec::new();

    for job in read(paths) {
        match job.state {
            State::Encoding => remove_partial(&job),
            State::Ready => {
                if job.result.is_file() {
                    remaining.push(job);
                }
            }
            State::Replacing { .. } | State::Keeping { .. } => {
                let applied = catalog_db::open_write(paths)
                    .and_then(|connection| apply(&connection, &job, recycle));
                if let Err(error) = applied {
                    tracing::warn!(
                        operation = "compression_recover",
                        media_id = job.source.id,
                        reason = %error,
                        "Interrupted decision is kept for the next start"
                    );
                    remaining.push(job);
                }
            }
        }
    }

    write(paths, &remaining)?;
    remaining.retain(|job| job.state == State::Ready);

    Ok(remaining)
}

fn message(text: &str) -> String {
    nexa_util::i18n::text(text).to_owned()
}

fn remove_partial(job: &Job) {
    if let Err(error) = fs::remove_file(&job.partial)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(
            operation = "compression",
            media_id = job.source.id,
            reason = %error,
            "Partial output could not be removed"
        );
    }
}

/// The id keeps `clip.mkv` and `clip.mp4` of one folder apart.
fn working_path(source: &Path, id: i64, suffix: &str) -> PathBuf {
    let stem = source
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();

    (1..)
        .map(|number| source.with_file_name(format!("{stem}.{id}-{number}.{suffix}")))
        .find(|path| !path.exists())
        .expect("an unused working name")
}

fn find(jobs: &mut [Job], id: i64) -> Result<&mut Job, String> {
    jobs.iter_mut()
        .find(|job| job.source.id == id)
        .ok_or_else(|| message("Задача сжатия не найдена"))
}

fn journal_lock() -> MutexGuard<'static, ()> {
    JOURNAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn journal_path(paths: &Paths) -> PathBuf {
    paths.config.with_file_name(JOURNAL_FILE)
}

fn read(paths: &Paths) -> Vec<Job> {
    match fs::read(journal_path(paths)) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            tracing::warn!(reason = %error, "Invalid compression journal ignored");
            Vec::new()
        }),
        Err(_) => Vec::new(),
    }
}

fn write(paths: &Paths, jobs: &[Job]) -> Result<(), String> {
    let path = journal_path(paths);
    let parent = path.parent().ok_or("Invalid journal path")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;

    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    let json = serde_json::to_vec_pretty(jobs).map_err(|error| error.to_string())?;
    file.write_all(&json).map_err(|error| error.to_string())?;
    file.as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    file.persist(&path).map_err(|error| error.to_string())?;

    Ok(())
}

/// Renames without ever replacing an existing file.
#[cfg(windows)]
fn rename_new(from: &Path, to: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;

    use windows::{
        Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW},
        core::PCWSTR,
    };

    let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    let (from, to) = (wide(from), wide(to));

    // SAFETY: both paths are NUL-terminated and outlive the synchronous call.
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|error| error.to_string())
}

#[cfg(not(windows))]
fn rename_new(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err("Destination already exists".into());
    }

    fs::rename(from, to).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests;
