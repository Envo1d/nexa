use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::{batch, load_saved, pair_key, prepare, save, set_rejection};
use nexa_platform::config::{Config, Paths};

fn paths(database: PathBuf) -> Paths {
    Paths {
        config: database.with_file_name("settings.json"),
        logs: database.with_file_name("logs"),
        cache: database.with_file_name("cache"),
        database,
    }
}

fn fixture(database: &Path) {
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
            "CREATE TABLE duplicate_fingerprints(media_id INTEGER PRIMARY KEY,revision TEXT,",
            "kind TEXT,algorithm_version INTEGER,sha256 TEXT,visual TEXT,visual_retry INTEGER,",
            "updated_at INTEGER);",
            "CREATE TABLE duplicate_searches(scope TEXT PRIMARY KEY,generation INTEGER,",
            "algorithm_version INTEGER,updated_at INTEGER,status TEXT,report_json TEXT,",
            "pairs_json TEXT);",
            "CREATE TABLE duplicate_rejections(left_hash TEXT,right_hash TEXT,created_at INTEGER,",
            "PRIMARY KEY(left_hash,right_hash));",
            "CREATE TABLE file_operations(media_id INTEGER,source_root TEXT,source_relative TEXT,",
            "source_revision TEXT,target_source INTEGER,target_root TEXT,target_relative TEXT);",
            "CREATE TABLE media_replacements(id INTEGER PRIMARY KEY,main_id INTEGER,stage_id INTEGER,",
            "old_source INTEGER,old_root TEXT,old_relative TEXT,old_revision TEXT,new_source INTEGER,",
            "new_root TEXT,new_relative TEXT,new_revision TEXT,library_root TEXT,backup_root TEXT,",
            "committed INTEGER,delete_old INTEGER,finished INTEGER);",
        ))
        .unwrap();
}

fn add_media(connection: &Connection, id: i64, source: i64, relative: &str, kind: &str) {
    connection
        .execute(
            concat!(
                "INSERT INTO media(id,source_id,artist_id,relative_path,original_filename,kind,",
                "extension,size_bytes,width,height,file_modified_at,file_created_at,favorite,",
                "naming_order,library_assignment,availability,needs_distribution,updated_at,",
                "stage_search_key,file_revision) VALUES(?,?,NULL,?,?,?,'PNG',1024,64,64,",
                "1793900000000,1793900000000,0,NULL,NULL,'present',0,0,NULL,NULL)",
            ),
            rusqlite::params![id, source, relative, relative, kind],
        )
        .unwrap();
}

fn write_pair(root: &Path) -> Vec<u8> {
    std::fs::create_dir_all(root).unwrap();
    let image = image::RgbImage::from_fn(64, 64, |x, y| {
        image::Rgb([(x * 4) as u8, (y * 4) as u8, ((x + y) * 2) as u8])
    });
    image.save(root.join("a.png")).unwrap();
    std::fs::copy(root.join("a.png"), root.join("b.png")).unwrap();
    image.save(root.join("other.png")).unwrap();

    let bytes = std::fs::read(root.join("a.png")).unwrap();
    assert_eq!(bytes, std::fs::read(root.join("b.png")).unwrap());
    bytes
}

#[test]
fn scan_matches_exact_content_and_reuses_cached_fingerprints() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    fixture(&database);
    let root = directory.path().join("Library");
    write_pair(&root);
    let root_text = super::queries::normalized(&root.to_string_lossy());
    let connection = Connection::open(&database).unwrap();
    connection
        .execute(
            "INSERT INTO sources VALUES(1,'library',?,?)",
            rusqlite::params![root_text, root_text],
        )
        .unwrap();
    add_media(&connection, 1, 1, "a.png", "image");
    add_media(&connection, 2, 1, "b.png", "image");
    connection
        .execute("INSERT INTO media_copyrights VALUES(1,1),(2,1)", [])
        .unwrap();
    drop(connection);

    let settings = Config {
        library_path: Some(root.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let paths = paths(database.clone());
    let inventory = prepare(&paths, &settings).unwrap();
    assert_eq!(inventory.total, 2);

    let first = batch(&paths, &settings, 0, &inventory.scope, inventory.upper_id).unwrap();
    assert_eq!(first.files.len(), 2);
    assert_eq!(first.reused, 0);
    assert_eq!(first.hashed, 2);
    assert_eq!(first.skipped, 0);
    assert_eq!(first.files[0].sha256, first.files[1].sha256);
    let second = batch(&paths, &settings, 0, &inventory.scope, inventory.upper_id).unwrap();
    assert_eq!(second.reused, 2);
    assert_eq!(second.hashed, 0);

    let pair = super::Pair {
        left_id: "1".into(),
        right_id: "2".into(),
        left_hash: first.files[0].sha256.clone(),
        right_hash: first.files[1].sha256.clone(),
        exact: true,
        distance: 0,
    };
    save(
        &paths,
        &settings,
        super::Checkpoint {
            scope: inventory.scope.clone(),
            generation: inventory.generation,
            status: "complete".into(),
            report: super::Report {
                total: 2,
                processed: 2,
                checked: 2,
                ..super::Report::default()
            },
            pairs: vec![pair.clone()],
        },
    )
    .unwrap();

    let loaded = load_saved(&paths, &settings).unwrap();
    assert!(loaded.saved.is_some());
    assert_eq!(loaded.pairs.len(), 1);
    assert_eq!(loaded.stale, 0);

    assert!(
        set_rejection(&paths, pair.left_hash.clone(), pair.right_hash, true).is_err(),
        "equal content hashes cannot be rejected as dissimilar"
    );
    set_rejection(&paths, "a".repeat(64), "b".repeat(64), true).unwrap();
    let reviewed = load_saved(&paths, &settings).unwrap();
    assert_eq!(reviewed.pairs.len(), 1);
    assert_eq!(reviewed.rejections.len(), 1);
    set_rejection(&paths, "a".repeat(64), "b".repeat(64), false).unwrap();
    assert!(load_saved(&paths, &settings).unwrap().rejections.is_empty());
}

#[test]
fn inventory_counts_stage_and_ignores_unavailable_rows() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    fixture(&database);
    let library = directory.path().join("Library");
    let stage = directory.path().join("Stage");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::create_dir_all(&stage).unwrap();
    let library_text = super::queries::normalized(&library.to_string_lossy());
    let stage_text = super::queries::normalized(&stage.to_string_lossy());
    let connection = Connection::open(&database).unwrap();
    connection
        .execute(
            "INSERT INTO sources VALUES(1,'library',?,?),(2,'stage',?,?)",
            rusqlite::params![library_text, library_text, stage_text, stage_text],
        )
        .unwrap();
    add_media(&connection, 1, 1, "a.png", "image");
    add_media(&connection, 2, 2, "b.png", "image");
    add_media(&connection, 3, 1, "missing.png", "image");
    connection
        .execute("UPDATE media SET availability='missing' WHERE id=3", [])
        .unwrap();
    connection
        .execute("UPDATE media SET needs_distribution=1 WHERE id=2", [])
        .unwrap();
    drop(connection);

    let settings = Config {
        library_path: Some(library.to_string_lossy().into_owned()),
        staging_path: Some(stage.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let inventory = prepare(&paths(database), &settings).unwrap();

    assert_eq!(inventory.total, 2);
    assert_eq!(inventory.rejections, Vec::new());
}

#[test]
fn unsaved_generation_rejects_stale_checkpoints() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    fixture(&database);
    let settings = Config::default();
    let paths = paths(database);
    let first = prepare(&paths, &settings).unwrap();
    let second = prepare(&paths, &settings).unwrap();

    assert!(second.generation > first.generation);
    let result = save(
        &paths,
        &settings,
        super::Checkpoint {
            scope: first.scope,
            generation: first.generation,
            status: "complete".into(),
            report: super::Report::default(),
            pairs: Vec::new(),
        },
    );

    assert!(result.is_err());
}

#[test]
fn rejection_requires_two_valid_distinct_hashes() {
    assert!(super::review::canonical_pair("aa".into(), "bb".into()).is_err());
    assert!(super::review::canonical_pair("a".repeat(64), "a".repeat(64)).is_err());
    let (left, right) = super::review::canonical_pair("b".repeat(64), "a".repeat(64)).unwrap();

    assert_eq!(left, "a".repeat(64));
    assert_eq!(right, "b".repeat(64));
    assert_ne!(pair_key(&left, &right), String::new());
}

#[test]
fn duplicate_scan_tolerates_an_empty_catalog() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    fixture(&database);
    let settings = Config::default();
    let paths = paths(database);

    let inventory = prepare(&paths, &settings).unwrap();
    assert_eq!(inventory.total, 0);

    let page = batch(&paths, &settings, 0, &inventory.scope, inventory.upper_id).unwrap();
    assert!(page.files.is_empty());
    assert!(!page.more);
    assert_eq!(page.processed, 0);
}
