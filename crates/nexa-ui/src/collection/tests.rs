use std::path::{Path, PathBuf};

use gpui::{Bounds, point, px, size};

use super::{back_to_top_bounds, first_visible_position, moved_anchor_row, preserved_scroll_row};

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

#[test]
fn reload_scrolls_only_when_the_first_visible_record_moved() {
    let paths = [
        Path::new("a"),
        Path::new("b"),
        Path::new("c"),
        Path::new("d"),
    ];
    let anchor = |name: &str, position| Some((PathBuf::from(name), position));

    assert_eq!(moved_anchor_row(paths, anchor("c", 2), 2), None);
    assert_eq!(moved_anchor_row(paths, anchor("d", 2), 2), Some(1));
    assert_eq!(moved_anchor_row(paths, anchor("missing", 0), 2), None);
    assert_eq!(moved_anchor_row(paths, None, 2), None);
}

#[test]
fn placeholder_gradient_is_stable_per_path_and_varies_between_files() {
    let first = Path::new("D:/Media/a.jpg");
    assert_eq!(
        super::placeholder::gradient_index(first),
        super::placeholder::gradient_index(first)
    );

    let indexes: std::collections::HashSet<_> = (0..40)
        .map(|n| super::placeholder::gradient_index(Path::new(&format!("D:/Media/{n}.jpg"))))
        .collect();
    assert!(indexes.len() > 3);
}

#[test]
fn back_to_top_button_clears_the_selection_bar_when_it_is_shown() {
    let viewport = Bounds::new(point(px(0.0), px(0.0)), size(px(800.0), px(600.0)));
    let plain = back_to_top_bounds(viewport, false);
    let lifted = back_to_top_bounds(viewport, true);

    assert_eq!(plain.right(), px(778.0));
    assert_eq!(plain.bottom(), px(586.0));
    assert_eq!(lifted.bottom(), px(520.0));
    assert!(lifted.bottom() <= viewport.bottom() - px(68.0));
}
