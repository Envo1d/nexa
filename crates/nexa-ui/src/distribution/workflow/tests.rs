use super::advance_position;

#[test]
fn finishing_the_whole_batch_preserves_the_range_that_close_commits() {
    let mut position = 0;
    assert!(!advance_position(&mut position, 4, 4));
    assert_eq!(position, 0);
    assert_eq!(position + 4, 4);
}

#[test]
fn finishing_the_last_file_after_advancing_does_not_count_it_twice() {
    let mut position = 0;
    assert!(advance_position(&mut position, 1, 3));
    assert!(advance_position(&mut position, 1, 3));
    assert!(!advance_position(&mut position, 1, 3));
    assert_eq!(position, 2);
    assert_eq!(position + 1, 3);
}

#[test]
fn excluding_a_batch_file_keeps_processed_files_and_at_least_one_remaining() {
    let mut queue = vec![3, 5, 8];
    assert!(super::exclude_from_queue(&mut queue, 1, 1));
    assert_eq!(queue, [3, 5]);
    assert!(!super::exclude_from_queue(&mut queue, 1, 0));
    assert!(!super::exclude_from_queue(&mut queue, 0, 2));
    assert_eq!(queue, [3, 5]);
}

#[test]
fn reports_the_first_missing_required_field() {
    use super::{Required, missing_required};

    assert_eq!(missing_required(" ", "", true), Some(Required::Artist));
    assert_eq!(missing_required("A", " ", true), Some(Required::Title));
    assert_eq!(missing_required("A", "", false), None);
}

#[test]
fn metadata_edit_completion_never_moves_library_files() {
    assert!(super::distribution_moves(true, &[4, 7], 2).is_empty());
    assert!(super::distribution_moves(true, &[4, 7], 0).is_empty());
    assert_eq!(super::distribution_moves(false, &[4, 7], 1), [4]);
}
