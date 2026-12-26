//! Persistent GPUI preferences and application storage locations.
//!
//! The layout is compatible with the previous version's, so existing data keeps
//! working. `dev` scopes `settings.json`, the database, logs and thumbnails under
//! the `dev` subdirectory, while `production` uses the root `ProjectDirs`
//! locations.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

const CONFIG_FILE: &str = "settings.json";
const WINDOW_STATE_FILE: &str = "window-state.json";
const PLAYER_PREFS_FILE: &str = "player.json";
const FFMPEG_PREFS_FILE: &str = "ffmpeg.json";
const LARGE_FILES_PREFS_FILE: &str = "large-files.json";
const TRACK_MEMORY_FILE: &str = "player-tracks.json";
const PLAYBACK_MEMORY_FILE: &str = "player-positions.json";
const PROJECT_QUALIFIER: &str = "com";
const PROJECT_ORGANIZATION: &str = "Envo1d";
const PROJECT_APPLICATION: &str = "NexaNew";

type ConfigResult<T> = Result<T, String>;

/// Storage mode: dev-scoped or production directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dev,
    Production,
}

impl Mode {
    pub fn from_build() -> Self {
        if cfg!(debug_assertions) {
            Self::Dev
        } else {
            Self::Production
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Production => "production",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locale {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "ru")]
    Russian,
}

impl Locale {
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::English,
            2 => Self::Russian,
            _ => Self::System,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::System => 0,
            Self::English => 1,
            Self::Russian => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    // Aliases keep settings written before the redesign loadable; the next save
    // stores the replacement name.
    #[default]
    #[serde(alias = "graphite")]
    MidnightViolet,
    #[serde(alias = "paper", alias = "arctic-blue")]
    Mist,
    #[serde(alias = "rosewood", alias = "forest")]
    Aurora,
    #[serde(alias = "warm-amber")]
    Sunset,
    Amber,
    Sand,
}

impl Theme {
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Mist,
            2 => Self::Aurora,
            3 => Self::Sunset,
            4 => Self::Amber,
            5 => Self::Sand,
            _ => Self::MidnightViolet,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::MidnightViolet => 0,
            Self::Mist => 1,
            Self::Aurora => 2,
            Self::Sunset => 3,
            Self::Amber => 4,
            Self::Sand => 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub library_path: Option<String>,
    pub staging_path: Option<String>,
    pub copyright_directory: bool,
    pub artist_directory: bool,
    pub character_separator: String,
    pub video_subfolder: String,
    pub gif_subfolder: String,
    pub sync_structure: bool,
    pub auto_scan: bool,
    pub auto_update_check: bool,
    pub locale: Locale,
    pub theme: Theme,
    pub window_background: WindowBackground,
    /// Limit of the thumbnail cache, in mebibytes.
    ///
    /// This and the next field are written only when they differ from the
    /// defaults: earlier versions reject unknown fields, so an untouched
    /// installation can still be downgraded without losing its settings.
    #[serde(skip_serializing_if = "is_default_cache_mb")]
    pub thumbnail_cache_mb: u64,
    /// Whether thumbnails are prepared in the background.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub thumbnail_pregeneration: bool,
}

/// The cache limit of a configuration that does not name one.
pub const DEFAULT_THUMBNAIL_CACHE_MB: u64 = 512;
/// Limits offered in Settings, in mebibytes.
pub const THUMBNAIL_CACHE_CHOICES_MB: [u64; 6] = [256, 512, 1024, 2048, 5120, 10_240];
/// Hand-edited values outside this range are replaced by the default.
const THUMBNAIL_CACHE_LIMIT_MB: std::ops::RangeInclusive<u64> = 64..=102_400;

fn is_default_cache_mb(value: &u64) -> bool {
    *value == DEFAULT_THUMBNAIL_CACHE_MB
}

impl Default for Config {
    fn default() -> Self {
        Self {
            library_path: None,
            staging_path: None,
            copyright_directory: true,
            artist_directory: true,
            character_separator: " х ".into(),
            video_subfolder: "Videos".into(),
            gif_subfolder: "Animations".into(),
            sync_structure: false,
            auto_scan: false,
            auto_update_check: false,
            locale: Locale::default(),
            theme: Theme::default(),
            window_background: WindowBackground::default(),
            thumbnail_cache_mb: DEFAULT_THUMBNAIL_CACHE_MB,
            thumbnail_pregeneration: false,
        }
    }
}

impl Config {
    pub fn thumbnail_cache_bytes(&self) -> u64 {
        self.thumbnail_cache_mb * 1024 * 1024
    }

    pub fn same_disk_structure(&self, other: &Self) -> bool {
        self.sync_structure == other.sync_structure
            && self.library_path == other.library_path
            && self.copyright_directory == other.copyright_directory
            && self.artist_directory == other.artist_directory
            && self.character_separator == other.character_separator
            && self.video_subfolder == other.video_subfolder
            && self.gif_subfolder == other.gif_subfolder
    }
}

/// Video player choices kept across sessions.
///
/// They live in their own file beside the settings: `Config` rejects unknown
/// fields, so adding them there would make other versions discard the settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlayerPrefs {
    pub volume: f32,
    pub repeat: bool,
    pub speed: f64,
    pub subtitles: SubtitleLook,
    /// Set once the hint about dragging a VR picture has been answered.
    pub vr_hint_seen: bool,
}

impl Default for PlayerPrefs {
    fn default() -> Self {
        Self {
            volume: 1.0,
            repeat: false,
            speed: 1.0,
            subtitles: SubtitleLook::default(),
            vr_hint_seen: false,
        }
    }
}

/// How text subtitles are drawn; one choice for every video.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SubtitleLook {
    pub backdrop: SubtitleBackdrop,
    pub size: SubtitleSize,
    pub position: SubtitlePosition,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubtitleBackdrop {
    /// A dark box behind the text.
    #[default]
    Plate,
    /// A dark outline around the glyphs.
    Outline,
    /// A soft dark shadow under the glyphs.
    Shadow,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubtitleSize {
    Small,
    #[default]
    Medium,
    Large,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubtitlePosition {
    /// Lifted so the control bar does not cover the text.
    #[default]
    AbovePanel,
    BottomOfPicture,
}

/// How a video's picture is laid out: flat, stereoscopic or surround.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ViewKind {
    /// An ordinary video.
    #[default]
    Flat,
    /// A 3D film with both eyes squeezed side by side.
    Sbs,
    /// A 3D film with two full-width eyes side by side.
    FullSbs,
    /// A 3D film with one eye above the other.
    TopBottom,
    /// VR 180 degrees, side by side.
    Vr180,
    /// VR 180 degrees from fisheye lenses, side by side.
    Fisheye,
    /// VR 360 degrees with one picture for both eyes.
    Vr360,
    /// VR 360 degrees, one eye above the other.
    Vr360TopBottom,
    /// VR 360 degrees, side by side.
    Vr360Sbs,
}

/// The view mode of one video, and the eye that is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ViewChoice {
    pub kind: ViewKind,
    pub right_eye: bool,
}

/// Where the user left the camera of a VR video, in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewCamera {
    pub yaw: f32,
    pub pitch: f32,
    pub fov: f32,
}

/// The audio track, view mode and camera chosen for each file, kept across
/// sessions.
///
/// Files are identified by a hash of their path, so the file holds no paths.
/// Only the most recent [`TrackMemory::LIMIT`] files are kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TrackMemory {
    audio: Vec<(u64, usize)>,
    views: Vec<(u64, ViewChoice)>,
    cameras: Vec<(u64, ViewCamera)>,
}

impl TrackMemory {
    pub const LIMIT: usize = 200;

    /// A stable identity of `path` that ignores letter case, as Windows does.
    pub fn file_key(path: &Path) -> u64 {
        let text = path.to_string_lossy().to_lowercase();

        text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    /// The stream index chosen earlier for the file, if any.
    pub fn audio_track(&self, key: u64) -> Option<usize> {
        self.audio
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, track)| *track)
    }

    /// Records the choice and makes it the most recent one.
    pub fn remember_audio_track(&mut self, key: u64, track: usize) {
        self.audio.retain(|(known, _)| *known != key);
        self.audio.push((key, track));

        if self.audio.len() > Self::LIMIT {
            let surplus = self.audio.len() - Self::LIMIT;
            self.audio.drain(..surplus);
        }
    }

    /// The view mode chosen earlier for the file; ordinary when none was.
    pub fn view(&self, key: u64) -> ViewChoice {
        self.views
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, choice)| *choice)
            .unwrap_or_default()
    }

    /// Records the view mode. An ordinary video needs no entry. A camera
    /// belongs to one kind of picture, so another kind forgets it.
    pub fn remember_view(&mut self, key: u64, choice: ViewChoice) {
        if self.view(key).kind != choice.kind {
            self.remember_camera(key, None);
        }

        self.views.retain(|(known, _)| *known != key);

        if choice.kind == ViewKind::Flat {
            return;
        }

        self.views.push((key, choice));

        if self.views.len() > Self::LIMIT {
            let surplus = self.views.len() - Self::LIMIT;
            self.views.drain(..surplus);
        }
    }

    /// The camera the user left for the file, if it was ever moved.
    pub fn camera(&self, key: u64) -> Option<ViewCamera> {
        self.cameras
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, camera)| *camera)
    }

    /// Records where the camera was left; `None` forgets it.
    pub fn remember_camera(&mut self, key: u64, camera: Option<ViewCamera>) {
        self.cameras.retain(|(known, _)| *known != key);

        let Some(camera) = camera else {
            return;
        };
        self.cameras.push((key, camera));

        if self.cameras.len() > Self::LIMIT {
            let surplus = self.cameras.len() - Self::LIMIT;
            self.cameras.drain(..surplus);
        }
    }
}

impl PlayerPrefs {
    const SPEED_RANGE: std::ops::RangeInclusive<f64> = 0.25..=2.0;

    /// Brings hand-edited or corrupted values back into their valid ranges.
    fn sanitized(self) -> Self {
        let defaults = Self::default();
        let volume = if self.volume.is_finite() {
            self.volume.clamp(0.0, 1.0)
        } else {
            defaults.volume
        };
        let speed = if Self::SPEED_RANGE.contains(&self.speed) {
            self.speed
        } else {
            defaults.speed
        };

        Self {
            volume,
            repeat: self.repeat,
            speed,
            subtitles: self.subtitles,
            vr_hint_seen: self.vr_hint_seen,
        }
    }
}

/// Whether Nexa has already offered to install the optional FFmpeg decoder.
///
/// Kept beside the settings for the same reason as [`PlayerPrefs`]. The offer
/// is made once; the option stays available in Settings afterwards.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FfmpegPrefs {
    pub offered: bool,
    /// An `ffmpeg.exe` the user chose for compression.
    pub encoder_path: Option<PathBuf>,
}

/// Size thresholds of the Large files screen, in megabytes.
///
/// Kept beside the settings for the same reason as [`PlayerPrefs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LargeFilePrefs {
    /// Videos of at least this size are listed.
    pub video_mb: u64,
    /// Photos and GIF files of at least this size are listed.
    pub photo_mb: u64,
}

impl Default for LargeFilePrefs {
    fn default() -> Self {
        Self {
            video_mb: Self::DEFAULT_VIDEO_MB,
            photo_mb: Self::DEFAULT_PHOTO_MB,
        }
    }
}

impl LargeFilePrefs {
    pub const DEFAULT_VIDEO_MB: u64 = 500;
    pub const DEFAULT_PHOTO_MB: u64 = 15;
    /// Thresholds offered by the video selector. Debug builds also offer zero,
    /// which lists every file of a known size, for testing.
    pub const VIDEO_CHOICES_MB: &[u64] = if cfg!(debug_assertions) {
        &[0, 100, 250, 500, 1024, 2048, 5120]
    } else {
        &[100, 250, 500, 1024, 2048, 5120]
    };
    /// Thresholds offered by the photo selector; zero as for videos.
    pub const PHOTO_CHOICES_MB: &[u64] = if cfg!(debug_assertions) {
        &[0, 5, 10, 15, 25, 50, 100]
    } else {
        &[5, 10, 15, 25, 50, 100]
    };
    /// Hand-edited values outside this range are replaced by the defaults.
    const LIMIT_MB: std::ops::RangeInclusive<u64> =
        (if cfg!(debug_assertions) { 0 } else { 1 })..=1_048_576;

    pub fn video_bytes(self) -> u64 {
        self.video_mb * 1024 * 1024
    }

    pub fn photo_bytes(self) -> u64 {
        self.photo_mb * 1024 * 1024
    }

    fn sanitized(self) -> Self {
        let defaults = Self::default();

        Self {
            video_mb: if Self::LIMIT_MB.contains(&self.video_mb) {
                self.video_mb
            } else {
                defaults.video_mb
            },
            photo_mb: if Self::LIMIT_MB.contains(&self.photo_mb) {
                self.photo_mb
            } else {
                defaults.photo_mb
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub database: PathBuf,
    pub logs: PathBuf,
    pub cache: PathBuf,
}

impl Paths {
    pub fn resolve(mode: Mode) -> ConfigResult<Self> {
        let dirs = ProjectDirs::from(PROJECT_QUALIFIER, PROJECT_ORGANIZATION, PROJECT_APPLICATION)
            .ok_or("Unable to locate application system folders")?;
        let scoped = |root: &Path| match mode {
            Mode::Dev => root.join("dev"),
            Mode::Production => root.to_path_buf(),
        };

        Ok(Self {
            config: scoped(dirs.config_dir()).join(CONFIG_FILE),
            database: scoped(dirs.data_local_dir()).join("db/vault.db"),
            logs: scoped(dirs.data_local_dir()).join("logs"),
            cache: scoped(dirs.cache_dir()).join("thumbnails"),
        })
    }

    /// Main window geometry lives beside the mode-scoped settings file.
    pub fn window_state(&self) -> PathBuf {
        self.config.with_file_name(WINDOW_STATE_FILE)
    }

    /// Player choices live beside the mode-scoped settings file.
    pub fn player_prefs(&self) -> PathBuf {
        self.config.with_file_name(PLAYER_PREFS_FILE)
    }

    /// Per-file audio track choices live beside the mode-scoped settings file.
    pub fn track_memory(&self) -> PathBuf {
        self.config.with_file_name(TRACK_MEMORY_FILE)
    }

    /// Where videos were left lives beside the mode-scoped settings file.
    pub fn playback_memory(&self) -> PathBuf {
        self.config.with_file_name(PLAYBACK_MEMORY_FILE)
    }

    /// The FFmpeg offer state lives beside the mode-scoped settings file.
    pub fn ffmpeg_prefs(&self) -> PathBuf {
        self.config.with_file_name(FFMPEG_PREFS_FILE)
    }

    /// The Large files thresholds live beside the mode-scoped settings file.
    pub fn large_files_prefs(&self) -> PathBuf {
        self.config.with_file_name(LARGE_FILES_PREFS_FILE)
    }

    /// The mode-scoped folder that holds the database, logs and optional
    /// downloaded components such as the FFmpeg decoder.
    pub fn data_root(&self) -> PathBuf {
        self.database
            .parent()
            .and_then(Path::parent)
            .map_or_else(|| self.logs.clone(), Path::to_path_buf)
    }

    /// Safety backups live beside the database.
    pub fn backups(&self) -> PathBuf {
        self.database
            .parent()
            .map(|parent| parent.join("catalog-backups"))
            .unwrap_or_else(|| self.database.with_extension("backups"))
    }
}

/// What shows behind the interface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowBackground {
    #[default]
    Solid,
    Acrylic,
    Mica,
}

impl WindowBackground {
    pub const ALL: [Self; 3] = [Self::Solid, Self::Acrylic, Self::Mica];

    /// Position in `ALL`, as the settings selector lists them.
    pub fn index(self) -> usize {
        match self {
            Self::Solid => 0,
            Self::Acrylic => 1,
            Self::Mica => 2,
        }
    }
}

/// Where videos were left, so that they continue from there.
///
/// Files are identified like in [`TrackMemory`], and only the most recent
/// [`PlaybackMemory::LIMIT`] are kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackMemory {
    /// File key and whole seconds.
    positions: Vec<(u64, u64)>,
}

impl PlaybackMemory {
    pub const LIMIT: usize = 500;
    /// Shorter videos always start over.
    const MIN_DURATION: Duration = Duration::from_secs(60);
    /// Positions this close to the start or the end are not worth keeping.
    const MARGIN: Duration = Duration::from_secs(15);

    pub fn position(&self, key: u64) -> Option<Duration> {
        self.positions
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, seconds)| Duration::from_secs(*seconds))
    }

    /// Records where a video was left, or forgets it near either end: within
    /// 15 seconds of the start, or within the last 15 seconds or 5 percent.
    pub fn remember(&mut self, key: u64, position: Duration, duration: Duration) {
        let end_margin = Self::MARGIN.max(duration / 20);
        let worth_keeping = duration >= Self::MIN_DURATION
            && position >= Self::MARGIN
            && position + end_margin < duration;

        self.positions.retain(|(known, _)| *known != key);

        if !worth_keeping {
            return;
        }

        self.positions.push((key, position.as_secs()));

        if self.positions.len() > Self::LIMIT {
            let surplus = self.positions.len() - Self::LIMIT;
            self.positions.drain(..surplus);
        }
    }
}

/// Owns the loaded preferences for the lifetime of the main window.
pub struct Store {
    paths: Paths,
    config: Config,
    player: PlayerPrefs,
    ffmpeg: FfmpegPrefs,
    large_files: LargeFilePrefs,
    tracks: TrackMemory,
    playback: PlaybackMemory,
    persistent: bool,
}

impl Store {
    pub fn load(paths: Paths) -> Self {
        tracing::debug!(
            config_path = %paths.config.display(),
            "Loading configuration"
        );

        Self::load_at(paths)
    }

    /// Session-only preferences for `--demo`: defaults are used, nothing is read
    /// and saving stays in memory.
    pub fn in_memory(paths: Paths) -> Self {
        tracing::info!(
            persistence = false,
            "Demo configuration uses defaults without application storage"
        );

        Self {
            paths,
            config: Config::default(),
            player: PlayerPrefs::default(),
            ffmpeg: FfmpegPrefs::default(),
            large_files: LargeFilePrefs::default(),
            tracks: TrackMemory::default(),
            playback: PlaybackMemory::default(),
            persistent: false,
        }
    }

    fn load_at(paths: Paths) -> Self {
        let config = match Self::read(&paths.config) {
            Ok(config) => {
                tracing::info!("Configuration loaded");
                config
            }
            Err(_) if !paths.config.exists() => {
                let defaults = Config::default();
                match Self::write(&paths, &defaults, false) {
                    Ok(()) => tracing::info!("Default configuration created"),
                    Err(write_error) => tracing::warn!(
                        reason = %write_error,
                        "Default configuration could not be written"
                    ),
                }

                defaults
            }
            Err(error) => {
                tracing::error!(
                    reason = %error,
                    "Invalid configuration ignored; defaults used"
                );

                Config::default()
            }
        };

        let player = Self::read_player_prefs(&paths.player_prefs());
        let ffmpeg = Self::read_ffmpeg_prefs(&paths.ffmpeg_prefs());
        let large_files = Self::read_large_files_prefs(&paths.large_files_prefs());
        let tracks = Self::read_track_memory(&paths.track_memory());
        let playback = Self::read_playback_memory(&paths.playback_memory());

        Self {
            paths,
            config,
            player,
            ffmpeg,
            large_files,
            tracks,
            playback,
            persistent: true,
        }
    }

    /// A missing or invalid file yields defaults; it is rewritten on the next change.
    fn read_player_prefs(path: &Path) -> PlayerPrefs {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return PlayerPrefs::default();
            }
            Err(error) => {
                tracing::warn!(reason = %error, "Player preferences could not be read; defaults used");
                return PlayerPrefs::default();
            }
        };

        match serde_json::from_slice::<PlayerPrefs>(&bytes) {
            Ok(prefs) => prefs.sanitized(),
            Err(error) => {
                tracing::warn!(reason = %error, "Invalid player preferences ignored; defaults used");
                PlayerPrefs::default()
            }
        }
    }

    /// A missing or invalid file means no track was chosen yet.
    fn read_track_memory(path: &Path) -> TrackMemory {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                tracing::warn!(reason = %error, "Invalid track memory ignored; defaults used");
                TrackMemory::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => TrackMemory::default(),
            Err(error) => {
                tracing::warn!(reason = %error, "Track memory could not be read; defaults used");
                TrackMemory::default()
            }
        }
    }

    fn read_playback_memory(path: &Path) -> PlaybackMemory {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                tracing::warn!(reason = %error, "Invalid playback positions ignored");
                PlaybackMemory::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => PlaybackMemory::default(),
            Err(error) => {
                tracing::warn!(reason = %error, "Playback positions could not be read");
                PlaybackMemory::default()
            }
        }
    }

    /// A missing or invalid file yields the default thresholds.
    fn read_large_files_prefs(path: &Path) -> LargeFilePrefs {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice::<LargeFilePrefs>(&bytes)
                .map(LargeFilePrefs::sanitized)
                .unwrap_or_else(|error| {
                    tracing::warn!(reason = %error, "Invalid Large files preferences ignored; defaults used");
                    LargeFilePrefs::default()
                }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                LargeFilePrefs::default()
            }
            Err(error) => {
                tracing::warn!(reason = %error, "Large files preferences could not be read; defaults used");
                LargeFilePrefs::default()
            }
        }
    }

    /// A missing or invalid file means the offer has not been made yet.
    fn read_ffmpeg_prefs(path: &Path) -> FfmpegPrefs {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                tracing::warn!(reason = %error, "Invalid FFmpeg preferences ignored; defaults used");
                FfmpegPrefs::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => FfmpegPrefs::default(),
            Err(error) => {
                tracing::warn!(reason = %error, "FFmpeg preferences could not be read; defaults used");
                FfmpegPrefs::default()
            }
        }
    }

    fn read(path: &Path) -> ConfigResult<Config> {
        let bytes =
            fs::read(path).map_err(|error| format!("Cannot read configuration: {error}"))?;
        let mut value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Invalid configuration: {error}"))?;

        if let Some(settings) = value.as_object_mut()
            && settings.remove("watchFolders").is_some()
        {
            tracing::debug!("Retired folder monitoring preference ignored");
        }

        let mut config: Config = serde_json::from_value(value)
            .map_err(|error| format!("Invalid configuration: {error}"))?;

        if !THUMBNAIL_CACHE_LIMIT_MB.contains(&config.thumbnail_cache_mb) {
            tracing::warn!("Invalid thumbnail cache limit ignored; default used");
            config.thumbnail_cache_mb = DEFAULT_THUMBNAIL_CACHE_MB;
        }

        Ok(config)
    }

    fn write(paths: &Paths, config: &Config, replace: bool) -> ConfigResult<()> {
        let parent = paths.config.parent().ok_or("Invalid configuration path")?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Cannot create config directory: {error}"))?;

        let mut file = tempfile::NamedTempFile::new_in(parent)
            .map_err(|error| format!("Cannot create temporary config: {error}"))?;

        let json = serde_json::to_vec_pretty(config).map_err(|error| error.to_string())?;
        file.write_all(&json)
            .map_err(|error| format!("Cannot write configuration: {error}"))?;
        file.as_file()
            .sync_all()
            .map_err(|error| format!("Cannot flush configuration: {error}"))?;

        let result = if replace {
            file.persist(&paths.config)
        } else {
            file.persist_noclobber(&paths.config)
        };
        result.map_err(|error| format!("Cannot commit configuration: {error}"))?;

        Ok(())
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn player_prefs(&self) -> PlayerPrefs {
        self.player
    }

    /// Remembers the player choices; a `--demo` session keeps them in memory only.
    #[tracing::instrument(skip_all, fields(config_path = %self.paths.player_prefs().display()), err)]
    pub fn save_player_prefs(&mut self, prefs: PlayerPrefs) -> ConfigResult<()> {
        let prefs = prefs.sanitized();
        if prefs == self.player {
            return Ok(());
        }

        if self.persistent {
            let json = serde_json::to_vec_pretty(&prefs).map_err(|error| error.to_string())?;
            replace_file(&self.paths.player_prefs(), &json, "player preferences")?;
        }
        self.player = prefs;

        tracing::debug!(persistent = self.persistent, "Player preferences saved");

        Ok(())
    }

    pub fn playback_memory(&self) -> &PlaybackMemory {
        &self.playback
    }

    /// Remembers where videos were left; `--demo` keeps it in memory only.
    #[tracing::instrument(skip_all, err)]
    pub fn save_playback_memory(&mut self, playback: PlaybackMemory) -> ConfigResult<()> {
        if playback == self.playback {
            return Ok(());
        }

        if self.persistent {
            let json = serde_json::to_vec(&playback).map_err(|error| error.to_string())?;
            replace_file(&self.paths.playback_memory(), &json, "playback positions")?;
        }
        self.playback = playback;

        Ok(())
    }

    pub fn track_memory(&self) -> &TrackMemory {
        &self.tracks
    }

    /// Remembers per-file track choices; a `--demo` session keeps them in memory only.
    #[tracing::instrument(skip_all, err)]
    pub fn save_track_memory(&mut self, tracks: TrackMemory) -> ConfigResult<()> {
        if tracks == self.tracks {
            return Ok(());
        }

        if self.persistent {
            let json = serde_json::to_vec(&tracks).map_err(|error| error.to_string())?;
            replace_file(&self.paths.track_memory(), &json, "track memory")?;
        }
        self.tracks = tracks;

        tracing::debug!(persistent = self.persistent, "Track memory saved");

        Ok(())
    }

    pub fn ffmpeg_prefs(&self) -> FfmpegPrefs {
        self.ffmpeg.clone()
    }

    /// Remembers the FFmpeg offer state; a `--demo` session keeps it in memory only.
    #[tracing::instrument(skip_all, fields(config_path = %self.paths.ffmpeg_prefs().display()), err)]
    pub fn save_ffmpeg_prefs(&mut self, prefs: FfmpegPrefs) -> ConfigResult<()> {
        if prefs == self.ffmpeg {
            return Ok(());
        }

        if self.persistent {
            let json = serde_json::to_vec_pretty(&prefs).map_err(|error| error.to_string())?;
            replace_file(&self.paths.ffmpeg_prefs(), &json, "FFmpeg preferences")?;
        }
        self.ffmpeg = prefs;

        tracing::debug!(persistent = self.persistent, "FFmpeg preferences saved");

        Ok(())
    }

    pub fn large_files_prefs(&self) -> LargeFilePrefs {
        self.large_files
    }

    /// Remembers the Large files thresholds; a `--demo` session keeps them in memory only.
    #[tracing::instrument(skip_all, fields(config_path = %self.paths.large_files_prefs().display()), err)]
    pub fn save_large_files_prefs(&mut self, prefs: LargeFilePrefs) -> ConfigResult<()> {
        let prefs = prefs.sanitized();
        if prefs == self.large_files {
            return Ok(());
        }

        if self.persistent {
            let json = serde_json::to_vec_pretty(&prefs).map_err(|error| error.to_string())?;
            replace_file(
                &self.paths.large_files_prefs(),
                &json,
                "Large files preferences",
            )?;
        }
        self.large_files = prefs;

        tracing::debug!(
            persistent = self.persistent,
            "Large files preferences saved"
        );

        Ok(())
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    /// False for a `--demo` session, which must not touch application storage.
    pub fn persistent(&self) -> bool {
        self.persistent
    }

    #[tracing::instrument(skip_all, fields(config_path = %self.paths.config.display()), err)]
    pub fn save(&mut self, config: Config) -> ConfigResult<()> {
        let locale_changed = self.config.locale != config.locale;
        let theme_changed = self.config.theme != config.theme;
        let background_changed = self.config.window_background != config.window_background;

        if self.persistent {
            Self::write(&self.paths, &config, true)?;
        }
        self.config = config;

        tracing::info!(persistent = self.persistent, "Configuration saved");
        if locale_changed {
            tracing::info!(locale = ?self.config.locale, "Interface language changed");
        }
        if theme_changed {
            tracing::info!(theme = ?self.config.theme, "Interface theme changed");
        }
        if background_changed {
            tracing::info!(
                window_background = ?self.config.window_background,
                "Window background changed"
            );
        }

        Ok(())
    }
}

/// Atomically replaces a small preferences file. `what` names it in errors.
fn replace_file(path: &Path, contents: &[u8], what: &str) -> ConfigResult<()> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Invalid {what} path"))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Cannot create config directory: {error}"))?;

    let mut file = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Cannot create temporary {what}: {error}"))?;
    file.write_all(contents)
        .map_err(|error| format!("Cannot write {what}: {error}"))?;
    file.persist(path)
        .map_err(|error| format!("Cannot commit {what}: {error}"))?;

    Ok(())
}

#[cfg(windows)]
pub fn open_directory(path: &Path) -> ConfigResult<()> {
    use std::os::windows::ffi::OsStrExt;

    use windows::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        core::PCWSTR,
    };

    fs::create_dir_all(path)
        .map_err(|error| format!("Cannot create the logs directory: {error}"))?;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    if wide[..wide.len() - 1].contains(&0) {
        return Err("Invalid directory path".into());
    }
    let _apartment = crate::windows_com::Apartment::initialize()
        .map_err(|_| "Cannot initialize Windows Shell")?;

    // SAFETY: the directory path is NUL-terminated and lives through the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        Err("Windows could not open the logs directory".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{path::Path, time::Duration};

    use directories::ProjectDirs;

    use super::{
        Config, DEFAULT_THUMBNAIL_CACHE_MB, FfmpegPrefs, LargeFilePrefs, Locale, Mode,
        PROJECT_APPLICATION, PROJECT_ORGANIZATION, PROJECT_QUALIFIER, Paths, PlaybackMemory,
        PlayerPrefs, Store, SubtitleBackdrop, SubtitleLook, SubtitlePosition, SubtitleSize, Theme,
        TrackMemory, ViewCamera, ViewChoice, ViewKind, WindowBackground,
    };

    fn paths(directory: &std::path::Path) -> Paths {
        Paths {
            config: directory.join("settings.json"),
            database: directory.join("db").join("vault.db"),
            logs: directory.join("logs"),
            cache: directory.join("cache"),
        }
    }

    #[test]
    fn window_state_lives_beside_the_mode_settings() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());

        assert_eq!(
            paths.window_state(),
            directory.path().join("window-state.json")
        );
    }

    #[test]
    fn mode_defaults_to_the_build_profile() {
        assert_eq!(
            Mode::from_build(),
            if cfg!(debug_assertions) {
                Mode::Dev
            } else {
                Mode::Production
            }
        );
        assert_eq!(Mode::Dev.label(), "dev");
        assert_eq!(Mode::Production.label(), "production");
    }

    #[test]
    fn production_paths_match_nexa_new_storage() {
        let dirs = ProjectDirs::from(PROJECT_QUALIFIER, PROJECT_ORGANIZATION, PROJECT_APPLICATION)
            .unwrap();
        let paths = Paths::resolve(Mode::Production).unwrap();

        assert_eq!(paths.config, dirs.config_dir().join("settings.json"));
        assert_eq!(paths.database, dirs.data_local_dir().join("db/vault.db"));
        assert_eq!(paths.logs, dirs.data_local_dir().join("logs"));
        assert_eq!(paths.cache, dirs.cache_dir().join("thumbnails"));
        assert_eq!(
            paths.backups(),
            dirs.data_local_dir().join("db/catalog-backups")
        );
    }

    #[test]
    fn dev_paths_use_the_nexa_new_dev_scope() {
        let dirs = ProjectDirs::from(PROJECT_QUALIFIER, PROJECT_ORGANIZATION, PROJECT_APPLICATION)
            .unwrap();
        let paths = Paths::resolve(Mode::Dev).unwrap();

        assert_eq!(paths.config, dirs.config_dir().join("dev/settings.json"));
        assert_eq!(
            paths.database,
            dirs.data_local_dir().join("dev/db/vault.db")
        );
        assert_eq!(paths.logs, dirs.data_local_dir().join("dev/logs"));
        assert_eq!(paths.cache, dirs.cache_dir().join("dev/thumbnails"));
        assert_eq!(
            paths.backups(),
            dirs.data_local_dir().join("dev/db/catalog-backups")
        );
    }

    #[test]
    fn missing_configuration_creates_defaults_and_round_trips() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        let store = Store::load_at(paths.clone());
        assert_eq!(store.config(), &Config::default());
        assert!(paths.config.exists());

        let mut changed = store.config().clone();
        changed.library_path = Some("E:/Library".into());
        changed.staging_path = Some("E:/Incoming".into());
        changed.sync_structure = true;
        changed.auto_scan = true;
        changed.auto_update_check = true;
        changed.character_separator = " - ".into();
        changed.video_subfolder = "Clips".into();
        changed.gif_subfolder = "Gifs".into();
        changed.locale = Locale::Russian;
        changed.theme = Theme::Mist;
        let mut store = store;
        store.save(changed.clone()).unwrap();

        let reloaded = Store::load_at(paths);
        assert_eq!(reloaded.config(), &changed);
    }

    #[test]
    fn in_memory_store_never_reads_or_writes_configuration() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        std::fs::write(&paths.config, br#"{"theme":"forest"}"#).unwrap();
        let original = std::fs::read(&paths.config).unwrap();

        let mut store = Store::in_memory(paths.clone());
        assert!(!store.persistent());
        assert_eq!(store.config(), &Config::default());

        let mut changed = store.config().clone();
        changed.theme = Theme::Mist;
        store.save(changed.clone()).unwrap();
        assert_eq!(store.config(), &changed);
        assert_eq!(std::fs::read(&paths.config).unwrap(), original);

        let nested = directory.path().join("nested");
        let mut store = Store::in_memory(Paths {
            config: nested.join("settings.json"),
            ..paths
        });
        store.save(changed).unwrap();
        assert!(!nested.exists());
    }

    #[test]
    fn invalid_configuration_is_rejected_without_overwriting_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        std::fs::write(&paths.config, b"{\"theme\":\"unknown\"}").unwrap();
        let original = std::fs::read(&paths.config).unwrap();

        let store = Store::load_at(paths.clone());
        assert_eq!(store.config(), &Config::default());
        assert_eq!(std::fs::read(&paths.config).unwrap(), original);
    }

    #[test]
    fn retired_folder_monitoring_preference_is_ignored() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        std::fs::write(
            &paths.config,
            br#"{"theme":"forest","watchFolders":["E:/Media"]}"#,
        )
        .unwrap();

        let store = Store::load_at(paths);
        assert_eq!(store.config().theme, Theme::Aurora);
    }

    #[test]
    fn player_prefs_persist_across_loads() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        let prefs = PlayerPrefs {
            volume: 0.3,
            repeat: true,
            speed: 1.5,
            subtitles: SubtitleLook {
                backdrop: SubtitleBackdrop::Outline,
                size: SubtitleSize::Large,
                position: SubtitlePosition::BottomOfPicture,
            },
            vr_hint_seen: true,
        };

        let mut store = Store::load_at(paths.clone());
        assert_eq!(store.player_prefs(), PlayerPrefs::default());
        store.save_player_prefs(prefs).unwrap();

        assert_eq!(Store::load_at(paths).player_prefs(), prefs);
    }

    #[test]
    fn window_background_persists_in_the_settings_file() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());

        let mut store = Store::load_at(paths.clone());
        assert_eq!(store.config().window_background, WindowBackground::Solid);
        let mut config = store.config().clone();
        config.window_background = WindowBackground::Mica;
        store.save(config).unwrap();

        let settings = std::fs::read_to_string(&paths.config).unwrap();
        assert!(settings.contains("\"windowBackground\": \"mica\""));
        assert_eq!(
            Store::load_at(paths).config().window_background,
            WindowBackground::Mica
        );
    }

    #[test]
    fn ffmpeg_offer_is_remembered_across_loads() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());

        let mut store = Store::load_at(paths.clone());
        assert!(!store.ffmpeg_prefs().offered);
        store
            .save_ffmpeg_prefs(FfmpegPrefs {
                offered: true,
                ..FfmpegPrefs::default()
            })
            .unwrap();

        assert!(Store::load_at(paths).ffmpeg_prefs().offered);
    }

    #[test]
    fn thumbnail_preferences_are_written_only_when_changed() {
        let defaults = serde_json::to_value(Config::default()).unwrap();
        assert!(defaults.get("thumbnailCacheMb").is_none());
        assert!(defaults.get("thumbnailPregeneration").is_none());

        let changed = Config {
            thumbnail_cache_mb: 2048,
            thumbnail_pregeneration: true,
            ..Config::default()
        };
        let json = serde_json::to_value(&changed).unwrap();

        assert_eq!(json["thumbnailCacheMb"], 2048);
        assert_eq!(json["thumbnailPregeneration"], true);
        assert_eq!(serde_json::from_value::<Config>(json).unwrap(), changed);
    }

    #[test]
    fn an_out_of_range_cache_limit_falls_back_to_the_default() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        std::fs::write(&path, br#"{"thumbnailCacheMb":1,"autoScan":true}"#).unwrap();

        let config = Store::read(&path).unwrap();

        assert_eq!(config.thumbnail_cache_mb, DEFAULT_THUMBNAIL_CACHE_MB);
        assert!(config.auto_scan);
    }

    #[test]
    fn invalid_ffmpeg_prefs_mean_not_offered_yet() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        std::fs::write(paths.ffmpeg_prefs(), b"not json").unwrap();

        assert_eq!(Store::load_at(paths).ffmpeg_prefs(), FfmpegPrefs::default());
    }

    #[test]
    fn large_files_thresholds_persist_and_invalid_values_fall_back() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());

        let mut store = Store::load_at(paths.clone());
        assert_eq!(store.large_files_prefs(), LargeFilePrefs::default());
        store
            .save_large_files_prefs(LargeFilePrefs {
                video_mb: 1024,
                photo_mb: 25,
            })
            .unwrap();
        let reloaded = Store::load_at(paths.clone()).large_files_prefs();
        assert_eq!((reloaded.video_mb, reloaded.photo_mb), (1024, 25));
        assert_eq!(reloaded.video_bytes(), 1024 * 1024 * 1024);

        std::fs::write(
            paths.large_files_prefs(),
            br#"{"videoMb":2000000,"photoMb":10}"#,
        )
        .unwrap();
        let repaired = Store::load_at(paths.clone()).large_files_prefs();
        assert_eq!(repaired.video_mb, LargeFilePrefs::DEFAULT_VIDEO_MB);
        assert_eq!(repaired.photo_mb, 10);

        std::fs::write(paths.large_files_prefs(), b"not json").unwrap();
        assert_eq!(
            Store::load_at(paths).large_files_prefs(),
            LargeFilePrefs::default()
        );
    }

    #[test]
    fn data_root_is_the_folder_above_the_database_folder() {
        let directory = tempfile::tempdir().unwrap();

        assert_eq!(paths(directory.path()).data_root(), directory.path());
    }

    #[test]
    fn player_prefs_are_clamped_and_invalid_files_use_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        std::fs::write(
            paths.player_prefs(),
            br#"{"volume":4.0,"repeat":true,"speed":9.0}"#,
        )
        .unwrap();

        let prefs = Store::load_at(paths.clone()).player_prefs();
        assert_eq!(prefs.volume, 1.0);
        assert!(prefs.repeat);
        assert_eq!(prefs.speed, 1.0);

        std::fs::write(paths.player_prefs(), b"not json").unwrap();
        assert_eq!(Store::load_at(paths).player_prefs(), PlayerPrefs::default());
    }

    #[test]
    fn prefs_files_without_subtitle_choices_keep_the_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        std::fs::write(
            paths.player_prefs(),
            br#"{"volume":0.5,"repeat":false,"speed":1.0}"#,
        )
        .unwrap();

        assert_eq!(
            Store::load_at(paths).player_prefs().subtitles,
            SubtitleLook::default()
        );
    }

    #[test]
    fn the_shadow_look_loads_and_unknown_subtitle_fields_are_tolerated() {
        let prefs: PlayerPrefs =
            serde_json::from_str(r#"{"subtitles":{"backdrop":"shadow","size":"large","later":1}}"#)
                .unwrap();

        assert_eq!(prefs.subtitles.backdrop, SubtitleBackdrop::Shadow);
        assert_eq!(prefs.subtitles.size, SubtitleSize::Large);
        assert_eq!(prefs.subtitles.position, SubtitlePosition::AbovePanel);
    }

    #[test]
    fn playback_positions_skip_short_videos_and_both_ends() {
        let mut memory = PlaybackMemory::default();
        let seconds = Duration::from_secs;

        memory.remember(1, seconds(300), seconds(1200));
        assert_eq!(memory.position(1), Some(seconds(300)));

        memory.remember(1, seconds(10), seconds(1200));
        assert_eq!(memory.position(1), None);

        memory.remember(1, seconds(1150), seconds(1200));
        assert_eq!(memory.position(1), None);

        memory.remember(1, seconds(30), seconds(50));
        assert_eq!(memory.position(1), None);
    }

    #[test]
    fn track_memory_keeps_the_latest_choice_per_file_and_is_bounded() {
        let mut memory = TrackMemory::default();
        let first = TrackMemory::file_key(Path::new(r"C:MediaOne.mp4"));

        memory.remember_audio_track(first, 1);
        memory.remember_audio_track(first, 3);
        assert_eq!(memory.audio_track(first), Some(3));
        assert_eq!(
            first,
            TrackMemory::file_key(Path::new(r"c:mediaONE.mp4")),
            "keys ignore letter case"
        );

        for number in 0..TrackMemory::LIMIT as u64 + 5 {
            memory.remember_audio_track(number + 1_000, 0);
        }
        assert_eq!(memory.audio_track(first), None);
        assert_eq!(memory.audio.len(), TrackMemory::LIMIT);
    }

    #[test]
    fn track_memory_persists_across_loads_and_stays_in_memory_for_demo() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        let mut memory = TrackMemory::default();
        memory.remember_audio_track(7, 2);

        let mut store = Store::load_at(paths.clone());
        store.save_track_memory(memory.clone()).unwrap();
        assert_eq!(Store::load_at(paths.clone()).track_memory(), &memory);

        std::fs::write(paths.track_memory(), b"not json").unwrap();
        assert_eq!(
            Store::load_at(paths.clone()).track_memory(),
            &TrackMemory::default()
        );

        let demo_directory = tempfile::tempdir().unwrap();
        let demo_paths = self::paths(demo_directory.path());
        Store::in_memory(demo_paths.clone())
            .save_track_memory(memory)
            .unwrap();
        assert!(!demo_paths.track_memory().exists());
    }

    #[test]
    fn remembers_a_view_mode_until_the_video_is_ordinary_again() {
        let mut memory = TrackMemory::default();
        let choice = ViewChoice {
            kind: ViewKind::Vr180,
            right_eye: true,
        };

        memory.remember_view(7, choice);
        assert_eq!(memory.view(7), choice);
        assert_eq!(memory.view(8), ViewChoice::default());

        memory.remember_view(7, ViewChoice::default());
        assert!(memory.views.is_empty());
    }

    #[test]
    fn keeps_a_camera_until_the_kind_of_picture_changes() {
        let mut memory = TrackMemory::default();
        let sphere = ViewChoice {
            kind: ViewKind::Vr360,
            right_eye: false,
        };
        let camera = ViewCamera {
            yaw: 40.0,
            pitch: -5.0,
            fov: 70.0,
        };

        memory.remember_view(7, sphere);
        memory.remember_camera(7, Some(camera));
        memory.remember_view(
            7,
            ViewChoice {
                right_eye: true,
                ..sphere
            },
        );
        assert_eq!(memory.camera(7), Some(camera));

        let text = serde_json::to_string(&memory).unwrap();
        let reloaded: TrackMemory = serde_json::from_str(&text).unwrap();
        assert_eq!(reloaded.camera(7), Some(camera));

        memory.remember_view(
            7,
            ViewChoice {
                kind: ViewKind::Vr180,
                ..sphere
            },
        );
        assert_eq!(memory.camera(7), None);
    }

    #[test]
    fn keeps_only_the_most_recent_view_modes() {
        let mut memory = TrackMemory::default();
        let choice = ViewChoice {
            kind: ViewKind::Sbs,
            right_eye: false,
        };

        for key in 0..TrackMemory::LIMIT as u64 + 5 {
            memory.remember_view(key, choice);
        }

        assert_eq!(memory.views.len(), TrackMemory::LIMIT);
        assert_eq!(memory.view(0), ViewChoice::default());
    }

    #[test]
    fn reads_player_files_written_before_view_modes() {
        let memory: TrackMemory = serde_json::from_str(r#"{"audio":[[1,2]]}"#).unwrap();
        let prefs: PlayerPrefs = serde_json::from_str(r#"{"volume":0.5}"#).unwrap();

        assert_eq!(memory.audio_track(1), Some(2));
        assert_eq!(memory.view(1), ViewChoice::default());
        assert!(!prefs.vr_hint_seen);
    }

    #[test]
    fn demo_player_prefs_stay_in_memory() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        let mut store = Store::in_memory(paths.clone());

        store
            .save_player_prefs(PlayerPrefs {
                volume: 0.2,
                ..PlayerPrefs::default()
            })
            .unwrap();

        assert_eq!(store.player_prefs().volume, 0.2);
        assert!(!paths.player_prefs().exists());
    }

    #[test]
    fn replaced_themes_load_as_their_successors() {
        let successors = [
            ("graphite", Theme::MidnightViolet),
            ("warm-amber", Theme::Sunset),
            ("rosewood", Theme::Aurora),
            ("paper", Theme::Mist),
            ("arctic-blue", Theme::Mist),
            ("forest", Theme::Aurora),
        ];

        for (legacy, expected) in successors {
            let theme: Theme = serde_json::from_str(&format!("\"{legacy}\"")).unwrap();
            assert_eq!(theme, expected);
            assert_ne!(
                serde_json::to_string(&theme).unwrap(),
                format!("\"{legacy}\"")
            );
        }
    }

    #[test]
    fn locale_and_theme_indices_round_trip() {
        for index in 0..=2 {
            assert_eq!(Locale::from_index(index).index(), index);
        }
        for index in 0..=5 {
            assert_eq!(Theme::from_index(index).index(), index);
        }
        assert_eq!(Locale::from_index(99), Locale::System);
        assert_eq!(Theme::from_index(99), Theme::MidnightViolet);
    }
}
