use std::{fs, path::Path};

use rusqlite::Connection;

use super::*;
use nexa_platform::config::Paths;

struct Fixture {
    _temp: tempfile::TempDir,
    paths: Paths,
    original: PathBuf,
}

impl Fixture {
    fn connection(&self) -> Connection {
        Connection::open(&self.paths.database).unwrap()
    }

    /// Registers a job and stands in for the encoder.
    fn encoded(&self) -> Job {
        let source = sources(&self.paths, &[1]).unwrap().remove(0);
        let job = begin(&self.paths, &source, "mp4", "AV1").unwrap();
        fs::write(&job.partial, b"small").unwrap();
        let output = Output {
            width: 1920,
            height: 1080,
            fps: Some((30, 1)),
            duration_ms: 1_000,
            codec: "AV1".into(),
            ..Output::default()
        };

        complete(&self.paths, 1, output).unwrap()
    }

    fn row(&self, id: i64) -> (String, i64, bool, String) {
        self.connection()
            .query_row(
                concat!(
                    "SELECT m.relative_path,m.size_bytes,m.favorite,v.title FROM media m ",
                    "JOIN video_metadata v ON v.media_id=m.id WHERE m.id=?1",
                ),
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap()
    }
}

/// Stands in for the Recycle Bin.
fn delete(path: &Path) -> Result<(), String> {
    fs::remove_file(path).map_err(|error| error.to_string())
}

fn refuse(_path: &Path) -> Result<(), String> {
    Err("the Recycle Bin refused".into())
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let library = temp.path().join("Library");
    fs::create_dir(&library).unwrap();
    let original = library.join("clip.mkv");
    fs::write(&original, b"a large original video").unwrap();

    let database = temp.path().join("db/vault.db");
    fs::create_dir_all(database.parent().unwrap()).unwrap();
    let paths = Paths {
        config: temp.path().join("config.json"),
        database,
        logs: temp.path().join("logs"),
        cache: temp.path().join("cache"),
    };
    nexa_catalog::database::prepare(&paths.database).unwrap();

    let connection = Connection::open(&paths.database).unwrap();
    connection
        .execute(
            concat!(
                "INSERT INTO sources(id,kind,root_path,path_key,created_at) ",
                "VALUES(1,'library',?1,?1,1)",
            ),
            [library.to_str().unwrap()],
        )
        .unwrap();
    connection
        .execute(
            concat!(
                "INSERT INTO media(id,source_id,relative_path,original_filename,path_key,kind,",
                "extension,size_bytes,width,height,file_revision,favorite,last_seen_at,",
                "created_at,updated_at) VALUES(1,1,'clip.mkv','clip.mkv','clip.mkv','video',",
                "'mkv',22,1920,1080,?1,1,1,1,1)",
            ),
            [disk_sync::revision(&original).unwrap()],
        )
        .unwrap();
    connection
        .execute_batch(concat!(
            "INSERT INTO video_metadata(media_id,title,duration_ms) VALUES(1,'Keep',1000);",
            "INSERT INTO tags VALUES(1,'Tag','tag');",
            "INSERT INTO media_tags(media_id,tag_id) VALUES(1,1);",
        ))
        .unwrap();

    Fixture {
        _temp: temp,
        paths,
        original,
    }
}

#[test]
fn replacing_recycles_the_original_and_keeps_the_record() {
    let fixture = fixture();
    let job = fixture.encoded();
    assert!(fixture.original.is_file() && job.result.is_file());

    decide(&fixture.paths, 1, true, delete).unwrap();

    let target = fixture.original.with_file_name("clip.mp4");
    assert_eq!(fs::read(&target).unwrap(), b"small");
    assert!(!fixture.original.exists() && !job.result.exists());
    assert_eq!(fixture.row(1), ("clip.mp4".into(), 5, true, "Keep".into()));
    assert!(jobs(&fixture.paths).is_empty());
}

#[test]
fn keeping_both_adds_a_numbered_copy_of_the_metadata() {
    let fixture = fixture();
    fixture.encoded();
    let occupied = fixture.original.with_file_name("clip (AV1).mp4");
    fs::write(&occupied, b"someone else").unwrap();

    decide(&fixture.paths, 1, false, delete).unwrap();

    assert_eq!(fs::read(&occupied).unwrap(), b"someone else");
    assert!(fixture.original.is_file());
    assert_eq!(
        fixture.row(2),
        ("clip (AV1 2).mp4".into(), 5, true, "Keep".into())
    );
    let tags: i64 = fixture
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM media_tags WHERE media_id=2",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tags, 1);
}

#[test]
fn a_changed_original_is_never_replaced() {
    let fixture = fixture();
    let job = fixture.encoded();
    fs::write(&fixture.original, b"edited after the encode").unwrap();

    assert!(decide(&fixture.paths, 1, true, delete).is_err());

    assert!(fixture.original.is_file() && job.result.is_file());
    assert_eq!(jobs(&fixture.paths)[0].state, State::Ready);
}

#[test]
fn a_refused_recycle_leaves_the_result_for_review() {
    let fixture = fixture();
    let job = fixture.encoded();

    assert!(decide(&fixture.paths, 1, true, refuse).is_err());

    assert!(fixture.original.is_file() && job.result.is_file());
    assert_eq!(jobs(&fixture.paths)[0].state, State::Ready);
}

#[test]
fn deleting_the_result_keeps_the_original() {
    let fixture = fixture();
    let job = fixture.encoded();

    discard_with(&fixture.paths, 1, delete).unwrap();

    assert!(fixture.original.is_file() && !job.result.exists());
    assert!(jobs(&fixture.paths).is_empty());
}

#[test]
fn recovery_removes_partial_output_and_finishes_a_replacement() {
    let interrupted = fixture();
    let source = sources(&interrupted.paths, &[1]).unwrap().remove(0);
    let job = begin(&interrupted.paths, &source, "mp4", "AV1").unwrap();
    fs::write(&job.partial, b"half").unwrap();

    assert!(recover_with(&interrupted.paths, delete).unwrap().is_empty());
    assert!(!job.partial.exists() && interrupted.original.is_file());

    let decided = fixture();
    let mut job = decided.encoded();
    let target = decided.original.with_file_name("clip.mp4");
    job.state = State::Replacing {
        target: target.clone(),
    };
    write(&decided.paths, &[job]).unwrap();

    assert!(recover_with(&decided.paths, delete).unwrap().is_empty());
    assert!(target.is_file() && !decided.original.exists());
    assert_eq!(decided.row(1).0, "clip.mp4");
}

#[test]
fn a_file_has_one_job_and_working_names_are_not_media() {
    let fixture = fixture();
    let source = sources(&fixture.paths, &[1]).unwrap().remove(0);
    let job = begin(&fixture.paths, &source, "mp4", "AV1").unwrap();

    assert!(begin(&fixture.paths, &source, "mp4", "AV1").is_err());
    for path in [&job.partial, &job.result] {
        let extension = path.extension().unwrap().to_str().unwrap();
        assert!(
            indexing::kind_for_extension(extension).is_none(),
            "{extension}"
        );
    }
}
