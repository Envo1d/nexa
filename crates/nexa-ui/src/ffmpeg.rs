//! The optional FFmpeg video decoder: the one-time offer, the installation
//! and loading the installed libraries into the video engine.
//!
//! The engine uses FFmpeg for H.264 and HEVC only when its shared libraries
//! were loaded before the first decoder opens; otherwise it falls back to the
//! platform decoders. Nexa never ships the libraries. `nexa_ffmpeg` downloads
//! the pinned build after the user agrees.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui::Context;
use nexa_ffmpeg::Progress;
use nexa_platform::config::{FfmpegPrefs, Store};

use super::{
    Gallery,
    toasts::{ToastAction, ToastKind},
};

/// What the installation is doing right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Idle,
    Downloading { done: u64, total: u64 },
    Verifying,
    Extracting,
    Failed(String),
}

/// Where the libraries to load come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The pinned build Nexa installed in its own storage.
    Own(PathBuf),
    /// An FFmpeg already installed on the system, found on `PATH`.
    System,
}

pub(crate) struct State {
    dir: PathBuf,
    installed: bool,
    system: Option<PathBuf>,
    pub(crate) phase: Phase,
    cancel: Arc<AtomicBool>,
}

impl State {
    pub(crate) fn new(store: &Store) -> Self {
        let dir = nexa_ffmpeg::install_dir(&store.paths().data_root());
        let installed = nexa_ffmpeg::is_installed(&dir);
        let system = nexa_ffmpeg::find_on_system();
        tracing::debug!(
            operation = "ffmpeg_detect",
            installed,
            system = system.is_some(),
            "FFmpeg libraries detected"
        );

        Self {
            dir,
            installed,
            system,
            phase: Phase::Idle,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(crate) fn installed(&self) -> bool {
        self.installed
    }

    /// Whether the libraries found on the system can be used.
    pub(crate) fn on_system(&self) -> bool {
        self.system.is_some()
    }

    /// Whether the decoder is usable, from Nexa's copy or the system's.
    pub(crate) fn available(&self) -> bool {
        self.installed || self.system.is_some()
    }

    pub(crate) fn busy(&self) -> bool {
        !matches!(self.phase, Phase::Idle | Phase::Failed(_))
    }

    /// The folder to load at startup, when the libraries are already there.
    pub(crate) fn installed_dir(&self) -> Option<PathBuf> {
        self.installed.then(|| self.dir.clone())
    }

    /// What to load at startup: Nexa's own copy first, then the system's.
    pub(crate) fn source(&self) -> Option<Source> {
        match self.installed_dir() {
            Some(dir) => Some(Source::Own(dir)),
            None => self.system.is_some().then_some(Source::System),
        }
    }

    fn apply(&mut self, progress: Progress) {
        self.phase = match progress {
            Progress::Downloading { done, total } => Phase::Downloading { done, total },
            Progress::Verifying => Phase::Verifying,
            Progress::Extracting => Phase::Extracting,
        };
    }
}

/// Loads the installed libraries into the video engine. Must run before the
/// first video opens; once loaded they stay loaded for the process.
pub(crate) fn load(source: &Source) -> Result<(), String> {
    let loaded = match source {
        Source::Own(dir) => cadence_gpui::cadence::ffmpeg::load_from(dir),
        Source::System => cadence_gpui::cadence::ffmpeg::load(),
    };
    let origin = match source {
        Source::Own(_) => "own",
        Source::System => "system",
    };

    match loaded {
        Ok(info) => {
            tracing::info!(
                operation = "ffmpeg_load",
                origin,
                version = %info.version,
                license = %info.license,
                "FFmpeg decoder loaded"
            );
            Ok(())
        }
        Err(error) => {
            tracing::warn!(
                operation = "ffmpeg_load",
                origin,
                reason = %error,
                "FFmpeg decoder could not be loaded; platform decoders are used"
            );
            Err(error.to_string())
        }
    }
}

impl Gallery {
    /// Offers the decoder once, on the first start where it is missing. The
    /// answer is not asked again: ignoring the offer leaves the option in
    /// Settings.
    pub fn offer_ffmpeg_on_startup(&mut self, cx: &mut Context<Self>) {
        if self.demo_session() || self.ffmpeg.available() {
            return;
        }
        if self.settings.store.ffmpeg_prefs().offered {
            return;
        }

        if let Err(error) = self
            .settings
            .store
            .save_ffmpeg_prefs(FfmpegPrefs { offered: true })
        {
            // Without the saved mark the offer would repeat on every start.
            tracing::warn!(
                operation = "ffmpeg_offer",
                reason = %error,
                "FFmpeg offer not shown because its state could not be saved"
            );
            return;
        }

        self.toasts.push_keyed(
            "ffmpeg-offer",
            ToastKind::Info,
            nexa_util::i18n::text("Установить декодер FFmpeg?"),
            Some(
                nexa_util::i18n::text(
                    "Он улучшает воспроизведение видео H.264 и HEVC. Позже его можно установить в настройках.",
                )
                .to_owned(),
            ),
            Some(ToastAction::InstallFfmpeg),
            true,
        );
        tracing::info!(operation = "ffmpeg_offer", "FFmpeg installation offered");
        cx.notify();
    }

    /// Downloads, verifies and installs the decoder, then loads it so videos
    /// opened afterwards can use it.
    pub(crate) fn ffmpeg_install(&mut self, cx: &mut Context<Self>) {
        if self.demo_session() || self.ffmpeg.busy() || self.ffmpeg.available() {
            return;
        }

        let cancel = Arc::new(AtomicBool::new(false));
        self.ffmpeg.cancel = cancel.clone();
        self.ffmpeg.phase = Phase::Downloading { done: 0, total: 0 };
        let dir = self.ffmpeg.dir.clone();
        let (sender, receiver) = async_channel::unbounded::<Progress>();

        cx.spawn(async move |this, cx| {
            while let Ok(progress) = receiver.recv().await {
                if this
                    .update(cx, |this, cx| {
                        this.ffmpeg.apply(progress);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    nexa_ffmpeg::install(&dir, &cancel, move |progress| {
                        let _ = sender.try_send(progress);
                    })
                    .map_err(Failure::Install)?;

                    load(&Source::Own(dir)).map_err(Failure::Load)
                })
                .await;

            let _ = this.update(cx, |this, cx| this.ffmpeg_finished(result, cx));
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn ffmpeg_cancel(&mut self, cx: &mut Context<Self>) {
        if self.ffmpeg.busy() {
            self.ffmpeg.cancel.store(true, Ordering::Relaxed);
            cx.notify();
        }
    }

    fn ffmpeg_finished(&mut self, result: Result<(), Failure>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => {
                self.ffmpeg.installed = true;
                self.ffmpeg.phase = Phase::Idle;
                self.toasts.push(
                    ToastKind::Success,
                    nexa_util::i18n::text("Декодер FFmpeg установлен."),
                );
            }
            Err(Failure::Install(nexa_ffmpeg::Error::Cancelled)) => {
                self.ffmpeg.phase = Phase::Idle;
            }
            Err(failure) => {
                // The installation is complete even when loading failed, but
                // the engine cannot use it, so offer a retry rather than
                // claiming success.
                let message = nexa_util::i18n::text("Не удалось установить FFmpeg: {error}")
                    .replace("{error}", &failure.to_string());
                self.ffmpeg.phase = Phase::Failed(message.clone());
                self.toasts.push(ToastKind::Error, message);
            }
        }
        cx.notify();
    }
}

enum Failure {
    Install(nexa_ffmpeg::Error),
    Load(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Install(error) => write!(formatter, "{error}"),
            Self::Load(error) => write!(formatter, "{error}"),
        }
    }
}

#[cfg(test)]
mod tests;
