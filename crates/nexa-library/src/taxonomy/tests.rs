use super::*;

fn fixture() -> (Catalog, Vec<Entry>, Vec<Entry>) {
    let main: Vec<_> = nexa_catalog::catalog::demo_entries()
        .into_iter()
        .take(12)
        .collect();
    let incoming = nexa_catalog::catalog::incoming_demo_entries();
    let mut catalog = Catalog::default();
    catalog.refresh(main.iter().chain(incoming.iter()));

    (catalog, main, incoming)
}

fn find(catalog: &Catalog, category: Category, name: &str) -> i64 {
    catalog
        .records
        .iter()
        .find(|r| r.category == category && r.name == name)
        .unwrap()
        .id
}

#[test]
fn rename_updates_both_workspaces_and_rejects_collisions_without_changes() {
    let (mut catalog, mut main, mut incoming) = fixture();
    incoming[0].tags = main[0].tags.clone();
    catalog.refresh(main.iter().chain(incoming.iter()));
    let old = main[0].tags[0].clone();
    let id = find(&catalog, Category::Tag, &old);
    catalog
        .apply(id, Some(("  Новое имя  ", "")), &mut main, &mut incoming)
        .unwrap();
    assert!(main[0].tags.contains(&"Новое имя".into()));
    assert!(incoming[0].tags.contains(&"Новое имя".into()));
    let other = catalog
        .records
        .iter()
        .find(|r| r.category == Category::Tag && r.id != id)
        .unwrap()
        .name
        .clone();
    assert!(
        catalog
            .apply(
                id,
                Some((&other.to_uppercase(), "")),
                &mut main,
                &mut incoming
            )
            .is_err()
    );
    assert!(
        catalog
            .apply(id, Some(("bad\nname", "")), &mut main, &mut incoming)
            .is_err()
    );
    assert!(main[0].tags.contains(&"Новое имя".into()));
}

#[test]
fn character_reassignment_keeps_other_qualified_identity_and_remaining_copyright() {
    let (mut catalog, mut main, mut incoming) = fixture();
    main[0].details.character_copyrights = vec![
        ("Alice".into(), "Wonderland".into()),
        ("Bob".into(), "Wonderland".into()),
    ];
    main[1].details.character_copyrights = vec![("Alice".into(), "Lunar Tales".into())];
    catalog.refresh(main.iter().chain(incoming.iter()));
    let id = catalog
        .records
        .iter()
        .find(|r| {
            r.category == Category::Character && r.name == "Alice" && r.copyright == "Wonderland"
        })
        .unwrap()
        .id;
    catalog
        .apply(
            id,
            Some(("Alicia", "Lunar Tales")),
            &mut main,
            &mut incoming,
        )
        .unwrap();
    assert!(
        main[0]
            .details
            .character_copyrights
            .contains(&("Alicia".into(), "Lunar Tales".into()))
    );
    assert!(main[0].details.copyrights.contains(&"Wonderland".into()));
    assert!(
        main[1]
            .details
            .character_copyrights
            .contains(&("Alice".into(), "Lunar Tales".into()))
    );
    assert!(
        catalog
            .apply(id, Some(("Alice", "Lunar Tales")), &mut main, &mut incoming)
            .is_err()
    );
}

#[test]
fn deleting_tag_and_character_does_not_queue_files() {
    let (mut catalog, mut main, mut incoming) = fixture();
    let tag = main[0].tags[0].clone();
    let id = find(&catalog, Category::Tag, &tag);
    assert_eq!(
        catalog.apply(id, None, &mut main, &mut incoming).unwrap(),
        0
    );
    assert!(main.iter().all(|r| !r.tags.contains(&tag)));
    let character = catalog
        .records
        .iter()
        .find(|r| r.category == Category::Character)
        .unwrap()
        .clone();
    assert_eq!(
        catalog
            .apply(character.id, None, &mut main, &mut incoming)
            .unwrap(),
        0
    );
    assert_eq!(main.len(), 12);
    assert_eq!(incoming.len(), 96);
}

#[test]
fn deleting_copyright_queues_only_affected_main_and_removes_its_characters() {
    let (mut catalog, mut main, mut incoming) = fixture();
    let name = main[0].details.copyrights[0].clone();
    let expected = main
        .iter()
        .filter(|r| r.details.copyrights.contains(&name))
        .count();
    let paths: Vec<_> = main
        .iter()
        .chain(incoming.iter())
        .map(|r| r.path.clone())
        .collect();
    let id = find(&catalog, Category::Copyright, &name);
    assert_eq!(
        catalog.apply(id, None, &mut main, &mut incoming).unwrap(),
        expected
    );
    assert_eq!(main.len(), 12 - expected);
    assert_eq!(incoming.len(), 96 + expected);
    assert!(main.iter().chain(incoming.iter()).all(|r| {
        !r.details.copyrights.contains(&name)
            && r.details
                .character_copyrights
                .iter()
                .all(|(_, c)| c != &name)
    }));
    assert!(catalog.records.iter().all(|r| r.copyright != name));
    let mut after: Vec<_> = main
        .iter()
        .chain(incoming.iter())
        .map(|r| r.path.clone())
        .collect();
    let mut paths = paths;
    paths.sort();
    after.sort();
    assert_eq!(paths, after);
}

#[test]
fn filters_rank_prefix_and_preserve_unused_entries() {
    let (mut catalog, mut main, incoming) = fixture();
    catalog.records.push(Record {
        id: 9999,
        category: Category::Tag,
        name: "Unused".into(),
        copyright: String::new(),
        count: 0,
    });
    main.clear();
    catalog.refresh(main.iter().chain(incoming.iter()));
    assert!(
        catalog
            .filtered(Category::Tag, "UNU", Some(0), false)
            .contains(&9999)
    );
    assert!(
        catalog
            .filtered(Category::Tag, "UNU", Some(1), false)
            .is_empty()
    );
    catalog.records.push(Record {
        id: 10000,
        category: Category::Character,
        name: "Alice".into(),
        copyright: "Other".into(),
        count: 0,
    });
    assert!(catalog.repeated().contains(&naming::name_key("Alice")));
    let ids = catalog.filtered(Category::Character, "ali", None, true);
    assert!(ids.contains(&10000));
    assert!(
        ids.iter()
            .all(|id| catalog.records.iter().find(|r| r.id == *id).unwrap().name == "Alice")
    );
}

#[test]
fn copyright_rename_updates_qualified_records_and_artist_deletion_preserves_paths() {
    let (mut catalog, mut main, mut incoming) = fixture();
    let id = find(&catalog, Category::Copyright, "Wonderland");
    catalog
        .apply(id, Some(("New World", "")), &mut main, &mut incoming)
        .unwrap();
    assert!(catalog.records.iter().all(|r| r.copyright != "Wonderland"));
    assert!(
        main[0]
            .details
            .character_copyrights
            .iter()
            .all(|(_, copyright)| copyright == "New World")
    );
    let artist = main[0].details.artist.clone().unwrap();
    let path = main[0].path.clone();
    let id = find(&catalog, Category::Artist, &artist);
    let expected = main
        .iter()
        .filter(|r| r.details.artist.as_deref() == Some(&artist))
        .count();
    assert_eq!(
        catalog.apply(id, None, &mut main, &mut incoming).unwrap(),
        expected
    );
    assert!(
        incoming
            .iter()
            .any(|r| r.path == path && r.details.artist.is_none())
    );
}

#[test]
fn moving_last_character_removes_previous_copyright_and_updates_session_image_title() {
    let (mut catalog, mut main, mut incoming) = fixture();
    let id = catalog
        .records
        .iter()
        .find(|r| {
            r.category == Category::Character && r.name == "Alice" && r.copyright == "Wonderland"
        })
        .unwrap()
        .id;
    catalog
        .apply(
            id,
            Some(("Alicia", "Lunar Tales")),
            &mut main,
            &mut incoming,
        )
        .unwrap();
    assert_eq!(main[0].characters, "Alicia");
    assert_eq!(main[0].title, "Alicia");
    assert_eq!(main[0].details.copyrights, vec!["Lunar Tales"]);
    assert_eq!(main[1].characters, "Alicia, Bob");
    assert!(main[1].details.copyrights.contains(&"Wonderland".into()));
}

fn native_paths(database: std::path::PathBuf) -> nexa_platform::config::Paths {
    nexa_platform::config::Paths {
        config: database.with_file_name("settings.json"),
        logs: database.with_file_name("logs"),
        cache: database.with_file_name("cache"),
        database,
    }
}

fn native_fixture(database: &std::path::Path) {
    let connection = rusqlite::Connection::open(database).unwrap();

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

    connection
        .execute_batch(concat!(
            "PRAGMA foreign_keys=ON;",
            "INSERT INTO sources(id,kind,root_path,path_key,created_at)",
            "VALUES(1,'library','C:\\Library','C:\\Library',0);",
            "INSERT INTO sources(id,kind,root_path,path_key,created_at)",
            "VALUES(2,'stage','C:\\Stage','C:\\Stage',0);",
            "INSERT INTO copyrights(id,name,name_key) VALUES",
            "(1,'Wonderland','wonderland'),(2,'Lunar Tales','lunar tales');",
            "INSERT INTO artists(id,name,name_key) VALUES(1,'Aster','aster');",
            "INSERT INTO tags(id,name,name_key) VALUES",
            "(1,'Shared','shared'),(2,'Unused','unused');",
            "INSERT INTO characters(id,copyright_id,name,name_key) VALUES",
            "(1,1,'Alice','alice'),(2,1,'Bob','bob'),(3,2,'Alice','alice');",
            "INSERT INTO media(id,source_id,artist_id,relative_path,original_filename,path_key,",
            "kind,extension,availability,last_seen_at,created_at,updated_at)",
            "VALUES(1,1,1,'first.jpg','first.jpg','first.jpg','image','jpg','present',0,0,0);",
            "INSERT INTO media(id,source_id,relative_path,original_filename,path_key,",
            "kind,extension,availability,last_seen_at,created_at,updated_at)",
            "VALUES(2,2,'second.jpg','second.jpg','second.jpg','image','jpg','present',0,0,0);",
            "INSERT INTO media_copyrights(media_id,copyright_id) VALUES(1,1),(1,2),(2,1);",
            "INSERT INTO media_characters(media_id,character_id,copyright_id) VALUES",
            "(1,1,1),(1,2,1),(2,1,1);",
            "INSERT INTO media_tags(media_id,tag_id) VALUES(1,1);",
        ))
        .unwrap();
}

fn native_record(catalog: &Catalog, category: Category, name: &str) -> Record {
    catalog
        .records
        .iter()
        .find(|record| record.category == category && record.name == name)
        .unwrap()
        .clone()
}

#[test]
fn native_catalog_includes_unused_entries_and_renames_by_stable_id() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    native_fixture(&database);
    let paths = native_paths(database.clone());
    let catalog = super::native::load(&paths).unwrap();

    assert_eq!(
        native_record(&catalog, Category::Copyright, "Wonderland").count,
        2
    );
    assert_eq!(native_record(&catalog, Category::Artist, "Aster").count, 1);
    assert_eq!(native_record(&catalog, Category::Tag, "Shared").count, 1);
    assert_eq!(native_record(&catalog, Category::Tag, "Unused").count, 0);
    let character = native_record(&catalog, Category::Character, "Alice");
    assert_eq!(character.copyright, "Wonderland");
    assert_eq!(character.count, 2);

    super::native::rename(&paths, Category::Tag, 1, "  Common  ").unwrap();

    let connection = rusqlite::Connection::open(&database).unwrap();
    let (name, key): (String, String) = connection
        .query_row("SELECT name,name_key FROM tags WHERE id=1", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    assert_eq!(name, "Common");
    assert_eq!(key, nexa_util::naming::name_key("Common"));

    assert!(super::native::rename(&paths, Category::Tag, 2, "common").is_err());
    assert!(super::native::rename(&paths, Category::Tag, 1, "bad\nname").is_err());
    assert!(super::native::rename(&paths, Category::Tag, 99, "Other").is_err());
}

#[test]
fn native_character_reassignment_preserves_files_and_cleans_previous_copyrights() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    native_fixture(&database);
    let paths = native_paths(database.clone());

    assert!(
        super::native::update_character(&paths, 1, "Alice", 2).is_err(),
        "same name in the target copyright must be rejected"
    );

    assert_eq!(
        super::native::update_character(&paths, 1, "Alicia", 2).unwrap(),
        2
    );

    let connection = rusqlite::Connection::open(&database).unwrap();
    let character: (String, i64) = connection
        .query_row(
            "SELECT name,copyright_id FROM characters WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(character, ("Alicia".into(), 2));

    let links: Vec<(i64, i64)> = connection
        .prepare("SELECT media_id,copyright_id FROM media_characters WHERE character_id=1 ORDER BY media_id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(links, vec![(1, 2), (2, 2)]);

    let first_copyrights: Vec<i64> = connection
        .prepare("SELECT copyright_id FROM media_copyrights WHERE media_id=1 ORDER BY copyright_id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(first_copyrights, vec![1, 2]);
    let second_copyrights: Vec<i64> = connection
        .prepare("SELECT copyright_id FROM media_copyrights WHERE media_id=2 ORDER BY copyright_id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(second_copyrights, vec![2]);

    let catalog = super::native::load(&paths).unwrap();
    assert_eq!(
        native_record(&catalog, Category::Character, "Alicia").count,
        2
    );
    assert!(catalog.records.iter().all(|record| {
        record.category != Category::Character
            || record.name != "Alice"
            || record.copyright != "Wonderland"
    }));
}

#[test]
fn native_copyright_deletion_queues_files_and_removes_its_characters() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    native_fixture(&database);
    let paths = native_paths(database.clone());

    assert_eq!(
        super::native::delete(&paths, Category::Copyright, 1).unwrap(),
        2
    );

    let connection = rusqlite::Connection::open(&database).unwrap();
    let media: Vec<(i64, i64, Option<String>)> = connection
        .prepare("SELECT id,needs_distribution,relative_path FROM media ORDER BY id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(media.len(), 2);
    assert!(media.iter().all(|(_, distribution, _)| *distribution == 1));
    assert_eq!(media[0].2.as_deref(), Some("first.jpg"));
    assert_eq!(media[1].2.as_deref(), Some("second.jpg"));

    let copyright_links: i64 = connection
        .query_row(
            "SELECT count(*) FROM media_copyrights WHERE copyright_id=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(copyright_links, 0);
    let characters: i64 = connection
        .query_row(
            "SELECT count(*) FROM characters WHERE copyright_id=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(characters, 0);
    let stale_links: i64 = connection
        .query_row(
            "SELECT count(*) FROM media_characters WHERE copyright_id=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stale_links, 0);
}

#[test]
fn native_artist_and_tag_deletion_keep_files_and_skip_redistribution_for_tags() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    native_fixture(&database);
    let paths = native_paths(database.clone());

    assert_eq!(
        super::native::delete(&paths, Category::Artist, 1).unwrap(),
        1
    );
    assert_eq!(super::native::delete(&paths, Category::Tag, 1).unwrap(), 0);

    let connection = rusqlite::Connection::open(&database).unwrap();
    let (artist, distribution, path): (Option<i64>, i64, String) = connection
        .query_row(
            "SELECT artist_id,needs_distribution,relative_path FROM media WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(artist, None);
    assert_eq!(distribution, 1);
    assert_eq!(path, "first.jpg");
    let tag_links: i64 = connection
        .query_row("SELECT count(*) FROM media_tags", [], |row| row.get(0))
        .unwrap();
    assert_eq!(tag_links, 0);
    assert_eq!(super::native::delete(&paths, Category::Tag, 1).unwrap(), 0);
}

#[test]
fn record_lookup_keeps_categories_apart_when_native_ids_overlap() {
    let record = |id, category, name: &str| Record {
        id,
        category,
        name: name.into(),
        copyright: String::new(),
        count: 0,
    };
    // Active-mode dictionary tables number their rows independently.
    let catalog = Catalog::native(vec![
        record(1, Category::Character, "Alice"),
        record(1, Category::Artist, "Bob"),
        record(1, Category::Copyright, "Series"),
        record(1, Category::Tag, "solo"),
    ]);

    for (category, name) in [
        (Category::Artist, "Bob"),
        (Category::Character, "Alice"),
        (Category::Copyright, "Series"),
        (Category::Tag, "solo"),
    ] {
        assert_eq!(catalog.record(category, 1).unwrap().name, name);
    }
}

#[test]
fn character_filter_matches_the_copyright_qualified_label() {
    let (mut catalog, _, _) = fixture();
    catalog.records.clear();
    for (id, copyright) in [(1, "Test1"), (2, "Test2")] {
        catalog.records.push(Record {
            id,
            category: Category::Character,
            name: "Alice".into(),
            copyright: copyright.into(),
            count: 1,
        });
    }

    assert_eq!(
        catalog.filtered(Category::Character, "alice (test2)", None, false),
        [2]
    );
    assert_eq!(
        catalog
            .filtered(Category::Character, "alice", None, false)
            .len(),
        2
    );
}

fn linked_names(database: &std::path::Path, sql: &str) -> Vec<i64> {
    let connection = rusqlite::Connection::open(database).unwrap();
    let mut statement = connection.prepare(sql).unwrap();

    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn native_merge_keeps_every_file_link_once() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    native_fixture(&database);
    let paths = native_paths(database.clone());

    super::native::merge(&paths, Category::Tag, 1, 2).unwrap();
    super::native::merge(&paths, Category::Copyright, 1, 2).unwrap();

    assert_eq!(
        linked_names(&database, "SELECT media_id FROM media_tags WHERE tag_id=2"),
        [1]
    );
    assert_eq!(
        linked_names(
            &database,
            "SELECT media_id FROM media_copyrights WHERE copyright_id=2 ORDER BY 1"
        ),
        [1, 2]
    );
    // Both "Alice" rows became one, and "Bob" moved with the copyright.
    assert_eq!(
        linked_names(
            &database,
            "SELECT media_id FROM media_characters WHERE character_id=3 ORDER BY 1"
        ),
        [1, 2]
    );
    assert_eq!(
        linked_names(&database, "SELECT id FROM characters ORDER BY 1"),
        [2, 3]
    );
    assert_eq!(
        super::native::linked_files(&paths, Category::Copyright, 2, 6)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn native_merge_rejects_invalid_targets_without_changes() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    native_fixture(&database);
    let paths = native_paths(database.clone());

    assert!(super::native::merge(&paths, Category::Tag, 1, 1).is_err());
    assert!(super::native::merge(&paths, Category::Tag, 1, 99).is_err());
    assert!(super::native::merge(&paths, Category::Character, 1, 3).is_err());
    assert_eq!(
        linked_names(&database, "SELECT id FROM characters ORDER BY 1"),
        [1, 2, 3]
    );
}

#[test]
fn native_merge_rolls_back_as_a_whole_when_the_source_cannot_be_removed() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("vault.db");
    native_fixture(&database);
    rusqlite::Connection::open(&database)
        .unwrap()
        .execute_batch(concat!(
            "CREATE TRIGGER block_tag_delete BEFORE DELETE ON tags ",
            "BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
        ))
        .unwrap();
    let paths = native_paths(database.clone());
    let before_target = linked_names(&database, "SELECT media_id FROM media_tags WHERE tag_id=2");
    let before_source = linked_names(&database, "SELECT media_id FROM media_tags WHERE tag_id=1");

    assert!(super::native::merge(&paths, Category::Tag, 1, 2).is_err());

    assert_eq!(
        linked_names(&database, "SELECT media_id FROM media_tags WHERE tag_id=2"),
        before_target
    );
    assert_eq!(
        linked_names(&database, "SELECT media_id FROM media_tags WHERE tag_id=1"),
        before_source
    );
    assert_eq!(
        linked_names(&database, "SELECT id FROM tags ORDER BY 1"),
        [1, 2]
    );
}
