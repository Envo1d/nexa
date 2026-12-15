use nexa_library::taxonomy::{Category, Record};

use super::merge_allowed;

fn record(id: i64, category: Category, copyright: &str) -> Record {
    Record {
        id,
        category,
        name: format!("entry {id}"),
        copyright: copyright.into(),
        count: 1,
    }
}

#[test]
fn characters_merge_only_inside_one_copyright() {
    let alice = record(1, Category::Character, "Wonderland");
    let same = record(2, Category::Character, "Wonderland");
    let other = record(3, Category::Character, "Oz");

    assert!(merge_allowed(&alice, &same));
    assert!(!merge_allowed(&alice, &other));
}

#[test]
fn other_categories_merge_across_names_but_never_with_themselves() {
    let tag = record(1, Category::Tag, "");
    let other_tag = record(2, Category::Tag, "");
    let artist = record(2, Category::Artist, "");

    assert!(merge_allowed(&tag, &other_tag));
    assert!(!merge_allowed(&tag, &tag));
    assert!(!merge_allowed(&tag, &artist));
}
