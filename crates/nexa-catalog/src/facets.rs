//! Filters over the technical fields of a file: orientation, resolution,
//! duration, date and format.
//!
//! A file whose field is unknown never passes a filter on that field.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::catalog::Entry;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    #[default]
    Any,
    Landscape,
    Portrait,
    Square,
}

/// By the shorter side, so a portrait 1080x1920 file counts as 1080p.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Resolution {
    #[default]
    Any,
    BelowHd,
    Hd,
    FullHd,
    Qhd,
    Uhd,
}

/// Videos only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Length {
    #[default]
    Any,
    UnderMinute,
    ToFiveMinutes,
    ToTwentyMinutes,
    Longer,
}

/// By the file's modification time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Age {
    #[default]
    Any,
    Week,
    Month,
    Year,
}

impl Age {
    fn cutoff(self, now: SystemTime) -> Option<SystemTime> {
        let days = match self {
            Self::Any => return None,
            Self::Week => 7,
            Self::Month => 30,
            Self::Year => 365,
        };

        now.checked_sub(Duration::from_secs(days * 24 * 60 * 60))
    }
}

/// File size ranges; a megabyte is 1,048,576 bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileSize {
    #[default]
    Any,
    Under10Mb,
    To100Mb,
    To1Gb,
    Larger,
}

impl FileSize {
    /// Lowest size included and lowest size excluded.
    fn bounds(self) -> Option<(u64, u64)> {
        const MB: u64 = 1024 * 1024;

        match self {
            Self::Any => None,
            Self::Under10Mb => Some((0, 10 * MB)),
            Self::To100Mb => Some((10 * MB, 100 * MB)),
            Self::To1Gb => Some((100 * MB, 1024 * MB)),
            Self::Larger => Some((1024 * MB, i64::MAX as u64)),
        }
    }
}

/// Format groups offered as filters, with the extensions of each.
pub const FORMATS: [(&str, &[&str]); 11] = [
    ("JPEG", &["jpg", "jpeg"]),
    ("PNG", &["png"]),
    ("WebP", &["webp"]),
    ("GIF", &["gif"]),
    ("AVIF", &["avif"]),
    ("HEIC", &["heic", "heif"]),
    ("MP4", &["mp4", "m4v"]),
    ("MKV", &["mkv"]),
    ("WebM", &["webm"]),
    ("MOV", &["mov"]),
    ("AVI", &["avi"]),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facets {
    pub orientation: Orientation,
    pub resolution: Resolution,
    pub length: Length,
    pub age: Age,
    pub size: FileSize,
    /// Bit per [`FORMATS`] group; none set means any format.
    formats: u16,
}

impl Facets {
    pub fn has_format(&self, group: usize) -> bool {
        self.formats & (1 << group) != 0
    }

    pub fn toggle_format(&mut self, group: usize) {
        self.formats ^= 1 << group;
    }

    /// Number of filter groups in use.
    pub fn active(&self) -> usize {
        usize::from(self.orientation != Orientation::Any)
            + usize::from(self.resolution != Resolution::Any)
            + usize::from(self.length != Length::Any)
            + usize::from(self.age != Age::Any)
            + usize::from(self.size != FileSize::Any)
            + usize::from(self.formats != 0)
    }

    fn extensions(&self) -> impl Iterator<Item = &'static str> + '_ {
        FORMATS
            .iter()
            .enumerate()
            .filter(|(group, _)| self.has_format(*group))
            .flat_map(|(_, (_, extensions))| extensions.iter().copied())
    }

    /// `AND` conditions over `media m` and `video_metadata v`. Every value is
    /// a constant of this module or a number, so none is bound.
    pub(crate) fn sql(&self, now: SystemTime) -> String {
        let mut sql = String::new();

        sql.push_str(match self.orientation {
            Orientation::Any => "",
            Orientation::Landscape => " AND m.width>m.height",
            Orientation::Portrait => " AND m.width<m.height",
            Orientation::Square => " AND m.width=m.height",
        });
        sql.push_str(match self.resolution {
            Resolution::Any => "",
            Resolution::BelowHd => " AND min(m.width,m.height)<720",
            Resolution::Hd => " AND min(m.width,m.height)>=720",
            Resolution::FullHd => " AND min(m.width,m.height)>=1080",
            Resolution::Qhd => " AND min(m.width,m.height)>=1440",
            Resolution::Uhd => " AND min(m.width,m.height)>=2160",
        });
        sql.push_str(match self.length {
            Length::Any => "",
            Length::UnderMinute => " AND m.kind='video' AND v.duration_ms<60000",
            Length::ToFiveMinutes => {
                " AND m.kind='video' AND v.duration_ms>=60000 AND v.duration_ms<300000"
            }
            Length::ToTwentyMinutes => {
                " AND m.kind='video' AND v.duration_ms>=300000 AND v.duration_ms<1200000"
            }
            Length::Longer => " AND m.kind='video' AND v.duration_ms>=1200000",
        });

        if let Some((from, below)) = self.size.bounds() {
            sql.push_str(&format!(
                " AND m.size_bytes>={from} AND m.size_bytes<{below}"
            ));
        }

        if let Some(cutoff) = self.age.cutoff(now) {
            let millis = cutoff
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as i64);
            sql.push_str(&format!(" AND m.file_modified_at>={millis}"));
        }

        if self.formats != 0 {
            let list = self
                .extensions()
                .map(|extension| format!("'{extension}'"))
                .collect::<Vec<_>>()
                .join(",");
            sql.push_str(&format!(" AND lower(m.extension) IN ({list})"));
        }

        sql
    }

    /// The same filters for session-only records.
    pub(crate) fn matches(&self, entry: &Entry, now: SystemTime) -> bool {
        let size = entry.details.resolution;
        let shorter = size.map(|(width, height)| width.min(height));
        let seconds = entry
            .video
            .then(|| entry.duration.as_deref().and_then(label_seconds))
            .flatten();

        let orientation = match self.orientation {
            Orientation::Any => true,
            Orientation::Landscape => size.is_some_and(|(width, height)| width > height),
            Orientation::Portrait => size.is_some_and(|(width, height)| width < height),
            Orientation::Square => size.is_some_and(|(width, height)| width == height),
        };
        let resolution = match self.resolution {
            Resolution::Any => true,
            Resolution::BelowHd => shorter.is_some_and(|side| side < 720),
            Resolution::Hd => shorter.is_some_and(|side| side >= 720),
            Resolution::FullHd => shorter.is_some_and(|side| side >= 1080),
            Resolution::Qhd => shorter.is_some_and(|side| side >= 1440),
            Resolution::Uhd => shorter.is_some_and(|side| side >= 2160),
        };
        let length = match self.length {
            Length::Any => true,
            Length::UnderMinute => seconds.is_some_and(|value| value < 60),
            Length::ToFiveMinutes => seconds.is_some_and(|value| (60..300).contains(&value)),
            Length::ToTwentyMinutes => seconds.is_some_and(|value| (300..1200).contains(&value)),
            Length::Longer => seconds.is_some_and(|value| value >= 1200),
        };
        let age = self
            .age
            .cutoff(now)
            .is_none_or(|cutoff| entry.modified.is_some_and(|modified| modified >= cutoff));
        let format = self.formats == 0
            || self
                .extensions()
                .any(|extension| entry.extension.eq_ignore_ascii_case(extension));

        let bytes = self.size.bounds().is_none_or(|(from, below)| {
            entry
                .details
                .size
                .is_some_and(|size| (from..below).contains(&size))
        });

        orientation && resolution && length && age && bytes && format
    }
}

/// Seconds of a `m:ss` or `h:mm:ss` duration label.
pub(crate) fn label_seconds(label: &str) -> Option<u64> {
    label.split(':').try_fold(0_u64, |total, part| {
        Some(total * 60 + part.trim().parse::<u64>().ok()?)
    })
}
