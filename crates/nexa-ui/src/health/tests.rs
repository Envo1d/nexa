use super::Health;

#[test]
fn repairs_only_selected_category_and_preserves_remaining_counts() {
    let mut health = Health::new();
    health.choose(2);
    health.repair();
    assert_eq!(health.remaining, [true, true, false, true]);
    health.choose(0);
    assert!(!health.proposal);
    assert!(health.message.is_none());
    assert!(!health.remaining[2]);
}

#[test]
fn changing_category_discards_relink_confirmation() {
    let mut health = Health::new();
    health.proposal = true;
    health.confirmed = true;
    health.choose(1);
    assert!(!health.proposal);
    assert!(!health.confirmed);
    assert_eq!(health.remaining, [true; 4]);
}

#[test]
fn missing_file_repair_requires_both_proposal_and_confirmation() {
    let mut health = Health::new();
    health.category = 0;
    health.repair();
    assert!(health.remaining[0]);
    health.confirmed = true;
    health.repair();
    assert!(health.remaining[0]);
    health.proposal = true;
    health.confirmed = false;
    health.repair();
    assert!(health.remaining[0]);
    health.confirmed = true;
    health.repair();
    assert!(!health.remaining[0]);
    assert!(!health.can_repair());
    assert!(!health.proposal);
    assert!(!health.confirmed);
}

#[test]
fn metadata_save_resolves_only_metadata_problem_and_keeps_session_values() {
    let mut health = Health::new();
    health.metadata_entry.title = "Updated title".into();
    health.metadata_saved();
    assert_eq!(health.remaining, [true, true, true, false]);
    assert_eq!(health.metadata_entry.title, "Updated title");
    health.choose(2);
    assert_eq!(health.metadata_entry.title, "Updated title");
    assert!(!health.remaining[3]);
}

fn issue(key: &str, media_id: Option<i64>, technical: bool) -> nexa_library::health::Issue {
    nexa_library::health::Issue {
        key: key.into(),
        media_id,
        path: format!("{key}.mp4"),
        kind: "video".into(),
        reason: "technical".into(),
        technical,
        collection: "library".into(),
    }
}

fn page_of_three() -> super::Native {
    let mut native = super::Native::default();
    native.page.issues = vec![
        issue("a", Some(1), true),
        issue("b", Some(2), true),
        issue("c", None, true),
        issue("d", Some(4), false),
    ];

    native
}

#[test]
fn select_all_ticks_only_rows_that_can_be_read_again() {
    let mut native = page_of_three();

    native.toggle_all_checked();

    assert_eq!(native.checked.len(), 2);
    assert_eq!(native.rereadable_checked(), [1, 2]);
}

#[test]
fn select_all_clears_when_everything_is_already_ticked() {
    let mut native = page_of_three();
    native.toggle_all_checked();

    native.toggle_all_checked();

    assert!(native.checked.is_empty());
    assert!(native.rereadable_checked().is_empty());
}

#[test]
fn single_tick_toggles_one_row_and_feeds_the_batch() {
    let mut native = page_of_three();

    native.toggle_checked("b");
    assert_eq!(native.rereadable_checked(), [2]);

    native.toggle_checked("b");
    assert!(native.rereadable_checked().is_empty());
}

#[test]
fn rows_without_a_catalog_id_or_technical_flag_never_enter_the_batch() {
    let mut native = page_of_three();
    native.checked.extend(["c".to_owned(), "d".to_owned()]);

    assert!(native.rereadable_checked().is_empty());
}
