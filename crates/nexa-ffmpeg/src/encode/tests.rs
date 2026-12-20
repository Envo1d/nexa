use std::path::Path;

use super::*;

const REPORT: &str = "\
Input #0, matroska,webm, from 'clip.mkv':
  Duration: 00:12:05.50, start: 0.000000, bitrate: 54000 kb/s
  Stream #0:0(und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(progressive), 3840x2160 [SAR 1:1 DAR 16:9], 53000 kb/s, 29.97 fps, 29.97 tbr, 1k tbn
  Stream #0:1: Audio: aac (LC), 48000 Hz, stereo, fltp
  Stream #0:2: Audio: pcm_s16le, 48000 Hz, 5.1, s16
  Stream #0:3: Subtitle: subrip
  Stream #0:4: Subtitle: hdmv_pgs_subtitle
  Stream #0:5: Video: mjpeg, yuvj420p, 600x600, 90k tbr (attached pic)
";

fn source(width: u32, height: u32, fps: u32) -> MediaInfo {
    MediaInfo {
        width,
        height,
        fps: Some(Fps::whole(fps)),
        duration_ms: 60_000,
        video_codec: "h264".into(),
        audio: vec!["aac".into()],
        subtitles: Vec::new(),
    }
}

fn settings(encoder: Encoder) -> Settings {
    Settings {
        encoder,
        ten_bit: true,
        resolution: Resolution::P2160,
        fps: Fps::whole(120),
        container: Container::Mp4,
        audio: AudioMode::CopyOrOpus,
    }
}

fn command(settings: &Settings, source: &MediaInfo) -> String {
    arguments(Path::new("in.mkv"), Path::new("out.part"), settings, source)
        .iter()
        .map(|value| value.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn reads_the_streams_of_a_file_report() {
    let info = parse_media_info(REPORT).unwrap();

    assert_eq!((info.width, info.height), (3840, 2160));
    assert_eq!(
        info.fps,
        Some(Fps {
            num: 30_000,
            den: 1001
        })
    );
    assert_eq!(info.duration_ms, 725_500);
    assert_eq!(info.video_codec, "h264");
    assert_eq!(info.audio, ["aac", "pcm_s16le"]);
    assert_eq!(info.subtitles, ["subrip", "hdmv_pgs_subtitle"]);
    assert!(info.loses_subtitles());
}

#[test]
fn a_rotated_video_reports_its_shown_size() {
    let report = "  Stream #0:0: Video: hevc, yuv420p, 1920x1080, 30 fps\n    Side data:\n      displaymatrix: rotation of -90.00 degrees\n";

    let info = parse_media_info(report).unwrap();

    assert_eq!((info.width, info.height), (1080, 1920));
}

#[test]
fn frame_rates_are_exact_and_bounded() {
    assert_eq!(Fps::parse("48"), Some(Fps::whole(48)));
    assert_eq!(
        Fps::parse("23,976"),
        Some(Fps {
            num: 24_000,
            den: 1001
        })
    );
    assert_eq!(
        Fps::parse("24000/1001"),
        Some(Fps {
            num: 24_000,
            den: 1001
        })
    );
    assert_eq!(Fps::parse("0"), None);
    assert_eq!(Fps::parse("5000"), None);
    assert_eq!(Fps::parse("fast"), None);
    assert_eq!(Fps::parse("30/0"), None);
    assert_eq!(
        Fps {
            num: 30_000,
            den: 1001
        }
        .label(','),
        "29,97"
    );
}

#[test]
fn a_rate_above_the_source_keeps_the_source_frames() {
    let film = Fps {
        num: 30_000,
        den: 1001,
    };

    assert_eq!(converted_fps(Fps::whole(48), Some(film)), None);
    assert_eq!(converted_fps(Fps::whole(30), Some(film)), None);
    assert_eq!(
        converted_fps(Fps::whole(24), Some(film)),
        Some(Fps::whole(24))
    );
}

#[test]
fn a_video_is_scaled_down_but_never_up() {
    assert_eq!(Resolution::P2160.downscale(1920, 1080), None);
    assert_eq!(Resolution::P1080.downscale(3840, 2160), Some((1920, 1080)));
    assert_eq!(Resolution::P720.downscale(1080, 1920), Some((720, 1280)));
    assert_eq!(Resolution::P1080.downscale(3840, 1600), Some((1920, 800)));
    assert_eq!(Resolution::of(1920, 800), Resolution::P1080);
    assert_eq!(Resolution::of(640, 360), Resolution::P720);
    assert_eq!(Resolution::of(7680, 4320), Resolution::P2160);
}

#[test]
fn quality_follows_the_tables_and_interpolates_custom_rates() {
    assert_eq!(quality(Encoder::SvtAv1, Resolution::P1080, 24.0), 31);
    assert_eq!(quality(Encoder::SvtAv1, Resolution::P2160, 60.0), 35);
    assert_eq!(quality(Encoder::HevcNvenc, Resolution::P720, 120.0), 27);
    assert_eq!(quality(Encoder::X265, Resolution::P1440, 60.0), 26);
    assert_eq!(quality(Encoder::SvtAv1, Resolution::P720, 45.0), 31);
}

#[test]
fn the_av1_command_clamps_to_the_source_and_never_overwrites() {
    let command = command(&settings(Encoder::SvtAv1), &source(1920, 1080, 30));

    assert!(command.starts_with("-hide_banner -nostdin -n -i in.mkv"));
    assert!(!command.contains("-vf"), "{command}");
    assert!(command.contains("-c:v libsvtav1 -preset 5 -crf 31"));
    assert!(command.contains("-pix_fmt yuv420p10le -g 300"));
    assert!(command.contains("-c:a:0 copy"));
    assert!(command.ends_with("-progress pipe:1 -nostats -f mp4 out.part"));
}

#[test]
fn hevc_commands_follow_the_chosen_hardware() {
    let source = source(3840, 2160, 60);
    let mut amf = settings(Encoder::HevcAmf);
    amf.resolution = Resolution::P1080;
    amf.fps = Fps::whole(30);
    let amf_command = command(&amf, &source);

    assert!(amf_command.contains("-vf fps=30/1,scale=1920:1080:flags=lanczos"));
    assert!(amf_command.contains("-rc cqp -qp_i 23 -qp_p 23 -profile:v main10 -pix_fmt p010le"));
    assert!(amf_command.contains("-tag:v hvc1"));

    amf.ten_bit = false;
    assert!(command(&amf, &source).contains("-profile:v main -pix_fmt nv12"));

    let nvenc = command(&settings(Encoder::HevcNvenc), &source);
    assert!(nvenc.contains("-c:v hevc_nvenc -preset p7 -tune hq -rc vbr -cq 29"));
}

#[test]
fn audio_that_the_container_cannot_hold_becomes_opus() {
    let mut source = source(1280, 720, 30);
    source.audio = vec!["aac".into()];
    source.subtitles = vec!["hdmv_pgs_subtitle".into(), "ass".into()];
    let mut choices = settings(Encoder::SvtAv1);
    choices.container = Container::WebM;

    let command = command(&choices, &source);

    assert!(command.contains("-c:a:0 libopus -b:a:0 128k -ac:a:0 2"));
    assert!(command.contains("-map 0:s:1 -c:s webvtt"));
    assert!(!command.contains("0:s:0"));
    assert!(!command.contains("faststart"));
}

#[test]
fn progress_reports_give_the_share_and_time_left() {
    let mut progress = Progress::default();
    for line in [
        "frame=900",
        "fps=45.0",
        "out_time_us=30000000",
        "speed=1.5x",
    ] {
        assert!(!progress.read(line));
    }
    assert!(progress.read("progress=continue"));

    assert_eq!(progress.frame, 900);
    assert_eq!(progress.fraction(60_000), 0.5);
    assert_eq!(progress.remaining_seconds(60_000), Some(20));
}

#[test]
fn only_known_encoders_are_read_from_the_listing() {
    let listing = "Encoders:\n V....D libsvtav1            SVT-AV1\n V....D hevc_amf             AMD AMF\n V....D h264_amf             AMD\n";

    assert_eq!(parse_encoders(listing), [Encoder::SvtAv1, Encoder::HevcAmf]);
}

#[test]
fn a_build_says_whether_it_has_software_hevc() {
    let listing = " V....D libsvtav1  SVT-AV1\n V....D libx265  x265\n";
    let gpl = parse_build(
        "ffmpeg version 7.1-full Copyright\nconfiguration: --enable-gpl --enable-libx265",
        listing,
    );
    let lgpl = parse_build(
        "ffmpeg version n9.1-7 Copyright\nconfiguration: --enable-version3",
        listing,
    );

    assert_eq!(gpl.version, "7.1-full");
    assert!(gpl.gpl && gpl.encoders.contains(&Encoder::X265));
    assert!(!lgpl.gpl);
    assert_eq!(lgpl.encoders, [Encoder::SvtAv1]);
}
