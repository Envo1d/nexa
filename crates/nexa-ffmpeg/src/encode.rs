//! What to encode: profiles, quality tables, the FFmpeg command line and the
//! parsers for FFmpeg's text output. Pure data; [`crate::process`] runs it.

use std::{ffi::OsString, path::Path};

/// Seconds between keyframes.
const KEYFRAME_SECONDS: f64 = 10.0;
/// Frame rates closer than this are the same rate (29.97 and 30).
const FPS_TOLERANCE: f64 = 0.05;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Av1,
    Hevc,
}

impl Codec {
    pub fn label(self) -> &'static str {
        match self {
            Self::Av1 => "AV1",
            Self::Hevc => "HEVC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoder {
    SvtAv1,
    HevcNvenc,
    HevcAmf,
    HevcQsv,
    /// Software HEVC, only from a GPL FFmpeg the user installed.
    X265,
}

impl Encoder {
    /// Hardware first, so it is the preselected HEVC encoder.
    pub const ALL: [Self; 5] = [
        Self::SvtAv1,
        Self::HevcNvenc,
        Self::HevcAmf,
        Self::HevcQsv,
        Self::X265,
    ];

    pub fn codec(self) -> Codec {
        match self {
            Self::SvtAv1 => Codec::Av1,
            _ => Codec::Hevc,
        }
    }

    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::SvtAv1 => "libsvtav1",
            Self::HevcNvenc => "hevc_nvenc",
            Self::HevcAmf => "hevc_amf",
            Self::HevcQsv => "hevc_qsv",
            Self::X265 => "libx265",
        }
    }

    /// The pixel format of the 10-bit or 8-bit output.
    pub fn pixel_format(self, ten_bit: bool) -> &'static str {
        match (self, ten_bit) {
            (Self::SvtAv1 | Self::X265, true) => "yuv420p10le",
            (_, true) => "p010le",
            (Self::HevcNvenc | Self::HevcAmf | Self::HevcQsv, false) => "nv12",
            (_, false) => "yuv420p",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Mp4,
    WebM,
}

impl Container {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::WebM => "webm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Resolution {
    P720,
    P1080,
    P1440,
    P2160,
}

impl Resolution {
    pub const ALL: [Self; 4] = [Self::P720, Self::P1080, Self::P1440, Self::P2160];

    pub fn label(self) -> &'static str {
        match self {
            Self::P720 => "720p",
            Self::P1080 => "1080p",
            Self::P1440 => "2K",
            Self::P2160 => "4K",
        }
    }

    /// The long and short side of the frame this class holds.
    fn bounds(self) -> (u32, u32) {
        match self {
            Self::P720 => (1280, 720),
            Self::P1080 => (1920, 1080),
            Self::P1440 => (2560, 1440),
            Self::P2160 => (3840, 2160),
        }
    }

    /// The smallest class that holds the frame; 4K for anything larger.
    pub fn of(width: u32, height: u32) -> Self {
        let long = width.max(height);
        let short = width.min(height);

        Self::ALL
            .into_iter()
            .find(|class| long <= class.bounds().0 && short <= class.bounds().1)
            .unwrap_or(Self::P2160)
    }

    /// The even output size that fits the frame into this class, or `None`
    /// when the frame already fits: a video is never enlarged.
    pub fn downscale(self, width: u32, height: u32) -> Option<(u32, u32)> {
        let (long_limit, short_limit) = self.bounds();
        let long = width.max(height);
        let short = width.min(height);
        if long <= long_limit && short <= short_limit {
            return None;
        }

        let factor = f64::min(
            f64::from(long_limit) / f64::from(long),
            f64::from(short_limit) / f64::from(short),
        );
        let even = |side: u32| (((f64::from(side) * factor / 2.0).round() as u32) * 2).max(2);

        Some((even(width), even(height)))
    }
}

/// An exact frame rate, such as 24000/1001.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fps {
    pub num: u32,
    pub den: u32,
}

impl Fps {
    pub const fn whole(value: u32) -> Self {
        Self { num: value, den: 1 }
    }

    pub fn value(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }

    /// Accepts "48", "23.976", "23,976" and "24000/1001", from 1 to 1000.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().replace(',', ".");
        let fps = if let Some((num, den)) = text.split_once('/') {
            Self {
                num: num.trim().parse().ok()?,
                den: den.trim().parse().ok()?,
            }
        } else if let Ok(num) = text.parse::<u32>() {
            Self::whole(num)
        } else {
            let value: f64 = text.parse().ok()?;
            Self::from_value(value)?
        };
        let valid = fps.den != 0 && (1.0..=1000.0).contains(&fps.value());

        valid.then_some(fps)
    }

    /// The exact rate behind a rounded value such as 29.97.
    pub fn from_value(value: f64) -> Option<Self> {
        if !value.is_finite() || !(1.0..=1000.0).contains(&value) {
            return None;
        }

        let whole = value.round();
        if (value - whole).abs() < 0.001 {
            return Some(Self::whole(whole as u32));
        }

        let film = (value * 1.001).round();
        if (value - film / 1.001).abs() < 0.005 {
            return Some(Self {
                num: film as u32 * 1000,
                den: 1001,
            });
        }

        Some(Self {
            num: (value * 1000.0).round() as u32,
            den: 1000,
        })
    }

    pub fn exceeds(self, other: Self) -> bool {
        self.value() > other.value() + FPS_TOLERANCE
    }

    /// "30", "29,97" or "29.97".
    pub fn label(self, decimal: char) -> String {
        let text = format!("{:.3}", self.value());
        let text = text.trim_end_matches('0').trim_end_matches('.');

        text.replace('.', &decimal.to_string())
    }
}

/// The rate to convert to, or `None` to keep the source frames: a rate above
/// the source would only duplicate frames.
pub fn converted_fps(requested: Fps, source: Option<Fps>) -> Option<Fps> {
    match source {
        Some(source) if source.exceeds(requested) => Some(requested),
        Some(_) => None,
        None => Some(requested),
    }
}

/// Uncalibrated constant-quality starting values of PLAN-469 for the frame
/// rate classes up to 30, at 60 and at 120.
fn quality_row(encoder: Encoder, resolution: Resolution) -> [f64; 3] {
    let row = resolution as usize;

    match encoder {
        Encoder::SvtAv1 => [
            [30.0, 32.0, 33.0],
            [31.0, 33.0, 34.0],
            [32.0, 34.0, 35.0],
            [33.0, 35.0, 36.0],
        ][row],
        // QSV has no measured table yet and starts from the NVENC one.
        Encoder::HevcNvenc | Encoder::HevcQsv => [
            [24.0, 26.0, 27.0],
            [25.0, 27.0, 28.0],
            [26.0, 28.0, 29.0],
            [27.0, 29.0, 30.0],
        ][row],
        // AMF sits about two steps below NVENC.
        Encoder::HevcAmf => [
            [22.0, 24.0, 25.0],
            [23.0, 25.0, 26.0],
            [24.0, 26.0, 27.0],
            [25.0, 27.0, 28.0],
        ][row],
        Encoder::X265 => {
            let base = 22.0 + row as f64;
            [base, base + 2.0, base + 3.0]
        }
    }
}

/// The quality value for an output, interpolated between the frame classes.
pub fn quality(encoder: Encoder, resolution: Resolution, fps: f64) -> u32 {
    let [low, sixty, high] = quality_row(encoder, resolution);
    let between = |from: f64, to: f64, start: f64, end: f64| {
        from + (to - from) * ((fps - start) / (end - start)).clamp(0.0, 1.0)
    };
    let value = if fps <= 60.0 {
        between(low, sixty, 30.0, 60.0)
    } else {
        between(sixty, high, 60.0, 120.0)
    };

    value.round() as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMode {
    /// Keep tracks the container can hold, encode the rest to Opus.
    CopyOrOpus,
    Opus,
}

/// The choices of one job; each file is clamped to what its source allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub encoder: Encoder,
    pub ten_bit: bool,
    pub resolution: Resolution,
    pub fps: Fps,
    pub container: Container,
    pub audio: AudioMode,
}

/// What FFmpeg reports about a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaInfo {
    pub width: u32,
    pub height: u32,
    pub fps: Option<Fps>,
    pub duration_ms: u64,
    pub video_codec: String,
    pub audio: Vec<String>,
    pub subtitles: Vec<String>,
}

impl MediaInfo {
    /// Subtitle tracks the container cannot carry and the output will lose.
    pub fn loses_subtitles(&self) -> bool {
        self.subtitles.iter().any(|codec| !is_text_subtitle(codec))
    }
}

fn is_text_subtitle(codec: &str) -> bool {
    matches!(
        codec,
        "subrip" | "srt" | "ass" | "ssa" | "mov_text" | "webvtt" | "text"
    )
}

fn copies_audio(codec: &str, container: Container) -> bool {
    match container {
        Container::Mp4 => matches!(codec, "aac" | "mp3" | "opus" | "ac3" | "eac3"),
        Container::WebM => matches!(codec, "opus" | "vorbis"),
    }
}

/// The arguments of one encode. `output` must not exist: FFmpeg is told never
/// to overwrite it.
pub fn arguments(
    input: &Path,
    output: &Path,
    settings: &Settings,
    source: &MediaInfo,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    let mut push = |values: &[&str]| args.extend(values.iter().map(OsString::from));

    push(&["-hide_banner", "-nostdin", "-n", "-i"]);
    args.push(input.as_os_str().to_owned());
    let mut push = |values: &[&str]| args.extend(values.iter().map(OsString::from));
    push(&["-map", "0:v:0", "-map", "0:a?", "-map_metadata", "0"]);

    let converted = converted_fps(settings.fps, source.fps);
    let output_fps = converted.or(source.fps).unwrap_or(settings.fps);
    let output_size = settings.resolution.downscale(source.width, source.height);
    let (width, height) = output_size.unwrap_or((source.width, source.height));

    let mut filters = Vec::new();
    if let Some(fps) = converted {
        filters.push(format!("fps={}/{}", fps.num, fps.den));
    }
    if let Some((width, height)) = output_size {
        filters.push(format!("scale={width}:{height}:flags=lanczos"));
    }
    if !filters.is_empty() {
        push(&["-vf", &filters.join(",")]);
    }

    let encoder = settings.encoder;
    let class = Resolution::of(width, height);
    let value = quality(encoder, class, output_fps.value()).to_string();
    let gop = (output_fps.value() * KEYFRAME_SECONDS).round().to_string();
    push(&["-c:v", encoder.ffmpeg_name()]);

    match encoder {
        Encoder::SvtAv1 => {
            let preset = if class == Resolution::P2160 { "6" } else { "5" };
            push(&["-preset", preset, "-crf", &value]);
            push(&["-svtav1-params", "tune=0:film-grain=0:enable-overlays=1"]);
        }
        Encoder::HevcNvenc => {
            push(&["-preset", "p7", "-tune", "hq", "-rc", "vbr"]);
            push(&["-cq", &value, "-b:v", "0", "-multipass", "fullres"]);
            push(&[
                "-rc-lookahead",
                "32",
                "-spatial-aq",
                "1",
                "-temporal-aq",
                "1",
            ]);
        }
        Encoder::HevcAmf => {
            push(&["-usage", "transcoding", "-quality", "quality", "-rc", "cqp"]);
            push(&["-qp_i", &value, "-qp_p", &value]);
        }
        Encoder::HevcQsv => push(&["-global_quality", &value]),
        Encoder::X265 => push(&["-preset", "medium", "-crf", &value]),
    }

    if encoder.codec() == Codec::Hevc {
        let profile = if settings.ten_bit { "main10" } else { "main" };
        if encoder != Encoder::X265 {
            push(&["-profile:v", profile]);
        }
    }
    push(&[
        "-pix_fmt",
        encoder.pixel_format(settings.ten_bit),
        "-g",
        &gop,
    ]);

    for (index, codec) in source.audio.iter().enumerate() {
        let target = format!("-c:a:{index}");
        if settings.audio == AudioMode::CopyOrOpus && copies_audio(codec, settings.container) {
            push(&[&target, "copy"]);
        } else {
            let bitrate = format!("-b:a:{index}");
            let channels = format!("-ac:a:{index}");
            push(&[&target, "libopus", &bitrate, "128k", &channels, "2"]);
        }
    }

    // Text subtitles survive; picture subtitles cannot enter these containers.
    let subtitle_codec = match settings.container {
        Container::Mp4 => "mov_text",
        Container::WebM => "webvtt",
    };
    let mut kept = 0;
    for (index, codec) in source.subtitles.iter().enumerate() {
        if is_text_subtitle(codec) {
            push(&["-map", &format!("0:s:{index}")]);
            kept += 1;
        }
    }
    if kept > 0 {
        push(&["-c:s", subtitle_codec]);
    }

    if settings.container == Container::Mp4 {
        if encoder.codec() == Codec::Hevc {
            push(&["-tag:v", "hvc1"]);
        }
        push(&["-movflags", "+faststart"]);
    }
    push(&[
        "-progress",
        "pipe:1",
        "-nostats",
        "-f",
        settings.container.extension(),
    ]);
    args.push(output.as_os_str().to_owned());

    args
}

/// Reads the report `ffmpeg -i <file>` writes to standard error.
pub fn parse_media_info(report: &str) -> Option<MediaInfo> {
    let mut info = MediaInfo::default();
    let mut rotated = false;

    for line in report.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Duration:") {
            let value = rest.split(',').next().unwrap_or_default().trim();
            info.duration_ms = parse_clock(value).unwrap_or_default();
        } else if let Some(rest) = line.strip_prefix("displaymatrix: rotation of") {
            let degrees: f64 = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse().ok())
                .unwrap_or_default();
            rotated = (degrees.abs() - 90.0).abs() < 1.0;
        } else if !line.starts_with("Stream #") {
            continue;
        } else if let Some((_, stream)) = line.split_once(": Video: ") {
            if info.width != 0 || stream.contains("(attached pic)") {
                continue;
            }

            info.video_codec = first_word(stream);
            let size = stream.split([' ', ',']).find_map(|token| {
                let (width, height) = token.split_once('x')?;
                let width: u32 = width.parse().ok()?;
                let height: u32 = height.parse().ok()?;
                (width > 0 && height > 0).then_some((width, height))
            });
            if let Some((width, height)) = size {
                info.width = width;
                info.height = height;
            }
            info.fps = stream
                .split(',')
                .find_map(|part| part.trim().strip_suffix(" fps"))
                .and_then(|value| value.parse().ok())
                .and_then(Fps::from_value);
        } else if let Some((_, stream)) = line.split_once(": Audio: ") {
            info.audio.push(first_word(stream));
        } else if let Some((_, stream)) = line.split_once(": Subtitle: ") {
            info.subtitles.push(first_word(stream));
        }
    }

    if rotated {
        std::mem::swap(&mut info.width, &mut info.height);
    }

    (info.width > 0).then_some(info)
}

fn first_word(text: &str) -> String {
    text.split([' ', ',']).next().unwrap_or_default().to_owned()
}

/// "00:12:05.48" in milliseconds.
fn parse_clock(text: &str) -> Option<u64> {
    let mut parts = text.split(':');
    let hours: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;

    Some(((hours * 3600.0 + minutes * 60.0 + seconds) * 1000.0).round() as u64)
}

/// One report of `-progress pipe:1`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Progress {
    pub frame: u64,
    /// Frames encoded per second.
    pub fps: f32,
    pub out_time_ms: u64,
    /// Seconds of video encoded per second.
    pub speed: f32,
}

impl Progress {
    /// Takes one `key=value` line; returns true when a report is complete.
    pub fn read(&mut self, line: &str) -> bool {
        let Some((key, value)) = line.trim().split_once('=') else {
            return false;
        };
        let value = value.trim();

        match key {
            "frame" => self.frame = value.parse().unwrap_or(self.frame),
            "fps" => self.fps = value.parse().unwrap_or(self.fps),
            "out_time_us" => {
                if let Ok(microseconds) = value.parse::<i64>() {
                    self.out_time_ms = microseconds.max(0) as u64 / 1000;
                }
            }
            "speed" => {
                if let Ok(speed) = value.trim_end_matches('x').parse() {
                    self.speed = speed;
                }
            }
            "progress" => return true,
            _ => {}
        }

        false
    }

    /// Done share of a file of this duration, from 0 to 1.
    pub fn fraction(&self, duration_ms: u64) -> f32 {
        if duration_ms == 0 {
            return 0.0;
        }

        (self.out_time_ms as f64 / duration_ms as f64).clamp(0.0, 1.0) as f32
    }

    pub fn remaining_seconds(&self, duration_ms: u64) -> Option<u64> {
        if self.speed <= 0.0 || duration_ms == 0 {
            return None;
        }

        let left = duration_ms.saturating_sub(self.out_time_ms) as f64 / 1000.0;

        Some((left / f64::from(self.speed)).round() as u64)
    }
}

/// The encoder names of `ffmpeg -encoders` that compression knows.
pub fn parse_encoders(listing: &str) -> Vec<Encoder> {
    let names: Vec<&str> = listing
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .collect();

    Encoder::ALL
        .into_iter()
        .filter(|encoder| names.contains(&encoder.ffmpeg_name()))
        .collect()
}

/// What one `ffmpeg.exe` is, from `-version` and `-encoders`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Build {
    pub version: String,
    /// Built with `--enable-gpl`; without it there is no software HEVC.
    pub gpl: bool,
    pub encoders: Vec<Encoder>,
}

pub fn parse_build(version: &str, listing: &str) -> Build {
    let name = version
        .split_whitespace()
        .skip_while(|word| *word != "version")
        .nth(1)
        .unwrap_or_default();
    let gpl = version
        .split_whitespace()
        .any(|flag| flag == "--enable-gpl");
    let mut encoders = parse_encoders(listing);
    // A listing that names x265 without the GPL flag is not trusted.
    encoders.retain(|&encoder| gpl || encoder != Encoder::X265);

    Build {
        version: name.to_owned(),
        gpl,
        encoders,
    }
}

#[cfg(test)]
mod tests;
