use super::*;

fn file(id: i64, modified: i64, selected: bool) -> DateOrderFile {
    DateOrderFile {
        id,
        filename: format!("{id}.png"),
        kind: "image".into(),
        modified: Some(modified),
        created: Some(-modified),
        selected,
    }
}

fn state(groups: Vec<DateOrderGroup>) -> DateOrderState {
    let mut state = DateOrderState::new();
    state.groups = groups;
    state
}

fn group(key: &str, files: Vec<DateOrderFile>) -> DateOrderGroup {
    DateOrderGroup {
        key: key.into(),
        label: key.into(),
        files,
    }
}

#[test]
fn counts_only_files_that_get_another_number() {
    let state = state(vec![
        group(
            "a",
            vec![file(1, 30, true), file(2, 20, false), file(3, 10, true)],
        ),
        group("b", vec![file(4, 10, true), file(5, 20, true)]),
    ]);

    assert_eq!(state.selected_files(), 4);
    assert_eq!(state.changed_files(), 2);

    let updates = state.updates();

    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].key, "a");
    assert_eq!(updates[0].expected_ids, [1, 2, 3]);
    assert_eq!(updates[0].ids, [3, 2, 1]);
}

#[test]
fn the_chosen_date_and_direction_change_the_plan() {
    let mut state = state(vec![group("a", vec![file(1, 10, true), file(2, 20, true)])]);

    assert_eq!(state.changed_files(), 0);
    assert!(state.updates().is_empty());

    state.direction = DateDirection::NewestFirst;

    assert_eq!(state.changed_files(), 2);

    // The created date runs opposite to the modified date in this fixture.
    state.field = DateField::Created;

    assert_eq!(state.changed_files(), 0);
}

#[test]
fn counts_have_the_right_grammatical_number() {
    assert_eq!(selection_label(1, 1), "Выбрано 1 файл · 1 группа");
    assert_eq!(selection_label(6, 2), "Выбрано 6 файлов · 2 группы");
    assert_eq!(selection_label(24, 11), "Выбрано 24 файла · 11 групп");
    assert_eq!(group_note(4, 7), "4 из 7 файлов группы");
    assert_eq!(group_note(2, 21), "2 из 21 файла группы");
    assert_eq!(changed_label(1, false), "Изменятся номера у 1 файла");
    assert_eq!(changed_label(5, false), "Изменятся номера у 5 файлов");
}
