use std::path::Path;

use nexa_catalog::catalog::Entry;

use super::{
    fit, neighbor,
    reload::{Followed, follow},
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

mod tracks {
    use cadence_gpui::cadence::{AudioTrack, CodecId, SubtitleSource, SubtitleTrack, TrackId};
    use nexa_platform::config::{SubtitleBackdrop, SubtitleLook, SubtitlePosition, SubtitleSize};

    use super::super::tracks::{
        audio_entry, delay_label, restorable_audio, step_delay, style_for, subtitle_entry,
    };

    fn audio(id: usize, language: Option<&str>, title: Option<&str>, channels: u16) -> AudioTrack {
        AudioTrack {
            id,
            codec: CodecId::Aac,
            language: language.map(str::to_owned),
            title: title.map(str::to_owned),
            channels,
            sample_rate: 48_000,
            is_default: false,
            supported: true,
        }
    }

    fn subtitle(source: SubtitleSource, language: Option<&str>) -> SubtitleTrack {
        SubtitleTrack {
            id: TrackId(0),
            source,
            codec: CodecId::SubRip,
            language: language.map(str::to_owned),
            title: None,
            is_default: false,
            is_forced: false,
        }
    }

    #[test]
    fn audio_entries_name_the_language_in_itself_and_describe_the_stream() {
        let entry = audio_entry(&audio(1, Some("rus"), None, 6), 1);

        assert_eq!(entry.title, "Русский");
        assert_eq!(entry.detail, "AAC · 5.1");
        assert_eq!(
            audio_entry(&audio(2, Some("en-US"), Some("Commentary"), 2), 2).title,
            "English · Commentary"
        );
        assert_eq!(audio_entry(&audio(3, Some("xyz"), None, 1), 3).title, "XYZ");
    }

    #[test]
    fn a_track_without_language_or_title_is_numbered() {
        let entry = audio_entry(&audio(4, None, None, 2), 3);

        assert!(entry.title.contains('3'));
    }

    #[test]
    fn a_title_that_repeats_the_language_is_shown_once() {
        let entry = audio_entry(&audio(1, Some("eng"), Some("English"), 2), 1);

        assert_eq!(entry.title, "English");
    }

    #[test]
    fn subtitle_entries_tell_embedded_streams_from_files() {
        let embedded = subtitle(SubtitleSource::Stream { index: 3 }, Some("jpn"));
        let file = subtitle(
            SubtitleSource::File("C:/Media/movie.ru.SRT".into()),
            Some("rus"),
        );

        assert_eq!(subtitle_entry(&embedded, 1).title, "日本語");
        assert_eq!(subtitle_entry(&embedded, 1).detail, "встроенные");
        assert_eq!(subtitle_entry(&file, 2).title, "Русский");
        assert_eq!(subtitle_entry(&file, 2).detail, "файл · .srt");
    }

    #[test]
    fn only_a_saved_track_that_still_plays_is_restored() {
        let mut tracks = vec![
            audio(1, Some("rus"), None, 2),
            audio(2, Some("eng"), None, 2),
        ];
        tracks[1].supported = false;

        assert_eq!(restorable_audio(&tracks, Some(1)), Some(1));
        assert_eq!(restorable_audio(&tracks, Some(2)), None, "unsupported");
        assert_eq!(
            restorable_audio(&tracks, Some(9)),
            None,
            "gone from the file"
        );
        assert_eq!(restorable_audio(&tracks, None), None);
    }

    #[test]
    fn the_saved_look_maps_to_the_engine_style() {
        let plate = style_for(SubtitleLook::default());
        assert!(plate.background.is_some());
        assert_eq!(plate.outline_width, 0.0);

        let outline = style_for(SubtitleLook {
            backdrop: SubtitleBackdrop::Outline,
            size: SubtitleSize::Large,
            position: SubtitlePosition::BottomOfPicture,
        });
        assert!(outline.background.is_none());
        assert!(outline.outline_width > 0.0);
        assert!(outline.scale > plate.scale);
        assert!(outline.margin_vertical < plate.margin_vertical);
    }

    #[test]
    fn shadow_look_draws_a_shadow_without_plate_or_outline() {
        let style = style_for(SubtitleLook {
            backdrop: SubtitleBackdrop::Shadow,
            ..SubtitleLook::default()
        });

        assert!(style.shadow.is_some());
        assert!(style.background.is_none());
        assert_eq!(style.outline_width, 0.0);
        assert!(style_for(SubtitleLook::default()).shadow.is_none());
    }

    #[test]
    fn the_delay_steps_by_a_tenth_of_a_second_within_limits() {
        assert_eq!(step_delay(0, 1), 100);
        assert_eq!(step_delay(100, -1), 0);
        assert_eq!(step_delay(0, -1), -100);
        assert_eq!(step_delay(60_000, 1), 60_000);
        assert_eq!(step_delay(-60_000, -1), -60_000);
    }

    #[test]
    fn the_delay_label_has_one_decimal_and_a_sign() {
        assert_eq!(delay_label(0), "0,0 с");
        assert_eq!(delay_label(500), "+0,5 с");
        assert_eq!(delay_label(-1_250), "−1,3 с");
    }
}

#[test]
fn subtitle_cycle_walks_every_track_then_none_then_the_first_again() {
    use cadence_gpui::cadence::TrackId;

    use super::menus::next_subtitle;

    let tracks = [TrackId(4), TrackId(7)];

    assert_eq!(next_subtitle(&tracks, None), Some(TrackId(4)));
    assert_eq!(next_subtitle(&tracks, Some(TrackId(4))), Some(TrackId(7)));
    assert_eq!(next_subtitle(&tracks, Some(TrackId(7))), None);
    assert_eq!(next_subtitle(&tracks, Some(TrackId(99))), None);
    assert_eq!(next_subtitle(&[], None), None);
}

fn page(files: &[(i64, &str)]) -> Vec<Entry> {
    files
        .iter()
        .map(|&(id, path)| {
            let mut entry = nexa_catalog::catalog::entry(path.into()).expect("supported file");
            entry.native_id = Some(id);
            entry
        })
        .collect()
}

#[test]
fn reload_follows_the_open_file_to_its_new_position() {
    let reordered = page(&[(2, "b.png"), (3, "c.png"), (1, "a.png")]);

    assert_eq!(
        follow(&reordered, 1, Path::new("a.png")),
        Followed::SamePath(2)
    );
}

#[test]
fn reload_reports_an_open_file_that_was_moved() {
    let moved = page(&[(1, "sorted/a.png")]);

    assert_eq!(follow(&moved, 1, Path::new("a.png")), Followed::Moved(0));
}

#[test]
fn reload_never_substitutes_another_file_for_a_missing_one() {
    let without = page(&[(2, "a.png")]);

    assert_eq!(follow(&without, 1, Path::new("a.png")), Followed::Missing);
    assert_eq!(follow(&[], 1, Path::new("a.png")), Followed::Missing);
}
