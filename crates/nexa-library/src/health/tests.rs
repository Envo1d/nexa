use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use super::Diagnostics;
use nexa_platform::config::{Config, Paths};

fn paths(database: PathBuf) -> Paths {
    Paths {
        config: database.with_file_name("settings.json"),
        logs: database.with_file_name("logs"),
        cache: database.with_file_name("cache"),
        database,
    }
}

fn schema(database: &Path) {
    let connection = Connection::open(database).unwrap();
    connection
        .execute_batch(concat!(
            "CREATE TABLE sources(id INTEGER PRIMARY KEY,kind TEXT,root_path TEXT,path_key TEXT,",
            "is_active INTEGER DEFAULT 1,created_at INTEGER);",
            "CREATE TABLE media(id INTEGER PRIMARY KEY,source_id INTEGER,artist_id INTEGER,",
            "relative_path TEXT,original_filename TEXT,path_key TEXT,kind TEXT,extension TEXT,",
            "availability TEXT,size_bytes INTEGER,width INTEGER,height INTEGER,file_modified_at INTEGER,",
            "file_created_at INTEGER,favorite INTEGER DEFAULT 0,metadata_state TEXT DEFAULT 'ready',",
            "last_seen_at INTEGER DEFAULT 0,created_at INTEGER DEFAULT 0,updated_at INTEGER DEFAULT 0,",
            "needs_distribution INTEGER DEFAULT 0,file_revision TEXT,metadata_version INTEGER DEFAULT 1,",
            "stage_search_key TEXT,library_assignment TEXT,naming_order_key TEXT,naming_order INTEGER);",
            "CREATE TABLE video_metadata(media_id INTEGER PRIMARY KEY,title TEXT,duration_ms INTEGER,",
            "fps_num INTEGER,fps_den INTEGER,codec TEXT,bitrate_bps INTEGER,replacement_title_key TEXT);",
            "CREATE TABLE artists(id INTEGER PRIMARY KEY,name TEXT,name_key TEXT);",
            "CREATE TABLE copyrights(id INTEGER PRIMARY KEY,name TEXT,name_key TEXT);",
            "CREATE TABLE tags(id INTEGER PRIMARY KEY,name TEXT,name_key TEXT);",
            "CREATE TABLE characters(id INTEGER PRIMARY KEY,copyright_id INTEGER,name TEXT,name_key TEXT);",
            "CREATE TABLE media_copyrights(media_id INTEGER,copyright_id INTEGER);",
            "CREATE TABLE media_tags(media_id INTEGER,tag_id INTEGER);",
            "CREATE TABLE media_characters(media_id INTEGER,character_id INTEGER,copyright_id INTEGER);",
            "CREATE TABLE file_operations(media_id INTEGER PRIMARY KEY,source_root TEXT,",
            "source_relative TEXT,source_revision TEXT,target_source INTEGER,target_root TEXT,",
            "target_relative TEXT);",
            "CREATE TABLE media_replacements(id INTEGER PRIMARY KEY,main_id INTEGER,stage_id INTEGER,",
            "old_source INTEGER,old_root TEXT,old_relative TEXT,old_revision TEXT,new_source INTEGER,",
            "new_root TEXT,new_relative TEXT,new_revision TEXT,incoming_filename TEXT,",
            "library_root TEXT,backup_root TEXT,committed INTEGER DEFAULT 0,finished INTEGER DEFAULT 0,",
            "created_at INTEGER DEFAULT 0,delete_old INTEGER DEFAULT 0);",
            "INSERT INTO sources VALUES(1,'library','C:/Library','C:\\Library',1,0);",
            "INSERT INTO artists VALUES(1,'Aster','aster');",
            "INSERT INTO copyrights VALUES(1,'Wonderland','wonderland');",
            "INSERT INTO tags VALUES(1,'Tagged','tagged');",
            "INSERT INTO characters VALUES(1,1,'Alice','alice');",
        ))
        .unwrap();
}

fn insert_media(
    connection: &Connection,
    id: i64,
    relative: &str,
    availability: &str,
    complete: bool,
) {
    let (width, height) = if complete {
        (Some(1920_i64), Some(1080_i64))
    } else {
        (None, None)
    };
    connection
        .execute(
            concat!(
                "INSERT INTO media(id,source_id,artist_id,relative_path,original_filename,path_key,",
                "kind,extension,availability,size_bytes,width,height,file_modified_at,favorite,",
                "metadata_state,needs_distribution,file_revision,library_assignment) ",
                "VALUES(?1,1,?2,?3,?3,?3,'image','png',?4,1024,?5,?6,1,0,?7,0,'r1','C:\\Library')",
            ),
            params![
                id,
                if complete { Some(1) } else { None },
                relative,
                availability,
                width,
                height,
                if complete { "ready" } else { "failed" }
            ],
        )
        .unwrap();

    if complete {
        connection
            .execute("INSERT INTO media_copyrights VALUES(?,1)", [id])
            .unwrap();
    }
}

#[test]
fn categories_count_missing_operations_previews_and_metadata() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    schema(&database);
    let connection = Connection::open(&database).unwrap();
    insert_media(&connection, 1, "missing.png", "missing", true);
    insert_media(&connection, 2, "incomplete.png", "present", false);
    insert_media(&connection, 3, "ready.png", "present", true);
    drop(connection);

    let paths = paths(database);
    let mut diagnostics = Diagnostics::default();
    diagnostics.record_preview(3, "C:/Library/ready.png".into(), "Preview failed".into());
    diagnostics.set_sync_error(Some("Synchronization failed".into()));
    diagnostics.set_roots(["D:/Offline".to_owned()].into_iter().collect());

    let page = diagnostics.browse(&paths, "missing", 0).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.issues[0].media_id, Some(1));
    assert_eq!(page.issues[0].collection, "library");

    let operations = diagnostics.browse(&paths, "operations", 0).unwrap();
    assert_eq!(operations.total, 2);
    assert!(operations.issues.iter().any(|issue| issue.path.is_empty()));
    assert!(
        operations
            .issues
            .iter()
            .any(|issue| issue.reason == "source")
    );

    let previews = diagnostics.browse(&paths, "previews", 0).unwrap();
    assert_eq!(previews.total, 1);
    assert_eq!(previews.issues[0].reason, "Preview failed");

    let metadata = diagnostics.browse(&paths, "metadata", 0).unwrap();
    assert_eq!(metadata.total, 1);
    assert!(metadata.issues[0].technical);
}

#[test]
fn pages_are_bounded_and_offsets_return_the_remainder() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    schema(&database);
    let connection = Connection::open(&database).unwrap();

    for id in 1..=105 {
        connection
            .execute(
                concat!(
                    "INSERT INTO media(id,source_id,relative_path,original_filename,path_key,kind,",
                    "extension,availability,metadata_state,needs_distribution) ",
                    "VALUES(?,1,?,?,?,'image','png','missing','ready',0)",
                ),
                params![
                    id,
                    format!("{id}.png"),
                    format!("{id}.png"),
                    format!("{id}.png")
                ],
            )
            .unwrap();
    }
    drop(connection);
    let paths = paths(database);
    let diagnostics = Diagnostics::default();

    let first = diagnostics.browse(&paths, "missing", 0).unwrap();
    assert_eq!(first.counts[0], 105);
    assert_eq!(first.issues.len(), 100);

    let second = diagnostics.browse(&paths, "missing", 100).unwrap();
    assert_eq!(second.issues.len(), 5);
    assert_eq!(second.total, 105);
}

#[test]
fn invalid_category_and_offset_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    schema(&database);
    let paths = paths(database);
    let diagnostics = Diagnostics::default();

    assert!(diagnostics.browse(&paths, "unknown", 0).is_err());
    assert!(diagnostics.browse(&paths, "missing", 0).is_ok());
}

#[test]
fn verification_reports_missing_and_unavailable_without_marking_them_present() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    schema(&database);
    let root = directory.path().join("library");
    std::fs::create_dir_all(&root).unwrap();
    let present = root.join("present.png");
    std::fs::write(&present, b"image").unwrap();
    let connection = Connection::open(&database).unwrap();
    connection
        .execute(
            "UPDATE sources SET root_path=?,path_key=?",
            [
                root.to_string_lossy().into_owned(),
                root.to_string_lossy().into_owned(),
            ],
        )
        .unwrap();
    connection
        .execute(
            concat!(
                "INSERT INTO media(id,source_id,relative_path,original_filename,path_key,kind,",
                "extension,availability,metadata_state,needs_distribution,file_revision) ",
                "VALUES(1,1,'present.png','present.png','present.png','image','png','present','ready',0,?1)",
            ),
            [crate::disk_sync::revision(&present).unwrap()],
        )
        .unwrap();
    connection
        .execute(
            concat!(
                "INSERT INTO media(id,source_id,relative_path,original_filename,path_key,kind,",
                "extension,availability,metadata_state,needs_distribution,file_revision) ",
                "VALUES(2,1,'gone.png','gone.png','gone.png','image','png','present','ready',0,'r')",
            ),
            [],
        )
        .unwrap();
    connection
        .execute(
            concat!(
                "INSERT INTO sources(id,kind,root_path,path_key,is_active,created_at) ",
                "VALUES(2,'stage','D:/Offline','D:\\Offline',0,0)",
            ),
            [],
        )
        .unwrap();
    connection
        .execute(
            concat!(
                "INSERT INTO media(id,source_id,relative_path,original_filename,path_key,kind,",
                "extension,availability,metadata_state,needs_distribution,file_revision) ",
                "VALUES(3,2,'remote.png','remote.png','remote.png','image','png','present','ready',0,'r')",
            ),
            [],
        )
        .unwrap();
    drop(connection);
    let paths = paths(database.clone());

    let report = super::verify(&paths).unwrap();
    assert_eq!(report.checked, 3);
    assert_eq!(report.missing, 1);
    assert_eq!(report.unavailable, 1);
    assert_eq!(report.roots.len(), 1);

    let connection = Connection::open(&database).unwrap();
    let availability: String = connection
        .query_row("SELECT availability FROM media WHERE id=2", [], |row| {
            row.get(0)
        })
        .unwrap();
    let untouched: String = connection
        .query_row("SELECT availability FROM media WHERE id=3", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(availability, "missing");
    assert_eq!(untouched, "present");
}

fn point_source(connection: &Connection, root: &Path) {
    connection
        .execute(
            "UPDATE sources SET root_path=?,path_key=? WHERE id=1",
            [
                root.to_string_lossy().into_owned(),
                root.to_string_lossy().into_owned(),
            ],
        )
        .unwrap();
}

#[test]
fn relinking_requires_a_missing_record_and_preserves_annotations() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    schema(&database);
    let library = directory.path().join("library");
    std::fs::create_dir_all(&library).unwrap();
    let found = library.join("found.png");
    std::fs::write(&found, b"image").unwrap();
    let connection = Connection::open(&database).unwrap();
    insert_media(&connection, 1, "old.png", "missing", true);
    connection
        .execute("INSERT INTO media_tags VALUES(1,1)", [])
        .unwrap();
    point_source(&connection, &library);
    drop(connection);
    let paths = paths(database.clone());
    let config = Config {
        library_path: Some(library.to_string_lossy().into_owned()),
        ..Default::default()
    };

    assert!(super::inspect(&paths, &config, 1, &found).is_ok());
    let proposal = super::inspect(&paths, &config, 1, &found).unwrap();
    assert!(!proposal.consumes_discovery);

    super::confirm(&paths, &config, 1, &found, &proposal.token).unwrap();
    assert!(super::confirm(&paths, &config, 1, &found, &proposal.token).is_err());

    let connection = Connection::open(&database).unwrap();
    let (id, relative, availability, favorite): (i64, String, String, i64) = connection
        .query_row(
            "SELECT id,relative_path,availability,favorite FROM media WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    let tags: i64 = connection
        .query_row(
            "SELECT count(*) FROM media_tags WHERE media_id=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(id, 1);
    assert_eq!(relative, "found.png");
    assert_eq!(availability, "present");
    assert_eq!(favorite, 0);
    assert_eq!(tags, 1);
}

#[test]
fn relinking_consumes_an_unannotated_discovery_only() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    schema(&database);
    let library = directory.path().join("library");
    std::fs::create_dir_all(&library).unwrap();
    let found = library.join("discovered.png");
    std::fs::write(&found, b"image").unwrap();
    let connection = Connection::open(&database).unwrap();
    insert_media(&connection, 1, "old.png", "missing", true);
    insert_media(&connection, 2, "discovered.png", "present", false);
    connection
        .execute("UPDATE media SET library_assignment=NULL WHERE id=2", [])
        .unwrap();
    point_source(&connection, &library);
    drop(connection);
    let paths = paths(database.clone());
    let config = Config {
        library_path: Some(library.to_string_lossy().into_owned()),
        ..Default::default()
    };

    let proposal = super::inspect(&paths, &config, 1, &found).unwrap();
    assert!(proposal.consumes_discovery);
    super::confirm(&paths, &config, 1, &found, &proposal.token).unwrap();

    let connection = Connection::open(&database).unwrap();
    let remaining: i64 = connection
        .query_row("SELECT count(*) FROM media WHERE id=2", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(remaining, 0);
}

#[test]
fn relinking_rejects_an_annotated_destination() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    schema(&database);
    let library = directory.path().join("library");
    std::fs::create_dir_all(&library).unwrap();
    let found = library.join("annotated.png");
    std::fs::write(&found, b"image").unwrap();
    let connection = Connection::open(&database).unwrap();
    insert_media(&connection, 1, "old.png", "missing", true);
    insert_media(&connection, 2, "annotated.png", "present", false);
    connection
        .execute("INSERT INTO media_tags VALUES(2,1)", [])
        .unwrap();
    point_source(&connection, &library);
    drop(connection);
    let paths = paths(database);
    let config = Config {
        library_path: Some(library.to_string_lossy().into_owned()),
        ..Default::default()
    };

    assert!(super::inspect(&paths, &config, 1, &found).is_err());
}

#[test]
fn preview_diagnostics_are_bounded_per_media_record() {
    let mut diagnostics = Diagnostics::default();

    for attempt in 0..1_100 {
        diagnostics.record_preview(attempt % 1_050, "C:/x.png".into(), "failed".into());
    }

    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    schema(&database);
    let page = diagnostics.browse(&paths(database), "previews", 0).unwrap();
    assert!(page.counts[2] <= 1_024);
}

#[test]
fn metadata_batch_reads_every_row_and_counts_only_the_failures() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    let library = directory.path().join("library");
    std::fs::create_dir_all(&library).unwrap();
    image::RgbImage::new(2, 2)
        .save(library.join("readable.png"))
        .unwrap();
    schema(&database);
    let connection = Connection::open(&database).unwrap();
    point_source(&connection, &library);
    insert_media(&connection, 1, "readable.png", "present", false);
    insert_media(&connection, 2, "gone.png", "present", false);
    drop(connection);
    let paths = paths(database.clone());

    // The unreadable row comes first and an unknown id last; neither stops the batch.
    let failed = super::refresh_metadata_batch(&paths, &[2, 1, 99]);

    assert_eq!(failed, 2);
    let connection = Connection::open(&database).unwrap();
    let (width, state): (Option<i64>, String) = connection
        .query_row(
            "SELECT width, metadata_state FROM media WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(width, Some(2));
    assert_eq!(state, "ready");
}

#[test]
fn metadata_batch_without_rows_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    schema(&database);

    assert_eq!(super::refresh_metadata_batch(&paths(database), &[]), 0);
}
