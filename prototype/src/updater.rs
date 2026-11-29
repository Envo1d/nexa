//! Signed Velopack updates, ported from `src-tauri/src/updater.rs`.
//!
//! The feed signature, package validation and cached-package verification are
//! shared with the reference implementation; the GPUI window replaces the
//! reference update webview.

use std::{path::Path, sync::mpsc};

use velopack::{UpdateCheck, UpdateManager, UpdateOptions};

use crate::config::{Locale, Theme};

mod helper;
mod launch;
mod session;
#[path = "../../src-tauri/src/updater/source.rs"]
mod source;

pub(crate) use helper::{HelperState, Phase, run as run_helper};

#[cfg(test)]
#[path = "../../src-tauri/src/updater/tests.rs"]
mod tests;

/// A verified feed entry newer than the installed package.
#[derive(Clone)]
pub(crate) struct PendingUpdate {
    manager: UpdateManager,
    update: velopack::UpdateInfo,
}

impl PendingUpdate {
    pub(crate) fn version(&self) -> String {
        self.update.TargetFullRelease.Version.clone()
    }

    pub(crate) fn notes(&self) -> Option<String> {
        let notes = &self.update.TargetFullRelease.NotesMarkdown;

        (!notes.is_empty()).then(|| notes.clone())
    }
}

/// `check_for_updates`: reads and verifies the signed feed.
pub(crate) fn check() -> Result<Option<PendingUpdate>, String> {
    tracing::info!("Checking for signed Velopack updates");

    if !cfg!(windows) {
        return Err(
            crate::i18n::text("Обновление через пакеты поддерживается только в Windows.").into(),
        );
    }

    let manager = UpdateManager::new(
        source::SignedSource,
        Some(UpdateOptions {
            MaximumDeltasBeforeFallback: -1,
            ..Default::default()
        }),
        None,
    )
    .map_err(|error| {
        tracing::warn!(%error, "Velopack installation unavailable");
        crate::i18n::text("Чтобы включить обновления через пакеты, один раз установите новую Nexa из GitHub Releases. Этот механизм недоступен в режиме разработки и для старых установок NSIS.").to_owned()
    })?;

    let result = match manager.check_for_updates().map_err(|error| {
        tracing::warn!(%error, "Signed update feed check failed; retry is available");
        crate::i18n::text("Не удалось проверить обновления. Проверьте подключение и опубликованный релиз, затем повторите попытку.").to_owned()
    })? {
        UpdateCheck::UpdateAvailable(update) => Ok(Some(PendingUpdate {
            manager,
            update: *update,
        })),
        UpdateCheck::NoUpdateAvailable => Ok(None),
        UpdateCheck::RemoteIsEmpty => {
            tracing::warn!("Update feed is empty; no version comparison was possible");
            Err(crate::i18n::text(
                "Пакеты обновления для Windows ещё не опубликованы. Попробуйте позже.",
            )
            .into())
        }
    };

    if let Ok(available) = &result {
        tracing::info!(available = available.is_some(), "Update check completed");
    }

    result
}

/// First half of `install_update`: downloads the package and verifies the cache.
pub(crate) fn download(
    pending: &PendingUpdate,
    progress: impl Fn(u8) + Send,
) -> Result<(), String> {
    tracing::info!(version = %pending.update.TargetFullRelease.Version, "Downloading Velopack update");

    let (sender, receiver) = mpsc::channel::<i16>();
    let result = std::thread::scope(|scope| {
        scope.spawn(move || {
            for percent in receiver {
                progress(percent.clamp(0, 100) as u8);
            }
        });

        pending
            .manager
            .download_updates(&pending.update, Some(sender))?;

        // The SDK skips checksum validation when the target is cached.
        source::verify_cached_package(&pending.update.TargetFullRelease)
    });

    result.map_err(|error| {
        tracing::error!(%error, "Update download or verification failed");
        crate::i18n::text("Не удалось загрузить или проверить обновление. Установка не началась.")
            .to_owned()
    })?;

    tracing::info!("Verified update download completed");

    Ok(())
}

/// Second half of `install_update`: hands the verified package to the
/// independent update window. The caller exits once this returns `Ok`.
pub(crate) fn launch(
    pending: &PendingUpdate,
    logs: &Path,
    locale: Locale,
    theme: Theme,
) -> Result<(), String> {
    launch::start(&pending.update.TargetFullRelease, logs, locale, theme).map_err(|error| {
        tracing::error!(%error, "Independent updater handoff failed; application remains open");
        crate::i18n::text(
            "Не удалось запустить обновление. Nexa остаётся открытой; можно повторить попытку.",
        )
        .to_owned()
    })
}
