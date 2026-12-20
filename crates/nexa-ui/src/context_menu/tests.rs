use super::{Command, CompareChoice, CompressChoice, items, key_command};

#[test]
fn compare_key_works_in_both_keyboard_layouts() {
    assert!(matches!(key_command("c"), Some(Command::Compare)));
    assert!(matches!(key_command("с"), Some(Command::Compare)));
    assert!(matches!(key_command("а"), Some(Command::Favorite)));
    assert!(key_command("q").is_none());
}

#[test]
fn offers_compare_only_when_it_can_run() {
    let has_compare = |choice| {
        items(false, true, 3, choice, false, CompressChoice::Hidden)
            .iter()
            .any(|item| matches!(item.command, Command::Compare))
    };

    assert!(!has_compare(CompareChoice::Hidden));
    assert!(has_compare(CompareChoice::Pin));
}

#[test]
fn offers_file_details_for_a_single_file_only() {
    let has_details = |count| {
        items(
            false,
            true,
            count,
            CompareChoice::Hidden,
            false,
            CompressChoice::Hidden,
        )
        .iter()
        .any(|item| matches!(item.command, Command::Details))
    };

    assert!(has_details(1));
    assert!(!has_details(2));
}

#[test]
fn collection_shortcuts_cover_delete_edit_favorite_and_compare() {
    assert!(matches!(
        key_command("delete"),
        Some(Command::File(super::Action::Delete))
    ));
    assert!(matches!(key_command("e"), Some(Command::Metadata)));
    assert!(matches!(key_command("у"), Some(Command::Metadata)));
    assert!(matches!(key_command("f"), Some(Command::Favorite)));
    assert!(matches!(key_command("c"), Some(Command::Compare)));
}

#[test]
fn menu_items_show_the_hint_of_their_shortcut() {
    let hint = |command: fn(&Command) -> bool| {
        items(
            false,
            true,
            1,
            CompareChoice::Pin,
            false,
            CompressChoice::Hidden,
        )
        .into_iter()
        .find(|item| command(&item.command))
        .and_then(|item| item.shortcut())
    };

    assert_eq!(hint(|c| matches!(c, Command::Metadata)), Some("E"));
    assert_eq!(hint(|c| matches!(c, Command::Favorite)), Some("F"));
    assert_eq!(hint(|c| matches!(c, Command::Compare)), Some("C"));
    assert_eq!(
        hint(|c| matches!(c, Command::File(super::Action::Delete))),
        Some("Del")
    );
}

#[test]
fn edit_item_shows_the_selected_file_count_only_for_several_files() {
    let edit_label = |count| {
        items(
            false,
            true,
            count,
            CompareChoice::Hidden,
            false,
            CompressChoice::Hidden,
        )
        .into_iter()
        .find(|item| matches!(item.command, Command::Metadata))
        .map(|item| item.label)
        .unwrap()
    };

    assert!(!edit_label(1).contains('('));
    assert!(edit_label(4).ends_with("(4)"));
}

#[test]
fn incoming_menu_has_no_edit_or_favorite_items() {
    let commands: Vec<_> = items(
        true,
        true,
        1,
        CompareChoice::Pin,
        false,
        CompressChoice::Hidden,
    )
    .into_iter()
    .map(|item| item.command)
    .collect();

    assert!(!commands.iter().any(|c| matches!(c, Command::Metadata)));
    assert!(!commands.iter().any(|c| matches!(c, Command::Favorite)));
}

#[test]
fn order_by_date_needs_several_library_files() {
    let offered = |stage: bool, native: bool, count: usize| {
        items(
            stage,
            native,
            count,
            CompareChoice::Hidden,
            false,
            CompressChoice::Hidden,
        )
        .into_iter()
        .any(|item| matches!(item.command, Command::File(super::Action::OrderByDate)))
    };

    assert!(offered(false, true, 2));
    assert!(!offered(false, true, 1));
    assert!(!offered(false, false, 2));
    assert!(!offered(true, true, 2));
}

#[test]
fn compression_is_shown_disabled_without_ffmpeg() {
    let blocked = |choice| {
        items(false, true, 1, CompareChoice::Hidden, false, choice)
            .into_iter()
            .find(|item| matches!(item.command, Command::Compress))
            .map(|item| item.blocked.is_some())
    };

    assert_eq!(blocked(CompressChoice::Hidden), None);
    assert_eq!(blocked(CompressChoice::Ready), Some(false));
    assert_eq!(blocked(CompressChoice::Blocked("install")), Some(true));
}
