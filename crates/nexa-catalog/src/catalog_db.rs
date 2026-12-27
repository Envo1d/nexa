//! Active-mode catalog access.
//!
//! Both modes open their isolated NexaNew SQLite catalog, which
//! `database::prepare` creates and migrates at startup (`--demo` alone uses the
//! session demo catalog). Library and Stage browsing apply filters and ordering
//! in SQL, pages are bounded and totals are reported for the current filter.
//! Explicit indexing scans, favorite toggles, metadata/distribution saves,
//! preset writes and the Stage search-key backfill are the writers.

use std::{
    borrow::Cow,
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OpenFlags, params, params_from_iter, types::Value};

use crate::{
    catalog::{Entry, EntryDetails, SortMode, shuffle_factors},
    category::Category,
    columns::{Column, ColumnFilters, NO_VALUE},
    facets::Facets,
};
use nexa_platform::config::{Config, Mode, Paths};
use nexa_util::naming;

mod large_files;

pub use large_files::{
    LARGE_FILE_LIMIT, LargeFile, LargeFiles, accept_large_files, large_files, restore_large_files,
};

/// Rows in one Library or Stage page.
pub const PAGE_SIZE: usize = 500;

/// Ids bound per relation query, well below SQLite's variable limit.
const RELATION_CHUNK: usize = 5_000;

const MEDIA_SELECT: &str = concat!(
    "SELECT m.id,s.root_path,m.relative_path,m.original_filename,m.kind,m.extension,",
    "m.size_bytes,m.width,m.height,m.file_modified_at,m.file_created_at,m.favorite,",
    "m.naming_order,m.needs_distribution,a.name artist_name,v.title video_title,v.duration_ms,",
    "v.fps_num,v.fps_den,v.codec,v.bitrate_bps ",
);

const MEDIA_FROM: &str = concat!(
    " FROM media m JOIN sources s ON s.id=m.source_id ",
    "LEFT JOIN video_metadata v ON v.media_id=m.id ",
    "LEFT JOIN artists a ON a.id=m.artist_id ",
);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Gallery,
    Favorites,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    All,
    Video,
    /// Still images; animated GIF files have their own kind.
    Image,
    Gif,
}

impl Kind {
    /// Position of this kind in a `type_counts` array.
    fn count_index(self) -> usize {
        match self {
            Self::All => 0,
            Self::Video => 1,
            Self::Image => 2,
            Self::Gif => 3,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct BrowseQuery {
    pub scope: Scope,
    pub search: String,
    pub kind: Kind,
    pub sort: SortMode,
    pub facets: Facets,
    pub columns: ColumnFilters,
}

impl BrowseQuery {
    /// Stable signature used by the UI to skip redundant catalog requests.
    pub fn signature(&self, config: &Config) -> String {
        format!(
            "{:?}\u{1f}{:?}\u{1f}{:?}\u{1f}{:?}\u{1f}{:?}\u{1f}{}\u{1f}{}\u{1f}{}",
            self.scope,
            self.kind,
            self.sort,
            self.facets,
            self.columns,
            self.search.trim(),
            config.library_path.as_deref().unwrap_or_default(),
            config.staging_path.as_deref().unwrap_or_default(),
        )
    }
}

/// Stage page filter: normalized path search, kind and sorting.
#[derive(Clone, Debug, Default)]
pub struct StageQuery {
    pub search: String,
    pub kind: Kind,
    pub sort: SortMode,
    pub facets: Facets,
}

impl StageQuery {
    /// Stable signature used by the UI to skip redundant catalog requests.
    pub fn signature(&self, config: &Config) -> String {
        format!(
            "{:?}\u{1f}{:?}\u{1f}{:?}\u{1f}{}\u{1f}{}",
            self.kind,
            self.sort,
            self.facets,
            self.search.trim(),
            config.staging_path.as_deref().unwrap_or_default(),
        )
    }
}

#[derive(Clone, Default)]
pub struct Dictionary {
    pub copyrights: Vec<String>,
    pub artists: Vec<String>,
    pub characters: Vec<(String, String)>,
    pub tags: Vec<String>,
}

impl Dictionary {
    /// Dictionary names for the metadata-search suggestions.
    pub fn suggestions(&self) -> Vec<(Category, String, String)> {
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

pub struct Page {
    pub entries: Vec<Entry>,
    pub total: usize,
    pub type_counts: [usize; 4],
    pub tags: Vec<(String, usize)>,
    /// Unfiltered Library and Favorites sizes.
    pub totals: [usize; 2],
    pub has_more: bool,
}

pub struct StagePage {
    pub entries: Vec<Entry>,
    pub total: usize,
    pub queue_total: usize,
    pub type_counts: [usize; 4],
    pub has_more: bool,
}

impl Page {
    fn empty() -> Self {
        Self {
            entries: Vec::new(),
            total: 0,
            type_counts: [0; 4],
            tags: Vec::new(),
            totals: [0; 2],
            has_more: false,
        }
    }
}

pub struct Snapshot {
    pub library: Vec<Entry>,
    pub incoming: Vec<Entry>,
    pub library_total: usize,
    pub library_type_counts: [usize; 4],
    pub library_tags: Vec<(String, usize)>,
    pub library_totals: [usize; 2],
    pub incoming_total: usize,
    pub incoming_queue_total: usize,
    pub incoming_type_counts: [usize; 4],
    pub dictionary: Dictionary,
    pub error: Option<String>,
}

impl Snapshot {
    pub fn empty(error: Option<String>) -> Self {
        Self {
            library: Vec::new(),
            incoming: Vec::new(),
            library_total: 0,
            library_type_counts: [0; 4],
            library_tags: Vec::new(),
            library_totals: [0; 2],
            incoming_total: 0,
            incoming_queue_total: 0,
            incoming_type_counts: [0; 4],
            dictionary: Dictionary::default(),
            error,
        }
    }
}

/// Reads the complete dictionary used by metadata suggestions.
pub fn load_dictionary(paths: &Paths) -> Result<Dictionary, String> {
    Dictionary::load(&open_read(paths)?)
}

/// Loads the active-mode catalog after `database::prepare` created or
/// migrated it. A failure is shown as an empty catalog with its error.
pub fn load(mode: Mode, paths: &Paths, config: &Config) -> Snapshot {
    match read(paths, config) {
        Ok(snapshot) => {
            tracing::info!(
                operation = "load_catalog",
                mode = mode.label(),
                library = snapshot.library.len(),
                library_total = snapshot.library_total,
                incoming = snapshot.incoming.len(),
                "Catalog loaded"
            );

            snapshot
        }
        Err(error) => {
            tracing::error!(
                operation = "load_catalog",
                mode = mode.label(),
                reason = %error,
                "Catalog could not be loaded"
            );

            Snapshot::empty(Some(error))
        }
    }
}

/// Re-reads the first active-mode catalog page after an explicit catalog operation.
pub fn reload(paths: &Paths, config: &Config) -> Snapshot {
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
    let stage = stage_page_with(&connection, config, &StageQuery::default(), 0, PAGE_SIZE)?;
    let dictionary = Dictionary::load(&connection)?;

    Ok(Snapshot {
        library: page.entries,
        incoming: stage.entries,
        library_total: page.total,
        library_type_counts: page.type_counts,
        library_tags: page.tags,
        library_totals: page.totals,
        incoming_total: stage.total,
        incoming_queue_total: stage.queue_total,
        incoming_type_counts: stage.type_counts,
        dictionary,
        error: None,
    })
}

pub fn open_read(paths: &Paths) -> Result<Connection, String> {
    if !paths.database.is_file() {
        return Err(format!(
            "{}: {}",
            nexa_util::i18n::text("Файл каталога не найден"),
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
        .pragma_update(None, "foreign_keys", true)
        .map_err(|error| error.to_string())?;
    connection
        .create_collation("NEXA_FILENAME", |left, right| {
            naming::compare_names(left, right)
        })
        .map_err(|error| error.to_string())?;

    Ok(connection)
}

/// Loads one page for the current Library filter.
pub fn browse(
    paths: &Paths,
    config: &Config,
    query: &BrowseQuery,
    offset: usize,
    limit: usize,
) -> Result<Page, String> {
    let connection = open_read(paths)?;

    browse_with(&connection, config, query, offset, limit)
}

/// Loads whole pages up to the requested target size in one query, so a refresh
/// keeps the previously loaded prefix.
pub fn browse_until(
    paths: &Paths,
    config: &Config,
    query: &BrowseQuery,
    target: usize,
) -> Result<Page, String> {
    let connection = open_read(paths)?;

    browse_with(&connection, config, query, 0, whole_pages(target))
}

fn whole_pages(target: usize) -> usize {
    target.max(1).div_ceil(PAGE_SIZE).saturating_mul(PAGE_SIZE)
}

/// A file of the catalog and the revision the last scan recorded for it.
#[derive(Clone, Debug)]
pub struct PreviewSource {
    pub path: PathBuf,
    pub revision: String,
}

/// Files whose card thumbnails can be prepared ahead of time: the Library in
/// its default order (newest first), then the Incoming queue.
pub fn preview_sources(paths: &Paths, config: &Config) -> Result<Vec<PreviewSource>, String> {
    let connection = open_read(paths)?;
    let mut sources = Vec::new();

    if let Some(root) = root_key(config.library_path.as_deref()) {
        let staging_prefix = config.staging_path.as_deref().and_then(stage_prefix);
        let base = Base::new(&root, staging_prefix.as_deref(), false);
        let sql = format!(
            "SELECT s.root_path,m.relative_path,m.file_revision{}{} ORDER BY {}",
            MEDIA_FROM,
            base.sql,
            order_by(SortMode::Newest),
        );
        append_sources(&connection, &sql, &base.values, &mut sources)?;
    }

    let (eligible, values) = match root_key(config.staging_path.as_deref()) {
        Some(root) => (STAGE_ELIGIBLE, vec![Value::Text(root)]),
        None => (STAGE_NEEDS_DISTRIBUTION, Vec::new()),
    };
    let sql = format!(
        "SELECT s.root_path,m.relative_path,m.file_revision{}{} ORDER BY {}",
        STAGE_FROM,
        eligible,
        order_by(SortMode::Newest),
    );
    append_sources(&connection, &sql, &values, &mut sources)?;

    Ok(sources)
}

fn append_sources(
    connection: &Connection,
    sql: &str,
    values: &[Value],
    sources: &mut Vec<PreviewSource>,
) -> Result<(), String> {
    let mut statement = connection.prepare(sql).map_err(|error| error.to_string())?;
    let rows = statement
        .query_map(params_from_iter(values.iter()), |row| {
            let root: String = row.get(0)?;
            let relative: String = row.get(1)?;

            let revision: Option<String> = row.get(2)?;

            Ok(PreviewSource {
                path: Path::new(&root).join(relative),
                revision: revision.unwrap_or_default(),
            })
        })
        .map_err(|error| error.to_string())?;

    for row in rows {
        sources.push(row.map_err(|error| error.to_string())?);
    }

    Ok(())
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
    // Like Stage, the type buttons count every active filter (scope, metadata
    // search) except the type filter itself, so they always describe
    // what each button would show.
    let counted = base.filtered(&BrowseQuery {
        kind: Kind::All,
        ..query.clone()
    });
    let type_counts = query_type_counts(connection, &counted)?;
    let total = type_counts[query.kind.count_index()];
    let tags = query_tags(connection, &base)?;
    let totals = query_totals(
        connection,
        &Base::new(&root, staging_prefix.as_deref(), false),
    )?;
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
        totals,
        has_more,
    })
}

/// The names offered by a column filter with the number of Library files that
/// have each, most used first. Files without a value come last, under
/// [`crate::columns::NO_VALUE`].
pub fn column_values(
    paths: &Paths,
    config: &Config,
    scope: Scope,
    column: Column,
) -> Result<Vec<(String, usize)>, String> {
    let connection = open_read(paths)?;

    column_values_with(&connection, config, scope, column)
}

fn column_values_with(
    connection: &Connection,
    config: &Config,
    scope: Scope,
    column: Column,
) -> Result<Vec<(String, usize)>, String> {
    let Some(root) = root_key(config.library_path.as_deref()) else {
        return Ok(Vec::new());
    };

    let staging_prefix = config.staging_path.as_deref().and_then(stage_prefix);
    let base = Base::new(&root, staging_prefix.as_deref(), scope == Scope::Favorites);
    let (joins, missing) = match column {
        Column::Artist => ("JOIN artists d ON d.id=m.artist_id", "m.artist_id IS NULL"),
        Column::Copyright => (
            "JOIN media_copyrights l ON l.media_id=m.id JOIN copyrights d ON d.id=l.copyright_id",
            "NOT EXISTS(SELECT 1 FROM media_copyrights l WHERE l.media_id=m.id)",
        ),
        Column::Tag => (
            "JOIN media_tags l ON l.media_id=m.id JOIN tags d ON d.id=l.tag_id",
            "NOT EXISTS(SELECT 1 FROM media_tags l WHERE l.media_id=m.id)",
        ),
    };
    let sql = format!(
        "SELECT d.name,count(*) c{MEDIA_FROM}{joins}{} GROUP BY d.id ORDER BY c DESC,d.name_key",
        base.sql,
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
    let mut values = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;

    let without: i64 = connection
        .query_row(
            &format!("SELECT count(*){MEDIA_FROM}{} AND {missing}", base.sql),
            params_from_iter(base.values.iter()),
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if without > 0 {
        values.push((NO_VALUE.to_owned(), usize::try_from(without).unwrap_or(0)));
    }

    Ok(values)
}

/// Animated GIF files are images with a `.gif` extension.
const GIF_PREDICATE: &str = "lower(m.relative_path) LIKE '%.gif'";

fn order_by(sort: SortMode) -> Cow<'static, str> {
    Cow::Borrowed(match sort {
        SortMode::Newest => "m.file_modified_at DESC,m.id ASC",
        SortMode::Oldest => "m.file_modified_at ASC,m.id ASC",
        SortMode::NameAscending => concat!(
            "(m.kind='image' AND lower(m.relative_path) LIKE '%.gif') ASC,",
            "m.relative_path COLLATE NEXA_FILENAME ASC,m.id ASC",
        ),
        SortMode::NameDescending => concat!(
            "(m.kind='image' AND lower(m.relative_path) LIKE '%.gif') ASC,",
            "m.relative_path COLLATE NEXA_FILENAME DESC,m.id ASC",
        ),
        SortMode::LargestFirst => "m.size_bytes DESC NULLS LAST,m.id ASC",
        SortMode::SmallestFirst => "m.size_bytes ASC NULLS LAST,m.id ASC",
        SortMode::LongestFirst => "v.duration_ms DESC NULLS LAST,m.id ASC",
        SortMode::ShortestFirst => "v.duration_ms ASC NULLS LAST,m.id ASC",
        SortMode::ArtistAscending => "a.name_key ASC NULLS LAST,m.id ASC",
        SortMode::ArtistDescending => "a.name_key DESC NULLS LAST,m.id ASC",
        SortMode::CopyrightAscending => concat!(
            "(SELECT min(c.name_key) FROM media_copyrights l JOIN copyrights c ",
            "ON c.id=l.copyright_id WHERE l.media_id=m.id) ASC NULLS LAST,m.id ASC",
        ),
        SortMode::CopyrightDescending => concat!(
            "(SELECT min(c.name_key) FROM media_copyrights l JOIN copyrights c ",
            "ON c.id=l.copyright_id WHERE l.media_id=m.id) DESC NULLS LAST,m.id ASC",
        ),
        SortMode::HighestResolution => "m.width*m.height DESC NULLS LAST,m.id ASC",
        SortMode::LowestResolution => "m.width*m.height ASC NULLS LAST,m.id ASC",
        SortMode::Random(seed) => {
            let (factor, offset) = shuffle_factors(seed);
            let mixed = format!("((m.id%2147483647*{factor}+{offset})%2147483647)");

            return Cow::Owned(format!("{mixed}*{mixed}%2147483647,m.id ASC"));
        }
    })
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
                filtered.sql.push_str(&format!(
                    " AND m.kind=?{} AND NOT {}",
                    filtered.values.len(),
                    GIF_PREDICATE,
                ));
            }
            Kind::Gif => {
                filtered.values.push(Value::Text("image".into()));
                filtered.sql.push_str(&format!(
                    " AND m.kind=?{} AND {}",
                    filtered.values.len(),
                    GIF_PREDICATE,
                ));
            }
        }

        for value in query
            .search
            .split(';')
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            push_query_term(&mut filtered.sql, &mut filtered.values, value);
        }

        filtered.sql.push_str(&query.facets.sql(SystemTime::now()));
        query
            .columns
            .push_sql(&mut filtered.sql, &mut filtered.values);

        filtered
    }
}

/// Appends one term of the Library search. `-term` excludes the files that
/// match `term`, unless a name itself is spelled with that hyphen.
fn push_query_term(sql: &mut String, values: &mut Vec<Value>, term: &str) {
    let Some(excluded) = term.strip_prefix('-').filter(|rest| !rest.is_empty()) else {
        push_search_term(sql, values, term);
        return;
    };

    values.push(Value::Text(naming::name_key(term)));
    let index = values.len();
    let mut literal = String::new();
    push_search_term(&mut literal, values, term);
    let mut other = String::new();
    push_search_term(&mut other, values, excluded.trim_start());

    sql.push_str(&format!(
        concat!(
            " AND CASE WHEN EXISTS(SELECT 1 FROM artists WHERE name_key=?{0} ",
            "UNION ALL SELECT 1 FROM copyrights WHERE name_key=?{0} ",
            "UNION ALL SELECT 1 FROM characters WHERE name_key=?{0} ",
            "UNION ALL SELECT 1 FROM tags WHERE name_key=?{0}) ",
            "THEN 1{1} ELSE NOT (1{2}) END",
        ),
        index, literal, other,
    ));
}

/// Appends one `AND (...)` search condition. A term matches an artist,
/// copyright, character or tag by exact name key. A term written as
/// `name (copyright)` additionally matches the character of that name that
/// belongs to that copyright, and no character of the same name elsewhere.
pub fn push_search_term(sql: &mut String, values: &mut Vec<Value>, term: &str) {
    values.push(Value::Text(naming::name_key(term)));
    let index = values.len();
    sql.push_str(&format!(
        concat!(
            " AND (EXISTS(SELECT 1 FROM artists d WHERE d.id=m.artist_id ",
            "AND d.name_key=?{0}) OR EXISTS(SELECT 1 FROM media_copyrights l ",
            "JOIN copyrights d ON d.id=l.copyright_id WHERE l.media_id=m.id ",
            "AND d.name_key=?{0}) OR EXISTS(SELECT 1 FROM media_characters l ",
            "JOIN characters d ON d.id=l.character_id WHERE l.media_id=m.id ",
            "AND d.name_key=?{0}) OR EXISTS(SELECT 1 FROM media_tags l ",
            "JOIN tags d ON d.id=l.tag_id WHERE l.media_id=m.id AND d.name_key=?{0})",
        ),
        index,
    ));

    for (name, copyright) in naming::qualified_name_keys(term) {
        values.push(Value::Text(name));
        let name_index = values.len();
        values.push(Value::Text(copyright));
        let copyright_index = values.len();
        sql.push_str(&format!(
            concat!(
                " OR EXISTS(SELECT 1 FROM media_characters l ",
                "JOIN characters d ON d.id=l.character_id ",
                "JOIN copyrights c ON c.id=d.copyright_id WHERE l.media_id=m.id ",
                "AND d.name_key=?{0} AND c.name_key=?{1})",
            ),
            name_index, copyright_index,
        ));
    }

    sql.push(')');
}

fn query_type_counts(connection: &Connection, base: &Base) -> Result<[usize; 4], String> {
    let sql = format!(
        concat!(
            "SELECT count(*),coalesce(sum(m.kind='video'),0),",
            "coalesce(sum(m.kind='image' AND NOT lower(m.relative_path) LIKE '%.gif'),0),",
            "coalesce(sum(m.kind='image' AND lower(m.relative_path) LIKE '%.gif'),0){} {}",
        ),
        MEDIA_FROM, base.sql
    );
    connection
        .query_row(&sql, params_from_iter(base.values.iter()), |row| {
            Ok([
                usize::try_from(row.get::<_, i64>(0)?).unwrap_or(0),
                usize::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                usize::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
                usize::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
            ])
        })
        .map_err(|error| error.to_string())
}

/// Unfiltered Library and Favorites sizes from one pass over the Library.
fn query_totals(connection: &Connection, library: &Base) -> Result<[usize; 2], String> {
    let sql = format!(
        "SELECT count(*),coalesce(sum(m.favorite=1),0){}{}",
        MEDIA_FROM, library.sql
    );
    connection
        .query_row(&sql, params_from_iter(library.values.iter()), |row| {
            Ok([
                usize::try_from(row.get::<_, i64>(0)?).unwrap_or(0),
                usize::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
            ])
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

    Ok(media)
}

/// Stage eligibility.
const STAGE_FROM: &str = concat!(
    " FROM media m JOIN sources s ON s.id=m.source_id ",
    "LEFT JOIN video_metadata v ON v.media_id=m.id ",
    "LEFT JOIN artists a ON a.id=m.artist_id ",
);

const STAGE_ELIGIBLE: &str = concat!(
    " WHERE ((s.kind='stage' AND s.path_key=?1 AND m.availability='present' ",
    "AND m.library_assignment IS NULL) OR m.needs_distribution=1)",
);

const STAGE_NEEDS_DISTRIBUTION: &str = " WHERE m.needs_distribution=1";

pub fn open_write(paths: &Paths) -> Result<Connection, String> {
    if !paths.database.is_file() {
        return Err(format!(
            "{}: {}",
            nexa_util::i18n::text("Файл каталога не найден"),
            paths.database.display()
        ));
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection =
        Connection::open_with_flags(&paths.database, flags).map_err(|error| error.to_string())?;
    connection
        .busy_timeout(Duration::from_secs(3))
        .map_err(|error| error.to_string())?;
    connection
        .execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")
        .map_err(|error| error.to_string())?;

    Ok(connection)
}

/// Loads one Stage page for the current queue filter.
pub fn stage_browse(
    paths: &Paths,
    config: &Config,
    query: &StageQuery,
    offset: usize,
    limit: usize,
) -> Result<StagePage, String> {
    maintain_stage_search_keys(paths)?;
    let connection = open_read(paths)?;

    stage_page_with(&connection, config, query, offset, limit)
}

/// Loads whole Stage pages up to the requested target size in one query, so a
/// refresh keeps the previously loaded prefix.
pub fn stage_browse_until(
    paths: &Paths,
    config: &Config,
    query: &StageQuery,
    target: usize,
) -> Result<StagePage, String> {
    maintain_stage_search_keys(paths)?;
    let connection = open_read(paths)?;

    stage_page_with(&connection, config, query, 0, whole_pages(target))
}

fn stage_page_with(
    connection: &Connection,
    config: &Config,
    query: &StageQuery,
    offset: usize,
    limit: usize,
) -> Result<StagePage, String> {
    let root = root_key(config.staging_path.as_deref());
    let search = naming::name_key(&query.search.trim().replace('\\', "/"));
    let (base_sql, base_values) = if let Some(root) = root {
        (
            STAGE_ELIGIBLE.to_owned(),
            vec![Value::Text(root.to_owned())],
        )
    } else {
        (STAGE_NEEDS_DISTRIBUTION.to_owned(), Vec::new())
    };
    let search_index = base_values.len() + 1;
    let mut count_values = base_values.clone();
    count_values.push(Value::Text(search.clone()));
    let facets = query.facets.sql(SystemTime::now());
    let (queue_total, all_count, video_count, image_count, gif_count) =
        query_stage_counts(connection, &base_sql, search_index, &facets, &count_values)?;
    let type_counts = [all_count, video_count, image_count, gif_count];
    let total = match query.kind {
        Kind::Video => video_count,
        Kind::Image => image_count,
        Kind::Gif => gif_count,
        Kind::All => all_count,
    };

    // `stage_search_key` is backfilled before matching; the empty predicate
    // keeps a never-scanned imported row visible until that happens.
    let mut values = base_values;
    values.push(Value::Text(search.clone()));
    let mut sql = format!(
        concat!("{0}{1}{2} AND (?{3} = '' OR instr(m.stage_search_key,?{3})>0)",),
        MEDIA_SELECT, STAGE_FROM, base_sql, search_index,
    );
    sql.push_str(&facets);
    match query.kind {
        Kind::All => {}
        Kind::Video => {
            values.push(Value::Text("video".into()));
            sql.push_str(&format!(" AND m.kind=?{}", values.len()));
        }
        Kind::Image => {
            values.push(Value::Text("image".into()));
            sql.push_str(&format!(
                " AND m.kind=?{} AND NOT {}",
                values.len(),
                GIF_PREDICATE
            ));
        }
        Kind::Gif => {
            values.push(Value::Text("image".into()));
            sql.push_str(&format!(
                " AND m.kind=?{} AND {}",
                values.len(),
                GIF_PREDICATE
            ));
        }
    }
    let limit_index = values.len() + 1;
    let offset_index = values.len() + 2;
    sql.push_str(&format!(
        concat!(
            " ORDER BY CASE WHEN instr(substr(m.stage_search_key,",
            "length(rtrim(m.stage_search_key,replace(m.stage_search_key,'/','')))+1),",
            "?{}) = 1 THEN 0 ELSE 1 END,{} LIMIT ?{} OFFSET ?{}",
        ),
        search_index,
        order_by(query.sort),
        limit_index,
        offset_index,
    ));
    values.push(Value::Integer(limit.max(1) as i64));
    values.push(Value::Integer(offset as i64));

    let rows = query_rows(connection, &sql, &values)?;
    let relations = Relations::for_rows(connection, &rows)?;
    let entries = rows
        .iter()
        .map(|row| row.to_entry(&relations, true))
        .collect::<Vec<_>>();
    let has_more = offset.saturating_add(entries.len()) < total;

    Ok(StagePage {
        entries,
        total,
        queue_total,
        type_counts,
        has_more,
    })
}

fn query_stage_counts(
    connection: &Connection,
    base_sql: &str,
    search_index: usize,
    facets: &str,
    values: &[Value],
) -> Result<(usize, usize, usize, usize, usize), String> {
    let sql = format!(
        concat!(
            "SELECT count(*),coalesce(sum((?{0} = '' OR instr(m.stage_search_key,?{0})>0)",
            "{3}),0),",
            "coalesce(sum((?{0} = '' OR instr(m.stage_search_key,?{0})>0){3} ",
            "AND m.kind='video'),0),",
            "coalesce(sum((?{0} = '' OR instr(m.stage_search_key,?{0})>0){3} ",
            "AND m.kind='image' AND NOT lower(m.relative_path) LIKE '%.gif'),0),",
            "coalesce(sum((?{0} = '' OR instr(m.stage_search_key,?{0})>0){3} ",
            "AND m.kind='image' AND lower(m.relative_path) LIKE '%.gif'),0){1}{2}",
        ),
        search_index, STAGE_FROM, base_sql, facets
    );
    connection
        .query_row(&sql, params_from_iter(values.iter()), |row| {
            Ok((
                usize::try_from(row.get::<_, i64>(0)?).unwrap_or(0),
                usize::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                usize::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
                usize::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
                usize::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
            ))
        })
        .map_err(|error| error.to_string())
}

/// Backfills the normalized search key for imported or externally
/// changed rows without filesystem reads. Runs under the catalog operation lock
/// and only touches rows whose key is NULL.
fn maintain_stage_search_keys(paths: &Paths) -> Result<(), String> {
    if !paths.database.is_file() {
        return Err(format!(
            "{}: {}",
            nexa_util::i18n::text("Файл каталога не найден"),
            paths.database.display()
        ));
    }

    let missing: i64 = {
        let connection = open_read(paths)?;
        connection
            .query_row(
                concat!(
                    "SELECT count(*) FROM media m JOIN sources s ON s.id=m.source_id ",
                    "WHERE m.stage_search_key IS NULL AND (s.kind IN ('stage','library') ",
                    "OR m.needs_distribution=1)",
                ),
                [],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?
    };
    if missing == 0 {
        return Ok(());
    }

    let _guard = nexa_util::operations::lock()?;
    let mut connection = open_write(paths)?;
    let mut updated = 0_usize;

    loop {
        let rows = {
            let mut statement = connection
                .prepare(concat!(
                    "SELECT m.id,s.root_path,m.relative_path FROM media m ",
                    "JOIN sources s ON s.id=m.source_id WHERE m.stage_search_key IS NULL ",
                    "AND (s.kind IN ('stage','library') OR m.needs_distribution=1) LIMIT 500",
                ))
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map([], |row| {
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

        let transaction = connection
            .transaction()
            .map_err(|error| error.to_string())?;
        for (id, root, relative) in rows {
            let path = Path::new(&root).join(&relative);
            let key = naming::name_key(&path.to_string_lossy().replace('\\', "/"));
            transaction
                .execute(
                    concat!(
                        "UPDATE media SET stage_search_key=? ",
                        "WHERE id=? AND stage_search_key IS NULL",
                    ),
                    params![key, id],
                )
                .map_err(|error| error.to_string())?;
            updated += 1;
        }
        transaction.commit().map_err(|error| error.to_string())?;
    }

    tracing::info!(
        operation = "stage_search_keys",
        updated,
        "Stage search keys backfilled"
    );

    Ok(())
}

/// Loads one catalog entry by its stable ID for diagnostics and editors.
pub fn entry_by_id(paths: &Paths, id: i64) -> Result<Entry, String> {
    let connection = open_read(paths)?;
    entries_by_ids(&connection, &[id], false)?
        .into_iter()
        .next()
        .ok_or_else(|| nexa_util::i18n::text("Запись каталога не найдена").to_owned())
}

/// Loads catalog entries by stable IDs, preserving the requested order.
///
/// Replacement pickers reuse this mapping so displayed files keep their usual
/// title/relations while their identity remains the catalog row ID.
pub fn entries_by_ids(
    connection: &Connection,
    ids: &[i64],
    stage: bool,
) -> Result<Vec<Entry>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    let sql = format!(
        "{MEDIA_SELECT}{MEDIA_FROM} WHERE m.id IN ({})",
        placeholders(ids.len())
    );
    let values = ids.iter().map(|id| Value::Integer(*id)).collect::<Vec<_>>();
    let rows = query_rows(connection, &sql, &values)?;
    let relations = Relations::for_rows(connection, &rows)?;
    let mut entries = rows
        .iter()
        .map(|row| (row.id, row.to_entry(&relations, stage)))
        .collect::<HashMap<_, _>>();

    Ok(ids
        .iter()
        .filter_map(|id| entries.remove(id))
        .collect::<Vec<_>>())
}

/// Persists the favorite flag for one Library row.
pub fn set_favorite(paths: &Paths, id: i64, favorite: bool) -> Result<(), String> {
    let connection = open_write(paths)?;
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
        return Err(nexa_util::i18n::text("Запись каталога не найдена").into());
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
        fps_num: row.get("fps_num")?,
        fps_den: row.get("fps_den")?,
        codec: row.get("codec")?,
        bitrate_bps: row.get("bitrate_bps")?,
        needs_distribution: row
            .get::<_, Option<i64>>("needs_distribution")?
            .is_some_and(|value| value != 0),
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
    fps_num: Option<i64>,
    fps_den: Option<i64>,
    codec: Option<String>,
    bitrate_bps: Option<i64>,
    needs_distribution: bool,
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

        for chunk in ids.chunks(RELATION_CHUNK) {
            relations.load(connection, chunk)?;
        }

        Ok(relations)
    }

    fn load(&mut self, connection: &Connection, ids: &[i64]) -> Result<(), String> {
        load_names(
            connection,
            concat!(
                "SELECT l.media_id,d.name FROM media_copyrights l JOIN copyrights d ",
                "ON d.id=l.copyright_id WHERE l.media_id IN (",
            ),
            ids,
            ") ORDER BY d.name_key,d.id",
            &mut self.copyrights,
        )?;
        load_names(
            connection,
            concat!(
                "SELECT l.media_id,d.name FROM media_tags l JOIN tags d ",
                "ON d.id=l.tag_id WHERE l.media_id IN (",
            ),
            ids,
            ") ORDER BY d.name_key,d.id",
            &mut self.tags,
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
            self.characters
                .entry(media_id)
                .or_default()
                .push((name, copyright));
        }

        Ok(())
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
                fps: self
                    .fps_num
                    .zip(self.fps_den)
                    .filter(|&(_, den)| den != 0)
                    .map(|(num, den)| num as f64 / den as f64),
                codec: self.codec.clone(),
                bitrate_mbps: self.bitrate_bps.map(|value| value as f64 / 1_000_000.0),
                needs_distribution: self.needs_distribution,
                demo_path: None,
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

    use super::{BrowseQuery, Kind, Scope, StageQuery, format_duration};
    use crate::catalog::SortMode;
    use crate::columns::{Column, NO_VALUE};
    use crate::facets::{Facets, Orientation};
    use nexa_platform::config::{Config, Mode, Paths};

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
                "updated_at INTEGER,stage_search_key TEXT,file_revision TEXT);",
                "CREATE TABLE video_metadata(media_id INTEGER,title TEXT,duration_ms INTEGER,",
                "fps_num INTEGER,fps_den INTEGER,codec TEXT,bitrate_bps INTEGER);",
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
                        "1793900000000,0,3,'C:\\Library','present',0,0,NULL,NULL)",
                    ),
                    rusqlite::params![id, relative, relative, kind, date],
                )
                .unwrap();
            if *kind == "video" {
                connection
                    .execute(
                        "INSERT INTO video_metadata(media_id,title,duration_ms) VALUES(?,?,65000)",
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

    fn stage_rows(database: &std::path::Path, rows: &[(&str, &str, Option<i64>, bool)]) {
        let root = super::root_key(Some("C:/Stage")).unwrap();
        let connection = Connection::open(database).unwrap();
        connection
            .execute("INSERT INTO sources VALUES(2,'stage','C:/Stage',?)", [root])
            .unwrap();

        for (index, (relative, kind, date, distribute)) in rows.iter().enumerate() {
            let id = 100 + index as i64;
            connection
                .execute(
                    concat!(
                        "INSERT INTO media(id,source_id,artist_id,relative_path,original_filename,",
                        "kind,extension,size_bytes,width,height,file_modified_at,file_created_at,",
                        "favorite,naming_order,library_assignment,availability,needs_distribution,",
                        "updated_at,stage_search_key) VALUES(?,2,NULL,?,?,?,'mp4',1024,1920,1080,?,",
                        "1793900000000,0,NULL,NULL,'present',?,0,NULL)",
                    ),
                    rusqlite::params![
                        id,
                        relative,
                        relative,
                        kind,
                        date,
                        i64::from(*distribute)
                    ],
                )
                .unwrap();
        }
    }

    fn stage_fixture(database: &std::path::Path) {
        fixture(database, &[("folder/clip.mp4", "video", Some(9))]);
        stage_rows(
            database,
            &[
                ("Shots\\alpha.mp4", "video", Some(300), false),
                ("Shots\\beta.jpg", "image", Some(200), false),
                ("Other\\gamma.mp4", "video", Some(100), false),
                ("Elsewhere\\delta.mp4", "video", Some(400), true),
            ],
        );
    }

    fn names(paths: &Paths, config: &Config, query: &BrowseQuery) -> Vec<String> {
        super::browse(paths, config, query, 0, 100)
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.details.filename)
            .collect()
    }

    #[test]
    fn technical_filters_sorting_and_exclusion_shape_the_library() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("vault.db");
        fixture(
            &database,
            &[
                ("a.jpg", "image", Some(1)),
                ("b.mp4", "video", Some(2)),
                ("c.jpg", "image", Some(3)),
            ],
        );
        Connection::open(&database)
            .unwrap()
            .execute_batch(concat!(
                "UPDATE media SET extension='jpg' WHERE kind='image';",
                "UPDATE media SET width=720,height=1280,size_bytes=10 WHERE id=1;",
                "UPDATE media SET size_bytes=NULL,width=NULL,height=NULL WHERE id=3;",
                "DELETE FROM media_tags WHERE media_id<>1;",
            ))
            .unwrap();
        let config = Config {
            library_path: Some("C:/Library".into()),
            ..Default::default()
        };
        let paths = paths(database);
        let query = |search: &str, sort, facets| BrowseQuery {
            search: search.into(),
            sort,
            facets,
            ..Default::default()
        };

        let largest = query("", SortMode::LargestFirst, Facets::default());
        assert_eq!(
            names(&paths, &config, &largest),
            ["b.mp4", "a.jpg", "c.jpg"]
        );

        let excluded = query("-tagged", SortMode::Oldest, Facets::default());
        assert_eq!(names(&paths, &config, &excluded), ["b.mp4", "c.jpg"]);

        let mut portrait = Facets::default();
        portrait.orientation = Orientation::Portrait;
        let filtered = query("", SortMode::Oldest, portrait);
        let page = super::browse(&paths, &config, &filtered, 0, 100).unwrap();
        assert_eq!((page.total, page.type_counts), (1, [1, 0, 1, 0]));

        let names_of =
            |column| super::column_values(&paths, &config, Scope::Gallery, column).unwrap();
        assert_eq!(
            names_of(Column::Tag),
            [("Tagged".to_owned(), 1), (NO_VALUE.to_owned(), 2)]
        );
        assert_eq!(names_of(Column::Artist), [("Aster".to_owned(), 3)]);

        let mut untagged = query("", SortMode::Oldest, Facets::default());
        untagged.columns.toggle(Column::Tag, NO_VALUE);
        assert_eq!(names(&paths, &config, &untagged), ["b.mp4", "c.jpg"]);

        // Values of one column add up; different columns narrow each other.
        untagged.columns.toggle(Column::Tag, "Tagged");
        assert_eq!(names(&paths, &config, &untagged).len(), 3);
        untagged.columns.toggle(Column::Artist, "Nobody");
        assert!(names(&paths, &config, &untagged).is_empty());

        // Every table order is accepted and keeps the whole selection.
        for sort in [
            SortMode::ArtistAscending,
            SortMode::ArtistDescending,
            SortMode::CopyrightAscending,
            SortMode::CopyrightDescending,
            SortMode::HighestResolution,
            SortMode::LowestResolution,
        ] {
            let ordered = query("", sort, Facets::default());
            assert_eq!(names(&paths, &config, &ordered).len(), 3);
        }

        let mut videos = Facets::default();
        videos.toggle_format(6);

        let filtered = query("", SortMode::Oldest, videos);
        assert_eq!(names(&paths, &config, &filtered), ["b.mp4"]);

        // Pages of a random order join into the same whole.
        let random = query("", SortMode::Random(77), Facets::default());
        let paged = (0..3)
            .flat_map(|offset| {
                super::browse(&paths, &config, &random, offset, 1)
                    .unwrap()
                    .entries
            })
            .map(|entry| entry.details.filename)
            .collect::<Vec<_>>();
        assert_eq!(paged, names(&paths, &config, &random));
    }

    #[test]
    fn preview_sources_list_the_library_then_incoming_newest_first() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("vault.db");
        stage_fixture(&database);
        let config = Config {
            library_path: Some("C:/Library".into()),
            staging_path: Some("C:/Stage".into()),
            ..Default::default()
        };
        let paths = paths(database);

        let names = super::preview_sources(&paths, &config)
            .unwrap()
            .iter()
            .map(|source| {
                source
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect::<Vec<_>>();
        let library = super::browse(&paths, &config, &BrowseQuery::default(), 0, 100).unwrap();
        let stage = super::stage_browse(&paths, &config, &StageQuery::default(), 0, 100).unwrap();

        assert_eq!(names.len(), library.total + stage.total);
        assert_eq!(
            names[library.total..],
            ["delta.mp4", "alpha.mp4", "beta.jpg", "gamma.mp4"]
        );
    }

    #[test]
    fn stage_pages_apply_search_rank_kind_counts_and_queue_total() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("vault.db");
        stage_fixture(&database);
        let config = Config {
            staging_path: Some("C:/Stage".into()),
            ..Default::default()
        };
        let paths = paths(database);

        let first = super::stage_browse(&paths, &config, &StageQuery::default(), 0, 3).unwrap();
        assert_eq!(first.total, 4);
        assert_eq!(first.queue_total, 4);
        assert_eq!(first.type_counts, [4, 3, 1, 0]);
        assert!(first.has_more);
        assert_eq!(
            first
                .entries
                .iter()
                .map(|entry| entry.details.filename.as_str())
                .collect::<Vec<_>>(),
            ["delta.mp4", "alpha.mp4", "beta.jpg"]
        );

        let second = super::stage_browse(&paths, &config, &StageQuery::default(), 3, 3).unwrap();
        assert_eq!(second.entries.len(), 1);
        assert!(!second.has_more);
        assert_eq!(second.entries[0].details.filename, "gamma.mp4");

        let searched = super::stage_browse(
            &paths,
            &config,
            &StageQuery {
                search: "shots".into(),
                ..Default::default()
            },
            0,
            10,
        )
        .unwrap();
        assert_eq!(searched.total, 2);
        assert_eq!(searched.queue_total, 4);
        assert_eq!(searched.type_counts, [2, 1, 1, 0]);
        assert_eq!(searched.entries[0].details.filename, "alpha.mp4");
        assert_eq!(searched.entries[1].details.filename, "beta.jpg");

        let prefixed = super::stage_browse(
            &paths,
            &config,
            &StageQuery {
                search: "gamma".into(),
                ..Default::default()
            },
            0,
            10,
        )
        .unwrap();
        assert_eq!(prefixed.total, 1);
        assert_eq!(prefixed.entries[0].details.filename, "gamma.mp4");

        let images = super::stage_browse(
            &paths,
            &config,
            &StageQuery {
                kind: Kind::Image,
                ..Default::default()
            },
            0,
            10,
        )
        .unwrap();
        assert_eq!(images.total, 1);
        assert_eq!(images.entries[0].details.filename, "beta.jpg");
        assert_eq!(images.type_counts, [4, 3, 1, 0]);

        let names = super::stage_browse(
            &paths,
            &config,
            &StageQuery {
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
            ["alpha.mp4", "beta.jpg", "delta.mp4", "gamma.mp4"]
        );

        let staged = super::stage_browse(&paths, &config, &StageQuery::default(), 0, 10).unwrap();
        assert!(
            staged
                .entries
                .iter()
                .all(|entry| entry.details.filename != "clip.mp4")
        );
    }

    #[test]
    fn stage_gif_filter_counts_and_keeps_animations_out_of_name_order() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("vault.db");
        fixture(&database, &[("folder/clip.mp4", "video", Some(9))]);
        stage_rows(
            &database,
            &[
                ("test - 1.png", "image", Some(1), false),
                ("test - 1.GIF", "image", Some(2), false),
                ("test - 2.png", "image", Some(3), false),
            ],
        );
        let config = Config {
            staging_path: Some("C:/Stage".into()),
            ..Default::default()
        };
        let paths = paths(database);
        let page = |kind, sort| {
            let query = StageQuery {
                kind,
                sort,
                ..Default::default()
            };

            super::stage_browse(&paths, &config, &query, 0, 10).unwrap()
        };
        let names = |page: &super::StagePage| {
            page.entries
                .iter()
                .map(|entry| entry.details.filename.clone())
                .collect::<Vec<_>>()
        };

        let all = page(Kind::All, SortMode::NameAscending);
        assert_eq!(all.type_counts, [3, 0, 2, 1]);
        assert_eq!(
            names(&all),
            ["test - 1.png", "test - 2.png", "test - 1.GIF"]
        );

        let gifs = page(Kind::Gif, SortMode::NameAscending);
        assert_eq!(gifs.total, 1);
        assert_eq!(names(&gifs), ["test - 1.GIF"]);

        let images = page(Kind::Image, SortMode::NameAscending);
        assert_eq!(images.total, 2);
    }

    #[test]
    fn stage_backfills_missing_search_keys_once() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("vault.db");
        stage_fixture(&database);
        let config = Config {
            staging_path: Some("C:/Stage".into()),
            ..Default::default()
        };
        let paths = paths(database.clone());

        super::stage_browse(
            &paths,
            &config,
            &StageQuery {
                search: "shots".into(),
                ..Default::default()
            },
            0,
            10,
        )
        .unwrap();

        let connection = Connection::open(&database).unwrap();
        let missing: i64 = connection
            .query_row(
                "SELECT count(*) FROM media WHERE source_id=2 AND stage_search_key IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(missing, 0);
        let key: String = connection
            .query_row(
                "SELECT stage_search_key FROM media WHERE id=100",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(key.contains("shots/alpha.mp4"));
    }

    #[test]
    fn stage_without_a_staging_root_uses_flagged_rows_only() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("vault.db");
        stage_fixture(&database);
        let paths = paths(database);

        let page =
            super::stage_browse(&paths, &Config::default(), &StageQuery::default(), 0, 10).unwrap();
        assert_eq!(page.queue_total, 1);
        assert_eq!(page.total, 1);
        assert_eq!(page.entries[0].details.filename, "delta.mp4");
    }

    #[test]
    fn missing_database_reports_without_creating_it() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("missing.db");

        for mode in [Mode::Dev, Mode::Production] {
            let snapshot = super::load(mode, &paths(database.clone()), &Config::default());

            assert!(snapshot.library.is_empty());
            assert!(snapshot.error.is_some());
        }
        // Creation belongs to `database::prepare`, never to catalog reads.
        assert!(!database.exists());
    }

    #[test]
    fn catalog_connections_enforce_foreign_keys_like_the_reference_pool() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("db").join("vault.db");
        crate::database::prepare(&database).unwrap();
        let paths = paths(database);

        let writer = super::open_write(&paths).unwrap();
        let reader = super::open_read(&paths).unwrap();

        for connection in [&writer, &reader] {
            let enabled: i64 = connection
                .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
                .unwrap();
            assert_eq!(enabled, 1);
        }
        let orphan = writer.execute(
            "INSERT INTO media_tags (media_id, tag_id) VALUES (999, 999)",
            [],
        );
        assert!(orphan.is_err());
    }

    #[test]
    fn prepared_empty_catalog_loads_without_demo_fallback() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("db").join("vault.db");
        crate::database::prepare(&database).unwrap();

        let snapshot = super::load(Mode::Dev, &paths(database), &Config::default());

        assert!(snapshot.error.is_none());
        assert_eq!(snapshot.library_total, 0);
        assert!(snapshot.incoming.is_empty());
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
        let snapshot = super::load(Mode::Production, &paths(database), &config);
        let entry = &snapshot.library[0];

        assert_eq!(snapshot.library.len(), 1);
        assert_eq!(snapshot.library_total, 1);
        assert_eq!(snapshot.library_type_counts, [1, 1, 0, 0]);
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
    fn library_pages_apply_filters_and_report_unfiltered_type_counts() {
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
        assert_eq!(first.type_counts, [3, 2, 1, 0]);
        assert_eq!(first.entries[0].details.filename, "a.mp4");

        let second = super::browse(&paths, &config, &query, 2, 2).unwrap();
        assert_eq!(second.entries.len(), 1);
        assert!(!second.has_more);

        let refreshed = super::browse_until(&paths, &config, &query, 2).unwrap();
        assert_eq!(refreshed.entries.len(), 3);
        assert_eq!(refreshed.total, 3);
        assert_eq!(refreshed.totals, [3, 0]);
        assert!(!refreshed.has_more);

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
        assert_eq!(images.type_counts, [3, 2, 1, 0]);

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
    fn qualified_character_term_matches_only_that_copyright() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("vault.db");
        fixture(
            &database,
            &[("a.jpg", "image", Some(2)), ("b.jpg", "image", Some(1))],
        );
        {
            // Fixture character 1 is Alice of Wonderland. Add a second Alice
            // under another copyright and link one file to each. The fixture
            // links every file to character 1, so reset those links first.
            let connection = Connection::open(&database).unwrap();
            connection
                .execute_batch(concat!(
                    "INSERT INTO copyrights VALUES(2,'Test2','test2');",
                    "INSERT INTO characters VALUES(2,'Alice','alice',2);",
                    "DELETE FROM media_characters;",
                    "INSERT INTO media_characters VALUES(1,1,1);",
                    "INSERT INTO media_characters VALUES(2,2,2);",
                ))
                .unwrap();
        }
        let config = Config {
            library_path: Some("C:/Library".into()),
            ..Default::default()
        };
        let paths = paths(database);
        let titles = |search: &str| {
            let page = super::browse(
                &paths,
                &config,
                &BrowseQuery {
                    search: search.into(),
                    ..Default::default()
                },
                0,
                10,
            )
            .unwrap();
            let mut names: Vec<_> = page
                .entries
                .iter()
                .map(|entry| entry.details.filename.clone())
                .collect();
            names.sort();
            names
        };

        assert_eq!(titles("Alice (Test2)"), ["b.jpg"]);
        assert_eq!(titles("alice (wonderland)"), ["a.jpg"]);
        assert!(titles("Alice (Missing)").is_empty());
        assert_eq!(titles("Alice"), ["a.jpg", "b.jpg"]);
    }

    #[test]
    fn library_type_counts_follow_search_and_scope_but_not_the_type_filter() {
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
        {
            // Only the image and the first video carry the "Sunset" tag.
            let connection = Connection::open(&database).unwrap();
            connection
                .execute_batch(concat!(
                    "INSERT INTO tags VALUES(2,'Sunset','sunset');",
                    "INSERT INTO media_tags VALUES(1,2);",
                    "INSERT INTO media_tags VALUES(2,2);",
                ))
                .unwrap();
        }
        let config = Config {
            library_path: Some("C:/Library".into()),
            ..Default::default()
        };
        let paths = paths(database);
        let browse = |query: BrowseQuery| super::browse(&paths, &config, &query, 0, 10).unwrap();

        let searched = browse(BrowseQuery {
            search: "Sunset".into(),
            ..Default::default()
        });
        assert_eq!(searched.total, 2);
        assert_eq!(searched.type_counts, [2, 1, 1, 0]);

        // The type filter narrows the page, never its own counts.
        let videos = browse(BrowseQuery {
            search: "Sunset".into(),
            kind: Kind::Video,
            ..Default::default()
        });
        assert_eq!(videos.total, 1);
        assert_eq!(videos.type_counts, [2, 1, 1, 0]);

        let unmatched = browse(BrowseQuery {
            search: "missing".into(),
            ..Default::default()
        });
        assert_eq!(unmatched.type_counts, [0, 0, 0, 0]);

        super::set_favorite(&paths, 2, true).unwrap();
        let favorites = browse(BrowseQuery {
            scope: Scope::Favorites,
            search: "Sunset".into(),
            ..Default::default()
        });
        assert_eq!(favorites.type_counts, [1, 0, 1, 0]);

        // The sidebar totals ignore the search and the open scope.
        assert_eq!(favorites.totals, [3, 1]);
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
