//! Active-mode catalog access.
//!
//! Both modes open their isolated NexaNew SQLite catalog for reading; dev only
//! opens its `data/dev/db/vault.db` and keeps the demo catalog when that database
//! is missing or empty. Library browsing mirrors the reference page query:
//! filters and ordering are applied in SQL, pages are bounded and totals are
//! reported for the current filter. Explicit indexing scans and favorite
//! toggles are the only writers.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OpenFlags, params, params_from_iter, types::Value};

use crate::{
    catalog::{Entry, EntryDetails, SortMode},
    config::{Config, Mode, Paths},
    naming,
    taxonomy::Category,
};

/// Reference `get_library_files` page size.
pub(crate) const PAGE_SIZE: usize = 500;
const MAX_MEDIA_ROWS: usize = 100_000;

const MEDIA_SELECT: &str = concat!(
    "SELECT m.id,s.root_path,m.relative_path,m.original_filename,m.kind,m.extension,",
    "m.size_bytes,m.width,m.height,m.file_modified_at,m.file_created_at,m.favorite,",
    "m.naming_order,a.name artist_name,v.title video_title,v.duration_ms ",
);

const MEDIA_FROM: &str = concat!(
    " FROM media m JOIN sources s ON s.id=m.source_id ",
    "LEFT JOIN video_metadata v ON v.media_id=m.id ",
    "LEFT JOIN artists a ON a.id=m.artist_id ",
);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    Gallery,
    Favorites,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    All,
    Video,
    Image,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct BrowseQuery {
    pub scope: Scope,
    pub search: String,
    pub kind: Kind,
    pub sort: SortMode,
    pub tagged: bool,
}

impl BrowseQuery {
    /// Stable signature used by the UI to skip redundant catalog requests.
    pub(crate) fn signature(&self, config: &Config) -> String {
        format!(
            "{:?}\u{1f}{:?}\u{1f}{:?}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
            self.scope,
            self.kind,
            self.sort,
            self.tagged,
            self.search.trim(),
            config.library_path.as_deref().unwrap_or_default(),
            config.staging_path.as_deref().unwrap_or_default(),
        )
    }
}

#[derive(Clone, Default)]
pub(crate) struct Dictionary {
    pub copyrights: Vec<String>,
    pub artists: Vec<String>,
    pub characters: Vec<(String, String)>,
    pub tags: Vec<String>,
}

impl Dictionary {
    /// Dictionary names for the metadata-search suggestions.
    pub(crate) fn suggestions(&self) -> Vec<(Category, String, String)> {
        let mut values = Vec::new();

        for name in &self.copyrights {
            values.push((Category::Copyright, name.clone(), String::new()));
        }
        for name in &self.artists {
            values.push((Category::Artist, name.clone(), String::new()));
        }
        for (name, copyright) in &self.characters {
            values.push((Category::Character, name.clone(), copyright.clone()));
        }
        for name in &self.tags {
            values.push((Category::Tag, name.clone(), String::new()));
        }

        values
    }
}

pub(crate) struct Page {
    pub(crate) entries: Vec<Entry>,
    pub(crate) total: usize,
    pub(crate) type_counts: [usize; 3],
    pub(crate) tags: Vec<(String, usize)>,
    pub(crate) has_more: bool,
}

impl Page {
    fn empty() -> Self {
        Self {
            entries: Vec::new(),
            total: 0,
            type_counts: [0; 3],
            tags: Vec::new(),
            has_more: false,
        }
    }
}

pub(crate) struct Snapshot {
    pub(crate) library: Vec<Entry>,
    pub(crate) incoming: Vec<Entry>,
    pub(crate) library_total: usize,
    pub(crate) library_type_counts: [usize; 3],
    pub(crate) library_tags: Vec<(String, usize)>,
    pub(crate) dictionary: Dictionary,
    pub(crate) error: Option<String>,
}

impl Snapshot {
    fn empty(error: Option<String>) -> Self {
        Self {
            library: Vec::new(),
            incoming: Vec::new(),
            library_total: 0,
            library_type_counts: [0; 3],
            library_tags: Vec::new(),
            dictionary: Dictionary::default(),
            error,
        }
    }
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
            if mode == Mode::Dev && snapshot.library_total == 0 && snapshot.incoming.is_empty() {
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
                library_total = snapshot.library_total,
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

            Some(Snapshot::empty(Some(error)))
        }
    }
}

/// Re-reads the first active-mode catalog page after an explicit catalog operation.
pub(crate) fn reload(paths: &Paths, config: &Config) -> Snapshot {
    match read(paths, config) {
        Ok(snapshot) => {
            tracing::info!(
                operation = "reload_catalog",
                library = snapshot.library.len(),
                library_total = snapshot.library_total,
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

            Snapshot::empty(Some(error))
        }
    }
}

fn read(paths: &Paths, config: &Config) -> Result<Snapshot, String> {
    let connection = open_read(paths)?;
    let page = browse_with(&connection, config, &BrowseQuery::default(), 0, PAGE_SIZE)?;
    let staging_root = root_key(config.staging_path.as_deref());
    let incoming_rows = query_media(
        &connection,
        &incoming_sql(staging_root.is_some()),
        &incoming_params(staging_root.as_deref()),
    )?;
    let dictionary = Dictionary::load(&connection)?;
    let relations = Relations::for_rows(&connection, &incoming_rows)?;
    let incoming = incoming_rows
        .iter()
        .map(|row| row.to_entry(&relations, true))
        .collect();

    Ok(Snapshot {
        library: page.entries,
        incoming,
        library_total: page.total,
        library_type_counts: page.type_counts,
        library_tags: page.tags,
        dictionary,
        error: None,
    })
}

fn open_read(paths: &Paths) -> Result<Connection, String> {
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
    connection
        .create_collation("NEXA_FILENAME", |left, right| {
            naming::compare_names(left, right)
        })
        .map_err(|error| error.to_string())?;

    Ok(connection)
}

/// Loads one reference page for the current Library filter.
pub(crate) fn browse(
    paths: &Paths,
    config: &Config,
    query: &BrowseQuery,
    offset: usize,
    limit: usize,
) -> Result<Page, String> {
    let connection = open_read(paths)?;

    browse_with(&connection, config, query, offset, limit)
}

/// Loads pages until the requested target size is reached, mirroring the
/// reference refresh that keeps the previously loaded prefix.
pub(crate) fn browse_until(
    paths: &Paths,
    config: &Config,
    query: &BrowseQuery,
    target: usize,
) -> Result<Page, String> {
    let connection = open_read(paths)?;
    let mut result = browse_with(&connection, config, query, 0, PAGE_SIZE)?;
    let target = target.max(1);

    while result.has_more && result.entries.len() < target {
        let next = browse_with(&connection, config, query, result.entries.len(), PAGE_SIZE)?;
        if next.entries.is_empty() {
            result.has_more = false;
            break;
        }

        result.entries.extend(next.entries);
        result.has_more = next.has_more;
        result.total = next.total;
        result.type_counts = next.type_counts;
        result.tags = next.tags;
    }

    Ok(result)
}

fn browse_with(
    connection: &Connection,
    config: &Config,
    query: &BrowseQuery,
    offset: usize,
    limit: usize,
) -> Result<Page, String> {
    let Some(root) = root_key(config.library_path.as_deref()) else {
        return Ok(Page::empty());
    };

    let staging_prefix = config.staging_path.as_deref().and_then(stage_prefix);
    let base = Base::new(
        &root,
        staging_prefix.as_deref(),
        query.scope == Scope::Favorites,
    );
    let filtered = base.filtered(query);
    let type_counts = query_type_counts(connection, &base)?;
    let total = query_total(connection, &filtered)?;
    let tags = query_tags(connection, &base)?;
    let limit = limit.max(1);
    let mut values = filtered.values.clone();
    values.push(Value::Integer(limit as i64));
    values.push(Value::Integer(offset as i64));
    let sql = format!(
        "{}{}{} ORDER BY {} LIMIT ?{} OFFSET ?{}",
        MEDIA_SELECT,
        MEDIA_FROM,
        filtered.sql,
        order_by(query.sort),
        values.len() - 1,
        values.len(),
    );
    let rows = query_rows(connection, &sql, &values)?;
    let relations = Relations::for_rows(connection, &rows)?;
    let entries = rows
        .iter()
        .map(|row| row.to_entry(&relations, false))
        .collect::<Vec<_>>();
    let has_more = offset.saturating_add(entries.len()) < total;

    Ok(Page {
        entries,
        total,
        type_counts,
        tags,
        has_more,
    })
}

fn order_by(sort: SortMode) -> &'static str {
    match sort {
        SortMode::Newest => "m.file_modified_at DESC,m.id ASC",
        SortMode::Oldest => "m.file_modified_at ASC,m.id ASC",
        SortMode::NameAscending => "m.relative_path COLLATE NEXA_FILENAME ASC,m.id ASC",
        SortMode::NameDescending => "m.relative_path COLLATE NEXA_FILENAME DESC,m.id ASC",
    }
}

struct Base {
    sql: String,
    values: Vec<Value>,
}

impl Base {
    fn new(root: &str, staging_prefix: Option<&str>, favorites: bool) -> Self {
        let mut values = vec![Value::Text(root.to_owned())];
        let mut sql = concat!(
            " WHERE (m.library_assignment=?1 OR (s.kind='library' AND s.path_key=?1)) ",
            "AND m.availability='present' AND m.needs_distribution=0",
        )
        .to_owned();

        if let Some(prefix) = staging_prefix {
            values.push(Value::Integer(prefix.chars().count() as i64));
            values.push(Value::Text(prefix.to_owned()));
            sql.push_str(concat!(
                " AND (m.library_assignment=?1 OR substr(replace(s.root_path || '/' || ",
                "m.relative_path, char(92), '/'),1,?2) COLLATE NOCASE != ?3)",
            ));
        }
        if favorites {
            sql.push_str(" AND m.favorite=1");
        }

        Self { sql, values }
    }

    fn filtered(&self, query: &BrowseQuery) -> Self {
        let mut filtered = Self {
            sql: self.sql.clone(),
            values: self.values.clone(),
        };

        match query.kind {
            Kind::All => {}
            Kind::Video => {
                filtered.values.push(Value::Text("video".into()));
                filtered
                    .sql
                    .push_str(&format!(" AND m.kind=?{}", filtered.values.len()));
            }
            Kind::Image => {
                filtered.values.push(Value::Text("image".into()));
                filtered
                    .sql
                    .push_str(&format!(" AND m.kind=?{}", filtered.values.len()));
            }
        }

        if query.tagged {
            filtered
                .sql
                .push_str(" AND EXISTS(SELECT 1 FROM media_tags WHERE media_id=m.id)");
        }

        for value in query
            .search
            .split(';')
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let key = naming::name_key(value);
            filtered.values.push(Value::Text(key));
            let index = filtered.values.len();
            filtered.sql.push_str(&format!(
                concat!(
                    " AND (EXISTS(SELECT 1 FROM artists d WHERE d.id=m.artist_id ",
                    "AND d.name_key=?{0}) OR EXISTS(SELECT 1 FROM media_copyrights l ",
                    "JOIN copyrights d ON d.id=l.copyright_id WHERE l.media_id=m.id ",
                    "AND d.name_key=?{0}) OR EXISTS(SELECT 1 FROM media_characters l ",
                    "JOIN characters d ON d.id=l.character_id WHERE l.media_id=m.id ",
                    "AND d.name_key=?{0}) OR EXISTS(SELECT 1 FROM media_tags l ",
                    "JOIN tags d ON d.id=l.tag_id WHERE l.media_id=m.id AND d.name_key=?{0}))",
                ),
                index,
            ));
        }

        filtered
    }
}

fn query_type_counts(connection: &Connection, base: &Base) -> Result<[usize; 3], String> {
    let sql = format!(
        concat!(
            "SELECT count(*),coalesce(sum(m.kind='video'),0),",
            "coalesce(sum(m.kind='image'),0){} {}",
        ),
        MEDIA_FROM, base.sql
    );
    connection
        .query_row(&sql, params_from_iter(base.values.iter()), |row| {
            Ok([
                usize::try_from(row.get::<_, i64>(0)?).unwrap_or(0),
                usize::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                usize::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
            ])
        })
        .map_err(|error| error.to_string())
}

fn query_total(connection: &Connection, filtered: &Base) -> Result<usize, String> {
    let sql = format!("SELECT count(*){}{}", MEDIA_FROM, filtered.sql);
    connection
        .query_row(&sql, params_from_iter(filtered.values.iter()), |row| {
            Ok(usize::try_from(row.get::<_, i64>(0)?).unwrap_or(0))
        })
        .map_err(|error| error.to_string())
}

fn query_tags(connection: &Connection, base: &Base) -> Result<Vec<(String, usize)>, String> {
    let sql = format!(
        concat!(
            "SELECT d.name,count(*) c{}JOIN media_tags l ON l.media_id=m.id ",
            "JOIN tags d ON d.id=l.tag_id{} GROUP BY d.id ORDER BY c DESC,d.name_key",
        ),
        MEDIA_FROM, base.sql
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params_from_iter(base.values.iter()), |row| {
            Ok((
                row.get::<_, String>(0)?,
                usize::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
            ))
        })
        .map_err(|error| error.to_string())?;

    rows.map(|row| row.map_err(|error| error.to_string()))
        .collect()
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

    format!("{}{}{}", MEDIA_SELECT, MEDIA_FROM, filter)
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
    query_rows(connection, sql, values)
}

fn query_rows(
    connection: &Connection,
    sql: &str,
    values: &[Value],
) -> Result<Vec<MediaRow>, String> {
    let mut statement = connection.prepare(sql).map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params_from_iter(values.iter()), map_media_row)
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

/// Persists the reference favorite flag for one Library row.
pub(crate) fn set_favorite(paths: &Paths, id: i64, favorite: bool) -> Result<(), String> {
    if !paths.database.is_file() {
        return Err(format!(
            "{}: {}",
            crate::i18n::text("Файл каталога не найден"),
            paths.database.display()
        ));
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection =
        Connection::open_with_flags(&paths.database, flags).map_err(|error| error.to_string())?;
    connection
        .busy_timeout(Duration::from_secs(3))
        .map_err(|error| error.to_string())?;
    let updated = connection
        .execute(
            concat!(
                "UPDATE media SET favorite=?,updated_at=",
                "CAST(strftime('%s','now') AS INTEGER)*1000 WHERE id=?",
            ),
            params![favorite, id],
        )
        .map_err(|error| error.to_string())?;

    if updated != 1 {
        return Err(crate::i18n::text("Запись каталога не найдена").into());
    }

    tracing::info!(
        operation = "library_favorite",
        favorite,
        "Library favorite saved"
    );

    Ok(())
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
    fn for_rows(connection: &Connection, rows: &[MediaRow]) -> Result<Self, String> {
        if rows.is_empty() {
            return Ok(Self::default());
        }

        let ids = rows.iter().map(|row| row.id).collect::<Vec<_>>();
        let mut relations = Self::default();
        load_names(
            connection,
            concat!(
                "SELECT l.media_id,d.name FROM media_copyrights l JOIN copyrights d ",
                "ON d.id=l.copyright_id WHERE l.media_id IN (",
            ),
            &ids,
            ") ORDER BY d.name_key,d.id",
            &mut relations.copyrights,
        )?;
        load_names(
            connection,
            concat!(
                "SELECT l.media_id,d.name FROM media_tags l JOIN tags d ",
                "ON d.id=l.tag_id WHERE l.media_id IN (",
            ),
            &ids,
            ") ORDER BY d.name_key,d.id",
            &mut relations.tags,
        )?;

        let sql = format!(
            concat!(
                "SELECT l.media_id,d.name,c.name copyright FROM media_characters l ",
                "JOIN characters d ON d.id=l.character_id JOIN copyrights c ",
                "ON c.id=d.copyright_id WHERE l.media_id IN ({}) ",
                "ORDER BY d.name_key,d.id",
            ),
            placeholders(ids.len())
        );
        let mut statement = connection
            .prepare(&sql)
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map(params_from_iter(ids.iter()), |row| {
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

fn placeholders(count: usize) -> String {
    (1..=count)
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn load_names(
    connection: &Connection,
    prefix: &str,
    ids: &[i64],
    suffix: &str,
    target: &mut HashMap<i64, Vec<String>>,
) -> Result<(), String> {
    let sql = format!("{prefix}{}{suffix}", placeholders(ids.len()));
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params_from_iter(ids.iter()), |row| {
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

impl Dictionary {
    fn load(connection: &Connection) -> Result<Self, String> {
        Ok(Self {
            copyrights: dictionary_names(connection, "copyrights")?,
            artists: dictionary_names(connection, "artists")?,
            characters: dictionary_characters(connection)?,
            tags: dictionary_names(connection, "tags")?,
        })
    }
}

fn dictionary_names(connection: &Connection, table: &str) -> Result<Vec<String>, String> {
    let sql = format!("SELECT name FROM {table} ORDER BY name_key");
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|error| error.to_string())?;

    rows.map(|row| row.map_err(|error| error.to_string()))
        .collect()
}

fn dictionary_characters(connection: &Connection) -> Result<Vec<(String, String)>, String> {
    let mut statement = connection
        .prepare(concat!(
            "SELECT d.name,c.name copyright FROM characters d JOIN copyrights c ",
            "ON c.id=d.copyright_id ORDER BY d.name_key,c.name_key",
        ))
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| error.to_string())?;

    rows.map(|row| row.map_err(|error| error.to_string()))
        .collect()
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
            native_id: Some(self.id),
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

    use super::{BrowseQuery, Kind, Scope, format_duration};
    use crate::catalog::SortMode;
    use crate::config::{Config, Mode, Paths};

    fn paths(database: PathBuf) -> Paths {
        Paths {
            config: database.with_file_name("settings.json"),
            logs: database.with_file_name("logs"),
            cache: database.with_file_name("cache"),
            database,
        }
    }

    fn fixture(database: &std::path::Path, rows: &[(&str, &str, Option<i64>)]) {
        let connection = Connection::open(database).unwrap();
        connection
            .execute_batch(concat!(
                "CREATE TABLE sources(id INTEGER PRIMARY KEY,kind TEXT,root_path TEXT,path_key TEXT);",
                "CREATE TABLE media(id INTEGER PRIMARY KEY,source_id INTEGER,artist_id INTEGER,",
                "relative_path TEXT,original_filename TEXT,kind TEXT,extension TEXT,",
                "size_bytes INTEGER,width INTEGER,height INTEGER,file_modified_at INTEGER,",
                "file_created_at INTEGER,favorite INTEGER,naming_order INTEGER,",
                "library_assignment TEXT,availability TEXT,needs_distribution INTEGER,",
                "updated_at INTEGER);",
                "CREATE TABLE video_metadata(media_id INTEGER,title TEXT,duration_ms INTEGER);",
                "CREATE TABLE artists(id INTEGER PRIMARY KEY,name TEXT,name_key TEXT);",
                "CREATE TABLE copyrights(id INTEGER PRIMARY KEY,name TEXT,name_key TEXT);",
                "CREATE TABLE tags(id INTEGER PRIMARY KEY,name TEXT,name_key TEXT);",
                "CREATE TABLE characters(id INTEGER PRIMARY KEY,name TEXT,name_key TEXT,copyright_id INTEGER);",
                "CREATE TABLE media_copyrights(media_id INTEGER,copyright_id INTEGER);",
                "CREATE TABLE media_tags(media_id INTEGER,tag_id INTEGER);",
                "CREATE TABLE media_characters(media_id INTEGER,character_id INTEGER,copyright_id INTEGER);",
                "INSERT INTO sources VALUES(1,'library','C:/Library','C:\\Library');",
                "INSERT INTO artists VALUES(1,'Aster','aster');",
                "INSERT INTO copyrights VALUES(1,'Wonderland','wonderland');",
                "INSERT INTO tags VALUES(1,'Tagged','tagged');",
                "INSERT INTO characters VALUES(1,'Alice','alice',1);",
            ))
            .unwrap();

        for (index, (relative, kind, date)) in rows.iter().enumerate() {
            let id = index as i64 + 1;
            connection
                .execute(
                    concat!(
                        "INSERT INTO media VALUES(?,1,1,?,?,?,'mp4',1024,1920,1080,?,",
                        "1793900000000,0,3,'C:\\Library','present',0,0)",
                    ),
                    rusqlite::params![id, relative, relative, kind, date],
                )
                .unwrap();
            if *kind == "video" {
                connection
                    .execute(
                        "INSERT INTO video_metadata VALUES(?,?,65000)",
                        rusqlite::params![id, format!("Clip {id}")],
                    )
                    .unwrap();
            }
            connection
                .execute("INSERT INTO media_copyrights VALUES(?,1)", [id])
                .unwrap();
            connection
                .execute("INSERT INTO media_tags VALUES(?,1)", [id])
                .unwrap();
            connection
                .execute("INSERT INTO media_characters VALUES(?,1,1)", [id])
                .unwrap();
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
        fixture(
            &database,
            &[("folder\\clip.mp4", "video", Some(1_794_000_000_000))],
        );

        let config = Config {
            library_path: Some("C:/Library".into()),
            ..Default::default()
        };
        let snapshot = super::load(Mode::Production, &paths(database), &config).unwrap();
        let entry = &snapshot.library[0];

        assert_eq!(snapshot.library.len(), 1);
        assert_eq!(snapshot.library_total, 1);
        assert_eq!(snapshot.library_type_counts, [1, 1, 0]);
        assert_eq!(snapshot.library_tags, [("Tagged".to_owned(), 1)]);
        assert_eq!(entry.native_id, Some(1));
        assert_eq!(entry.title, "Clip 1");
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
    fn library_pages_apply_filters_and_report_base_counts() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("vault.db");
        fixture(
            &database,
            &[
                ("a.mp4", "video", Some(3)),
                ("b.jpg", "image", Some(2)),
                ("c.mp4", "video", Some(1)),
            ],
        );
        let config = Config {
            library_path: Some("C:/Library".into()),
            ..Default::default()
        };
        let paths = paths(database);
        let query = BrowseQuery::default();
        let first = super::browse(&paths, &config, &query, 0, 2).unwrap();

        assert_eq!(first.entries.len(), 2);
        assert_eq!(first.total, 3);
        assert!(first.has_more);
        assert_eq!(first.type_counts, [3, 2, 1]);
        assert_eq!(first.entries[0].details.filename, "a.mp4");

        let second = super::browse(&paths, &config, &query, 2, 2).unwrap();
        assert_eq!(second.entries.len(), 1);
        assert!(!second.has_more);

        let images = super::browse(
            &paths,
            &config,
            &BrowseQuery {
                kind: Kind::Image,
                ..Default::default()
            },
            0,
            10,
        )
        .unwrap();
        assert_eq!(images.total, 1);
        assert_eq!(images.entries[0].details.filename, "b.jpg");
        assert_eq!(images.type_counts, [3, 2, 1]);

        let names = super::browse(
            &paths,
            &config,
            &BrowseQuery {
                sort: SortMode::NameAscending,
                ..Default::default()
            },
            0,
            10,
        )
        .unwrap();
        assert_eq!(
            names
                .entries
                .iter()
                .map(|entry| entry.details.filename.as_str())
                .collect::<Vec<_>>(),
            ["a.mp4", "b.jpg", "c.mp4"]
        );

        let searched = super::browse(
            &paths,
            &config,
            &BrowseQuery {
                search: "tagged".into(),
                ..Default::default()
            },
            0,
            10,
        )
        .unwrap();
        assert_eq!(searched.total, 3);

        let tagged = super::browse(
            &paths,
            &config,
            &BrowseQuery {
                tagged: true,
                ..Default::default()
            },
            0,
            10,
        )
        .unwrap();
        assert_eq!(tagged.total, 3);

        super::set_favorite(&paths, 1, true).unwrap();
        let favorites = super::browse(
            &paths,
            &config,
            &BrowseQuery {
                scope: Scope::Favorites,
                ..Default::default()
            },
            0,
            10,
        )
        .unwrap();
        assert_eq!(favorites.total, 1);
        assert_eq!(favorites.entries[0].native_id, Some(1));
        assert!(favorites.entries[0].favorite);
    }

    #[test]
    fn favorite_writes_existing_rows_only() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("vault.db");
        fixture(&database, &[("a.mp4", "video", Some(1))]);
        let paths = paths(database.clone());

        super::set_favorite(&paths, 1, true).unwrap();
        let connection = Connection::open(&database).unwrap();
        let favorite: i64 = connection
            .query_row("SELECT favorite FROM media WHERE id=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(favorite, 1);
        assert!(super::set_favorite(&paths, 99, true).is_err());
    }

    #[test]
    fn durations_and_timestamps_handle_missing_values() {
        assert_eq!(format_duration(0).as_deref(), Some("00:00"));
        assert_eq!(format_duration(3_661_000).as_deref(), Some("01:01:01"));
        assert_eq!(format_duration(-1), None);
    }
}
