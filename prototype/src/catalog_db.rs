//! Active-mode catalog access.
//!
//! Both modes open their isolated NexaNew SQLite catalog for reading; dev only
//! opens its `data/dev/db/vault.db` and keeps the demo catalog when that database
//! is missing or empty. Explicit indexing scans are the only writer.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OpenFlags, types::Value};

use crate::{
    catalog::{Entry, EntryDetails},
    config::{Config, Mode, Paths},
};

const MAX_MEDIA_ROWS: usize = 100_000;

const MEDIA_COLUMNS: &str = concat!(
    "m.id,s.root_path,m.relative_path,m.original_filename,m.kind,m.extension,",
    "m.size_bytes,m.width,m.height,m.file_modified_at,m.file_created_at,m.favorite,",
    "m.naming_order,a.name artist_name,v.title video_title,v.duration_ms ",
    "FROM media m JOIN sources s ON s.id=m.source_id ",
    "LEFT JOIN video_metadata v ON v.media_id=m.id ",
    "LEFT JOIN artists a ON a.id=m.artist_id ",
);

pub(crate) struct Snapshot {
    pub(crate) library: Vec<Entry>,
    pub(crate) incoming: Vec<Entry>,
    pub(crate) error: Option<String>,
}

/// Loads the active-mode catalog; dev keeps the demo catalog only when its
/// isolated database is missing or empty.
pub(crate) fn load(mode: Mode, paths: &Paths, config: &Config) -> Option<Snapshot> {
    if mode == Mode::Dev && !paths.database.is_file() {
        tracing::info!(
            operation = "load_catalog",
            "Dev catalog database missing; demo catalog retained"
        );

        return None;
    }

    match read(paths, config) {
        Ok(snapshot) => {
            if mode == Mode::Dev && snapshot.library.is_empty() && snapshot.incoming.is_empty() {
                tracing::info!(
                    operation = "load_catalog",
                    "Dev catalog is empty; demo catalog retained"
                );

                return None;
            }

            tracing::info!(
                operation = "load_catalog",
                mode = mode.label(),
                library = snapshot.library.len(),
                incoming = snapshot.incoming.len(),
                "Catalog loaded"
            );

            Some(snapshot)
        }
        Err(error) => {
            tracing::error!(
                operation = "load_catalog",
                mode = mode.label(),
                reason = %error,
                "Catalog could not be loaded"
            );

            Some(Snapshot {
                library: Vec::new(),
                incoming: Vec::new(),
                error: Some(error),
            })
        }
    }
}

/// Re-reads the active-mode catalog after an explicit indexing scan.
pub(crate) fn reload(paths: &Paths, config: &Config) -> Snapshot {
    match read(paths, config) {
        Ok(snapshot) => {
            tracing::info!(
                operation = "reload_catalog",
                library = snapshot.library.len(),
                incoming = snapshot.incoming.len(),
                "Catalog reloaded after indexing"
            );

            snapshot
        }
        Err(error) => {
            tracing::error!(
                operation = "reload_catalog",
                reason = %error,
                "Catalog could not be reloaded after indexing"
            );

            Snapshot {
                library: Vec::new(),
                incoming: Vec::new(),
                error: Some(error),
            }
        }
    }
}

fn read(paths: &Paths, config: &Config) -> Result<Snapshot, String> {
    if !paths.database.is_file() {
        return Err(format!(
            "{}: {}",
            crate::i18n::text("Файл каталога не найден"),
            paths.database.display()
        ));
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection =
        Connection::open_with_flags(&paths.database, flags).map_err(|error| error.to_string())?;
    connection
        .busy_timeout(Duration::from_secs(3))
        .map_err(|error| error.to_string())?;

    let library_root = root_key(config.library_path.as_deref());
    let staging_root = root_key(config.staging_path.as_deref());
    let staging_prefix = config.staging_path.as_deref().and_then(stage_prefix);
    let library_rows = match &library_root {
        Some(root) => query_media(
            &connection,
            &library_sql(staging_prefix.as_deref()),
            &library_params(root, staging_prefix.as_deref()),
        )?,
        None => Vec::new(),
    };
    let incoming_rows = query_media(
        &connection,
        &incoming_sql(staging_root.is_some()),
        &incoming_params(staging_root.as_deref()),
    )?;
    let relations = Relations::load(&connection)?;

    Ok(Snapshot {
        library: library_rows
            .iter()
            .map(|row| row.to_entry(&relations, false))
            .collect(),
        incoming: incoming_rows
            .iter()
            .map(|row| row.to_entry(&relations, true))
            .collect(),
        error: None,
    })
}

fn library_sql(staging_prefix: Option<&str>) -> String {
    let stage_exclusion = if staging_prefix.is_some() {
        concat!(
            " AND (m.library_assignment=?1 OR substr(replace(s.root_path || '/' || ",
            "m.relative_path, char(92), '/'),1,?2) COLLATE NOCASE != ?3)",
        )
    } else {
        ""
    };

    format!(
        "SELECT {MEDIA_COLUMNS}WHERE (m.library_assignment=?1 OR (s.kind='library' AND s.path_key=?1)) AND m.availability='present' AND m.needs_distribution=0{stage_exclusion} ORDER BY m.file_modified_at DESC,m.id ASC LIMIT ?{}",
        if staging_prefix.is_some() { 4 } else { 2 }
    )
}

fn library_params(root: &str, staging_prefix: Option<&str>) -> Vec<Value> {
    let mut values = vec![Value::Text(root.to_owned())];

    if let Some(prefix) = staging_prefix {
        values.push(Value::Integer(prefix.chars().count() as i64));
        values.push(Value::Text(prefix.to_owned()));
    }

    values.push(Value::Integer(MAX_MEDIA_ROWS as i64));
    values
}

fn incoming_sql(has_staging_root: bool) -> String {
    let filter = if has_staging_root {
        concat!(
            "WHERE ((s.kind='stage' AND s.path_key=?1 AND m.availability='present' ",
            "AND m.library_assignment IS NULL) OR m.needs_distribution=1) ",
            "ORDER BY m.file_modified_at DESC,m.id ASC LIMIT ?2",
        )
    } else {
        concat!(
            "WHERE m.needs_distribution=1 ",
            "ORDER BY m.file_modified_at DESC,m.id ASC LIMIT ?1",
        )
    };

    format!("SELECT {MEDIA_COLUMNS}{filter}")
}

fn incoming_params(staging_root: Option<&str>) -> Vec<Value> {
    let mut values = Vec::new();

    if let Some(root) = staging_root {
        values.push(Value::Text(root.to_owned()));
    }

    values.push(Value::Integer(MAX_MEDIA_ROWS as i64));
    values
}

fn root_key(path: Option<&str>) -> Option<String> {
    path.map(|value| {
        Path::new(value)
            .components()
            .collect::<PathBuf>()
            .to_string_lossy()
            .into_owned()
    })
}

fn stage_prefix(path: &str) -> Option<String> {
    let key = Path::new(path)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_owned();

    (!key.is_empty()).then(|| format!("{key}/"))
}

fn query_media(
    connection: &Connection,
    sql: &str,
    values: &[Value],
) -> Result<Vec<MediaRow>, String> {
    let mut statement = connection.prepare(sql).map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(rusqlite::params_from_iter(values.iter()), map_media_row)
        .map_err(|error| error.to_string())?;
    let mut media = Vec::new();

    for row in rows {
        media.push(row.map_err(|error| error.to_string())?);
    }

    if media.len() >= MAX_MEDIA_ROWS {
        tracing::warn!(
            operation = "load_catalog",
            limit = MAX_MEDIA_ROWS,
            "Catalog query reached the row cap; the collection is truncated"
        );
    }

    Ok(media)
}

fn map_media_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MediaRow> {
    Ok(MediaRow {
        id: row.get("id")?,
        root_path: row.get("root_path")?,
        relative_path: row.get("relative_path")?,
        kind: row.get("kind")?,
        extension: row.get("extension")?,
        size_bytes: row.get("size_bytes")?,
        width: row.get("width")?,
        height: row.get("height")?,
        file_modified_at: row.get("file_modified_at")?,
        file_created_at: row.get("file_created_at")?,
        favorite: row.get::<_, i64>("favorite")? != 0,
        naming_order: row.get("naming_order")?,
        artist_name: row.get("artist_name")?,
        video_title: row.get("video_title")?,
        duration_ms: row.get("duration_ms")?,
    })
}

struct MediaRow {
    id: i64,
    root_path: String,
    relative_path: String,
    kind: String,
    extension: String,
    size_bytes: Option<i64>,
    width: Option<i64>,
    height: Option<i64>,
    file_modified_at: Option<i64>,
    file_created_at: Option<i64>,
    favorite: bool,
    naming_order: Option<i64>,
    artist_name: Option<String>,
    video_title: Option<String>,
    duration_ms: Option<i64>,
}

#[derive(Default)]
struct Relations {
    copyrights: HashMap<i64, Vec<String>>,
    tags: HashMap<i64, Vec<String>>,
    characters: HashMap<i64, Vec<(String, String)>>,
}

impl Relations {
    fn load(connection: &Connection) -> Result<Self, String> {
        let mut relations = Self::default();
        load_names(
            connection,
            concat!(
                "SELECT l.media_id,d.name FROM media_copyrights l JOIN copyrights d ",
                "ON d.id=l.copyright_id ORDER BY d.name_key,d.id",
            ),
            &mut relations.copyrights,
        )?;
        load_names(
            connection,
            concat!(
                "SELECT l.media_id,d.name FROM media_tags l JOIN tags d ",
                "ON d.id=l.tag_id ORDER BY d.name_key,d.id",
            ),
            &mut relations.tags,
        )?;

        let mut statement = connection
            .prepare(concat!(
                "SELECT l.media_id,d.name,c.name copyright FROM media_characters l ",
                "JOIN characters d ON d.id=l.character_id JOIN copyrights c ",
                "ON c.id=d.copyright_id ORDER BY d.name_key,d.id",
            ))
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>("media_id")?,
                    row.get::<_, String>("name")?,
                    row.get::<_, String>("copyright")?,
                ))
            })
            .map_err(|error| error.to_string())?;

        for row in rows {
            let (media_id, name, copyright) = row.map_err(|error| error.to_string())?;
            relations
                .characters
                .entry(media_id)
                .or_default()
                .push((name, copyright));
        }

        Ok(relations)
    }
}

fn load_names(
    connection: &Connection,
    sql: &str,
    target: &mut HashMap<i64, Vec<String>>,
) -> Result<(), String> {
    let mut statement = connection.prepare(sql).map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>("media_id")?,
                row.get::<_, String>("name")?,
            ))
        })
        .map_err(|error| error.to_string())?;

    for row in rows {
        let (media_id, name) = row.map_err(|error| error.to_string())?;
        target.entry(media_id).or_default().push(name);
    }

    Ok(())
}

impl MediaRow {
    fn to_entry(&self, relations: &Relations, stage: bool) -> Entry {
        let video = self.kind == "video";
        let filename = Path::new(&self.relative_path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let stem = Path::new(&filename)
            .file_stem()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| filename.clone());
        let characters = relations
            .characters
            .get(&self.id)
            .map(|values| {
                values
                    .iter()
                    .map(|(name, _)| name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let title = if stage {
            filename.clone()
        } else if video {
            self.video_title
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .unwrap_or(stem)
        } else if characters.is_empty() {
            stem
        } else {
            characters.clone()
        };
        let artist = self
            .artist_name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);

        Entry {
            title,
            path: Path::new(&self.root_path).join(&self.relative_path),
            video,
            demo: false,
            tags: relations.tags.get(&self.id).cloned().unwrap_or_default(),
            favorite: self.favorite,
            extension: self.extension.to_uppercase(),
            characters,
            duration: video
                .then(|| self.duration_ms.and_then(format_duration))
                .flatten(),
            date_label: self.file_modified_at.and_then(format_timestamp),
            modified: self.file_modified_at.and_then(system_time),
            details: EntryDetails {
                order_position: self
                    .naming_order
                    .and_then(|value| usize::try_from(value).ok()),
                character_copyrights: relations
                    .characters
                    .get(&self.id)
                    .cloned()
                    .unwrap_or_default(),
                filename,
                relative_path: self.relative_path.replace('\\', "/"),
                artist,
                copyrights: relations
                    .copyrights
                    .get(&self.id)
                    .cloned()
                    .unwrap_or_default(),
                size: self.size_bytes.and_then(|value| u64::try_from(value).ok()),
                resolution: self.width.zip(self.height).and_then(|(width, height)| {
                    Some((u32::try_from(width).ok()?, u32::try_from(height).ok()?))
                }),
                created_label: self.file_created_at.and_then(format_timestamp),
            },
        }
    }
}

fn system_time(milliseconds: i64) -> Option<SystemTime> {
    let milliseconds = u64::try_from(milliseconds).ok()?;
    UNIX_EPOCH.checked_add(Duration::from_millis(milliseconds))
}

fn format_timestamp(milliseconds: i64) -> Option<String> {
    let time = system_time(milliseconds)?;

    Some(
        chrono::DateTime::<chrono::Local>::from(time)
            .format("%d.%m.%Y %H:%M")
            .to_string(),
    )
}

fn format_duration(milliseconds: i64) -> Option<String> {
    let seconds = u64::try_from(milliseconds).ok()? / 1_000;
    let hours = seconds / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let seconds = seconds % 60;

    Some(if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rusqlite::Connection;

    use super::format_duration;
    use crate::config::{Config, Mode, Paths};

    fn paths(database: PathBuf) -> Paths {
        Paths {
            config: database.with_file_name("settings.json"),
            logs: database.with_file_name("logs"),
            cache: database.with_file_name("cache"),
            database,
        }
    }

    #[test]
    fn dev_mode_keeps_demo_when_the_database_is_missing() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path().join("missing.db"));

        assert!(super::load(Mode::Dev, &paths, &Config::default()).is_none());
    }

    #[test]
    fn missing_database_reports_without_creating_it() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("missing.db");
        let snapshot = super::load(
            Mode::Production,
            &paths(database.clone()),
            &Config::default(),
        )
        .unwrap();

        assert!(snapshot.library.is_empty());
        assert!(snapshot.error.is_some());
        assert!(!database.exists());
    }

    #[test]
    fn library_rows_map_metadata_and_bound_limits() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("vault.db");
        let connection = Connection::open(&database).unwrap();
        connection
            .execute_batch(concat!(
                "CREATE TABLE sources(id INTEGER PRIMARY KEY,kind TEXT,root_path TEXT,path_key TEXT);",
                "CREATE TABLE media(id INTEGER PRIMARY KEY,source_id INTEGER,artist_id INTEGER,",
                "relative_path TEXT,original_filename TEXT,kind TEXT,extension TEXT,",
                "size_bytes INTEGER,width INTEGER,height INTEGER,file_modified_at INTEGER,",
                "file_created_at INTEGER,favorite INTEGER,naming_order INTEGER,",
                "library_assignment TEXT,availability TEXT,needs_distribution INTEGER);",
                "CREATE TABLE video_metadata(media_id INTEGER,title TEXT,duration_ms INTEGER);",
                "CREATE TABLE artists(id INTEGER PRIMARY KEY,name TEXT);",
                "CREATE TABLE copyrights(id INTEGER PRIMARY KEY,name TEXT,name_key TEXT);",
                "CREATE TABLE tags(id INTEGER PRIMARY KEY,name TEXT,name_key TEXT);",
                "CREATE TABLE characters(id INTEGER PRIMARY KEY,name TEXT,name_key TEXT,copyright_id INTEGER);",
                "CREATE TABLE media_copyrights(media_id INTEGER,copyright_id INTEGER);",
                "CREATE TABLE media_tags(media_id INTEGER,tag_id INTEGER);",
                "CREATE TABLE media_characters(media_id INTEGER,character_id INTEGER,copyright_id INTEGER);",
                "INSERT INTO sources VALUES(1,'library','C:/Library','C:\\Library');",
                "INSERT INTO artists VALUES(1,'Aster');",
                "INSERT INTO copyrights VALUES(1,'Wonderland','wonderland');",
                "INSERT INTO tags VALUES(1,'Tagged','tagged');",
                "INSERT INTO characters VALUES(1,'Alice','alice',1);",
                "INSERT INTO media VALUES(1,1,1,'folder\\clip.mp4','clip.mp4','video','mp4',",
                "1024,1920,1080,1794000000000,1793900000000,1,3,'C:\\Library','present',0);",
                "INSERT INTO video_metadata VALUES(1,'A clip',65000);",
                "INSERT INTO media_copyrights VALUES(1,1);",
                "INSERT INTO media_tags VALUES(1,1);",
                "INSERT INTO media_characters VALUES(1,1,1);",
            ))
            .unwrap();
        drop(connection);

        let config = Config {
            library_path: Some("C:/Library".into()),
            ..Default::default()
        };
        let snapshot = super::load(Mode::Production, &paths(database), &config).unwrap();
        let entry = &snapshot.library[0];

        assert_eq!(snapshot.library.len(), 1);
        assert_eq!(entry.title, "A clip");
        assert_eq!(entry.extension, "MP4");
        assert_eq!(entry.characters, "Alice");
        assert_eq!(entry.tags, ["Tagged"]);
        assert_eq!(entry.duration.as_deref(), Some("01:05"));
        assert_eq!(entry.details.filename, "clip.mp4");
        assert_eq!(entry.details.relative_path, "folder/clip.mp4");
        assert_eq!(entry.details.artist.as_deref(), Some("Aster"));
        assert_eq!(entry.details.size, Some(1024));
        assert_eq!(entry.details.resolution, Some((1920, 1080)));
        assert_eq!(entry.details.order_position, Some(3));
    }

    #[test]
    fn durations_and_timestamps_handle_missing_values() {
        assert_eq!(format_duration(0).as_deref(), Some("00:00"));
        assert_eq!(format_duration(3_661_000).as_deref(), Some("01:01:01"));
        assert_eq!(format_duration(-1), None);
    }
}
