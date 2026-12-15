//! Audio tracks and subtitles of the viewer's video: menu entries, the saved
//! choice for a file and the subtitle look handed to cadence.
//!
//! The engine lists the tracks and switches them; this module only decides
//! how they are named and which one to restore.

use cadence_gpui::{
    SubtitleShadow, SubtitleStyle,
    cadence::{AudioTrack, SubtitleSource, SubtitleTrack},
};
use nexa_appearance::{Role, paint, tint};
use nexa_platform::config::{SubtitleBackdrop, SubtitleLook, SubtitlePosition, SubtitleSize};

/// A row of a track menu: the name and a short technical line below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) title: String,
    pub(super) detail: String,
}

/// The language written in itself, as the menu boards show it.
fn language_name(code: &str) -> Option<&'static str> {
    let primary = code.split(['-', '_']).next().unwrap_or(code);

    Some(match primary.to_ascii_lowercase().as_str() {
        "rus" | "ru" => "Русский",
        "eng" | "en" => "English",
        "jpn" | "ja" => "日本語",
        "ukr" | "uk" => "Українська",
        "deu" | "ger" | "de" => "Deutsch",
        "fra" | "fre" | "fr" => "Français",
        "spa" | "es" => "Español",
        "ita" | "it" => "Italiano",
        "por" | "pt" => "Português",
        "pol" | "pl" => "Polski",
        "tur" | "tr" => "Türkçe",
        "kor" | "ko" => "한국어",
        "zho" | "chi" | "zh" => "中文",
        "ara" | "ar" => "العربية",
        "nld" | "dut" | "nl" => "Nederlands",
        "swe" | "sv" => "Svenska",
        "ces" | "cze" | "cs" => "Čeština",
        _ => return None,
    })
}

/// "Русский", the raw code for an unknown language, or `None` without one.
fn language_label(language: Option<&str>) -> Option<String> {
    let code = language?.trim();
    if code.is_empty() || code.eq_ignore_ascii_case("und") {
        return None;
    }

    Some(language_name(code).map_or_else(|| code.to_uppercase(), str::to_owned))
}

fn channel_layout(channels: u16) -> String {
    match channels {
        1 => "1.0".into(),
        2 => "2.0".into(),
        3 => "2.1".into(),
        4 => "4.0".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        other => format!("{other}ch"),
    }
}

/// The name of a track: its language and, when the file names it, the title.
fn track_title(language: Option<&str>, title: Option<&str>, number: usize) -> String {
    let title = title.map(str::trim).filter(|title| !title.is_empty());
    let language = language_label(language);

    match (language, title) {
        (Some(language), Some(title)) if !title.eq_ignore_ascii_case(&language) => {
            format!("{language} · {title}")
        }
        (Some(language), _) => language,
        (None, Some(title)) => title.to_owned(),
        (None, None) => {
            nexa_util::i18n::text("Дорожка {number}").replace("{number}", &number.to_string())
        }
    }
}

/// `number` is the position in the menu, counted from 1.
pub(super) fn audio_entry(track: &AudioTrack, number: usize) -> Entry {
    Entry {
        title: track_title(track.language.as_deref(), track.title.as_deref(), number),
        detail: format!(
            "{} · {}",
            track.codec.name().to_uppercase(),
            channel_layout(track.channels)
        ),
    }
}

pub(super) fn subtitle_entry(track: &SubtitleTrack, number: usize) -> Entry {
    let detail = match &track.source {
        SubtitleSource::Stream { .. } => nexa_util::i18n::text("встроенные").to_owned(),
        SubtitleSource::File(path) => {
            let extension = path
                .extension()
                .map(|extension| extension.to_string_lossy().to_lowercase())
                .unwrap_or_default();

            nexa_util::i18n::text("файл · .{extension}").replace("{extension}", &extension)
        }
    };
    // A file track is named by its file name, which the menu does not repeat.
    let title = match &track.source {
        SubtitleSource::File(_) if track.language.is_some() => {
            track_title(track.language.as_deref(), None, number)
        }
        _ => track_title(track.language.as_deref(), track.title.as_deref(), number),
    };

    Entry { title, detail }
}

/// The saved track for a file, when the file still has it and it can play.
pub(super) fn restorable_audio(tracks: &[AudioTrack], remembered: Option<usize>) -> Option<usize> {
    let wanted = remembered?;

    tracks
        .iter()
        .find(|track| track.id == wanted && track.supported)
        .map(|track| track.id)
}

/// The cadence style for a saved look. Colors come from the shared palette:
/// white text on the dark media colors, in every theme.
pub(super) fn style_for(look: SubtitleLook) -> SubtitleStyle {
    let (background, outline_width, shadow) = match look.backdrop {
        SubtitleBackdrop::Plate => (Some(tint(Role::MediaScrim, 0xb3).into()), 0.0, None),
        SubtitleBackdrop::Outline => (None, 0.07, None),
        SubtitleBackdrop::Shadow => (
            None,
            0.0,
            Some(SubtitleShadow {
                color: tint(Role::MediaBackdrop, 0xe6).into(),
                ..SubtitleShadow::default()
            }),
        ),
    };

    SubtitleStyle {
        color: paint(Role::OnMedia).into(),
        outline_color: paint(Role::MediaBackdrop).into(),
        background,
        outline_width,
        shadow,
        scale: match look.size {
            SubtitleSize::Small => 0.8,
            SubtitleSize::Medium => 1.0,
            SubtitleSize::Large => 1.3,
        },
        margin_vertical: match look.position {
            SubtitlePosition::AbovePanel => 0.18,
            SubtitlePosition::BottomOfPicture => 0.05,
        },
        ..SubtitleStyle::default()
    }
}

/// One press of the delay stepper, in milliseconds.
pub(super) const DELAY_STEP_MS: i64 = 100;
/// The delay never goes beyond this, either way.
const DELAY_LIMIT_MS: i64 = 60_000;

/// The delay after one step; `direction` is `1` or `-1`, and it stays within the limit.
pub(super) fn step_delay(current_ms: i64, direction: i64) -> i64 {
    (current_ms + direction * DELAY_STEP_MS).clamp(-DELAY_LIMIT_MS, DELAY_LIMIT_MS)
}

/// The delay in seconds with one decimal and a sign for non-zero values:
/// "+0,5 с" in Russian, "+0.5 s" in English.
pub(super) fn delay_label(delay_ms: i64) -> String {
    let tenths = (delay_ms as f64 / 100.0).round() as i64;
    let sign = match tenths.signum() {
        1 => "+",
        -1 => "−",
        _ => "",
    };
    let value = format!("{sign}{}.{}", tenths.abs() / 10, tenths.abs() % 10);

    if nexa_util::i18n::english() {
        format!("{value} s")
    } else {
        format!("{} с", value.replace('.', ","))
    }
}
