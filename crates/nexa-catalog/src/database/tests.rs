use rusqlite::{Connection, params};

use super::{DatabaseError, Migration, checksum, migrate, migrations, open, prepare};

/// History rows written by SQLx 0.9 (`Migrator::run`, SQL canonicalized to LF
/// as in the previous app) for `migrations/`, recorded 2026-11-30 with a
/// one-off sqlx program against a scratch database.
const SQLX_HISTORY: [(i64, &str, &str); 10] = [
    (
        1,
        "init",
        "62bf0d5b3f9c02c6cdd7f4e088f37ceaff030b885622da20b2804ab1c0d34626a073533536fe27619bbe8f1c059a3528",
    ),
    (
        2,
        "redistribution",
        "699a0c55d0a3861653ffa4ebeb4a003251c5f438ed3838728e18eb433573b62c1b84fa3c28b1f1963184517c2447caef",
    ),
    (
        3,
        "stage scan",
        "73ee1767b0805dc16e9fbb36a683b806b5106f16b58880cc602a973023887e47e3abe5f4cad04047a162c995afcf665f",
    ),
    (
        4,
        "disk sync",
        "7c16617cf64253e57e90cf659149af9aad41e192cb430f5aca0c41fbc2a1512b957c33fe40fca8cd4a3707f6df265483",
    ),
    (
        5,
        "duplicate order",
        "85e6bd5e33ffac38ff9effeb1b19d3ac234cbeaed03aae8681558230c3c46e441e52c4d38117bb795554f0739879bd73",
    ),
    (
        6,
        "media replacements",
        "ae332993e06e5383544c0c05c4268f08130a4735d9c52d6d6f6ad51f718e938bf61463740482e29abace67777aa5337d",
    ),
    (
        7,
        "replacement cleanup",
        "b0755e9c3fae81a9b5c8b5a317e064cf61b4b6a83d2df23ea6bdd6bf4daca4513230bd0cfa77bf08ff52ca394450bcfa",
    ),
    (
        8,
        "metadata presets",
        "1eaf009707ea20e427564feec02d8869e624306c2aac439b89eeeb3a42213b45504cc4605350e0a1c3fcbb1a00ec9ab6",
    ),
    (
        9,
        "duplicate rejections",
        "0b3aed5108eb9ae4d9758109d33e7e4c3ca778b3ea0cb336ebe85f0da76245ec4fe776e1ccffe7adc35b2170631c0cf7",
    ),
    (
        10,
        "duplicate cache",
        "f8f9d9106a9eada92610d3c6aa3c07933172699889524a42eaca4cda9ba83e73dbb3c9e378b508ba77fa0c37313b8274",
    ),
];

/// Migrations added after the previous app; SQLx never recorded them.
const NATIVE_MIGRATIONS: usize = 1;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn history(connection: &Connection) -> Vec<(i64, String, bool, String, i64)> {
    let mut statement = connection
        .prepare(concat!(
            "SELECT version, description, success, checksum, execution_time ",
            "FROM _sqlx_migrations ORDER BY version"
        ))
        .unwrap();

    statement
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                hex(&row.get::<_, Vec<u8>>(3)?),
                row.get(4)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn application_tables(connection: &Connection) -> i64 {
    connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

fn database() -> (tempfile::TempDir, std::path::PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("data").join("db").join("vault.db");

    (directory, path)
}

#[test]
fn embedded_migrations_match_sqlx_descriptions_and_checksums() {
    let embedded = migrations();

    assert_eq!(embedded.len(), SQLX_HISTORY.len() + NATIVE_MIGRATIONS);
    let native = &embedded[SQLX_HISTORY.len()];
    assert_eq!(native.version, 11);
    assert_eq!(native.description, "large file acceptances");
    assert!(!native.sql.contains('\r'));
    for (migration, (version, description, expected)) in embedded.iter().zip(SQLX_HISTORY) {
        assert_eq!(migration.version, version);
        assert_eq!(migration.description, description);
        assert_eq!(hex(&migration.checksum), expected);
        assert!(!migration.sql.contains('\r'));
    }
}

#[test]
fn creates_a_fresh_catalog_with_sqlx_history_rows() {
    let (_directory, path) = database();

    let prepared = prepare(&path).unwrap();

    assert!(prepared.created);
    assert_eq!(prepared.applied, 11);
    assert_eq!(prepared.schema_version, 11);

    let connection = Connection::open(&path).unwrap();
    let rows = history(&connection);

    assert_eq!(rows.len(), 11);
    for (row, (version, description, expected)) in rows.iter().zip(SQLX_HISTORY) {
        assert_eq!((row.0, row.1.as_str(), row.2), (version, description, true));
        assert_eq!(row.3, expected);
        assert!(row.4 > 0, "execution time is recorded after the commit");
    }
    // Seventeen application tables plus the SQLx history.
    assert_eq!(application_tables(&connection), 18);

    let journal: String = connection
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(journal, "wal");
}

#[test]
fn reopening_is_idempotent() {
    let (_directory, path) = database();
    prepare(&path).unwrap();

    let reopened = prepare(&path).unwrap();

    assert!(!reopened.created);
    assert_eq!(reopened.applied, 0);
    assert_eq!(reopened.schema_version, 11);
    assert_eq!(history(&Connection::open(&path).unwrap()).len(), 11);
}

#[test]
fn upgrades_a_partially_migrated_catalog_and_keeps_its_data() {
    let (_directory, path) = database();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let embedded = migrations();
    {
        let mut connection = open(&path).unwrap();
        migrate(&mut connection, &embedded[..7], true).unwrap();
        connection
            .execute(
                "INSERT INTO tags (name, name_key) VALUES (?1, ?2)",
                params!["Nature", "nature"],
            )
            .unwrap();
    }

    let prepared = prepare(&path).unwrap();

    assert_eq!(prepared.applied, 4);
    assert_eq!(prepared.schema_version, 11);
    let connection = Connection::open(&path).unwrap();
    let tag: String = connection
        .query_row("SELECT name FROM tags", [], |row| row.get(0))
        .unwrap();
    assert_eq!(tag, "Nature");
    assert_eq!(history(&connection).len(), 11);
}

#[test]
fn refuses_modified_history_without_changing_it() {
    let (_directory, path) = database();
    prepare(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE _sqlx_migrations SET checksum = ?1 WHERE version = 5",
            params![checksum("changed")],
        )
        .unwrap();

    let error = prepare(&path).unwrap_err();

    assert!(
        matches!(error, DatabaseError::VersionMismatch(5)),
        "{error}"
    );
    let stored: Vec<u8> = Connection::open(&path)
        .unwrap()
        .query_row(
            "SELECT checksum FROM _sqlx_migrations WHERE version = 5",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored, checksum("changed"));
}

#[test]
fn refuses_a_catalog_from_a_newer_version() {
    let (_directory, path) = database();
    prepare(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute(
            concat!(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) ",
                "VALUES (12, 'future', TRUE, ?1, 1)"
            ),
            params![checksum("future")],
        )
        .unwrap();

    let error = prepare(&path).unwrap_err();

    assert!(
        matches!(error, DatabaseError::VersionMissing(12)),
        "{error}"
    );
}

#[test]
fn refuses_dirty_history_and_unmanaged_schemas() {
    let (_directory, path) = database();
    prepare(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE _sqlx_migrations SET success = FALSE WHERE version = 3",
            [],
        )
        .unwrap();

    assert!(matches!(
        prepare(&path).unwrap_err(),
        DatabaseError::Dirty(3)
    ));

    let (_other, unmanaged) = database();
    std::fs::create_dir_all(unmanaged.parent().unwrap()).unwrap();
    Connection::open(&unmanaged)
        .unwrap()
        .execute("CREATE TABLE notes (id INTEGER)", [])
        .unwrap();

    assert!(matches!(
        prepare(&unmanaged).unwrap_err(),
        DatabaseError::UnmanagedSchema
    ));
    assert_eq!(
        application_tables(&Connection::open(&unmanaged).unwrap()),
        1
    );
}

#[test]
fn accepts_historical_crlf_checksums_only_for_versions_one_to_four() {
    let (_directory, path) = database();
    prepare(&path).unwrap();
    let embedded = migrations();
    let crlf = |version: usize| checksum(&embedded[version - 1].sql.replace('\n', "\r\n"));
    let connection = Connection::open(&path).unwrap();
    connection
        .execute(
            "UPDATE _sqlx_migrations SET checksum = ?1 WHERE version = 1",
            params![crlf(1)],
        )
        .unwrap();
    let body = embedded[1].sql.strip_suffix('\n').unwrap();
    connection
        .execute(
            "UPDATE _sqlx_migrations SET checksum = ?1 WHERE version = 2",
            params![checksum(&format!("{body}\r\n"))],
        )
        .unwrap();

    assert_eq!(prepare(&path).unwrap().applied, 0);
    // Stored history is preserved as written.
    let stored: Vec<u8> = connection
        .query_row(
            "SELECT checksum FROM _sqlx_migrations WHERE version = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored, crlf(1));

    connection
        .execute(
            "UPDATE _sqlx_migrations SET checksum = ?1 WHERE version = 5",
            params![crlf(5)],
        )
        .unwrap();
    assert!(matches!(
        prepare(&path).unwrap_err(),
        DatabaseError::VersionMismatch(5)
    ));
}

#[test]
fn a_failing_migration_rolls_back_its_schema_and_history() {
    let (_directory, path) = database();
    prepare(&path).unwrap();
    let mut embedded = migrations();
    embedded.push(Migration {
        version: 12,
        description: "broken".into(),
        sql: "CREATE TABLE half_done (id INTEGER); SELECT * FROM missing_table;".into(),
        checksum: checksum("broken"),
    });
    let mut connection = open(&path).unwrap();

    let error = migrate(&mut connection, &embedded, false).unwrap_err();

    assert!(matches!(error, DatabaseError::Execute(_, 12)), "{error}");
    assert_eq!(history(&connection).len(), 11);
    let leftover: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name = 'half_done'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(leftover, 0);
}

#[test]
fn rejects_relative_paths() {
    assert!(matches!(
        prepare(std::path::Path::new("vault.db")).unwrap_err(),
        DatabaseError::InvalidPath
    ));
}
