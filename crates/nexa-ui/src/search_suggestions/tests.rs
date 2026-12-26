use super::*;

fn record(name: &str, category: Category, copyright: &str) -> Record {
    Record {
        id: 0,
        name: name.into(),
        category,
        copyright: copyright.into(),
        count: 1,
    }
}

#[test]
fn ranks_prefix_excludes_previous_terms_and_preserves_qualified_characters() {
    let records = vec![
        record("Cat", Category::Tag, ""),
        record("Bobcat", Category::Tag, ""),
        record("Cat", Category::Character, "A"),
        record("Cat", Category::Character, "B"),
        record("Cat", Category::Tag, ""),
    ];
    let values = matches("ca", &records);
    assert_eq!(values.len(), 4);
    assert_eq!(values.last().unwrap().name, "Bobcat");
    assert_eq!(matches("CAT; ca", &records).len(), 1);
    assert!(matches("Cat; ", &records).is_empty());
}

#[test]
fn caps_matches_and_replaces_only_final_term() {
    let records: Vec<_> = (0..40)
        .map(|i| record(&format!("tag {i}"), Category::Tag, ""))
        .collect();
    assert_eq!(matches("tag", &records).len(), 30);
    assert_eq!(choose(" Artist ; ; par", "Character"), "Artist; Character");
    assert_eq!(choose("partial", "Tag"), "Tag");
}

#[test]
fn keyboard_navigation_wraps_and_handles_empty_results() {
    assert_eq!(next_index(None, 3, false), Some(2));
    assert_eq!(next_index(None, 3, true), Some(0));
    assert_eq!(next_index(Some(2), 3, true), Some(0));
    assert_eq!(next_index(Some(0), 3, false), Some(2));
    assert_eq!(next_index(None, 0, true), None);
}

#[test]
fn library_draft_does_not_filter_until_committed() {
    use nexa_catalog::catalog::{self, BrowseFilter};

    let entries = catalog::demo_entries();
    let mut state = Suggestions::default();
    let draft = "nonexistent search value";
    let browse =
        |query: &str| catalog::browse_with_counts(&entries, query, BrowseFilter::default());

    assert_eq!(browse(&state.applied).0.len(), entries.len());
    state.applied = draft.into();
    assert!(browse(&state.applied).0.is_empty());
    assert_eq!(state.applied, draft);
    state.applied.clear();
    assert_eq!(browse(&state.applied).0.len(), entries.len());
}

#[test]
fn typed_terms_are_added_once_to_the_applied_filters() {
    assert_eq!(super::append("City", "night; CITY ;"), "City; night");
    assert_eq!(super::append("", "  "), "");
}

#[test]
fn qualified_character_suggestions_apply_their_copyright() {
    let records = vec![
        record("alice", Category::Character, "test1"),
        record("alice", Category::Character, "test2"),
        record("alice", Category::Tag, ""),
    ];
    let alice: Vec<_> = matches("ali", &records).iter().map(label).collect();
    assert_eq!(alice, ["alice", "alice (test1)", "alice (test2)"]);
    assert_eq!(choose("ali", "alice (test2)"), "alice (test2)");
    let remaining: Vec<_> = matches("alice (test2); ali", &records)
        .iter()
        .map(label)
        .collect();
    assert_eq!(remaining, ["alice", "alice (test1)"]);
}

#[test]
fn character_links_search_by_name_and_copyright() {
    let mut entry = nexa_catalog::catalog::demo_entries().remove(0);
    entry.characters = "Alice, Bob".into();
    entry.details.character_copyrights = vec![
        ("Alice".into(), "Test2".into()),
        ("Bob".into(), String::new()),
    ];

    assert_eq!(
        character_links(&entry),
        [
            ("Alice".to_owned(), "Alice (Test2)".to_owned()),
            ("Bob".to_owned(), "Bob".to_owned()),
        ]
    );

    entry.details.character_copyrights.clear();

    assert_eq!(
        character_links(&entry),
        [
            ("Alice".to_owned(), "Alice".to_owned()),
            ("Bob".to_owned(), "Bob".to_owned()),
        ]
    );
}

#[test]
fn a_leading_hyphen_stays_on_the_suggestion_it_excludes() {
    let tag = |name: &str| record(name, Category::Tag, "");
    let records = [tag("rain"), tag("-dash")];

    assert_eq!(choose_term("sky; -ra", "rain", &records), "sky; -rain");
    // A name spelled with a hyphen is chosen as it is.
    assert_eq!(choose_term("-da", "-dash", &records), "-dash");
    assert_eq!(matches("-rai", &records).len(), 1);
}
