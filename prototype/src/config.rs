//! Persistent GPUI preferences and application storage locations.
//!
//! The configuration layout mirrors the Tauri reference (`src-tauri/src/config.rs`).
//! Two modes match the reference host directories: `dev` scopes `settings.json`,
//! the database, logs and thumbnails under the `dev` subdirectory, while
//! `production` uses the root `ProjectDirs` locations and therefore the same
//! settings, database and logs as the Tauri production host.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

const CONFIG_FILE: &str = "settings.json";
const WINDOW_STATE_FILE: &str = "window-state.json";
const PROJECT_QUALIFIER: &str = "com";
const PROJECT_ORGANIZATION: &str = "Envo1d";
const PROJECT_APPLICATION: &str = "NexaNew";

type ConfigResult<T> = Result<T, String>;

/// Storage mode matching the Tauri dev-scoped and production directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Dev,
    Production,
}

impl Mode {
    pub(crate) fn from_build() -> Self {
        if cfg!(debug_assertions) {
            Self::Dev
        } else {
            Self::Production
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Production => "production",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Locale {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "ru")]
    Russian,
}

impl Locale {
    pub(crate) fn from_index(index: usize) -> Self {
        match index {
            1 => Self::English,
            2 => Self::Russian,
            _ => Self::System,
        }
    }

    pub(crate) fn index(self) -> usize {
        match self {
            Self::System => 0,
            Self::English => 1,
            Self::Russian => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Theme {
    #[default]
    MidnightViolet,
    Graphite,
    ArcticBlue,
    Forest,
    WarmAmber,
    Rosewood,
    Paper,
}

impl Theme {
    pub(crate) fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Graphite,
            2 => Self::ArcticBlue,
            3 => Self::Forest,
            4 => Self::WarmAmber,
            5 => Self::Rosewood,
            6 => Self::Paper,
            _ => Self::MidnightViolet,
        }
    }

    pub(crate) fn index(self) -> usize {
        match self {
            Self::MidnightViolet => 0,
            Self::Graphite => 1,
            Self::ArcticBlue => 2,
            Self::Forest => 3,
            Self::WarmAmber => 4,
            Self::Rosewood => 5,
            Self::Paper => 6,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Config {
    pub(crate) library_path: Option<String>,
    pub(crate) staging_path: Option<String>,
    pub(crate) copyright_directory: bool,
    pub(crate) artist_directory: bool,
    pub(crate) character_separator: String,
    pub(crate) video_subfolder: String,
    pub(crate) gif_subfolder: String,
    pub(crate) sync_structure: bool,
    pub(crate) auto_scan: bool,
    pub(crate) auto_update_check: bool,
    pub(crate) locale: Locale,
    pub(crate) theme: Theme,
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
        }
    }
}

impl Config {
    pub(crate) fn same_disk_structure(&self, other: &Self) -> bool {
        self.sync_structure == other.sync_structure
            && self.library_path == other.library_path
            && self.copyright_directory == other.copyright_directory
            && self.artist_directory == other.artist_directory
            && self.character_separator == other.character_separator
            && self.video_subfolder == other.video_subfolder
            && self.gif_subfolder == other.gif_subfolder
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Paths {
    pub(crate) config: PathBuf,
    pub(crate) database: PathBuf,
    pub(crate) logs: PathBuf,
    pub(crate) cache: PathBuf,
}

impl Paths {
    pub(crate) fn resolve(mode: Mode) -> ConfigResult<Self> {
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
    pub(crate) fn window_state(&self) -> PathBuf {
        self.config.with_file_name(WINDOW_STATE_FILE)
    }

    /// Safety backups live beside the database, matching the Tauri restore flow.
    pub(crate) fn backups(&self) -> PathBuf {
        self.database
            .parent()
            .map(|parent| parent.join("catalog-backups"))
            .unwrap_or_else(|| self.database.with_extension("backups"))
    }
}

/// Owns the loaded preferences for the lifetime of the prototype window.
pub(crate) struct Store {
    paths: Paths,
    config: Config,
    persistent: bool,
}

impl Store {
    pub(crate) fn load(paths: Paths) -> Self {
        tracing::debug!(
            config_path = %paths.config.display(),
            "Loading configuration"
        );

        Self::load_at(paths)
    }

    /// Session-only preferences for `--demo`, matching the Tauri native demo:
    /// defaults are used, nothing is read and saving stays in memory.
    pub(crate) fn in_memory(paths: Paths) -> Self {
        tracing::info!(
            persistence = false,
            "Demo configuration uses defaults without application storage"
        );

        Self {
            paths,
            config: Config::default(),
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

        Self {
            paths,
            config,
            persistent: true,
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

        serde_json::from_value(value).map_err(|error| format!("Invalid configuration: {error}"))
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

    pub(crate) fn config(&self) -> &Config {
        &self.config
    }

    pub(crate) fn paths(&self) -> &Paths {
        &self.paths
    }

    /// False for a `--demo` session, which must not touch application storage.
    pub(crate) fn persistent(&self) -> bool {
        self.persistent
    }

    #[tracing::instrument(skip_all, fields(config_path = %self.paths.config.display()), err)]
    pub(crate) fn save(&mut self, config: Config) -> ConfigResult<()> {
        let locale_changed = self.config.locale != config.locale;
        let theme_changed = self.config.theme != config.theme;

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

        Ok(())
    }
}

#[cfg(windows)]
pub(crate) fn open_directory(path: &Path) -> ConfigResult<()> {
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
    use directories::ProjectDirs;

    use super::{
        Config, Locale, Mode, PROJECT_APPLICATION, PROJECT_ORGANIZATION, PROJECT_QUALIFIER, Paths,
        Store, Theme,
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
    fn production_paths_match_tauri_storage() {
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
    fn dev_paths_use_the_tauri_dev_scope() {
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
        changed.theme = Theme::Paper;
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
        changed.theme = Theme::Paper;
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
        assert_eq!(store.config().theme, Theme::Forest);
    }

    #[test]
    fn locale_and_theme_indices_round_trip() {
        for index in 0..=2 {
            assert_eq!(Locale::from_index(index).index(), index);
        }
        for index in 0..=6 {
            assert_eq!(Theme::from_index(index).index(), index);
        }
        assert_eq!(Locale::from_index(99), Locale::System);
        assert_eq!(Theme::from_index(99), Theme::MidnightViolet);
    }
}
