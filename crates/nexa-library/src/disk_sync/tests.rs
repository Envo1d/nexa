use std::path::PathBuf;

use rusqlite::Connection;

use super::*;

fn migrate(connection: &Connection) {
    for migration in [
        include_str!("../../../nexa-catalog/migrations/0001_init.sql"),
        include_str!("../../../nexa-catalog/migrations/0002_redistribution.sql"),
        include_str!("../../../nexa-catalog/migrations/0003_stage_scan.sql"),
        include_str!("../../../nexa-catalog/migrations/0004_disk_sync.sql"),
        include_str!("../../../nexa-catalog/migrations/0005_duplicate_order.sql"),
        include_str!("../../../nexa-catalog/migrations/0006_media_replacements.sql"),
        include_str!("../../../nexa-catalog/migrations/0007_replacement_cleanup.sql"),
        include_str!("../../../nexa-catalog/migrations/0008_metadata_presets.sql"),
        include_str!("../../../nexa-catalog/migrations/0009_duplicate_rejections.sql"),
        include_str!("../../../nexa-catalog/migrations/0010_duplicate_cache.sql"),
        include_str!("../../../nexa-catalog/migrations/0011_large_file_acceptances.sql"),
    ] {
        connection.execute_batch(migration).unwrap();
    }
}

fn fixture() -> (tempfile::TempDir, Paths, Config, PathBuf, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("library");
    let source = root.join("old.png");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(&source, b"image").unwrap();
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
        .execute("INSERT INTO artists VALUES(1,'Artist','artist')", [])
        .unwrap();
    connection
        .execute("INSERT INTO copyrights VALUES(1,'Series','series')", [])
        .unwrap();
    connection
        .execute(
            concat!(
                "INSERT INTO media(id,source_id,artist_id,relative_path,original_filename,path_key,",
                "kind,extension,availability,last_seen_at,created_at,updated_at,needs_distribution,",
                "file_revision) VALUES(1,1,1,'old.png','old.png','old.png','image','png','present',",
                "1,1,1,0,?)",
            ),
            [revision(&source).unwrap()],
        )
        .unwrap();
    connection
        .execute("INSERT INTO media_copyrights VALUES(1,1)", [])
        .unwrap();
    drop(connection);

    let paths = Paths {
        config: directory.path().join("settings.json"),
        database,
        logs: directory.path().join("logs"),
        cache: directory.path().join("cache"),
    };
    let config = Config {
        library_path: Some(root_text),
        sync_structure: true,
        ..Default::default()
    };

    (directory, paths, config, root, source)
}

fn media_path(paths: &Paths) -> (String, String, String) {
    let connection = Connection::open(&paths.database).unwrap();

    connection
        .query_row(
            "SELECT s.root_path,m.relative_path,m.path_key FROM media m JOIN sources s ON s.id=m.source_id WHERE m.id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
}

#[test]
fn moves_library_file_into_configured_structure() {
    let (_directory, paths, config, root, source) = fixture();
    let mut reports = Vec::new();

    let status = run(
        &paths,
        &config,
        || true,
        |status| reports.push(status.clone()),
    )
    .unwrap();

    assert_eq!(status.completed, 1);
    assert_eq!(status.total, 1);
    assert!(
        reports
            .iter()
            .any(|status| status.running && status.total == 1)
    );
    assert!(!source.exists());
    let destination = root.join("Series/Artist/old [Artist].png");
    assert!(destination.is_file());
    assert_eq!(std::fs::read(destination).unwrap(), b"image");
    assert_eq!(
        media_path(&paths),
        (
            root.to_string_lossy().into_owned(),
            "Series\\Artist\\old [Artist].png".into(),
            "Series\\Artist\\old [Artist].png".into(),
        )
    );
}

#[test]
fn existing_destination_is_preserved_and_source_is_not_removed() {
    let (_directory, paths, config, root, source) = fixture();
    let destination = root.join("Series/Artist/old [Artist].png");
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::write(&destination, b"occupied").unwrap();

    assert!(run(&paths, &config, || true, |_| {}).is_err());
    assert_eq!(std::fs::read(&source).unwrap(), b"image");
    assert_eq!(std::fs::read(destination).unwrap(), b"occupied");
    assert_eq!(media_path(&paths).1, "old.png");
}

#[test]
fn disabled_sync_does_not_move_files() {
    let (_directory, paths, mut config, _root, source) = fixture();
    config.sync_structure = false;

    let status = run(&paths, &config, || true, |_| {}).unwrap();

    assert!(!status.running);
    assert_eq!(status.completed, 0);
    assert!(source.exists());
}

#[test]
fn stale_revision_stops_before_moving() {
    let (_directory, paths, config, _root, source) = fixture();
    std::fs::write(&source, b"changed").unwrap();

    assert!(run(&paths, &config, || true, |_| {}).is_err());
    assert!(source.exists());
    assert_eq!(media_path(&paths).1, "old.png");
}

fn date_file(
    id: i64,
    modified: Option<i64>,
    created: Option<i64>,
    selected: bool,
) -> DateOrderFile {
    DateOrderFile {
        id,
        filename: format!("{id}.png"),
        kind: "image".into(),
        modified,
        created,
        selected,
    }
}

#[test]
fn date_order_moves_only_selected_files_between_their_own_slots() {
    let group = DateOrderGroup {
        key: "group".into(),
        label: "Artist".into(),
        files: vec![
            date_file(1, Some(40), None, true),
            date_file(2, Some(10), None, false),
            date_file(3, Some(30), None, true),
            date_file(4, Some(20), None, false),
            date_file(5, Some(10), None, true),
        ],
    };

    assert_eq!(
        group.plan(DateField::Modified, DateDirection::OldestFirst),
        [5, 2, 3, 4, 1]
    );
    assert_eq!(
        group.plan(DateField::Modified, DateDirection::NewestFirst),
        [1, 2, 3, 4, 5]
    );
}

#[test]
fn date_order_uses_the_chosen_date_and_keeps_ties_and_missing_dates_stable() {
    let group = DateOrderGroup {
        key: "group".into(),
        label: "Artist".into(),
        files: vec![
            date_file(1, Some(5), None, true),
            date_file(2, Some(5), Some(9), true),
            date_file(3, Some(1), Some(3), true),
        ],
    };

    assert_eq!(
        group.plan(DateField::Modified, DateDirection::OldestFirst),
        [3, 1, 2]
    );
    // Created: file 1 has no date and goes last, in both directions.
    assert_eq!(
        group.plan(DateField::Created, DateDirection::OldestFirst),
        [3, 2, 1]
    );
    assert_eq!(
        group.plan(DateField::Created, DateDirection::NewestFirst),
        [2, 3, 1]
    );
}
