use super::*;

#[test]
fn select_all_takes_visible_files_up_to_one_distribution() {
    let few = [4, 1, 7];
    assert_eq!(all_selectable(&few), BTreeSet::from([1, 4, 7]));

    let many: Vec<usize> = (0..PAGE_SIZE + 20).collect();
    assert_eq!(all_selectable(&many), (0..PAGE_SIZE).collect());
    assert!(all_selectable(&[]).is_empty());
}

#[test]
fn side_padding_starts_gestures_while_cards_and_scrollbar_do_not() {
    for list in [false, true] {
        let marquee = gesture((0.0, 5.0), (100.0, 50.0), list);
        let eligible = |x, y| {
            background_at(
                marquee.viewport.origin + point(px(x), px(y)),
                marquee.viewport,
                marquee.layout,
                marquee.inset,
                px(0.0),
                40,
            )
        };
        assert!(eligible(8.0, 30.0), "left margin must accept gestures");
        assert!(eligible(1020.0, 30.0), "right margin must accept gestures");
        assert!(!eligible(30.0, 30.0), "card must keep click handling");
        assert!(
            !eligible(1035.0, 30.0),
            "scrollbar gutter must retain input"
        );
        assert!(!eligible(-1.0, 30.0));

        let from_left = gesture((8.0, 30.0), (100.0, 50.0), list);
        assert_eq!(
            from_left.selected(&(0..40).collect::<Vec<_>>(), px(0.0)),
            BTreeSet::from([0])
        );
        let from_right = gesture((1020.0, 30.0), (990.0, 50.0), list);
        assert_eq!(
            from_right.selected(&(0..40).collect::<Vec<_>>(), px(0.0)),
            BTreeSet::from([marquee.layout.columns - 1])
        );
    }
}

fn gesture(start: (f32, f32), end: (f32, f32), list: bool) -> Marquee {
    let viewport = Bounds::new(
        point(px(100.0), px(200.0)),
        gpui::size(px(1038.0), px(400.0)),
    );
    let mut marquee = Marquee::new(
        viewport.origin + point(px(start.0), px(start.1)),
        viewport,
        CollectionLayout::new(1000.0, list),
        COLLECTION_INSET,
        px(0.0),
        BTreeSet::new(),
    );
    marquee.pointer = viewport.origin + point(px(end.0), px(end.1));

    marquee
}

#[test]
fn plain_toggle_and_shift_selection_follow_the_reference_rules() {
    let visible: Vec<_> = (0..6).collect();
    let mut selected = BTreeSet::new();
    let mut focus = None;
    let mut anchor = None;

    select(
        &mut selected,
        &mut focus,
        &mut anchor,
        1,
        &visible,
        Modifiers::default(),
    );
    assert_eq!(selected, BTreeSet::from([1]));
    assert_eq!(focus, Some(1));
    assert_eq!(anchor, Some(1));

    select(
        &mut selected,
        &mut focus,
        &mut anchor,
        4,
        &visible,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(selected, BTreeSet::from([1, 2, 3, 4]));
    assert_eq!(focus, None);
    assert_eq!(anchor, Some(1));

    select(
        &mut selected,
        &mut focus,
        &mut anchor,
        2,
        &visible,
        Modifiers {
            control: true,
            ..Default::default()
        },
    );
    assert_eq!(selected, BTreeSet::from([1, 3, 4]));
    assert_eq!(focus, None);
    assert_eq!(anchor, Some(2));

    select(
        &mut selected,
        &mut focus,
        &mut anchor,
        5,
        &visible,
        Modifiers {
            shift: true,
            control: true,
            ..Default::default()
        },
    );
    assert_eq!(selected, BTreeSet::from([1, 2, 3, 4, 5]));
    assert_eq!(focus, None);
    assert_eq!(anchor, Some(2));
}

#[test]
fn pruning_removes_invisible_entries_and_keeps_survivors() {
    let visible: Vec<_> = (0..6).filter(|index| index % 2 == 0).collect();
    let mut selected = BTreeSet::from([0, 1, 2, 5]);
    let mut focus = Some(1);
    let mut anchor = Some(5);

    prune(&mut selected, &mut focus, &mut anchor, &visible);
    assert_eq!(selected, BTreeSet::from([0, 2]));
    assert_eq!(focus, None);
    assert_eq!(anchor, None);
}

#[test]
fn rectangle_selects_intersecting_grid_cards_in_both_directions() {
    let visible: Vec<_> = (0..40).collect();
    let forward = gesture((0.0, 5.0), (285.0, 100.0), false);
    let backward = gesture((285.0, 100.0), (0.0, 5.0), false);
    assert_eq!(forward.selected(&visible, px(0.0)), BTreeSet::from([0, 1]));
    assert_eq!(
        forward.selected(&visible, px(0.0)),
        backward.selected(&visible, px(0.0))
    );
}

#[test]
fn additive_selection_retains_base_but_replaces_previous_rectangle_hits() {
    let visible: Vec<_> = (0..40).collect();
    let mut marquee = gesture((0.0, 5.0), (285.0, 100.0), false);
    marquee.base.insert(39);
    assert_eq!(
        marquee.selected(&visible, px(0.0)),
        BTreeSet::from([0, 1, 39])
    );
    marquee.pointer.x = marquee.viewport.origin.x + px(100.0);
    assert_eq!(marquee.selected(&visible, px(0.0)), BTreeSet::from([0, 39]));
}

#[test]
fn scroll_extends_selection_into_virtualized_rows_in_filtered_order() {
    let visible: Vec<_> = (0..40).map(|index| 100 - index * 2).collect();
    let marquee = gesture((0.0, 5.0), (100.0, 50.0), false);
    let offset = px(-3.0 * marquee.layout.row_height);
    assert_eq!(
        marquee.selected(&visible, offset),
        BTreeSet::from([100, 92, 84, 76])
    );
    assert_eq!(marquee.rectangle(offset).top(), px(5.0));
}

#[test]
fn list_rows_touch_and_zero_area_selects_nothing() {
    let visible: Vec<_> = (0..10).collect();
    let boundary = gesture((0.0, 50.0), (500.0, 62.0), true);
    assert_eq!(boundary.selected(&visible, px(0.0)), BTreeSet::from([0, 1]));
    let click = gesture((0.0, 5.0), (0.0, 5.0), true);
    assert!(click.selected(&visible, px(0.0)).is_empty());
    let rows = gesture((0.0, 5.0), (500.0, 150.0), true);
    assert_eq!(rows.selected(&visible, px(0.0)), BTreeSet::from([0, 1, 2]));
}

#[test]
fn edge_scrolling_and_rectangle_are_bounded_by_viewport() {
    let mut marquee = gesture((0.0, 5.0), (2000.0, 500.0), false);
    assert_eq!(marquee.scroll_speed(), 720.0);
    assert_eq!(marquee.rectangle(px(0.0)).right(), px(1032.0));
    assert_eq!(marquee.rectangle(px(0.0)).bottom(), px(400.0));
    marquee.pointer.y = marquee.viewport.origin.y - px(20.0);
    assert_eq!(marquee.scroll_speed(), -720.0);
    marquee.pointer.y = marquee.viewport.origin.y + px(200.0);
    assert_eq!(marquee.scroll_speed(), 0.0);
}

#[test]
fn switching_to_an_empty_workspace_drops_stale_positions_and_selection() {
    // Stage had files selected; the swapped-in Library page is still empty.
    let mut selected = std::collections::BTreeSet::from([0, 5]);
    let (mut focus, mut anchor) = (Some(5), Some(0));

    let visible = super::reset_to_entries(0, &mut selected, &mut focus, &mut anchor);

    assert!(visible.is_empty());
    assert!(selected.is_empty());
    assert_eq!((focus, anchor), (None, None));

    let mut selected = std::collections::BTreeSet::from([1, 7]);
    let (mut focus, mut anchor) = (Some(7), Some(1));
    let visible = super::reset_to_entries(3, &mut selected, &mut focus, &mut anchor);

    assert_eq!(visible, vec![0, 1, 2]);
    assert_eq!(selected, std::collections::BTreeSet::from([1]));
    assert_eq!((focus, anchor), (None, Some(1)));
}
