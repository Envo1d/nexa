//! Persistent GPUI session preferences.
//!
//! The layout mirrors the Tauri reference configuration (`src-tauri/src/config.rs`),
//! but reads and writes only the isolated `NexaNew/gpui-prototype` directory. It
//! never opens the production settings file or the production database.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

const CONFIG_FILE: &str = "settings.json";
const ISOLATED_DIRECTORY: [&str; 2] = ["NexaNew", "gpui-prototype"];

type ConfigResult<T> = Result<T, String>;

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

#[derive(Debug, Clone)]
pub(crate) struct Paths {
    pub(crate) config: PathBuf,
    pub(crate) logs: PathBuf,
    pub(crate) cache: PathBuf,
}

impl Paths {
    pub(crate) fn resolve() -> Self {
        let root = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                tracing::warn!(
                    operation = "resolve_settings_path",
                    "LOCALAPPDATA unavailable; using the temporary directory"
                );
                std::env::temp_dir()
            });
        let base = ISOLATED_DIRECTORY
            .iter()
            .fold(root, |path, segment| path.join(segment));

        Self {
            config: base.join(CONFIG_FILE),
            logs: base.join("logs"),
            cache: base.join("cache"),
        }
    }
}

/// Owns the loaded preferences for the lifetime of the prototype window.
pub(crate) struct Store {
    paths: Paths,
    config: Config,
}

impl Store {
    pub(crate) fn load() -> Self {
        let paths = Paths::resolve();
        tracing::debug!(
            config_path = %paths.config.display(),
            "Loading isolated configuration"
        );

        Self::load_at(paths)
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

        Self { paths, config }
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

    #[tracing::instrument(skip_all, fields(config_path = %self.paths.config.display()), err)]
    pub(crate) fn save(&mut self, config: Config) -> ConfigResult<()> {
        let locale_changed = self.config.locale != config.locale;
        let theme_changed = self.config.theme != config.theme;

        Self::write(&self.paths, &config, true)?;
        self.config = config;

        tracing::info!("Configuration saved");
        if locale_changed {
            tracing::info!(locale = ?self.config.locale, "Interface language changed");
        }
        if theme_changed {
            tracing::info!(theme = ?self.config.theme, "Interface theme changed");
        }

        Ok(())
    }

    /// Clears only the isolated prototype cache directory.
    pub(crate) fn clear_cache(&self) -> ConfigResult<usize> {
        let directory = &self.paths.cache;
        if !directory.exists() {
            return Ok(0);
        }

        let entries = fs::read_dir(directory)
            .map_err(|error| format!("Cannot read the cache directory: {error}"))?;
        let mut removed = 0;
        for entry in entries {
            let entry = entry.map_err(|error| format!("Cannot read a cache entry: {error}"))?;
            let path = entry.path();
            let result = if entry
                .file_type()
                .map_err(|error| format!("Cannot inspect a cache entry: {error}"))?
                .is_dir()
            {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            result.map_err(|error| format!("Cannot remove a cache entry: {error}"))?;
            removed += 1;
        }

        Ok(removed)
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
    use super::{Config, Locale, Paths, Store, Theme};

    fn paths(directory: &std::path::Path) -> Paths {
        Paths {
            config: directory.join("settings.json"),
            logs: directory.join("logs"),
            cache: directory.join("cache"),
        }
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

    #[test]
    fn cache_clear_removes_only_cache_entries() {
        let directory = tempfile::tempdir().unwrap();
        let paths = paths(directory.path());
        std::fs::create_dir_all(paths.cache.join("nested")).unwrap();
        std::fs::write(paths.cache.join("thumb.bin"), b"cache").unwrap();
        std::fs::write(paths.cache.join("nested/thumb.bin"), b"cache").unwrap();
        let settings = directory.path().join("settings.json");
        std::fs::write(&settings, b"keep").unwrap();

        let store = Store::load_at(paths.clone());
        assert_eq!(store.clear_cache().unwrap(), 2);
        assert!(std::fs::read_dir(&paths.cache).unwrap().next().is_none());
        assert!(settings.exists());
    }
}
