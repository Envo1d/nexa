//! Catalog Record eligibility and duplicate file projection.

use std::path::{Path, PathBuf};

use rusqlite::Row;

use super::File;
use nexa_catalog::catalog_db;
use nexa_platform::config::Config;

pub(super) const CURSOR_SELECT: &str = concat!(
    "SELECT m.id,m.relative_path,m.kind,m.file_revision,m.availability,",
    "m.needs_distribution,m.library_assignment,s.root_path,s.kind source_kind ",
    "FROM media m JOIN sources s ON s.id=m.source_id ",
);

#[derive(Clone)]
pub(super) struct Record {
    pub(super) id: i64,
    pub(super) relative_path: String,
    pub(super) kind: String,
    pub(super) file_revision: Option<String>,
    pub(super) availability: String,
    pub(super) needs_distribution: i64,
    pub(super) library_assignment: Option<String>,
    pub(super) root_path: String,
    pub(super) source_kind: String,
}

impl Record {
    pub(super) fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            relative_path: row.get("relative_path")?,
            kind: row.get("kind")?,
            file_revision: row.get("file_revision")?,
            availability: row.get("availability")?,
            needs_distribution: row.get("needs_distribution")?,
            library_assignment: row.get("library_assignment")?,
            root_path: row.get("root_path")?,
            source_kind: row.get("source_kind")?,
        })
    }
}

pub(super) fn normalized(path: &str) -> String {
    Path::new(path)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned()
}

pub(super) fn is_main(record: &Record, settings: &Config) -> bool {
    let Some(library) = settings.library_path.as_deref().map(normalized) else {
        return false;
    };
    let assigned = record.library_assignment.as_deref() == Some(library.as_str());
    let in_stage = settings.staging_path.as_ref().is_some_and(|path| {
        Path::new(&record.root_path)
            .join(&record.relative_path)
            .starts_with(Path::new(&normalized(path)))
    });
    let own_root = record.source_kind == "library" && record.root_path == library && !in_stage;

    record.availability == "present" && record.needs_distribution == 0 && (assigned || own_root)
}

pub(super) fn is_stage(record: &Record, settings: &Config) -> bool {
    let own_root = settings.staging_path.as_ref().is_some_and(|path| {
        record.source_kind == "stage"
            && record.library_assignment.is_none()
            && normalized(path) == normalized(&record.root_path)
    });

    record.availability == "present" && (record.needs_distribution != 0 || own_root)
}

/// Loads the reference entry projection for one eligible duplicate file.
pub(super) fn file(
    connection: &rusqlite::Connection,
    record: &Record,
    main: bool,
) -> Result<File, String> {
    let entry = catalog_db::entries_by_ids(connection, &[record.id], !main)?
        .into_iter()
        .next()
        .ok_or_else(|| nexa_util::i18n::text("Медиафайл недоступен").to_owned())?;

    Ok(File {
        entry,
        main,
        sha256: String::new(),
        visual: None,
    })
}
