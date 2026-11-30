use super::{first_visible_position, preserved_scroll_row};

#[test]
fn first_visible_position_converts_pixel_offset_to_grid_position() {
    assert_eq!(first_visible_position(0.0, 3, 100.0), 0);
    assert_eq!(first_visible_position(-250.0, 3, 100.0), 6);
    assert_eq!(first_visible_position(50.0, 3, 100.0), 0);
    assert_eq!(first_visible_position(-250.0, 0, 0.0), 0);
}

#[test]
fn preserved_scroll_row_keeps_an_unchanged_anchor_in_place() {
    let visible: Vec<_> = (0..12).collect();
    assert_eq!(
        preserved_scroll_row(&visible, &visible, -200.0, 3, 100.0),
        None
    );
}

#[test]
fn preserved_scroll_row_tracks_a_moved_anchor() {
    let previous: Vec<_> = (0..12).collect();
    let next: Vec<_> = (2..14).collect();
    assert_eq!(
        preserved_scroll_row(&previous, &next, -200.0, 1, 100.0),
        Some(0)
    );
}

#[test]
fn preserved_scroll_row_uses_the_first_survivor_or_nearest_predecessor() {
    let previous: Vec<_> = (0..12).collect();

    let next = vec![0, 1, 2, 5, 6, 7];
    assert_eq!(
        preserved_scroll_row(&previous, &next, -300.0, 1, 100.0),
        Some(3)
    );

    let next = vec![0, 1];
    assert_eq!(
        preserved_scroll_row(&previous, &next, -300.0, 1, 100.0),
        Some(1)
    );
}
