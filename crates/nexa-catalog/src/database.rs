//! Catalog database creation and schema migrations.
//!
//! Port of the previous version's database module, which used
//! `sqlx::migrate!("./migrations")`. The embedded `migrations/*.sql` are
//! applied and recorded exactly like SQLx 0.9 does for SQLite, so a catalog
//! migrated by the previous app is recognized as up to date and the reverse:
//!
//! - history lives in `_sqlx_migrations` (same `CREATE TABLE` statement);
//! - each migration runs in its own transaction together with its history row
//!   `(version, description, TRUE, SHA-384 checksum, -1)`; the execution time
//!   in nanoseconds is updated after the commit;
//! - the description is the file name after the first `_`, without `.sql`,
//!   with `_` replaced by spaces;
//! - dirty history, applied versions missing from this build, and checksum
//!   mismatches are refused instead of repaired.
//!
//! Like the reference, the SQL is checksummed with LF line endings and the
//! historical CRLF variants of versions 1-4 are accepted without rewriting
//! stored history. A non-empty database without SQLx history is refused, and a
//! failure never deletes, resets or replaces the database.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use rusqlite::{Connection, OpenFlags, params};
use sha2::{Digest, Sha384};

const MIGRATIONS_TABLE: &str = "_sqlx_migrations";

/// SQLx 0.9 `ensure_migrations_table` for SQLite, verbatim.
const CREATE_MIGRATIONS_TABLE: &str = r#"
CREATE TABLE IF NOT EXISTS _sqlx_migrations (
    version BIGINT PRIMARY KEY,
    description TEXT NOT NULL,
    installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    success BOOLEAN NOT NULL,
    checksum BLOB NOT NULL,
    execution_time BIGINT NOT NULL
);
                "#;

/// Embedded migrations as `(file name, SQL)`, in version order.
const MIGRATIONS: &[(&str, &str)] = &[
    ("0001_init.sql", include_str!("../migrations/0001_init.sql")),
    (
        "0002_redistribution.sql",
        include_str!("../migrations/0002_redistribution.sql"),
    ),
    (
        "0003_stage_scan.sql",
        include_str!("../migrations/0003_stage_scan.sql"),
    ),
    (
        "0004_disk_sync.sql",
        include_str!("../migrations/0004_disk_sync.sql"),
    ),
    (
        "0005_duplicate_order.sql",
        include_str!("../migrations/0005_duplicate_order.sql"),
    ),
    (
        "0006_media_replacements.sql",
        include_str!("../migrations/0006_media_replacements.sql"),
    ),
    (
        "0007_replacement_cleanup.sql",
        include_str!("../migrations/0007_replacement_cleanup.sql"),
    ),
    (
        "0008_metadata_presets.sql",
        include_str!("../migrations/0008_metadata_presets.sql"),
    ),
    (
        "0009_duplicate_rejections.sql",
        include_str!("../migrations/0009_duplicate_rejections.sql"),
    ),
    (
        "0010_duplicate_cache.sql",
        include_str!("../migrations/0010_duplicate_cache.sql"),
    ),
    (
        "0011_large_file_acceptances.sql",
        include_str!("../migrations/0011_large_file_acceptances.sql"),
    ),
];

#[derive(Debug, thiserror::Error)]
pub enum DatabaseError {
    #[error("Database path must be absolute and have a filename")]
    InvalidPath,
    #[error("Cannot create database directory: {0}")]
    Directory(#[source] std::io::Error),
    #[error("Cannot open SQLite database: {0}")]
    Open(#[source] rusqlite::Error),
    #[error("Cannot inspect database schema: {0}")]
    Inspect(#[source] rusqlite::Error),
    #[error("Existing database has an unrecognized schema; refusing to initialize it")]
    UnmanagedSchema,
    #[error(
        "migration {0} is partially applied; try repairing your database or resolving the problem manually"
    )]
    Dirty(i64),
    #[error(
        "migration {0} was previously applied but is missing in the resolved migrations; this catalog was created by a newer Nexa"
    )]
    VersionMissing(i64),
    #[error("migration {0} was previously applied but has been modified")]
    VersionMismatch(i64),
    #[error("while executing migration {1}: {0}")]
    Execute(#[source] rusqlite::Error, i64),
}

/// One embedded migration resolved the way SQLx resolves a migration file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Migration {
    pub(crate) version: i64,
    pub(crate) description: String,
    pub(crate) sql: String,
    pub(crate) checksum: Vec<u8>,
}

/// Outcome of [`prepare`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prepared {
    pub(crate) created: bool,
    pub(crate) applied: usize,
    pub(crate) schema_version: i64,
}

pub(crate) fn checksum(sql: &str) -> Vec<u8> {
    Sha384::digest(sql.as_bytes()).to_vec()
}

/// Embedded migrations with LF SQL and SQLx descriptions/checksums.
pub(crate) fn migrations() -> Vec<Migration> {
    MIGRATIONS
        .iter()
        .map(|(file_name, sql)| {
            let (version, rest) = file_name
                .split_once('_')
                .expect("migration file names start with a version");
            let description = rest
                .strip_suffix(".sql")
                .expect("migration files end with .sql")
                .replace('_', " ");
            let sql = sql.replace("\r\n", "\n");

            Migration {
                version: version.parse().expect("numeric migration version"),
                checksum: checksum(&sql),
                description,
                sql,
            }
        })
        .collect()
}

/// Creates the catalog (and its directory) when missing, validates its SQLx
/// history and applies pending migrations. Startup owns error reporting.
#[tracing::instrument(skip_all, fields(database_path = %path.display()))]
pub fn prepare(path: &Path) -> Result<Prepared, DatabaseError> {
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(DatabaseError::InvalidPath);
    }

    let parent = path.parent().ok_or(DatabaseError::InvalidPath)?;
    let created = !path.exists();

    tracing::info!(created, "Opening SQLite database");
    std::fs::create_dir_all(parent).map_err(DatabaseError::Directory)?;

    let mut connection = open(path)?;
    let prepared = migrate(&mut connection, &migrations(), created)?;

    tracing::info!(
        schema_version = prepared.schema_version,
        applied = prepared.applied,
        "Database migrations completed"
    );

    Ok(prepared)
}

/// Reference connection settings: WAL, synchronous FULL, foreign keys, a
/// five-second busy timeout and the `NEXA_FILENAME` collation.
fn open(path: &Path) -> Result<Connection, DatabaseError> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(path, flags).map_err(DatabaseError::Open)?;

    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(DatabaseError::Open)?;
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .map_err(DatabaseError::Open)?;
    connection
        .pragma_update(None, "synchronous", "FULL")
        .map_err(DatabaseError::Open)?;
    connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(DatabaseError::Open)?;
    connection
        .create_collation("NEXA_FILENAME", nexa_util::naming::compare_names)
        .map_err(DatabaseError::Open)?;

    Ok(connection)
}

/// SQLx `Migrator::run` for SQLite, with the reference line-ending tolerance.
fn migrate(
    connection: &mut Connection,
    embedded: &[Migration],
    created: bool,
) -> Result<Prepared, DatabaseError> {
    let (tables, tracked): (i64, i64) = connection
        .query_row(
            concat!(
                "SELECT count(*), coalesce(sum(name = '_sqlx_migrations'), 0) ",
                "FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'"
            ),
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(DatabaseError::Inspect)?;

    if tables > 0 && tracked == 0 {
        return Err(DatabaseError::UnmanagedSchema);
    }

    tracing::info!(
        embedded_migrations = embedded.len(),
        "Validating and applying database migrations"
    );

    connection
        .execute_batch(CREATE_MIGRATIONS_TABLE)
        .map_err(DatabaseError::Inspect)?;

    let dirty: Option<i64> = connection
        .query_row(
            &format!(
                "SELECT version FROM {MIGRATIONS_TABLE} WHERE success = false ORDER BY version LIMIT 1"
            ),
            [],
            |row| row.get(0),
        )
        .map(Some)
        .or_else(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            error => Err(error),
        })
        .map_err(DatabaseError::Inspect)?;

    if let Some(version) = dirty {
        return Err(DatabaseError::Dirty(version));
    }

    let applied = applied_migrations(connection)?;

    for (version, _) in &applied {
        let known = embedded
            .iter()
            .any(|migration| migration.version == *version);

        if !known {
            return Err(DatabaseError::VersionMissing(*version));
        }
    }

    let mut count = 0;

    for migration in embedded {
        match applied
            .iter()
            .find(|(version, _)| *version == migration.version)
        {
            Some((_, stored)) => {
                if !matches_history(migration, stored) {
                    return Err(DatabaseError::VersionMismatch(migration.version));
                }
            }
            None => {
                apply(connection, migration)?;
                count += 1;
            }
        }
    }

    let schema_version = connection
        .query_row(
            &format!("SELECT coalesce(max(version), 0) FROM {MIGRATIONS_TABLE} WHERE success = 1"),
            [],
            |row| row.get(0),
        )
        .map_err(DatabaseError::Inspect)?;

    Ok(Prepared {
        created,
        applied: count,
        schema_version,
    })
}

fn applied_migrations(connection: &Connection) -> Result<Vec<(i64, Vec<u8>)>, DatabaseError> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT version, checksum FROM {MIGRATIONS_TABLE} ORDER BY version"
        ))
        .map_err(DatabaseError::Inspect)?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(DatabaseError::Inspect)?;

    rows.collect::<Result<_, _>>()
        .map_err(DatabaseError::Inspect)
}

/// Exact LF checksum, or one of the byte-proven historical line-ending
/// variants the reference accepted for versions 1-4.
fn matches_history(migration: &Migration, stored: &[u8]) -> bool {
    if migration.checksum == stored {
        return true;
    }

    if !(1..=4).contains(&migration.version) {
        return false;
    }

    let mut variants = vec![migration.sql.replace('\n', "\r\n")];

    // Local pre-CI version 2 had LF lines and a final CRLF.
    if migration.version == 2
        && let Some(body) = migration.sql.strip_suffix('\n')
    {
        variants.push(format!("{body}\r\n"));
    }

    let accepted = variants.iter().any(|sql| checksum(sql) == stored);

    if accepted {
        tracing::warn!(
            migration_version = migration.version,
            "Accepted historical migration line endings; stored history preserved"
        );
    }

    accepted
}

fn apply(connection: &mut Connection, migration: &Migration) -> Result<(), DatabaseError> {
    let _span = tracing::info_span!("apply_migration", version = migration.version).entered();
    let start = Instant::now();
    let execute = |error| DatabaseError::Execute(error, migration.version);
    let transaction = connection.transaction().map_err(execute)?;

    transaction.execute_batch(&migration.sql).map_err(execute)?;
    transaction
        .execute(
            &format!(
                "INSERT INTO {MIGRATIONS_TABLE} ( version, description, success, checksum, execution_time ) VALUES ( ?1, ?2, TRUE, ?3, -1 )"
            ),
            params![migration.version, migration.description, migration.checksum],
        )
        .map_err(execute)?;
    transaction.commit().map_err(execute)?;

    let elapsed = i64::try_from(start.elapsed().as_nanos()).unwrap_or(i64::MAX);

    // Like SQLx, a lost execution time is acceptable.
    if let Err(error) = connection.execute(
        &format!("UPDATE {MIGRATIONS_TABLE} SET execution_time = ?1 WHERE version = ?2"),
        params![elapsed, migration.version],
    ) {
        tracing::warn!(%error, "Migration execution time could not be recorded");
    }

    tracing::info!(description = %migration.description, "Migration applied");

    Ok(())
}

#[cfg(test)]
mod tests;
