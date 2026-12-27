//! The choices of the technical filters and their names.

use nexa_catalog::facets::{Age, FileSize, Length, Orientation, Resolution};
use nexa_util::i18n::text;

pub(crate) const ORIENTATIONS: [Orientation; 4] = [
    Orientation::Any,
    Orientation::Landscape,
    Orientation::Portrait,
    Orientation::Square,
];

pub(crate) const RESOLUTIONS: [Resolution; 6] = [
    Resolution::Any,
    Resolution::BelowHd,
    Resolution::Hd,
    Resolution::FullHd,
    Resolution::Qhd,
    Resolution::Uhd,
];

pub(crate) const LENGTHS: [Length; 5] = [
    Length::Any,
    Length::UnderMinute,
    Length::ToFiveMinutes,
    Length::ToTwentyMinutes,
    Length::Longer,
];

pub(crate) const AGES: [Age; 4] = [Age::Any, Age::Week, Age::Month, Age::Year];

pub(crate) const SIZES: [FileSize; 5] = [
    FileSize::Any,
    FileSize::Under10Mb,
    FileSize::To100Mb,
    FileSize::To1Gb,
    FileSize::Larger,
];

pub(crate) fn orientation_label(value: Orientation) -> &'static str {
    match value {
        Orientation::Any => text("Любая"),
        Orientation::Landscape => text("Горизонтальные"),
        Orientation::Portrait => text("Вертикальные"),
        Orientation::Square => text("Квадратные"),
    }
}

pub(crate) fn resolution_label(value: Resolution) -> &'static str {
    match value {
        Resolution::Any => text("Любое"),
        Resolution::BelowHd => "< 720p",
        Resolution::Hd => "720p+",
        Resolution::FullHd => "1080p+",
        Resolution::Qhd => "1440p+",
        Resolution::Uhd => "4K+",
    }
}

pub(crate) fn length_label(value: Length) -> &'static str {
    match value {
        Length::Any => text("Любая"),
        Length::UnderMinute => text("До 1 мин"),
        Length::ToFiveMinutes => text("1–5 мин"),
        Length::ToTwentyMinutes => text("5–20 мин"),
        Length::Longer => text("От 20 мин"),
    }
}

pub(crate) fn age_label(value: Age) -> &'static str {
    match value {
        Age::Any => text("Любая"),
        Age::Week => text("7 дней"),
        Age::Month => text("30 дней"),
        Age::Year => text("Год"),
    }
}

pub(crate) fn size_label(value: FileSize) -> &'static str {
    match value {
        FileSize::Any => text("Любой"),
        FileSize::Under10Mb => text("До 10 МБ"),
        FileSize::To100Mb => text("10–100 МБ"),
        FileSize::To1Gb => text("100 МБ – 1 ГБ"),
        FileSize::Larger => text("От 1 ГБ"),
    }
}
