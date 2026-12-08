use super::rows;
use nexa_catalog::catalog::demo_entries;

#[test]
fn marks_only_rows_that_differ() {
    let left = demo_entries().remove(0);
    let mut right = left.clone();

    assert!(rows(&left, &right).iter().all(|row| !row.differs()));

    right.details.artist = Some("Another artist".into());
    let differing: Vec<_> = rows(&left, &right)
        .into_iter()
        .filter(|row| row.differs())
        .map(|row| row.label)
        .collect();

    assert_eq!(differing, ["Автор"]);
}
