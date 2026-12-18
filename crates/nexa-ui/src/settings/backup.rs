use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{
    Connection, OpenFlags, TransactionBehavior, params_from_iter, types::Value as SqlValue,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use nexa_platform::config::{Config, Paths};

const TABLES: &[&str] = &[
    "sources",
    "copyrights",
    "artists",
    "tags",
    "characters",
    "media",
    "video_metadata",
    "media_copyrights",
    "media_tags",
    "media_characters",
    "metadata_presets",
    "media_replacements",
    "duplicate_rejections",
    "large_file_acceptances",
];

/// The only catalog schema whose backups can be restored.
const SCHEMA: i64 = 11;

const MAX_BYTES: u64 = 256 * 1024 * 1024;
const FORMAT: &str = "nexa-catalog-backup";
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) type Record = Map<String, Value>;

#[derive(Clone, PartialEq, Deserialize, Serialize)]
pub(super) struct Snapshot {
    pub(super) format: String,
    pub(super) version: u32,
    pub(super) schema: i64,
    pub(super) created_at: u64,
    pub(super) tables: BTreeMap<String, Vec<Record>>,
}

pub(super) struct Preview {
    pub(super) path: PathBuf,
    pub(super) digest: String,
    pub(super) created_at: u64,
    pub(super) media_count: usize,
    pub(super) roots: Vec<String>,
}

impl Snapshot {
    fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT || self.version != 1 || self.schema != SCHEMA {
            return Err("Unsupported catalog backup format or database version.".into());
        }

        if self.tables.len() != TABLES.len()
            || TABLES.iter().any(|table| !self.tables.contains_key(*table))
        {
            return Err("The backup has missing or unsupported tables.".into());
        }

        for row in &self.tables["sources"] {
            let root = row
                .get("root_path")
                .and_then(Value::as_str)
                .ok_or("Invalid source root")?;

            if !Path::new(root).is_absolute()
                || root.contains('\0')
                || row.get("path_key").and_then(Value::as_str) != Some(root)
            {
                return Err("Invalid source root in backup.".into());
            }
        }

        for row in &self.tables["media"] {
            let relative = row
                .get("relative_path")
                .and_then(Value::as_str)
                .ok_or("Invalid media path")?;
            let key = row
                .get("path_key")
                .and_then(Value::as_str)
                .ok_or("Invalid media path key")?;

            if !safe_relative(relative) || !safe_relative(key) {
                return Err("Invalid relative media path in backup.".into());
            }
        }

        if self.tables["media_replacements"]
            .iter()
            .any(|row| row.get("finished").and_then(Value::as_i64) != Some(1))
        {
            return Err("Backups containing pending file recovery cannot be restored.".into());
        }

        Ok(())
    }
}

pub(super) fn inspect(path: PathBuf) -> Result<Preview, String> {
    let (snapshot, digest) = read(&path)?;
    snapshot.validate()?;

    Ok(Preview {
        path,
        digest,
        created_at: snapshot.created_at,
        media_count: snapshot.tables["media"].len(),
        roots: snapshot.tables["sources"]
            .iter()
            .filter_map(|row| row["root_path"].as_str().map(str::to_owned))
            .collect(),
    })
}

pub(super) fn export(paths: &Paths, destination: &Path, portable: bool) -> Result<(), String> {
    let snapshot = capture(paths)?;
    let value = if portable {
        portable_export(&snapshot)?
    } else {
        serde_json::to_value(&snapshot).map_err(|error| error.to_string())?
    };
    let bytes = serde_json::to_vec_pretty(&value).map_err(|error| error.to_string())?;

    write(destination, &bytes)
}

pub(super) fn restore(
    paths: &Paths,
    config: &Config,
    preview: &Preview,
) -> Result<PathBuf, String> {
    let settings = check_root_settings(config)?;
    let (backup, observed) = read(&preview.path)?;

    if observed != preview.digest {
        return Err("The backup changed. Select it again before restoring.".into());
    }

    backup.validate()?;
    check_roots(&backup, settings)?;

    let current = capture(paths)?;
    let safety_root = paths.backups();
    fs::create_dir_all(&safety_root)
        .map_err(|_| "Could not create the catalog-backups directory".to_string())?;

    let bytes = serde_json::to_vec_pretty(&current).map_err(|error| error.to_string())?;
    let suffix = digest_hex(&bytes);
    let safety = safety_root.join(format!(
        "before-restore-{}-{}.json",
        current.created_at,
        &suffix[..16]
    ));

    write(&safety, &bytes)?;
    restore_database(paths, &backup, &current)?;

    tracing::info!(
        operation = "catalog_restore",
        media_count = backup.tables["media"].len(),
        safety = %safety.display(),
        "Catalog restore completed"
    );

    Ok(safety)
}

fn check_root_settings(config: &Config) -> Result<&Config, String> {
    if config.sync_structure || config.auto_scan {
        return Err(
            "Disable and save disk synchronization and automatic scanning before restoring.".into(),
        );
    }

    Ok(config)
}

fn check_roots(backup: &Snapshot, settings: &Config) -> Result<(), String> {
    for row in &backup.tables["sources"] {
        let active = row
            .get("is_active")
            .and_then(Value::as_i64)
            .ok_or("Invalid source activation")?;

        if active != 1 {
            continue;
        }

        let configured = match row.get("kind").and_then(Value::as_str) {
            Some("library") => settings.library_path.as_deref(),
            Some("stage") => settings.staging_path.as_deref(),
            _ => return Err("Invalid source kind".into()),
        };
        let root = row["root_path"].as_str().ok_or("Invalid source root")?;

        if configured.map(Path::new) != Some(Path::new(root)) {
            return Err(
                "Set and save the Library/Stage folders shown in the backup before restoring."
                    .into(),
            );
        }
    }

    Ok(())
}

fn capture(paths: &Paths) -> Result<Snapshot, String> {
    let mut connection = Connection::open_with_flags(
        &paths.database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| format!("Cannot open the catalog database: {error}"))?;
    connection
        .busy_timeout(BUSY_TIMEOUT)
        .map_err(|error| error.to_string())?;
    connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(|error| error.to_string())?;

    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;
    let snapshot = capture_in(&transaction)?;
    transaction.rollback().map_err(|error| error.to_string())?;

    Ok(snapshot)
}

fn capture_in(connection: &Connection) -> Result<Snapshot, String> {
    settled(connection)?;

    let schema: Option<i64> = connection
        .query_row(
            "SELECT max(version) FROM _sqlx_migrations WHERE success=1",
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    let schema = schema.ok_or("Cannot determine the catalog schema version.")?;
    let mut tables = BTreeMap::new();

    for table in TABLES {
        let columns = table_columns(connection, table)?;
        let mut pairs = Vec::with_capacity(columns.len());

        for column in &columns {
            pairs.push(format!(
                "'{}', \"{}\"",
                escape_literal(column),
                escape_identifier(column)
            ));
        }

        let sql = format!(
            "SELECT json_object({}) FROM \"{}\" ORDER BY rowid",
            pairs.join(","),
            escape_identifier(table)
        );
        let mut statement = connection
            .prepare(&sql)
            .map_err(|error| error.to_string())?;
        let json_rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| error.to_string())?;
        let mut rows = Vec::new();

        for row in json_rows {
            rows.push(
                serde_json::from_str::<Record>(&row.map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?,
            );
        }

        tables.insert((*table).to_owned(), rows);
    }

    Ok(Snapshot {
        format: FORMAT.into(),
        version: 1,
        schema,
        created_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis() as u64,
        tables,
    })
}

fn settled(connection: &Connection) -> Result<(), String> {
    let pending: i64 = connection
        .query_row(
            concat!(
                "SELECT (SELECT count(*) FROM file_operations) + ",
                "(SELECT count(*) FROM media_replacements WHERE finished=0)",
            ),
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;

    if pending != 0 {
        return Err(
            "Finish pending disk recovery before backing up or restoring the catalog.".into(),
        );
    }

    Ok(())
}

fn restore_database(paths: &Paths, backup: &Snapshot, expected: &Snapshot) -> Result<(), String> {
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

    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;
    let current = capture_in(&transaction)?;

    if current.schema != backup.schema {
        return Err("Unsupported catalog backup format or database version.".into());
    }

    if current.tables != expected.tables {
        return Err(
            "The catalog changed while saving the safety backup. Retry restoration.".into(),
        );
    }

    for table in ["duplicate_searches", "duplicate_fingerprints"]
        .into_iter()
        .chain(TABLES.iter().rev().copied())
    {
        transaction
            .execute(&format!("DELETE FROM \"{}\"", escape_identifier(table)), [])
            .map_err(|error| error.to_string())?;
    }

    for table in TABLES {
        let columns = table_columns(&transaction, table)?;

        for row in &backup.tables[*table] {
            if row.len() != columns.len() || columns.iter().any(|column| !row.contains_key(column))
            {
                return Err("Backup columns do not match the current catalog schema.".into());
            }

            let values = columns
                .iter()
                .map(|column| sql_value(&row[column]))
                .collect::<Result<Vec<_>, _>>()?;
            let placeholders = vec!["?"; columns.len()].join(",");
            let names = columns
                .iter()
                .map(|column| format!("\"{}\"", escape_identifier(column)))
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!(
                "INSERT INTO \"{}\"({names}) VALUES({placeholders})",
                escape_identifier(table)
            );

            transaction
                .execute(&sql, params_from_iter(values))
                .map_err(|error| error.to_string())?;
        }
    }

    let violation = transaction
        .prepare("PRAGMA foreign_key_check")
        .map_err(|error| error.to_string())?
        .exists([])
        .map_err(|error| error.to_string())?;

    if violation {
        return Err("Invalid backup relationships.".into());
    }

    transaction.commit().map_err(|error| error.to_string())
}

fn table_columns(connection: &Connection, table: &str) -> Result<Vec<String>, String> {
    let sql = format!("PRAGMA table_info(\"{}\")", escape_identifier(table));
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| error.to_string())?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;

    Ok(names)
}

fn sql_value(value: &Value) -> Result<SqlValue, String> {
    match value {
        Value::Null => Ok(SqlValue::Null),
        Value::String(value) => Ok(SqlValue::Text(value.clone())),
        Value::Number(value) if value.is_i64() => {
            Ok(SqlValue::Integer(value.as_i64().unwrap_or(0)))
        }
        _ => Err("Invalid backup cell type.".into()),
    }
}

fn read(path: &Path) -> Result<(Snapshot, String), String> {
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;

    if bytes.len() as u64 > MAX_BYTES {
        return Err("Catalog files are limited to 256 MiB.".into());
    }

    let digest = digest_hex(&bytes);
    let snapshot =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid catalog backup JSON.".to_string())?;

    Ok((snapshot, digest))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if !path.is_absolute() || bytes.len() as u64 > MAX_BYTES {
        return Err("Choose an absolute destination; catalog files are limited to 256 MiB.".into());
    }

    let parent = path.parent().ok_or("Invalid destination")?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    temporary
        .write_all(bytes)
        .map_err(|error| error.to_string())?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    temporary.persist_noclobber(path).map_err(|_| {
        "The destination already exists or cannot be written. Choose a new filename.".to_string()
    })?;

    Ok(())
}

fn digest_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn safe_relative(value: &str) -> bool {
    !value.is_empty()
        && !value.contains('\0')
        && Path::new(value)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}

fn escape_literal(value: &str) -> String {
    value.replace('\'', "''")
}

fn escape_identifier(value: &str) -> String {
    value.replace('"', "\"\"")
}

fn index<'a>(snapshot: &'a Snapshot, table: &'a str) -> std::collections::HashMap<i64, &'a Record> {
    snapshot.tables[table]
        .iter()
        .filter_map(|row| row["id"].as_i64().map(|id| (id, row)))
        .collect()
}

fn portable_export(snapshot: &Snapshot) -> Result<Value, String> {
    let sources = index(snapshot, "sources");
    let artists = index(snapshot, "artists");
    let copyrights = index(snapshot, "copyrights");
    let characters = index(snapshot, "characters");
    let tags = index(snapshot, "tags");
    let videos: std::collections::HashMap<_, _> = snapshot.tables["video_metadata"]
        .iter()
        .filter_map(|row| row["media_id"].as_i64().map(|id| (id, row)))
        .collect();

    let qualified = |row: &Record| -> Result<Value, String> {
        let parent = row["copyright_id"]
            .as_i64()
            .and_then(|id| copyrights.get(&id))
            .ok_or("Invalid character copyright")?;

        Ok(json!({ "name": row["name"], "copyright": parent["name"] }))
    };

    let mut links: std::collections::HashMap<(&str, i64), Vec<Value>> =
        std::collections::HashMap::new();

    for (table, key, dictionary) in [
        ("media_copyrights", "copyright_id", &copyrights),
        ("media_tags", "tag_id", &tags),
        ("media_characters", "character_id", &characters),
    ] {
        for row in &snapshot.tables[table] {
            let media_id = row["media_id"].as_i64().ok_or("Invalid media link")?;
            let entry = row[key]
                .as_i64()
                .and_then(|id| dictionary.get(&id))
                .ok_or("Invalid taxonomy link")?;
            let value = if table == "media_characters" {
                qualified(entry)?
            } else {
                entry["name"].clone()
            };

            links.entry((table, media_id)).or_default().push(value);
        }
    }

    let mut files = Vec::new();

    for row in &snapshot.tables["media"] {
        let id = row["id"].as_i64().ok_or("Invalid media ID")?;
        let source = row["source_id"]
            .as_i64()
            .and_then(|id| sources.get(&id))
            .ok_or("Invalid media source")?;
        let artist = row["artist_id"]
            .as_i64()
            .and_then(|id| artists.get(&id))
            .map(|row| &row["name"]);

        files.push(json!({
            "sourceRoot": source["root_path"], "sourceKind": source["kind"],
            "relativePath": row["relative_path"], "originalFilename": row["original_filename"],
            "kind": row["kind"], "availability": row["availability"],
            "libraryAssignment": row["library_assignment"],
            "needsDistribution": row["needs_distribution"] == 1,
            "artist": artist,
            "copyrights": links.get(&("media_copyrights", id)).cloned().unwrap_or_default(),
            "characters": links.get(&("media_characters", id)).cloned().unwrap_or_default(),
            "tags": links.get(&("media_tags", id)).cloned().unwrap_or_default(),
            "favorite": row["favorite"] == 1,
            "videoTitle": videos.get(&id).map(|row| &row["title"]),
            "namingOrderKey": row["naming_order_key"], "namingOrder": row["naming_order"],
        }));
    }

    let characters = snapshot.tables["characters"]
        .iter()
        .map(qualified)
        .collect::<Result<Vec<_>, _>>()?;
    let presets = snapshot.tables["metadata_presets"]
        .iter()
        .map(|row| {
            let metadata: Value =
                serde_json::from_str(row["metadata"].as_str().ok_or("Invalid preset")?)
                    .map_err(|error| error.to_string())?;

            Ok(json!({ "name": row["name"], "metadata": metadata }))
        })
        .collect::<Result<Vec<Value>, String>>()?;

    Ok(json!({
        "format": "nexa-portable-metadata", "version": 1, "createdAt": snapshot.created_at,
        "sources": snapshot.tables["sources"].iter().map(|row| json!({
            "root": row["root_path"], "kind": row["kind"], "active": row["is_active"] == 1,
        })).collect::<Vec<_>>(),
        "taxonomy": { "artists": names(snapshot, "artists"), "copyrights": names(snapshot, "copyrights"),
            "characters": characters, "tags": names(snapshot, "tags") },
        "presets": presets, "files": files,
    }))
}

fn names(snapshot: &Snapshot, table: &str) -> Vec<Value> {
    snapshot.tables[table]
        .iter()
        .map(|row| row["name"].clone())
        .collect()
}

#[cfg(test)]
mod tests;
