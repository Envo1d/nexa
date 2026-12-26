use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::{
    Discovered, Prepared, SourceKind, activate_source, discover, kind_for_extension, reconcile,
    save_batch, scan_with_progress, video_title_from_filename,
};
use nexa_media::media_metadata::MediaKind;
use nexa_platform::config::{Config, Paths};

fn connection() -> Connection {
    let connection = Connection::open_in_memory().unwrap();

    migrate(&connection);

    connection
}

fn file_connection(path: &Path) -> Connection {
    let connection = Connection::open(path).unwrap();

    migrate(&connection);

    connection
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

fn discovered(relative: &str, kind: MediaKind) -> Discovered {
    Discovered {
        path: PathBuf::from("C:/Library").join(relative),
        relative: relative.into(),
        extension: if kind == MediaKind::Video {
            "mp4".into()
        } else {
            "png".into()
        },
        kind,
        size: 128,
        modified: Some(1_000),
        created: Some(900),
        revision: "128:modified".into(),
    }
}

fn paths(database: PathBuf) -> Paths {
    Paths {
        config: database.with_file_name("settings.json"),
        logs: database.with_file_name("logs"),
        cache: database.with_file_name("cache"),
        database,
    }
}

#[test]
fn extensions_map_to_media_kinds() {
    assert_eq!(kind_for_extension("png"), Some(MediaKind::Image));
    assert_eq!(kind_for_extension("mp4"), Some(MediaKind::Video));
    assert_eq!(kind_for_extension("txt"), None);
}

#[test]
fn structured_video_filenames_recover_titles() {
    assert_eq!(
        video_title_from_filename("Alice х Zed - Clip [Artist] - 1.mp4"),
        Some("Clip")
    );
    assert_eq!(
        video_title_from_filename("Alice х Zed - Clip [Artist].mp4"),
        Some("Clip")
    );
    assert_eq!(video_title_from_filename("unnamed.mp4"), None);
    assert_eq!(
        video_title_from_filename("Alice х Zed - Clip [Artist] - 0.mp4"),
        None
    );
}

#[test]
fn scan_requires_a_saved_root_and_an_existing_database() {
    let directory = tempfile::tempdir().unwrap();
    let paths = paths(directory.path().join("missing.db"));

    assert_eq!(
        scan_with_progress(&paths, &Config::default(), SourceKind::Library, |_| {}).unwrap_err(),
        "Save a Library directory in Settings first"
    );

    let config = Config {
        library_path: Some("C:/Library".into()),
        ..Default::default()
    };

    assert!(scan_with_progress(&paths, &config, SourceKind::Library, |_| {}).is_err());
}

#[test]
fn discovery_records_relative_paths_and_media_kinds() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("root");
    let nested = root.join("nested");

    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(root.join("cover.png"), b"image").unwrap();
    std::fs::write(root.join("notes.txt"), b"text").unwrap();
    std::fs::write(nested.join("clip.mp4"), b"video").unwrap();

    let image = discover(root.join("cover.png"), &root).unwrap().unwrap();

    assert_eq!(image.kind, MediaKind::Image);
    assert_eq!(image.extension, "png");
    assert_eq!(image.relative, "cover.png");
    assert_eq!(image.size, 5);

    assert!(discover(root.join("notes.txt"), &root).unwrap().is_none());

    let video = discover(nested.join("clip.mp4"), &root).unwrap().unwrap();

    assert_eq!(video.kind, MediaKind::Video);
    assert_eq!(video.relative.replace('\\', "/"), "nested/clip.mp4");
}

#[test]
fn save_batch_upserts_and_reconcile_marks_unseen_media_missing() {
    let mut connection = connection();
    let source = activate_source(
        &mut connection,
        Path::new("C:/Library"),
        1_000,
        SourceKind::Library,
    )
    .unwrap();

    save_batch(
        &mut connection,
        source,
        1_000,
        vec![Prepared {
            file: discovered("folder/alpha.png", MediaKind::Image),
            metadata: None,
            failed: false,
        }],
    )
    .unwrap();

    let (availability, state): (String, String) = connection
        .query_row(
            "SELECT availability,metadata_state FROM media WHERE source_id=?",
            [source],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();

    assert_eq!(availability, "present");
    assert_eq!(state, "ready");

    assert!(reconcile(&mut connection, source, 2_000, true, 0).unwrap());

    let availability: String = connection
        .query_row("SELECT availability FROM media", [], |row| row.get(0))
        .unwrap();
    let successful: i64 = connection
        .query_row("SELECT last_successful_scan_at FROM sources", [], |row| {
            row.get(0)
        })
        .unwrap();

    assert_eq!(availability, "missing");
    assert_eq!(successful, 2_000);
}

#[test]
fn incomplete_traversal_preserves_existing_availability() {
    let mut connection = connection();
    let source = activate_source(
        &mut connection,
        Path::new("C:/Library"),
        1_000,
        SourceKind::Library,
    )
    .unwrap();

    save_batch(
        &mut connection,
        source,
        1_000,
        vec![Prepared {
            file: discovered("alpha.png", MediaKind::Image),
            metadata: None,
            failed: false,
        }],
    )
    .unwrap();

    assert!(!reconcile(&mut connection, source, 2_000, false, 0).unwrap());
    assert!(!reconcile(&mut connection, source, 2_000, true, 1).unwrap());

    let availability: String = connection
        .query_row("SELECT availability FROM media", [], |row| row.get(0))
        .unwrap();

    assert_eq!(availability, "present");
}

#[test]
fn library_and_stage_sources_cannot_share_a_root() {
    let mut connection = connection();

    activate_source(
        &mut connection,
        Path::new("C:/Library"),
        1_000,
        SourceKind::Library,
    )
    .unwrap();

    assert!(
        activate_source(
            &mut connection,
            Path::new("C:/Library"),
            2_000,
            SourceKind::Stage
        )
        .is_err()
    );
}

#[test]
fn scan_indexes_a_library_file_end_to_end() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("library");
    let database = directory.path().join("vault.db");

    std::fs::create_dir_all(&root).unwrap();
    image::save_buffer(
        root.join("cover.png"),
        &[255, 0, 0, 255],
        1,
        1,
        image::ColorType::Rgba8,
    )
    .unwrap();

    drop(file_connection(&database));

    let config = Config {
        library_path: Some(root.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let mut updates = Vec::new();
    let status = scan_with_progress(
        &paths(database.clone()),
        &config,
        SourceKind::Library,
        |status| updates.push(status.clone()),
    )
    .unwrap();

    assert_eq!(status.scanned, 1);
    assert_eq!(status.extracted, 1);
    assert!(updates.iter().any(|status| status.running));
    assert!(
        updates
            .iter()
            .any(|status| status.running && status.scanned == 1)
    );
    assert_eq!(updates.last().map(|status| status.running), Some(false));

    let connection = Connection::open(&database).unwrap();
    let (kind, extension, availability, source_kind): (String, String, String, String) = connection
        .query_row(
            concat!(
                "SELECT m.kind,m.extension,m.availability,s.kind ",
                "FROM media m JOIN sources s ON s.id=m.source_id",
            ),
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();

    assert_eq!(kind, "image");
    assert_eq!(extension, "png");
    assert_eq!(availability, "present");
    assert_eq!(source_kind, "library");
}

#[test]
fn parallel_results_keep_the_item_order() {
    let items: Vec<usize> = (0..50).collect();
    let both = std::sync::Barrier::new(2);

    let results = super::parallel_map(&items, 2, |&item| {
        // The first two items can only finish if they run at the same time.
        if item < 2 {
            both.wait();
        }

        item * 2
    });

    assert_eq!(results, (0..100).step_by(2).collect::<Vec<_>>());
    assert!(super::parallel_map(&[0_u8; 0], 4, |_| ()).is_empty());
}

#[test]
fn each_scanned_file_keeps_its_own_metadata() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("library");
    let database = directory.path().join("vault.db");
    std::fs::create_dir_all(&root).unwrap();

    for width in 1..=12 {
        image::RgbImage::new(width, 1)
            .save(root.join(format!("{width}.png")))
            .unwrap();
    }

    drop(file_connection(&database));
    let config = Config {
        library_path: Some(root.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let paths = paths(database.clone());

    let status = scan_with_progress(&paths, &config, SourceKind::Library, |_| {}).unwrap();

    assert_eq!((status.extracted, status.errors), (12, 0));

    let matching: i64 = Connection::open(&database)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM media WHERE original_filename=width||'.png'",
            [],
            |row| row.get(0),
        )
        .unwrap();

    assert_eq!(matching, 12);
}

#[test]
fn metadata_extraction_works_from_a_multithreaded_apartment_worker() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sample.png");
    image::RgbImage::new(32, 16).save(&path).unwrap();

    // GPUI background-executor workers are already MTA, like this thread.
    std::thread::spawn(move || {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .unwrap();

        let direct = nexa_media::media_metadata::query_media_metadata(&path, MediaKind::Image);
        assert!(direct.is_err(), "the shared extractor requires an STA");

        let metadata = super::query_metadata(&path, MediaKind::Image).unwrap();
        assert_eq!((metadata.width, metadata.height), (Some(32), Some(16)));

        unsafe { CoUninitialize() };
    })
    .join()
    .unwrap();
}

#[test]
fn abandons_a_blocked_metadata_worker() {
    let (release, blocked) = std::sync::mpsc::channel::<()>();

    let result = super::run_bounded(std::time::Duration::from_millis(20), move || {
        let _ = blocked.recv();
        Ok(())
    });

    assert!(matches!(
        result,
        Err(nexa_media::media_metadata::MetadataError::TimedOut)
    ));
    drop(release);
}
