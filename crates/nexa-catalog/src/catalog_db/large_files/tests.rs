use rusqlite::Connection;

use super::{accept_large_files, large_files, restore_large_files};
use nexa_platform::config::{Config, LargeFilePrefs, Paths};

const MB: i64 = 1024 * 1024;

fn catalog() -> (tempfile::TempDir, Paths, Config) {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("db/vault.db");
    crate::database::prepare(&database).unwrap();
    let root = directory.path().join("library");
    let root_text = root.to_string_lossy().into_owned();
    let connection = Connection::open(&database).unwrap();
    connection
        .execute(
            "INSERT INTO sources(id,kind,root_path,path_key,is_active,created_at) VALUES(1,'library',?1,?1,1,1)",
            [&root_text],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO artists(id,name,name_key) VALUES(1,'Kai Studio','kai studio')",
            [],
        )
        .unwrap();

    // (id, file, kind, size in MB, availability, modified)
    let rows: [(i64, &str, &str, i64, &str, i64); 7] = [
        (1, "City nights.mp4", "video", 4800, "present", 10),
        (2, "Short clip.mp4", "video", 120, "present", 11),
        (3, "Sunset.jpg", "image", 62, "present", 12),
        (4, "Small.jpg", "image", 3, "present", 13),
        (5, "Loop.gif", "image", 18, "present", 14),
        (6, "Gone.mp4", "video", 900, "missing", 15),
        (7, "Edge.jpg", "image", 15, "present", 16),
    ];
    for (id, file, kind, size_mb, availability, modified) in rows {
        let extension = file.rsplit('.').next().unwrap();
        connection
            .execute(
                concat!(
                    "INSERT INTO media(id,source_id,artist_id,relative_path,original_filename,path_key,",
                    "kind,extension,availability,size_bytes,width,height,file_modified_at,",
                    "last_seen_at,created_at,updated_at) VALUES(?1,1,1,?2,?2,lower(?2),?3,?4,?5,?6,",
                    "1920,1080,?7,1,1,1)",
                ),
                rusqlite::params![id, file, kind, extension, availability, size_mb * MB, modified],
            )
            .unwrap();
    }
    drop(connection);

    let paths = Paths {
        config: directory.path().join("settings.json"),
        database,
        logs: directory.path().join("logs"),
        cache: directory.path().join("cache"),
    };
    let config = Config {
        library_path: Some(root_text),
        ..Default::default()
    };

    (directory, paths, config)
}

fn names(files: &super::LargeFiles) -> Vec<&str> {
    files
        .files
        .iter()
        .map(|file| file.entry.details.filename.as_str())
        .collect()
}

#[test]
fn lists_present_files_over_their_kind_threshold_largest_first() {
    let (_directory, paths, config) = catalog();

    let listing = large_files(&paths, &config, LargeFilePrefs::default()).unwrap();

    // 500 MB for video, 15 MB for photos and GIF files; the threshold itself qualifies.
    assert_eq!(
        names(&listing),
        ["City nights.mp4", "Sunset.jpg", "Loop.gif", "Edge.jpg"]
    );
    assert!(!listing.truncated);
    assert!(listing.files.iter().all(|file| !file.accepted));
    assert_eq!(listing.files[0].size, 4800 * MB as u64);
    assert_eq!(
        listing.files[0].entry.details.artist.as_deref(),
        Some("Kai Studio")
    );
    assert_eq!(
        listing.files[0].entry.details.resolution,
        Some((1920, 1080))
    );
}

#[test]
fn thresholds_change_the_listing() {
    let (_directory, paths, config) = catalog();
    let prefs = LargeFilePrefs {
        video_mb: 100,
        photo_mb: 50,
    };

    let listing = large_files(&paths, &config, prefs).unwrap();

    assert_eq!(
        names(&listing),
        ["City nights.mp4", "Short clip.mp4", "Sunset.jpg"]
    );
}

fn accepted_names(paths: &Paths, config: &Config) -> Vec<String> {
    large_files(paths, config, LargeFilePrefs::default())
        .unwrap()
        .files
        .iter()
        .filter(|file| file.accepted)
        .map(|file| file.entry.details.filename.clone())
        .collect()
}

fn execute(paths: &Paths, sql: &str) {
    let connection = Connection::open(&paths.database).unwrap();
    connection
        .execute_batch(&format!("PRAGMA foreign_keys=ON; {sql}"))
        .unwrap();
}

fn mark_count(paths: &Paths) -> i64 {
    Connection::open(&paths.database)
        .unwrap()
        .query_row("SELECT count(*) FROM large_file_acceptances", [], |row| {
            row.get(0)
        })
        .unwrap()
}

#[test]
fn an_acceptance_holds_only_while_size_and_modification_time_match() {
    let (_directory, paths, config) = catalog();

    assert_eq!(accept_large_files(&paths, &[1]).unwrap(), 1);
    assert_eq!(accepted_names(&paths, &config), ["City nights.mp4"]);

    // The file was rewritten: its modification time moved on.
    execute(
        &paths,
        "UPDATE media SET file_modified_at=file_modified_at+1 WHERE id=1",
    );
    assert!(accepted_names(&paths, &config).is_empty());

    // The file was rewritten: its size changed.
    execute(
        &paths,
        "UPDATE media SET file_modified_at=10,size_bytes=size_bytes+1 WHERE id=1",
    );
    assert!(accepted_names(&paths, &config).is_empty());

    // Accepting again records the present state.
    accept_large_files(&paths, &[1]).unwrap();
    assert_eq!(accepted_names(&paths, &config), ["City nights.mp4"]);

    // A rename keeps the row, so it keeps the mark.
    execute(
        &paths,
        "UPDATE media SET relative_path='Renamed.mp4',path_key='renamed.mp4' WHERE id=1",
    );
    assert_eq!(accepted_names(&paths, &config).len(), 1);
}

#[test]
fn restoring_returns_a_file_to_the_list() {
    let (_directory, paths, config) = catalog();
    accept_large_files(&paths, &[1, 3]).unwrap();

    assert_eq!(restore_large_files(&paths, &[1]).unwrap(), 1);

    assert_eq!(accepted_names(&paths, &config), ["Sunset.jpg"]);
}

#[test]
fn a_missing_file_leaves_the_whole_selection_unmarked() {
    let (_directory, paths, _config) = catalog();

    assert!(accept_large_files(&paths, &[1, 6]).is_err());
    assert!(accept_large_files(&paths, &[1, 99]).is_err());

    assert_eq!(mark_count(&paths), 0);
}

#[test]
fn deleting_a_media_row_removes_its_mark() {
    let (_directory, paths, _config) = catalog();
    accept_large_files(&paths, &[1]).unwrap();

    execute(&paths, "DELETE FROM media WHERE id=1");

    assert_eq!(mark_count(&paths), 0);
}

#[test]
fn without_a_library_folder_nothing_is_listed() {
    let (_directory, paths, _config) = catalog();

    let listing = large_files(&paths, &Config::default(), LargeFilePrefs::default()).unwrap();

    assert!(listing.files.is_empty());
}
