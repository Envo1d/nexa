use rusqlite::Connection;

use super::{Character, Metadata, delete, list, save};
use nexa_platform::config::Paths;

fn paths(database: std::path::PathBuf) -> Paths {
    Paths {
        config: database.with_file_name("settings.json"),
        logs: database.with_file_name("logs"),
        cache: database.with_file_name("cache"),
        database,
    }
}

fn database(directory: &std::path::Path) -> std::path::PathBuf {
    let database = directory.join("vault.db");
    let connection = Connection::open(&database).unwrap();
    for migration in [
        include_str!("../../../nexa-catalog/migrations/0001_init.sql"),
        include_str!("../../../nexa-catalog/migrations/0008_metadata_presets.sql"),
    ] {
        connection.execute_batch(migration).unwrap();
    }

    database
}

fn metadata() -> Metadata {
    Metadata {
        artist: "Aster".into(),
        copyrights: vec!["Wonderland".into()],
        characters: vec![Character {
            name: "Alice".into(),
            copyright: "Wonderland".into(),
        }],
        tags: vec!["Tag".into()],
    }
}

#[test]
fn presets_round_trip_and_sort_by_name() {
    let directory = tempfile::tempdir().unwrap();
    let paths = paths(database(directory.path()));

    let second = save(&paths, None, "Zeta", metadata()).unwrap();
    let first = save(&paths, None, "alpha", metadata()).unwrap();
    let presets = list(&paths).unwrap();

    assert_eq!(
        presets
            .iter()
            .map(|preset| preset.name.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "Zeta"]
    );
    assert_eq!(presets[0].id, first.id);
    assert_eq!(presets[1].id, second.id);
    assert_eq!(presets[0].metadata, metadata());
}

#[test]
fn preset_updates_reuse_the_row_and_reject_duplicate_names() {
    let directory = tempfile::tempdir().unwrap();
    let paths = paths(database(directory.path()));
    let preset = save(&paths, None, "Set", metadata()).unwrap();

    let mut changed = metadata();
    changed.tags = vec!["Other".into()];
    let updated = save(&paths, Some(preset.id), "Renamed", changed).unwrap();

    assert_eq!(updated.id, preset.id);
    assert_eq!(list(&paths).unwrap().len(), 1);
    assert!(save(&paths, None, "renamed", metadata()).is_err());
}

#[test]
fn presets_require_qualified_characters_and_valid_names() {
    let directory = tempfile::tempdir().unwrap();
    let paths = paths(database(directory.path()));
    let mut orphan = metadata();
    orphan.copyrights.clear();

    assert!(save(&paths, None, "Set", orphan).is_err());
    assert!(save(&paths, None, &"Я".repeat(257), metadata()).is_err());
    assert!(save(&paths, None, "  ", metadata()).is_err());
}

#[test]
fn deleting_a_missing_preset_reports_failure() {
    let directory = tempfile::tempdir().unwrap();
    let paths = paths(database(directory.path()));

    assert!(delete(&paths, 99).is_err());
}
