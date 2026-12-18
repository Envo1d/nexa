use std::{fs, path::PathBuf};

use rusqlite::Connection;

use super::{
    Request, candidates, record, recover, source, token,
    workflow::{Operation, backup, begin, finish, preserve},
};
use crate::disk_sync;
use nexa_platform::config::{Config, Paths};
use nexa_util::naming::name_key;

struct Fixture {
    temp: tempfile::TempDir,
    paths: Paths,
    settings: Config,
}

impl Fixture {
    fn old(&self) -> PathBuf {
        PathBuf::from(self.settings.library_path.as_ref().unwrap()).join("old.mp4")
    }

    fn incoming(&self) -> PathBuf {
        PathBuf::from(self.settings.staging_path.as_ref().unwrap()).join("full.webm")
    }

    fn backups(&self) -> PathBuf {
        self.temp.path().join("backups")
    }

    fn connection(&self) -> Connection {
        Connection::open(&self.paths.database).unwrap()
    }

    fn request(&self) -> Request {
        let connection = self.connection();
        let main = record(&connection, 1).unwrap();
        let stage = record(&connection, 2).unwrap();

        Request {
            main_id: 1,
            stage_id: 2,
            main_token: token(&main),
            stage_token: token(&stage),
            sync_with_disk: self.settings.sync_structure,
        }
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

fn fixture(sync: bool) -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let library = temp.path().join("Library");
    let stage = temp.path().join("Stage");

    fs::create_dir(&library).unwrap();
    fs::create_dir(&stage).unwrap();
    fs::write(library.join("old.mp4"), b"old partial video").unwrap();
    fs::write(stage.join("full.webm"), b"complete new video contents").unwrap();

    let database = temp.path().join("db/vault.db");
    fs::create_dir_all(database.parent().unwrap()).unwrap();
    let connection = Connection::open(&database).unwrap();

    migrate(&connection);
    connection
        .execute(
            concat!(
                "INSERT INTO sources(id,kind,root_path,path_key,created_at) VALUES",
                "(1,'library',?,?,1),(2,'stage',?,?,1)",
            ),
            [
                library.to_str().unwrap(),
                library.to_str().unwrap(),
                stage.to_str().unwrap(),
                stage.to_str().unwrap(),
            ],
        )
        .unwrap();
    connection
        .execute_batch(concat!(
            "INSERT INTO artists VALUES(1,'Artist','artist');",
            "INSERT INTO tags VALUES(1,'Keep','keep');",
            "INSERT INTO copyrights VALUES(1,'Copyright','copyright');",
            "INSERT INTO characters VALUES(1,1,'Character','character');",
        ))
        .unwrap();

    for (id, source, path, filename, extension, _title) in [
        (
            1,
            1,
            library.join("old.mp4"),
            "old.mp4",
            "mp4",
            "Keep title",
        ),
        (
            2,
            2,
            stage.join("full.webm"),
            "full.webm",
            "webm",
            "Incoming title",
        ),
    ] {
        let size = fs::metadata(&path).unwrap().len() as i64;

        connection
            .execute(
                concat!(
                    "INSERT INTO media(id,source_id,relative_path,path_key,original_filename,",
                    "kind,extension,size_bytes,width,height,file_revision,metadata_state,",
                    "metadata_version,last_seen_at,created_at,updated_at,stage_search_key) ",
                    "VALUES(?,?,?,?,?,'video',?,?,?,?,?,'ready',1,1,1,1,?)",
                ),
                rusqlite::params![
                    id,
                    source,
                    filename,
                    filename,
                    filename,
                    extension,
                    size,
                    if id == 1 { 1280 } else { 1920 },
                    1080,
                    disk_sync::revision(&path).unwrap(),
                    name_key(filename),
                ],
            )
            .unwrap();
    }

    connection
        .execute_batch(concat!(
            "UPDATE media SET artist_id=1,favorite=1,naming_order_key='group',",
            "naming_order=3 WHERE id=1;",
            "INSERT INTO media_tags VALUES(1,1);",
            "INSERT INTO media_copyrights VALUES(1,1);",
            "INSERT INTO media_characters VALUES(1,1,1);",
            "INSERT INTO video_metadata(media_id,title,duration_ms,codec) VALUES",
            "(1,'Keep title',1000,'old'),(2,'Incoming title',8000,'new');",
        ))
        .unwrap();

    let paths = Paths {
        config: temp.path().join("settings.json"),
        database,
        logs: temp.path().join("logs"),
        cache: temp.path().join("cache"),
    };

    Fixture {
        temp,
        paths,
        settings: Config {
            library_path: Some(library.to_string_lossy().into_owned()),
            staging_path: Some(stage.to_string_lossy().into_owned()),
            sync_structure: sync,
            ..Default::default()
        },
    }
}

fn pending(fixture: &Fixture) -> Operation {
    let connection = fixture.connection();
    let main = record(&connection, 1).unwrap();
    let incoming = record(&connection, 2).unwrap();

    connection
        .execute(
            concat!(
                "INSERT INTO media_replacements(main_id,stage_id,old_source,old_root,",
                "old_relative,old_revision,new_source,new_root,new_relative,new_revision,",
                "incoming_filename,library_root,backup_root,delete_old) ",
                "VALUES(1,2,1,?,'old.mp4',?,2,?,'full.webm',?,'full.webm',?,?,1)",
            ),
            rusqlite::params![
                main.root_path,
                main.file_revision,
                incoming.root_path,
                incoming.file_revision,
                super::root(&fixture.settings).unwrap(),
                fixture
                    .settings
                    .sync_structure
                    .then(|| fixture.backups().to_string_lossy().into_owned()),
            ],
        )
        .unwrap();

    connection
        .query_row(
            "SELECT * FROM media_replacements ORDER BY id DESC LIMIT 1",
            [],
            Operation::read,
        )
        .unwrap()
}

#[test]
fn replacement_retains_main_annotations_order_and_refreshes_technical_fields() {
    let fixture = fixture(false);
    let mut connection = fixture.connection();
    let before = token(&record(&connection, 1).unwrap());
    let report = begin(
        &mut connection,
        &fixture.settings,
        &fixture.backups(),
        fixture.request(),
    )
    .unwrap();

    assert!(report.old_file_deleted);
    assert!(!fixture.old().exists());
    assert_eq!(
        fs::read(fixture.incoming()).unwrap(),
        b"complete new video contents"
    );

    let row = record(&connection, 1).unwrap();
    assert_ne!(token(&row), before);
    assert_eq!(row.source_id, 2);
    assert_eq!(row.original_filename, "old.mp4");
    assert_eq!(row.extension, "webm");
    assert_eq!(row.width, Some(1920));
    let (favorite, artist, title, duration, order, codec): (
        i64,
        Option<i64>,
        String,
        i64,
        i64,
        String,
    ) = connection
        .query_row(
            concat!(
                "SELECT m.favorite,m.artist_id,v.title,v.duration_ms,m.naming_order,v.codec ",
                "FROM media m JOIN video_metadata v ON v.media_id=m.id WHERE m.id=1",
            ),
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(favorite, 1);
    assert_eq!(artist, Some(1));
    assert_eq!(title, "Keep title");
    assert_eq!(duration, 8000);
    assert_eq!(order, 3);
    assert_eq!(codec, "new");
    let links: i64 = connection
        .query_row(
            concat!(
                "SELECT (SELECT count(*) FROM media_tags WHERE media_id=1)+",
                "(SELECT count(*) FROM media_characters WHERE media_id=1)+",
                "(SELECT count(*) FROM media_copyrights WHERE media_id=1)",
            ),
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(links, 3);
    assert!(record(&connection, 2).is_err());
    assert_eq!(
        candidates(&fixture.paths, &fixture.settings, "video", "", None)
            .unwrap()
            .files
            .len(),
        1
    );

    recover(&mut connection).unwrap();
    let title: String = connection
        .query_row(
            "SELECT title FROM video_metadata WHERE media_id=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(title, "Keep title");
}

#[test]
fn enabled_sync_removes_old_file_and_temporary_backup_after_commit() {
    let fixture = fixture(true);
    let mut connection = fixture.connection();
    let report = begin(
        &mut connection,
        &fixture.settings,
        &fixture.backups(),
        fixture.request(),
    )
    .unwrap();

    assert!(!fixture.old().exists());
    assert!(report.old_file_deleted);
    assert_eq!(fs::read_dir(fixture.backups()).unwrap().count(), 0);
    assert_eq!(
        fs::read(fixture.incoming()).unwrap(),
        b"complete new video contents"
    );
}

#[test]
fn rejects_stale_tokens_settings_kinds_and_changed_bytes_without_retiring_stage() {
    let fixture = fixture(false);
    let mut connection = fixture.connection();

    let mut request = fixture.request();
    request.main_token = "stale".into();
    assert!(
        begin(
            &mut connection,
            &fixture.settings,
            &fixture.backups(),
            request
        )
        .is_err()
    );

    let mut request = fixture.request();
    request.sync_with_disk = true;
    assert!(
        begin(
            &mut connection,
            &fixture.settings,
            &fixture.backups(),
            request
        )
        .is_err()
    );

    let request = fixture.request();
    fs::write(fixture.incoming(), b"changed source").unwrap();
    assert!(
        begin(
            &mut connection,
            &fixture.settings,
            &fixture.backups(),
            request
        )
        .is_err()
    );
    connection
        .execute_batch(
            "DELETE FROM video_metadata WHERE media_id=2; UPDATE media SET kind='image' WHERE id=2",
        )
        .unwrap();
    assert!(
        begin(
            &mut connection,
            &fixture.settings,
            &fixture.backups(),
            fixture.request()
        )
        .is_err()
    );
    assert!(record(&connection, 2).is_ok());
    let count: i64 = connection
        .query_row("SELECT count(*) FROM media_replacements", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(count, 0);
    assert_eq!(fs::read(fixture.old()).unwrap(), b"old partial video");
}

#[test]
fn failed_commit_abandons_intent_and_keeps_originals() {
    let fixture = fixture(true);
    let mut connection = fixture.connection();
    connection
        .execute_batch(concat!(
            "CREATE TRIGGER reject_replacement BEFORE UPDATE OF source_id ON media ",
            "WHEN OLD.id=1 BEGIN SELECT RAISE(ABORT,'test commit failure'); END;",
        ))
        .unwrap();

    assert!(
        begin(
            &mut connection,
            &fixture.settings,
            &fixture.backups(),
            fixture.request()
        )
        .is_err()
    );
    assert!(record(&connection, 2).is_ok());
    assert_eq!(record(&connection, 1).unwrap().source_id, 1);
    assert_eq!(fs::read(fixture.old()).unwrap(), b"old partial video");
    let finished: i64 = connection
        .query_row("SELECT finished FROM media_replacements", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(finished, 1);
}

#[test]
fn recovers_intent_and_existing_backup_without_duplicate_records() {
    for backed_up in [false, true] {
        let fixture = fixture(true);
        let operation = pending(&fixture);
        let mut connection = fixture.connection();

        if backed_up {
            preserve(&operation).unwrap();
        }

        recover(&mut connection).unwrap();
        recover(&mut connection).unwrap();
        assert!(!fixture.old().exists());
        assert!(!backup(&operation).unwrap().exists());
        assert!(record(&connection, 2).is_err());
        assert_eq!(record(&connection, 1).unwrap().source_id, 2);
    }
}

#[test]
fn committed_cleanup_failure_waits_for_adopted_file() {
    let fixture = fixture(true);
    let operation = pending(&fixture);
    let mut connection = fixture.connection();
    let old_time = fs::metadata(fixture.old()).unwrap().modified().unwrap();

    finish(&mut connection, operation.clone()).unwrap();
    // Restore the post-commit cleanup boundary: the transient copy exists with
    // the original revision, and the old file reappears with changed bytes.
    let temporary = backup(&operation).unwrap();
    fs::write(&temporary, b"old partial video").unwrap();
    fs::File::options()
        .write(true)
        .open(&temporary)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(old_time))
        .unwrap();
    fs::write(fixture.old(), b"externally changed old file").unwrap();
    connection
        .execute("UPDATE media_replacements SET finished=0", [])
        .unwrap();

    assert!(recover(&mut connection).is_err());
    assert_eq!(
        fs::read(fixture.old()).unwrap(),
        b"externally changed old file"
    );
    assert_eq!(fs::read(&temporary).unwrap(), b"old partial video");

    fs::remove_file(fixture.old()).unwrap();
    recover(&mut connection).unwrap();
    assert!(!temporary.exists());
    assert!(!fixture.old().exists());
}

#[test]
fn picker_searches_metadata_and_pages_full_main_independent_of_stage() {
    let fixture = fixture(false);

    for search in ["Artist", "Character", "Keep", "Copyright"] {
        assert_eq!(
            candidates(&fixture.paths, &fixture.settings, "video", search, None)
                .unwrap()
                .files
                .len(),
            1,
            "{search}"
        );
    }
    assert!(
        candidates(&fixture.paths, &fixture.settings, "video", "full", None)
            .unwrap()
            .files
            .is_empty()
    );
    assert!(
        candidates(&fixture.paths, &fixture.settings, "image", "", None)
            .unwrap()
            .files
            .is_empty()
    );
    assert!(
        candidates(
            &fixture.paths,
            &fixture.settings,
            "video",
            "Artist; Other",
            None
        )
        .unwrap()
        .files
        .is_empty()
    );

    let connection = fixture.connection();
    for value in 3..=56 {
        let filename = format!("item-{value}.mp4");

        connection
            .execute(
                concat!(
                    "INSERT INTO media(id,source_id,relative_path,path_key,",
                    "original_filename,kind,extension,last_seen_at,created_at,updated_at) ",
                    "VALUES(?,1,?,?,?,'video','mp4',1,1,1)",
                ),
                rusqlite::params![value, filename, filename, filename],
            )
            .unwrap();
    }

    let first = candidates(&fixture.paths, &fixture.settings, "video", "", None).unwrap();
    assert_eq!(first.files.len(), 50);

    let second = candidates(
        &fixture.paths,
        &fixture.settings,
        "video",
        "",
        first.next.as_deref(),
    )
    .unwrap();
    assert_eq!(second.files.len(), 5);
    assert!(second.next.is_none());
}

#[test]
fn source_returns_stage_file_with_preferred_main_and_annotation_flag() {
    let fixture = fixture(false);
    let result = source(&fixture.paths, &fixture.settings, 2, Some(1)).unwrap();

    assert!(result.has_annotations);
    assert!(!result.sync_with_disk);
    assert_eq!(result.file.entry.native_id, Some(2));
    assert_eq!(result.preferred.unwrap().entry.native_id, Some(1));
    assert!(source(&fixture.paths, &fixture.settings, 1, None).is_err());
    assert!(source(&fixture.paths, &fixture.settings, 2, Some(2)).is_err());
}
