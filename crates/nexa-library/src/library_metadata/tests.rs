use std::path::Path;

use rusqlite::{Connection, params};

use super::{Draft, normalize, save, undo};
use nexa_platform::config::{Config, Paths};

fn paths(database: std::path::PathBuf) -> Paths {
    Paths {
        config: database.with_file_name("settings.json"),
        logs: database.with_file_name("logs"),
        cache: database.with_file_name("cache"),
        database,
    }
}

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

fn fixture(database: &Path) {
    let connection = Connection::open(database).unwrap();
    migrate(&connection);
    connection
        .execute_batch(concat!(
            "INSERT INTO sources(id,kind,root_path,path_key,created_at)",
            "VALUES(1,'library','C:\\Library','C:\\Library',0);",
            "INSERT INTO sources(id,kind,root_path,path_key,created_at)",
            "VALUES(2,'stage','C:\\Stage','C:\\Stage',0);",
        ))
        .unwrap();

    for (id, source, relative, kind) in [
        (1, 1, "video.mp4", "video"),
        (2, 2, "Shots\\first.mp4", "video"),
        (3, 2, "Shots\\second.jpg", "image"),
    ] {
        connection
            .execute(
                concat!(
                    "INSERT INTO media(id,source_id,relative_path,original_filename,path_key,",
                    "kind,extension,availability,last_seen_at,created_at,updated_at) ",
                    "VALUES(?,?,?,?,?,?,'mp4','present',0,0,0)",
                ),
                params![
                    id,
                    source,
                    relative,
                    relative.rsplit('\\').next().unwrap(),
                    relative,
                    kind
                ],
            )
            .unwrap();
    }
}

fn draft() -> Draft {
    Draft {
        copyrights: vec!["Wonderland".into()],
        artists: vec!["Aster".into()],
        characters: vec![("Alice".into(), "Wonderland".into())],
        tags: vec!["Tag".into()],
        video_title: "Clip".into(),
    }
}

#[test]
fn distribution_assigns_library_metadata_and_incoming_order() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    fixture(&database);
    let paths = paths(database.clone());
    let config = Config {
        library_path: Some("C:/Library".into()),
        staging_path: Some("C:/Stage".into()),
        ..Default::default()
    };

    save(&paths, &config, true, &[2, 3], &draft()).unwrap();

    let connection = Connection::open(&database).unwrap();
    let library = normalize("C:/Library");
    for (id, position) in [(2_i64, 0_i64), (3, 1)] {
        let (assignment, distribution, order): (Option<String>, i64, Option<i64>) = connection
            .query_row(
                concat!(
                    "SELECT library_assignment,needs_distribution,naming_order ",
                    "FROM media WHERE id=?",
                ),
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(assignment.as_deref(), Some(library.as_str()));
        assert_eq!(distribution, 0);
        assert_eq!(order, Some(position));
    }

    let artist: String = connection
        .query_row(
            "SELECT a.name FROM media m JOIN artists a ON a.id=m.artist_id WHERE m.id=2",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(artist, "Aster");

    let tag: String = connection
        .query_row(
            concat!(
                "SELECT t.name FROM media_tags l JOIN tags t ON t.id=l.tag_id ",
                "WHERE l.media_id=2",
            ),
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tag, "Tag");

    let character: (String, String) = connection
        .query_row(
            concat!(
                "SELECT c.name,p.name FROM media_characters l JOIN characters c ",
                "ON c.id=l.character_id JOIN copyrights p ON p.id=l.copyright_id ",
                "WHERE l.media_id=2",
            ),
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(character, ("Alice".into(), "Wonderland".into()));

    let title: String = connection
        .query_row(
            "SELECT title FROM video_metadata WHERE media_id=2",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(title, "Clip");
}

#[test]
fn undo_returns_distributed_files_to_stage_unless_they_changed() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    fixture(&database);
    let paths = paths(database.clone());
    let config = Config {
        library_path: Some("C:/Library".into()),
        staging_path: Some("C:/Stage".into()),
        ..Default::default()
    };
    let state = || {
        Connection::open(&database)
            .unwrap()
            .query_row(
                concat!(
                    "SELECT COUNT(*),COUNT(artist_id),COUNT(library_assignment),",
                    "COUNT(naming_order),(SELECT COUNT(*) FROM media_tags),",
                    "(SELECT COUNT(*) FROM media_characters),",
                    "(SELECT COUNT(*) FROM video_metadata) FROM media",
                ),
                [],
                |row| {
                    (0..7)
                        .map(|index| row.get(index))
                        .collect::<Result<Vec<i64>, _>>()
                },
            )
            .unwrap()
    };
    let before = state();

    let snapshot = save(&paths, &config, true, &[2, 3], &draft()).unwrap();
    assert_ne!(state(), before);
    undo(&paths, &snapshot).unwrap();
    assert_eq!(state(), before);

    let snapshot = save(&paths, &config, true, &[2, 3], &draft()).unwrap();
    Connection::open(&database)
        .unwrap()
        .execute("UPDATE media SET relative_path='moved.png' WHERE id=3", [])
        .unwrap();
    let distributed = state();
    assert!(undo(&paths, &snapshot).is_err());
    assert_eq!(state(), distributed);
}

#[test]
fn distribution_requires_a_video_title() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    fixture(&database);
    let paths = paths(database);
    let config = Config {
        library_path: Some("C:/Library".into()),
        staging_path: Some("C:/Stage".into()),
        ..Default::default()
    };
    let mut draft = draft();
    draft.video_title.clear();

    assert!(save(&paths, &config, true, &[2], &draft).is_err());
}

#[test]
fn editing_rejects_rows_outside_the_library() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    fixture(&database);
    let paths = paths(database);
    let config = Config {
        library_path: Some("C:/Library".into()),
        staging_path: Some("C:/Stage".into()),
        ..Default::default()
    };

    assert!(save(&paths, &config, false, &[2], &draft()).is_err());
    assert!(save(&paths, &config, false, &[1], &draft()).is_ok());
}

#[test]
fn distribution_requires_a_configured_library_root() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    fixture(&database);

    assert!(save(&paths(database), &Config::default(), true, &[2], &draft()).is_err());
}
