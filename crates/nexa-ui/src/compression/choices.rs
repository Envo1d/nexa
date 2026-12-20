//! What the dialog preselects and allows; no interface state.

use nexa_ffmpeg::{
    encode::{AudioMode, Codec, Container, Encoder, Fps, MediaInfo, Resolution, Settings},
    process::Available,
};

pub(super) const STANDARD_FPS: [u32; 5] = [12, 24, 30, 60, 120];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FpsChoice {
    Standard(u32),
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Choices {
    pub(super) encoder: Encoder,
    pub(super) resolution: Resolution,
    pub(super) fps: FpsChoice,
    pub(super) audio: AudioMode,
    pub(super) container: Container,
}

/// The largest resolution class among the sources; larger ones are disabled.
pub(super) fn max_resolution<'a>(infos: impl IntoIterator<Item = &'a MediaInfo>) -> Resolution {
    infos
        .into_iter()
        .map(|info| Resolution::of(info.width, info.height))
        .max()
        .unwrap_or(Resolution::P720)
}

pub(super) fn max_fps<'a>(infos: impl IntoIterator<Item = &'a MediaInfo>) -> Option<Fps> {
    infos
        .into_iter()
        .filter_map(|info| info.fps)
        .max_by(|a, b| a.value().total_cmp(&b.value()))
}

/// The standard button that stands for this rate: 30 for 29.97.
fn standard_fps(fps: Fps) -> Option<u32> {
    STANDARD_FPS.into_iter().find(|&standard| {
        let standard = f64::from(standard);

        (fps.value() - standard).abs() < 0.05 || (fps.value() * 1.001 - standard).abs() < 0.05
    })
}

pub(super) fn has_codec(available: &[Available], codec: Codec) -> bool {
    available.iter().any(|item| item.encoder.codec() == codec)
}

impl Choices {
    /// The source's own resolution and frame rate, AV1 when it works, and the
    /// text the custom frame rate field starts with.
    pub(super) fn initial(infos: &[&MediaInfo], available: &[Available]) -> Option<(Self, String)> {
        let encoder = available
            .iter()
            .map(|item| item.encoder)
            .find(|encoder| encoder.codec() == Codec::Av1)
            .or_else(|| available.first().map(|item| item.encoder))?;
        let rate = max_fps(infos.iter().copied());
        let fps = match rate {
            Some(rate) => standard_fps(rate).map_or(FpsChoice::Custom, FpsChoice::Standard),
            None => FpsChoice::Standard(30),
        };
        let decimal = if nexa_util::i18n::english() { '.' } else { ',' };
        let custom = rate.map(|rate| rate.label(decimal)).unwrap_or_default();

        Some((
            Self {
                encoder,
                resolution: max_resolution(infos.iter().copied()),
                fps,
                audio: AudioMode::CopyOrOpus,
                container: Container::Mp4,
            },
            custom,
        ))
    }

    /// Switches to the first working encoder of `codec`, hardware first.
    pub(super) fn set_codec(&mut self, codec: Codec, available: &[Available]) {
        if let Some(item) = available.iter().find(|item| item.encoder.codec() == codec) {
            self.set_encoder(item.encoder);
        }
    }

    pub(super) fn set_encoder(&mut self, encoder: Encoder) {
        self.encoder = encoder;
        if encoder.codec() == Codec::Hevc {
            self.container = Container::Mp4;
        }
    }

    pub(super) fn requested_fps(&self, custom: &str) -> Option<Fps> {
        match self.fps {
            FpsChoice::Standard(value) => Some(Fps::whole(value)),
            FpsChoice::Custom => Fps::parse(custom),
        }
    }

    /// The job settings, or `None` while the custom rate is not a number.
    pub(super) fn settings(&self, available: &[Available], custom: &str) -> Option<Settings> {
        let item = available.iter().find(|item| item.encoder == self.encoder)?;

        Some(Settings {
            encoder: self.encoder,
            ten_bit: item.ten_bit,
            resolution: self.resolution,
            fps: self.requested_fps(custom)?,
            container: self.container,
            audio: self.audio,
        })
    }
}
