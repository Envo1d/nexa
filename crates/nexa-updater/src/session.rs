//! Update handoff files, ported from `src-tauri/src/updater/helper/session.rs`.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use velopack::{VelopackAsset, locator::VelopackLocatorConfig};

use nexa_platform::config::{Locale, Theme};

#[derive(Deserialize, Serialize)]
pub(super) struct Request {
    pub asset: VelopackAsset,
    pub installation: VelopackLocatorConfig,
    pub logs: PathBuf,
    pub parent_pid: u32,
    #[serde(default = "default_locale")]
    pub locale: Locale,
    #[serde(default)]
    pub theme: Theme,
}

fn default_locale() -> Locale {
    Locale::English
}

// Publish complete files, so neither process can observe partially written JSON.
pub(super) fn write<T: Serialize>(directory: &Path, name: &str, value: &T) -> Result<(), String> {
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|error| error.to_string())?;

    serde_json::to_writer(&mut file, value).map_err(|error| error.to_string())?;
    file.flush().map_err(|error| error.to_string())?;
    file.persist(directory.join(name))
        .map_err(|error| error.to_string())?;

    Ok(())
}

pub(super) fn read<T: for<'a> Deserialize<'a>>(directory: &Path, name: &str) -> Result<T, String> {
    let file = fs::File::open(directory.join(name)).map_err(|error| error.to_string())?;

    serde_json::from_reader(file).map_err(|error| error.to_string())
}

pub(super) fn wait_for_launch(directory: &Path, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;

    while Instant::now() < deadline {
        if directory.join("launched.json").exists() {
            return read::<Result<(), String>>(directory, "launched.json")?;
        }

        thread::sleep(Duration::from_millis(100));
    }

    Err(nexa_util::i18n::text("Окно обновления не подготовилось вовремя.").into())
}

pub(super) fn await_commit(directory: &Path, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;

    while Instant::now() < deadline {
        if directory.join("cancel.json").exists() {
            return Err(nexa_util::i18n::text(
                "Передача обновления отменена. Nexa остаётся открытой; повторите попытку из настроек.",
            )
            .into());
        }

        if directory.join("commit.json").exists() {
            return Ok(());
        }

        thread::sleep(Duration::from_millis(100));
    }

    Err(
        nexa_util::i18n::text("Nexa не подтвердила обновление. Повторите попытку из настроек.")
            .into(),
    )
}
