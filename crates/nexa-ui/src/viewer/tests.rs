use super::{
    fit, neighbor,
    speed::{SPEEDS, label},
    video::{time, volume_icon},
};

#[test]
fn image_fits_both_portrait_and_landscape_without_stretching() {
    assert_eq!(fit(Some((6000, 4000)), 1200.0, 900.0), (1200.0, 800.0));
    assert_eq!(fit(Some((4000, 6000)), 1200.0, 900.0), (600.0, 900.0));
    assert_eq!(fit(Some((100, 100)), 800.0, 600.0), (600.0, 600.0));
}

#[test]
fn zero_sized_viewports_do_not_produce_invalid_image_geometry() {
    assert_eq!(fit(Some((6000, 4000)), 0.0, 0.0), (0.0, 0.0));
    assert_eq!(fit(Some((0, 0)), -1.0, 800.0), (0.0, 800.0));
}

#[test]
fn navigation_follows_filtered_order_without_wrapping_or_opening_hidden_selection() {
    let visible = [8, 2, 9];
    assert_eq!(neighbor(&visible, Some(8), -1), None);
    assert_eq!(neighbor(&visible, Some(8), 1), Some(2));
    assert_eq!(neighbor(&visible, Some(9), 1), None);
    assert_eq!(neighbor(&visible, Some(2), -1), Some(8));
    assert_eq!(neighbor(&visible, Some(1), 1), None);
    assert_eq!(neighbor(&[], None, 1), None);
}

#[test]
fn video_time_preserves_reference_padding_hours_and_flooring() {
    assert_eq!(time(0.0), "00:00");
    assert_eq!(time(2.99), "00:02");
    assert_eq!(time(3661.9), "01:01:01");
    assert_eq!(time(-20.0), "00:00");
}

#[test]
fn offered_video_speeds_are_supported_by_the_engine_and_labelled_compactly() {
    assert!(SPEEDS.iter().all(|speed| (0.25..=4.0).contains(speed)));
    assert!(SPEEDS.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(
        SPEEDS.map(label),
        ["0.25×", "0.5×", "0.75×", "1×", "1.25×", "1.5×", "2×"]
    );
}

#[test]
fn volume_icon_steps_from_muted_to_low_to_high() {
    assert_eq!(volume_icon(0.0), "volume-x");
    assert_eq!(volume_icon(0.01), "volume-1");
    assert_eq!(volume_icon(0.5), "volume-1");
    assert_eq!(volume_icon(0.51), "volume-2");
    assert_eq!(volume_icon(1.0), "volume-2");
}
