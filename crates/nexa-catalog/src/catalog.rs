use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use crate::{
    columns::ColumnFilters,
    facets::{Facets, label_seconds},
};

/// Records in the demo catalog.
pub(super) const DEMO_COUNT: usize = 480;
/// The first 96 of them form the demo Incoming queue.
const INCOMING_DEMO_COUNT: usize = 96;
pub const MAX_OPEN_FILES: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortMode {
    #[default]
    Newest,
    Oldest,
    NameAscending,
    NameDescending,
    LargestFirst,
    SmallestFirst,
    LongestFirst,
    ShortestFirst,
    ArtistAscending,
    ArtistDescending,
    CopyrightAscending,
    CopyrightDescending,
    HighestResolution,
    LowestResolution,
    /// A shuffle that stays the same for one seed, across pages and reloads.
    Random(u32),
}

const SHUFFLE_PRIME: u64 = 2_147_483_647;

/// Multiplier and offset of the shuffle for a seed, both below the prime.
pub(crate) fn shuffle_factors(seed: u32) -> (u64, u64) {
    let mixed = u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 16;

    (
        1_000_003 + mixed % (SHUFFLE_PRIME - 2_000_000),
        u64::from(seed) % SHUFFLE_PRIME,
    )
}

/// The same value as the catalog's `ORDER BY` for a random order.
fn shuffle_rank(id: u64, seed: u32) -> u64 {
    let (factor, offset) = shuffle_factors(seed);
    let mixed = (id % SHUFFLE_PRIME * factor + offset) % SHUFFLE_PRIME;

    mixed * mixed % SHUFFLE_PRIME
}

/// Orders known values, keeping unknown ones last in both directions.
fn known_first<T: Ord>(left: Option<T>, right: Option<T>, descending: bool) -> std::cmp::Ordering {
    match (left, right) {
        (Some(left), Some(right)) if descending => right.cmp(&left),
        (Some(left), Some(right)) => left.cmp(&right),
        (left, right) => right.is_some().cmp(&left.is_some()),
    }
}

impl SortMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Newest => nexa_util::i18n::text("Сначала новые"),
            Self::Oldest => nexa_util::i18n::text("Сначала старые"),
            Self::NameAscending => nexa_util::i18n::text("По имени А → Я"),
            Self::NameDescending => nexa_util::i18n::text("По имени Я → А"),
            Self::LargestFirst => nexa_util::i18n::text("Сначала большие"),
            Self::SmallestFirst => nexa_util::i18n::text("Сначала маленькие"),
            Self::LongestFirst => nexa_util::i18n::text("Сначала длинные"),
            Self::ShortestFirst => nexa_util::i18n::text("Сначала короткие"),
            Self::ArtistAscending => nexa_util::i18n::text("По автору А → Я"),
            Self::ArtistDescending => nexa_util::i18n::text("По автору Я → А"),
            Self::CopyrightAscending => nexa_util::i18n::text("По произведению А → Я"),
            Self::CopyrightDescending => nexa_util::i18n::text("По произведению Я → А"),
            Self::HighestResolution => nexa_util::i18n::text("Сначала высокое разрешение"),
            Self::LowestResolution => nexa_util::i18n::text("Сначала низкое разрешение"),
            Self::Random(_) => nexa_util::i18n::text("Случайный порядок"),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct BrowseFilter {
    pub path_search: bool,
    pub videos_only: bool,
    pub images_only: bool,
    pub gifs_only: bool,
    pub favorites_only: bool,
    pub sort: SortMode,
    pub facets: Facets,
}

pub fn browse_with_counts(
    entries: &[Entry],
    query: &str,
    filter: BrowseFilter,
) -> (Vec<usize>, [usize; 4]) {
    browse_with_columns(entries, query, filter, &ColumnFilters::default())
}

/// The same with the name filters of the Library table columns.
pub fn browse_with_columns(
    entries: &[Entry],
    query: &str,
    filter: BrowseFilter,
    columns: &ColumnFilters,
) -> (Vec<usize>, [usize; 4]) {
    let filename_prefixes = filter.path_search.then(|| {
        let query = normalized_path_query(query);
        entries
            .iter()
            .map(|entry| nexa_util::naming::name_key(&entry.details.filename).starts_with(&query))
            .collect::<Vec<_>>()
    });
    let mut visible = if filter.path_search {
        let query = normalized_path_query(query);
        entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry_path_key(entry).contains(&query))
            .map(|(index, _)| index)
            .collect()
    } else {
        matching(entries, query, false)
    };
    let now = SystemTime::now();
    visible.retain(|&index| {
        let entry = &entries[index];
        let favorite_matches = !filter.favorites_only || entry.favorite;

        favorite_matches && filter.facets.matches(entry, now) && columns.matches(entry)
    });
    let videos = visible
        .iter()
        .filter(|&&index| entries[index].video)
        .count();
    let gifs = visible
        .iter()
        .filter(|&&index| is_gif(&entries[index]))
        .count();
    let counts = [visible.len(), videos, visible.len() - videos - gifs, gifs];
    visible.retain(|&index| {
        let entry = &entries[index];
        let gif = is_gif(entry);

        (!filter.images_only || (!entry.video && !gif))
            && (!filter.videos_only || entry.video)
            && (!filter.gifs_only || gif)
    });
    visible.sort_by(|&left, &right| {
        let relevance = filename_prefixes
            .as_ref()
            .map_or(std::cmp::Ordering::Equal, |prefixes| {
                prefixes[right].cmp(&prefixes[left])
            });
        let order = match filter.sort {
            SortMode::NameAscending => nexa_util::naming::compare_names(
                &entries[left].details.filename,
                &entries[right].details.filename,
            ),
            SortMode::NameDescending => nexa_util::naming::compare_names(
                &entries[right].details.filename,
                &entries[left].details.filename,
            ),
            SortMode::Oldest => entries[left].modified.cmp(&entries[right].modified),
            SortMode::Newest => entries[right].modified.cmp(&entries[left].modified),
            SortMode::LargestFirst | SortMode::SmallestFirst => known_first(
                entries[left].details.size,
                entries[right].details.size,
                filter.sort == SortMode::LargestFirst,
            ),
            SortMode::LongestFirst | SortMode::ShortestFirst => known_first(
                entries[left].duration.as_deref().and_then(label_seconds),
                entries[right].duration.as_deref().and_then(label_seconds),
                filter.sort == SortMode::LongestFirst,
            ),
            SortMode::ArtistAscending | SortMode::ArtistDescending => known_first(
                entries[left]
                    .details
                    .artist
                    .as_deref()
                    .map(nexa_util::naming::name_key),
                entries[right]
                    .details
                    .artist
                    .as_deref()
                    .map(nexa_util::naming::name_key),
                filter.sort == SortMode::ArtistDescending,
            ),
            SortMode::CopyrightAscending | SortMode::CopyrightDescending => known_first(
                first_copyright(&entries[left]),
                first_copyright(&entries[right]),
                filter.sort == SortMode::CopyrightDescending,
            ),
            SortMode::HighestResolution | SortMode::LowestResolution => known_first(
                pixels(&entries[left]),
                pixels(&entries[right]),
                filter.sort == SortMode::HighestResolution,
            ),
            SortMode::Random(seed) => {
                shuffle_rank(left as u64, seed).cmp(&shuffle_rank(right as u64, seed))
            }
        };

        // Animations never interleave with still images in name order.
        let grouping = match filter.sort {
            SortMode::NameAscending | SortMode::NameDescending => {
                is_gif(&entries[left]).cmp(&is_gif(&entries[right]))
            }
            _ => std::cmp::Ordering::Equal,
        };

        relevance
            .then_with(|| grouping)
            .then_with(|| order)
            .then_with(|| left.cmp(&right))
    });

    (visible, counts)
}

fn first_copyright(entry: &Entry) -> Option<String> {
    entry
        .details
        .copyrights
        .iter()
        .map(|name| nexa_util::naming::name_key(name))
        .min()
}

fn pixels(entry: &Entry) -> Option<u64> {
    entry
        .details
        .resolution
        .map(|(width, height)| u64::from(width) * u64::from(height))
}

/// Whether the entry is an animated-image file, which has its own type filter
/// and its own place in name ordering.
pub fn is_gif(entry: &Entry) -> bool {
    !entry.video
        && std::path::Path::new(&entry.details.filename)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
}

fn normalized_path_query(query: &str) -> String {
    nexa_util::naming::name_key(&query.trim().replace('\\', "/"))
}

fn entry_path_key(entry: &Entry) -> String {
    let path = entry.path.to_string_lossy().replace('\\', "/");
    let relative = entry.details.relative_path.replace('\\', "/");

    nexa_util::naming::name_key(&format!("{path}\n{relative}"))
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub native_id: Option<i64>,
    pub title: String,
    pub path: PathBuf,
    pub video: bool,
    pub demo: bool,
    pub tags: Vec<String>,
    pub favorite: bool,
    pub extension: String,
    pub characters: String,
    pub duration: Option<String>,
    pub date_label: Option<String>,
    pub modified: Option<SystemTime>,
    pub details: EntryDetails,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct EntryDetails {
    pub order_position: Option<usize>,
    pub character_copyrights: Vec<(String, String)>,
    pub filename: String,
    pub relative_path: String,
    pub artist: Option<String>,
    pub copyrights: Vec<String>,
    pub size: Option<u64>,
    pub resolution: Option<(u32, u32)>,
    pub created_label: Option<String>,
    /// `video_metadata.fps_num / fps_den`.
    #[serde(default)]
    pub fps: Option<f64>,
    #[serde(default)]
    pub codec: Option<String>,
    /// `video_metadata.bitrate_bps` in Mbit/s.
    #[serde(default)]
    pub bitrate_mbps: Option<f64>,
    /// `media.needs_distribution`: queued again for redistribution.
    #[serde(default)]
    pub needs_distribution: bool,
    /// Mock `item.path` shown for demo records, whose `Entry::path` is the
    /// bundled preview image.
    #[serde(default)]
    pub demo_path: Option<String>,
}

impl Entry {
    /// The file path shown to the user: a mock path in demo sessions, otherwise
    /// the real file path.
    pub fn display_path(&self) -> String {
        self.details
            .demo_path
            .clone()
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

pub fn demo_entries() -> Vec<Entry> {
    (0..DEMO_COUNT)
        .map(|index| Entry {
            native_id: None,
            title: demo_title(index).into(),
            path: crate::demo_assets::preview_path(index),
            video: matches!(index % 12, 1 | 4 | 7 | 10 | 11),
            demo: true,
            tags: if index > 11 && index % 9 == 0 {
                Vec::new()
            } else {
                demo_tags(index).iter().map(|tag| (*tag).into()).collect()
            },
            favorite: index % 7 == 1 || index % 11 == 0,
            extension: if matches!(index % 12, 1 | 4 | 7 | 10 | 11) {
                "MP4"
            } else if index % 12 == 8 {
                "PNG"
            } else {
                "JPG"
            }
            .into(),
            characters: demo_characters(index).into(),
            duration: matches!(index % 12, 1 | 4 | 7 | 10 | 11).then(|| {
                let seconds = [21, 75, 8, 156, 42][index % 5];
                format!("{:02}:{:02}", seconds / 60, seconds % 60)
            }),
            date_label: Some(demo_date(index)),
            modified: Some(
                SystemTime::UNIX_EPOCH + Duration::from_secs(1_791_402_300 - index as u64 * 5_760),
            ),
            details: demo_details(index),
        })
        .collect()
}

/// Demo Incoming files: `Capture NNN.ext` under an
/// `Images`/`Videos` folder, with metadata and favorites cleared.
pub fn incoming_demo_entries() -> Vec<Entry> {
    demo_entries()
        .into_iter()
        .take(INCOMING_DEMO_COUNT)
        .enumerate()
        .map(|(index, mut entry)| {
            entry.title = format!(
                "Capture {:03}.{}",
                index + 1,
                entry.extension.to_lowercase()
            );
            entry.details.filename = entry.title.clone();
            let folder = if entry.video { "Videos" } else { "Images" };
            entry.details.relative_path = format!("{folder}/{}", entry.title);
            entry.details.demo_path =
                Some(format!(r"C:\Media\Nexa staging\{folder}\{}", entry.title));
            entry.tags.clear();
            entry.characters.clear();
            entry.details.character_copyrights.clear();
            entry.details.artist = None;
            entry.details.copyrights.clear();
            entry.favorite = false;

            entry
        })
        .collect()
}

pub fn entry(path: PathBuf) -> Option<Entry> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let video = matches!(
        extension.as_str(),
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v"
    );
    let image = matches!(
        extension.as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "avif" | "heic" | "heif"
    );
    if !video && !image {
        return None;
    }

    let metadata = std::fs::metadata(&path).ok();
    let modified = metadata
        .as_ref()
        .and_then(|metadata| metadata.modified().ok());
    let filename = path.file_name()?.to_string_lossy().into_owned();
    let details = EntryDetails {
        filename: filename.clone(),
        relative_path: path.to_string_lossy().into_owned(),
        size: metadata.as_ref().map(|metadata| metadata.len()),
        created_label: metadata
            .as_ref()
            .and_then(|metadata| metadata.created().ok())
            .map(format_date),
        ..Default::default()
    };

    Some(Entry {
        native_id: None,
        title: filename,
        path,
        video,
        demo: false,
        tags: Vec::new(),
        favorite: false,
        extension: extension.to_uppercase(),
        characters: String::new(),
        duration: None,
        date_label: modified.map(format_date),
        modified,
        details,
    })
}

fn format_date(time: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(time)
        .format("%d.%m.%Y %H:%M")
        .to_string()
}

fn demo_details(index: usize) -> EntryDetails {
    let video = matches!(index % 12, 1 | 4 | 7 | 10 | 11);
    let group = (index + index / 12) % 6;
    let artist = format!(
        "{} {:03}",
        ["Mira", "Sora", "Aster", "Yuki"][index / 12 % 4],
        index + 1
    );
    let title = if video {
        format!(" - {}", demo_title(index))
    } else {
        String::new()
    };
    let extension = if video {
        "mp4"
    } else if index % 12 == 8 {
        "png"
    } else {
        "jpg"
    };
    let filename = format!(
        "{}{title} [{artist}].{extension}",
        demo_characters(index).replace(", ", " х ")
    );
    let copyrights: Vec<String> = if matches!(group, 2 | 5) {
        vec!["Wonderland".into(), "Lunar Tales".into()]
    } else {
        vec![
            if group < 3 {
                "Wonderland"
            } else {
                "Lunar Tales"
            }
            .into(),
        ]
    };

    EntryDetails {
        order_position: None,
        character_copyrights: demo_characters(index)
            .split(", ")
            .map(|name| (name.to_owned(), copyrights[0].clone()))
            .collect(),
        relative_path: String::new(),
        artist: Some(artist),
        copyrights,
        size: Some(if video {
            ((128.0 + index as f64 * 1.35) * 1024.0_f64.powi(2)) as u64
        } else {
            (3 + index % 15) as u64 * 1024 * 1024
        }),
        resolution: Some(if video { (3840, 2160) } else { (6000, 4000) }),
        created_label: Some(demo_date(index + 15)),
        fps: video.then_some(29.97),
        codec: video.then(|| "H.264 / AVC".to_owned()),
        bitrate_mbps: video.then_some(50.2),
        needs_distribution: false,
        demo_path: Some(format!(r"C:\Media\Nexa demo\{filename}")),
        filename,
    }
}

pub fn tag_counts(entries: &[Entry]) -> Vec<(String, usize)> {
    let mut counts = BTreeMap::new();
    for entry in entries {
        for tag in &entry.tags {
            *counts.entry(tag.clone()).or_insert(0_usize) += 1;
        }
    }
    let mut tags: Vec<_> = counts.into_iter().collect();
    tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    tags
}

fn demo_title(index: usize) -> &'static str {
    const TITLES: [&str; 12] = [
        "Alice",
        "Above the city",
        "Alice, Bob, Carol",
        "Luna",
        "A moment of stillness",
        "Luna, Kai, Nova",
        "Alice",
        "Golden hour in the forest",
        "Alice, Bob, Carol",
        "Luna",
        "The city never sleeps",
        "Under the northern lights",
    ];
    if matches!(index % 12, 1 | 4 | 7 | 10 | 11) {
        TITLES[index % TITLES.len()]
    } else {
        demo_characters(index)
    }
}

fn demo_characters(index: usize) -> &'static str {
    const GROUPS: [&str; 6] = [
        "Alice",
        "Alice, Bob",
        "Alice, Bob, Carol",
        "Luna",
        "Luna, Kai",
        "Luna, Kai, Nova",
    ];
    GROUPS[(index + index / 12) % GROUPS.len()]
}

// Demo fixture clock: 2026-10-07 19:45, 96 minutes apart.
fn demo_date(index: usize) -> String {
    let elapsed = index * 96;
    let start = 19 * 60 + 45;
    let days = elapsed.saturating_sub(start).div_ceil(1440);
    let minutes = (start + days * 1440).saturating_sub(elapsed);
    let (mut year, mut month, mut day) = (2026, 10_usize, 7_usize);

    for _ in 0..days {
        if day > 1 {
            day -= 1;
        } else {
            if month == 1 {
                year -= 1;
                month = 12;
            } else {
                month -= 1;
            }
            day = match month {
                4 | 6 | 9 | 11 => 30,
                2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
                2 => 28,
                _ => 31,
            };
        }
    }

    format!(
        "{day:02}.{month:02}.{year} {:02}:{:02}",
        minutes / 60,
        minutes % 60
    )
}

fn demo_tags(index: usize) -> &'static [&'static str] {
    const TAGS: [&[&str]; 12] = [
        &["Nature", "Mountains"],
        &["Drone", "City", "Sunset"],
        &["Nature", "Water"],
        &["Travel", "Sunset"],
        &["Nature", "Sea"],
        &["City", "Night"],
        &["Nature", "Mountains", "Travel"],
        &["Nature", "Forest"],
        &["Nature", "Lake"],
        &["Travel", "Summer"],
        &["City", "Timelapse"],
        &["Nature", "Night"],
    ];
    TAGS[index % TAGS.len()]
}

/// A `name (copyright)` term selects the character of that copyright only.
fn qualified_character_match(entry: &Entry, term: &str) -> bool {
    let candidates = nexa_util::naming::qualified_name_keys(term);

    entry
        .details
        .character_copyrights
        .iter()
        .any(|(name, copyright)| {
            let name = nexa_util::naming::name_key(name);
            let copyright = nexa_util::naming::name_key(copyright);

            candidates.iter().any(|(wanted_name, wanted_copyright)| {
                *wanted_name == name && *wanted_copyright == copyright
            })
        })
}

fn has_value(entry: &Entry, term: &str) -> bool {
    entry
        .tags
        .iter()
        .chain(entry.details.copyrights.iter())
        .chain(entry.details.artist.iter())
        .any(|value| nexa_util::naming::name_key(value) == term)
        || entry
            .characters
            .split(", ")
            .any(|value| nexa_util::naming::name_key(value) == term)
        || qualified_character_match(entry, term)
}

pub fn matching(entries: &[Entry], query: &str, videos_only: bool) -> Vec<usize> {
    let terms: Vec<_> = query
        .split(';')
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(nexa_util::naming::name_key)
        .collect();
    // `-term` excludes, unless a value itself starts with that hyphen.
    let terms: Vec<_> = terms
        .into_iter()
        .map(|term| match term.strip_prefix('-') {
            Some(rest) if !rest.is_empty() => {
                let literal = entries.iter().any(|entry| has_value(entry, &term));

                if literal {
                    (term, false)
                } else {
                    (rest.to_owned(), true)
                }
            }
            _ => (term, false),
        })
        .collect();
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            let matches = terms.iter().all(|(term, excluded)| {
                let local_filename_match = !entry.demo
                    && nexa_util::naming::name_key(&entry.details.filename).contains(term);

                (has_value(entry, term) || local_filename_match) != *excluded
            });

            (!videos_only || entry.video) && matches
        })
        .map(|(index, _)| index)
        .collect()
}

#[cfg(test)]
mod tests;
