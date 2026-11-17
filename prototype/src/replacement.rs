//! Recoverable content adoption: keep Main identity and never overwrite media bytes.
//!
//! Mirrors the reference replacement workflow: the Stage row supplies new bytes,
//! format and technical metadata, while the Main row keeps its annotations,
//! Library assignment and file order. A durable `media_replacements` intent is
//! written before any filesystem cleanup, and interrupted operations are
//! completed or safely abandoned on the next catalog operation.

use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, Row, types::Value};

use crate::{
    catalog::Entry,
    catalog_db,
    config::{Config, Paths},
    naming::name_key,
};

mod queries;
mod workflow;

pub(crate) use queries::{candidates, source};
pub(crate) use workflow::recover;
pub(crate) use workflow::replace;

#[derive(Clone)]
pub(crate) struct Candidate {
    pub(crate) entry: Entry,
    pub(crate) token: String,
}

pub(crate) struct Source {
    pub(crate) file: Candidate,
    pub(crate) preferred: Option<Candidate>,
    pub(crate) sync_with_disk: bool,
    pub(crate) has_annotations: bool,
}

pub(crate) struct Candidates {
    pub(crate) files: Vec<Candidate>,
    pub(crate) next: Option<String>,
}

pub(crate) struct Request {
    pub(crate) main_id: i64,
    pub(crate) stage_id: i64,
    pub(crate) main_token: String,
    pub(crate) stage_token: String,
    pub(crate) sync_with_disk: bool,
}

pub(crate) struct Report {
    pub(crate) old_file_deleted: bool,
}

const SELECT_BODY: &str = concat!(
    "SELECT m.id,m.source_id,m.relative_path,m.original_filename,m.kind,m.extension,",
    "m.size_bytes,m.width,m.height,m.file_modified_at,m.file_created_at,m.file_revision,",
    "m.library_assignment,m.availability,m.needs_distribution,m.metadata_state,",
    "m.metadata_version,m.last_seen_at,s.root_path,s.kind source_kind ",
);

const SELECT_FROM: &str = "FROM media m JOIN sources s ON s.id=m.source_id ";

#[derive(Clone)]
struct Record {
    id: i64,
    source_id: i64,
    root_path: String,
    relative_path: String,
    original_filename: String,
    kind: String,
    extension: String,
    size_bytes: Option<i64>,
    width: Option<i64>,
    height: Option<i64>,
    file_modified_at: Option<i64>,
    file_created_at: Option<i64>,
    file_revision: Option<String>,
    library_assignment: Option<String>,
    availability: String,
    needs_distribution: i64,
    metadata_state: String,
    metadata_version: i64,
    last_seen_at: i64,
    source_kind: String,
}

impl Record {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            source_id: row.get("source_id")?,
            root_path: row.get("root_path")?,
            relative_path: row.get("relative_path")?,
            original_filename: row.get("original_filename")?,
            kind: row.get("kind")?,
            extension: row.get("extension")?,
            size_bytes: row.get("size_bytes")?,
            width: row.get("width")?,
            height: row.get("height")?,
            file_modified_at: row.get("file_modified_at")?,
            file_created_at: row.get("file_created_at")?,
            file_revision: row.get("file_revision")?,
            library_assignment: row.get("library_assignment")?,
            availability: row.get("availability")?,
            needs_distribution: row.get("needs_distribution")?,
            metadata_state: row.get("metadata_state")?,
            metadata_version: row.get("metadata_version")?,
            last_seen_at: row.get("last_seen_at")?,
            source_kind: row.get("source_kind")?,
        })
    }
}

fn token(record: &Record) -> String {
    serde_json::to_string(&(
        record.id,
        record.source_id,
        &record.root_path,
        &record.relative_path,
        &record.file_revision,
        &record.kind,
    ))
    .expect("Serializable identity")
}

fn candidate(
    connection: &rusqlite::Connection,
    rows: Vec<Record>,
    stage: bool,
) -> Result<Vec<Candidate>, String> {
    let ids = rows.iter().map(|record| record.id).collect::<Vec<_>>();
    let entries = catalog_db::entries_by_ids(connection, &ids, stage)?;

    Ok(rows
        .into_iter()
        .zip(entries)
        .map(|(record, entry)| Candidate {
            token: token(&record),
            entry,
        })
        .collect())
}

fn record(connection: &rusqlite::Connection, value: i64) -> Result<Record, String> {
    let sql = format!("{SELECT_BODY}{SELECT_FROM} WHERE m.id=?");
    connection
        .query_row(&sql, [value], Record::read)
        .optional()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| crate::i18n::text("Медиафайл недоступен").to_owned())
}

fn root(settings: &Config) -> Result<String, String> {
    settings
        .library_path
        .as_deref()
        .map(normalize)
        .ok_or_else(|| crate::i18n::text("Сначала настройте библиотеку").to_owned())
}

fn normalize(value: &str) -> String {
    Path::new(value)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned()
}

fn is_main(record: &Record, settings: &Config) -> bool {
    let Ok(library) = root(settings) else {
        return false;
    };
    let assigned = record.library_assignment.as_deref() == Some(&library);
    let in_stage = settings.staging_path.as_ref().is_some_and(|path| {
        Path::new(&record.root_path)
            .join(&record.relative_path)
            .starts_with(path)
    });

    record.availability == "present"
        && record.needs_distribution == 0
        && (assigned || record.source_kind == "library" && record.root_path == library && !in_stage)
}

fn is_stage(record: &Record, settings: &Config) -> bool {
    record.availability == "present"
        && (record.needs_distribution != 0
            || record.source_kind == "stage"
                && record.library_assignment.is_none()
                && settings
                    .staging_path
                    .as_ref()
                    .is_some_and(|path| path == Path::new(&record.root_path)))
}

fn stage_prefix(path: &str) -> Option<String> {
    let key = normalize(path)
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_owned();

    (!key.is_empty()).then(|| format!("{key}/"))
}

fn search_values(search: &str) -> Vec<Value> {
    search
        .split(';')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| Value::Text(name_key(value)))
        .collect()
}

fn backup(paths: &Paths) -> PathBuf {
    paths
        .database
        .parent()
        .and_then(Path::parent)
        .map(|parent| parent.join("replacement-backups"))
        .unwrap_or_else(|| paths.database.with_extension("replacement-backups"))
}

#[cfg(test)]
mod tests;
