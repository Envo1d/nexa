use nexa_ffmpeg::{
    encode::{Codec, Container, Encoder, Fps, MediaInfo, Resolution},
    process::Available,
};

use super::choices::{Choices, FpsChoice};

fn info(width: u32, height: u32, fps: Fps) -> MediaInfo {
    MediaInfo {
        width,
        height,
        fps: Some(fps),
        ..MediaInfo::default()
    }
}

fn available() -> Vec<Available> {
    vec![
        Available {
            encoder: Encoder::SvtAv1,
            ten_bit: true,
        },
        Available {
            encoder: Encoder::HevcAmf,
            ten_bit: false,
        },
    ]
}

#[test]
fn the_dialog_starts_from_the_source_resolution_and_rate() {
    let film = info(
        1920,
        1080,
        Fps {
            num: 30_000,
            den: 1001,
        },
    );

    let (choices, _) = Choices::initial(&[&film], &available()).unwrap();

    assert_eq!(choices.encoder, Encoder::SvtAv1);
    assert_eq!(choices.resolution, Resolution::P1080);
    assert_eq!(choices.fps, FpsChoice::Standard(30));
}

#[test]
fn a_batch_starts_from_its_largest_file_and_odd_rates_are_custom() {
    let small = info(1280, 720, Fps::whole(25));
    let large = info(3840, 2160, Fps::whole(48));

    let (choices, custom) = Choices::initial(&[&small, &large], &available()).unwrap();

    assert_eq!(choices.resolution, Resolution::P2160);
    assert_eq!(choices.fps, FpsChoice::Custom);
    assert_eq!(custom, "48");
}

#[test]
fn hevc_takes_its_own_encoder_depth_and_mp4() {
    let source = info(1920, 1080, Fps::whole(60));
    let (mut choices, _) = Choices::initial(&[&source], &available()).unwrap();
    choices.container = Container::WebM;

    choices.set_codec(Codec::Hevc, &available());
    let settings = choices.settings(&available(), "").unwrap();

    assert_eq!(settings.encoder, Encoder::HevcAmf);
    assert!(!settings.ten_bit);
    assert_eq!(settings.container, Container::Mp4);
}

#[test]
fn a_custom_rate_that_is_not_a_number_blocks_the_start() {
    let source = info(1920, 1080, Fps::whole(30));
    let (mut choices, _) = Choices::initial(&[&source], &available()).unwrap();
    choices.fps = FpsChoice::Custom;

    assert!(choices.settings(&available(), "fast").is_none());
    assert_eq!(
        choices.settings(&available(), "18").unwrap().fps,
        Fps::whole(18)
    );
}

#[test]
fn nothing_can_start_without_a_working_encoder() {
    let source = info(1920, 1080, Fps::whole(30));

    assert!(Choices::initial(&[&source], &[]).is_none());
}

#[test]
fn a_larger_result_is_not_called_smaller() {
    assert!(super::review::saving(1000, 400).1);
    assert!(!super::review::saving(1000, 1400).1);
}

#[test]
fn closing_asks_only_while_something_is_encoding() {
    use super::close::{CloseStep, close_step};

    assert_eq!(close_step(false, false), CloseStep::Close);
    assert_eq!(close_step(true, false), CloseStep::Ask);
    assert_eq!(close_step(true, true), CloseStep::Wait);
    assert_eq!(close_step(false, true), CloseStep::Close);
}
