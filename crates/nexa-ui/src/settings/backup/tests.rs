use std::path::Path;

use rusqlite::Connection;
use serde_json::json;

use super::*;

fn migrate(connection: &Connection) {
    for migration in [
        include_str!("../../../../nexa-catalog/migrations/0001_init.sql"),
        include_str!("../../../../nexa-catalog/migrations/0002_redistribution.sql"),
        include_str!("../../../../nexa-catalog/migrations/0003_stage_scan.sql"),
        include_str!("../../../../nexa-catalog/migrations/0004_disk_sync.sql"),
        include_str!("../../../../nexa-catalog/migrations/0005_duplicate_order.sql"),
        include_str!("../../../../nexa-catalog/migrations/0006_media_replacements.sql"),
        include_str!("../../../../nexa-catalog/migrations/0007_replacement_cleanup.sql"),
        include_str!("../../../../nexa-catalog/migrations/0008_metadata_presets.sql"),
        include_str!("../../../../nexa-catalog/migrations/0009_duplicate_rejections.sql"),
        include_str!("../../../../nexa-catalog/migrations/0010_duplicate_cache.sql"),
        include_str!("../../../../nexa-catalog/migrations/0011_large_file_acceptances.sql"),
    ] {
        connection.execute_batch(migration).unwrap();
    }

    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS _sqlx_migrations(version INTEGER PRIMARY KEY, success INTEGER);
             INSERT OR REPLACE INTO _sqlx_migrations VALUES(11, 1);",
        )
        .unwrap();
}

fn fixture() -> (tempfile::TempDir, Paths, Config, String) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("media");
    std::fs::create_dir_all(&root).unwrap();
    let root_text = root.to_string_lossy().into_owned();
    let database = directory.path().join("db/vault.db");
    std::fs::create_dir_all(database.parent().unwrap()).unwrap();
    let connection = Connection::open(&database).unwrap();

    migrate(&connection);
    connection
        .execute(
            "INSERT INTO sources(id,kind,root_path,path_key,is_active,created_at) VALUES(1,'library',?,?,1,1)",
            [&root_text, &root_text],
        )
        .unwrap();
    connection
        .execute_batch(concat!(
            "INSERT INTO artists VALUES(1,'Artist','artist');",
            "INSERT INTO copyrights VALUES(1,'Series','series');",
            "INSERT INTO characters VALUES(1,1,'Hero','hero');",
            "INSERT INTO tags VALUES(1,'Tag','tag'),(2,'Unused','unused');",
            "INSERT INTO media(id,source_id,artist_id,relative_path,original_filename,path_key,kind,",
            "extension,last_seen_at,created_at,updated_at,favorite,naming_order_key,naming_order) ",
            "VALUES(9007199254740993,1,1,'clip.mp4','original.mp4','clip.mp4','video','mp4',1,1,1,1,'group',2);",
            "INSERT INTO video_metadata(media_id,title) VALUES(9007199254740993,'Video title');",
            "INSERT INTO media_copyrights VALUES(9007199254740993,1);",
            "INSERT INTO media_characters VALUES(9007199254740993,1,1);",
            "INSERT INTO media_tags VALUES(9007199254740993,1);",
            "INSERT INTO metadata_presets(name,name_key,metadata) VALUES('Saved','saved','{}');",
        ))
        .unwrap();
    drop(connection);

    let paths = Paths {
        config: directory.path().join("settings.json"),
        database,
        logs: directory.path().join("logs"),
        cache: directory.path().join("cache"),
    };
    let config = Config {
        library_path: Some(root_text.clone()),
        ..Default::default()
    };

    (directory, paths, config, root_text)
}

#[test]
fn backup_roundtrip_preserves_annotations_large_ids_and_unused_taxonomy() {
    let (directory, paths, config, _root) = fixture();
    let original = capture(&paths).unwrap();
    let backup = directory.path().join("catalog.json");
    export(&paths, &backup, false).unwrap();
    let preview = inspect(backup).unwrap();

    assert_eq!(preview.media_count, 1);
    assert!(preview.created_at >= original.created_at);
    assert_eq!(preview.digest.len(), 64);

    let connection = Connection::open(&paths.database).unwrap();
    connection
        .execute("UPDATE media SET favorite=0,naming_order=5", [])
        .unwrap();
    drop(connection);

    let changed = capture(&paths).unwrap();
    assert_ne!(changed.tables, original.tables);

    let safety = restore(&paths, &config, &preview).unwrap();
    assert!(safety.is_file());

    let restored = capture(&paths).unwrap();
    assert_eq!(original.tables, restored.tables);
    assert_eq!(
        restored.tables["media"][0]["id"],
        json!(9007199254740993_i64)
    );
    assert_eq!(restored.tables["tags"].len(), 2);
}

#[test]
fn portable_metadata_resolves_names_without_database_ids() {
    let (_directory, paths, _config, _root) = fixture();
    let snapshot = capture(&paths).unwrap();
    let result = portable_export(&snapshot).unwrap();
    let file = &result["files"][0];

    assert_eq!(file["artist"], "Artist");
    assert_eq!(
        file["characters"],
        json!([{ "name": "Hero", "copyright": "Series" }])
    );
    assert_eq!(file["tags"], json!(["Tag"]));
    assert_eq!(file["videoTitle"], "Video title");
    assert_eq!(file["namingOrder"], 2);
    assert!(file.get("artist_id").is_none());
    assert_eq!(result["taxonomy"]["tags"], json!(["Tag", "Unused"]));
}

#[test]
fn malformed_paths_and_unsafe_destinations_are_rejected() {
    let (directory, paths, config, _root) = fixture();
    let mut snapshot = capture(&paths).unwrap();
    snapshot.tables.get_mut("media").unwrap()[0]
        .insert("relative_path".into(), json!("../escape.png"));
    assert!(snapshot.validate().is_err());

    let backup = directory.path().join("catalog.json");
    export(&paths, &backup, false).unwrap();
    assert!(export(&paths, &backup, false).is_err());

    let preview = inspect(backup.clone()).unwrap();
    std::fs::write(&backup, b"changed").unwrap();
    assert!(restore(&paths, &config, &preview).is_err());

    let mut config = config;
    config.sync_structure = true;
    let preview = inspect({
        let path = directory.path().join("second.json");
        export(&paths, &path, false).unwrap();
        path
    })
    .unwrap();
    assert!(restore(&paths, &config, &preview).is_err());
}

#[test]
fn changed_safety_boundary_is_reported_before_database_replacement() {
    let (directory, paths, config, _root) = fixture();
    let backup = directory.path().join("catalog.json");
    export(&paths, &backup, false).unwrap();
    let preview = inspect(backup).unwrap();
    let current = capture(&paths).unwrap();

    let connection = Connection::open(&paths.database).unwrap();
    connection
        .execute("UPDATE media SET favorite=0", [])
        .unwrap();
    drop(connection);

    let safety = restore(&paths, &config, &preview).unwrap();
    assert!(safety.is_file());
    let restored = capture(&paths).unwrap();
    assert_eq!(current.tables, restored.tables);
}

#[test]
fn invalid_links_roll_back_the_entire_catalog() {
    let (directory, paths, config, _root) = fixture();
    let original = capture(&paths).unwrap();
    let mut broken = capture(&paths).unwrap();
    broken.tables.get_mut("media_tags").unwrap()[0].insert("tag_id".into(), json!(99));

    let backup = directory.path().join("broken.json");
    let bytes = serde_json::to_vec(&broken).unwrap();
    std::fs::write(&backup, bytes).unwrap();
    let preview = inspect(backup).unwrap();

    assert!(restore(&paths, &config, &preview).is_err());
    assert_eq!(original.tables, capture(&paths).unwrap().tables);
}

fn accept_clip(paths: &Paths) {
    Connection::open(&paths.database)
        .unwrap()
        .execute_batch("INSERT INTO large_file_acceptances VALUES(9007199254740993,5,NULL,1);")
        .unwrap();
}

#[test]
fn a_backup_restores_accepted_large_files() {
    let (directory, paths, config, _root) = fixture();
    accept_clip(&paths);
    let original = capture(&paths).unwrap();
    assert_eq!(original.schema, 11);
    let backup = directory.path().join("catalog.json");
    export(&paths, &backup, false).unwrap();
    Connection::open(&paths.database)
        .unwrap()
        .execute("DELETE FROM large_file_acceptances", [])
        .unwrap();

    restore(&paths, &config, &inspect(backup).unwrap()).unwrap();

    assert_eq!(original.tables, capture(&paths).unwrap().tables);
}

#[test]
fn a_schema_ten_backup_is_rejected() {
    let (directory, paths, _config, _root) = fixture();
    let mut older = capture(&paths).unwrap();
    older.schema = 10;
    older.tables.remove("large_file_acceptances");
    let backup = directory.path().join("schema-10.json");
    std::fs::write(&backup, serde_json::to_vec(&older).unwrap()).unwrap();

    assert_eq!(
        inspect(backup).err().as_deref(),
        Some("Unsupported catalog backup format or database version.")
    );
}

#[test]
fn absolute_write_path_is_required() {
    let (_directory, paths, _config, _root) = fixture();
    assert!(export(&paths, Path::new("relative.json"), false).is_err());
}
