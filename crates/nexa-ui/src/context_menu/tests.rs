use super::{Command, CompareChoice, items, key_command};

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
        items(false, false, true, 3, choice, false)
            .iter()
            .any(|item| matches!(item.command, Command::Compare))
    };

    assert!(!has_compare(CompareChoice::Hidden));
    assert!(has_compare(CompareChoice::Pin));
}

#[test]
fn offers_file_details_for_a_single_file_only() {
    let has_details = |count| {
        items(false, false, true, count, CompareChoice::Hidden, false)
            .iter()
            .any(|item| matches!(item.command, Command::Details))
    };

    assert!(has_details(1));
    assert!(!has_details(2));
}
