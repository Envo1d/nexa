//! The optional FFmpeg: the one-time offer, the installation, loading the
//! installed libraries into the video engine and choosing the program that
//! compresses videos.
//!
//! The engine uses FFmpeg for H.264 and HEVC only when its shared libraries
//! were loaded before the first decoder opens; otherwise it falls back to the
//! platform decoders. Nexa never ships the libraries. `nexa_ffmpeg` downloads
//! the pinned build after the user agrees.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui::{Context, PathPromptOptions, Window};
use nexa_ffmpeg::{Progress, encode::Build, process};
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

/// Where a compression program comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    System,
    Downloaded,
    Chosen,
}

pub(crate) struct State {
    dir: PathBuf,
    /// Libraries installed by an earlier version, without `ffmpeg.exe`.
    decoder_dir: PathBuf,
    installed: bool,
    /// The installation also has the program compression runs.
    complete: bool,
    system: Option<PathBuf>,
    system_binary: Option<PathBuf>,
    /// The `ffmpeg.exe` the user chose.
    chosen: Option<PathBuf>,
    /// The programs compression may run, in the order they are tried.
    candidates: Vec<PathBuf>,
    /// The first of them that answered, with what it reported about itself.
    build: Option<(Origin, Build)>,
    pub(crate) phase: Phase,
    cancel: Arc<AtomicBool>,
}

impl State {
    pub(crate) fn new(store: &Store) -> Self {
        let data_root = store.paths().data_root();
        let dir = nexa_ffmpeg::install_dir(&data_root);
        let decoder_dir = nexa_ffmpeg::decoder_dir(&data_root);
        let complete = nexa_ffmpeg::is_complete(&dir);
        let installed = nexa_ffmpeg::is_installed(&dir) || nexa_ffmpeg::is_installed(&decoder_dir);
        let system = nexa_ffmpeg::find_on_system();
        let system_binary = process::find_binary_on_system();
        tracing::debug!(
            operation = "ffmpeg_detect",
            installed,
            complete,
            system = system.is_some(),
            system_binary = system_binary.is_some(),
            "FFmpeg detected"
        );

        let mut state = Self {
            dir,
            decoder_dir,
            installed,
            complete,
            system,
            system_binary,
            chosen: store.ffmpeg_prefs().encoder_path,
            candidates: Vec::new(),
            build: None,
            phase: Phase::Idle,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        state.refresh_candidates();

        state
    }

    /// The system program first, then Nexa's installation, then the file the
    /// user chose.
    fn refresh_candidates(&mut self) {
        let own = self
            .complete
            .then(|| self.dir.join(nexa_ffmpeg::ENCODER_BINARY));
        let chosen = self.chosen.clone().filter(|path| path.is_file());
        let mut candidates: Vec<PathBuf> = Vec::new();
        for path in [self.system_binary.clone(), own, chosen]
            .into_iter()
            .flatten()
        {
            if !candidates.contains(&path) {
                candidates.push(path);
            }
        }

        if candidates != self.candidates {
            self.build = None;
        }
        self.candidates = candidates;
    }

    /// The programs compression tries, empty while there is none.
    pub(crate) fn candidates(&self) -> &[PathBuf] {
        &self.candidates
    }

    fn origin(&self, binary: &Path) -> Origin {
        if self.system_binary.as_deref() == Some(binary) {
            Origin::System
        } else if binary.starts_with(&self.dir) {
            Origin::Downloaded
        } else {
            Origin::Chosen
        }
    }

    pub(crate) fn chosen(&self) -> Option<&Path> {
        self.chosen.as_deref()
    }

    pub(crate) fn build(&self) -> Option<(Origin, &Build)> {
        self.build.as_ref().map(|(origin, build)| (*origin, build))
    }

    /// Whether Nexa's installation has everything.
    pub(crate) fn complete(&self) -> bool {
        self.complete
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
        let full = nexa_ffmpeg::is_installed(&self.dir);

        self.installed.then(|| {
            if full {
                self.dir.clone()
            } else {
                self.decoder_dir.clone()
            }
        })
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
        let ready = self.ffmpeg.available() && !self.ffmpeg.candidates.is_empty();
        if self.demo_session() || ready {
            return;
        }
        if self.settings.store.ffmpeg_prefs().offered {
            return;
        }

        if let Err(error) = self.settings.store.save_ffmpeg_prefs(FfmpegPrefs {
            offered: true,
            ..self.settings.store.ffmpeg_prefs()
        }) {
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
            nexa_util::i18n::text("Установить FFmpeg?"),
            Some(
                nexa_util::i18n::text(
                    "Он нужен для сжатия видео и улучшает воспроизведение H.264 и HEVC. В этой сборке (LGPL) нет программного HEVC (x265). Позже его можно установить в настройках.",
                )
                .to_owned(),
            ),
            Some(ToastAction::InstallFfmpeg),
            true,
        );
        tracing::info!(operation = "ffmpeg_offer", "FFmpeg installation offered");
        cx.notify();
    }

    /// Downloads, verifies and installs FFmpeg, then loads the libraries so
    /// videos opened afterwards can use them.
    pub(crate) fn ffmpeg_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo_session() || self.ffmpeg.busy() || self.ffmpeg.complete {
            return;
        }

        let cancel = Arc::new(AtomicBool::new(false));
        self.ffmpeg.cancel = cancel.clone();
        self.ffmpeg.phase = Phase::Downloading { done: 0, total: 0 };
        let dir = self.ffmpeg.dir.clone();
        // Loaded libraries stay for the process; the new ones wait for a restart.
        let load_now = !self.ffmpeg.available();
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

        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    nexa_ffmpeg::install(&dir, &cancel, move |progress| {
                        let _ = sender.try_send(progress);
                    })
                    .map_err(Failure::Install)?;

                    if load_now {
                        load(&Source::Own(dir)).map_err(Failure::Load)
                    } else {
                        Ok(())
                    }
                })
                .await;

            let _ = this.update_in(cx, |this, window, cx| {
                this.ffmpeg_finished(result, window, cx);
            });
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

    fn ffmpeg_finished(
        &mut self,
        result: Result<(), Failure>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(()) => {
                self.ffmpeg.installed = true;
                self.ffmpeg.complete = true;
                self.ffmpeg.phase = Phase::Idle;
                self.ffmpeg.refresh_candidates();
                self.toasts.push(
                    ToastKind::Success,
                    nexa_util::i18n::text("FFmpeg установлен."),
                );
                self.compression_program_changed(window, cx);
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

    /// Asks the compression programs what they are, for Settings. The first
    /// one that answers with a supported encoder is the active build.
    pub(crate) fn describe_ffmpeg(&mut self, cx: &mut Context<Self>) {
        if self.demo_session() || self.ffmpeg.candidates.is_empty() {
            return;
        }

        let candidates = self.ffmpeg.candidates.clone();
        let asked = candidates.clone();
        let task = cx.background_executor().spawn(async move {
            asked
                .into_iter()
                .find_map(|binary| match process::describe(&binary) {
                    Ok(build) if !build.encoders.is_empty() => Some((binary, build)),
                    Ok(_) => None,
                    Err(error) => {
                        tracing::warn!(
                            operation = "ffmpeg_describe",
                            reason = %error,
                            "FFmpeg program could not be described"
                        );
                        None
                    }
                })
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.ffmpeg.candidates != candidates {
                    return;
                }
                this.ffmpeg.build = found.map(|(binary, build)| {
                    let origin = this.ffmpeg.origin(&binary);
                    tracing::info!(
                        operation = "ffmpeg_describe",
                        origin = ?origin,
                        version = %build.version,
                        gpl = build.gpl,
                        encoders = build.encoders.len(),
                        "FFmpeg program described"
                    );

                    (origin, build)
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Saves or forgets the user's own `ffmpeg.exe`.
    pub(crate) fn set_chosen_ffmpeg(
        &mut self,
        chosen: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prefs = FfmpegPrefs {
            encoder_path: chosen.clone(),
            ..self.settings.store.ffmpeg_prefs()
        };
        if let Err(error) = self.settings.store.save_ffmpeg_prefs(prefs) {
            tracing::warn!(
                operation = "ffmpeg_choose",
                reason = %error,
                "FFmpeg location could not be saved"
            );
            self.toast_notice(error);
        }

        self.ffmpeg.chosen = chosen;
        self.ffmpeg.refresh_candidates();
        self.compression_program_changed(window, cx);
        cx.notify();
    }

    pub(crate) fn choose_ffmpeg(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo_session() || self.dialog_open {
            return;
        }

        self.dialog_open = true;
        let prompt = nexa_util::i18n::text("Указать свой ffmpeg.exe…").to_owned();
        let selection = crate::dialogs::open(
            window,
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(prompt.into()),
            },
            "choose_ffmpeg",
        );
        cx.spawn_in(window, async move |this, cx| {
            let result = selection.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.dialog_open = false;
                match result {
                    Ok(Some(paths)) => {
                        let chosen =
                            paths.into_iter().next().filter(|path| {
                                path.file_name().and_then(|name| name.to_str()).is_some_and(
                                    |name| name.eq_ignore_ascii_case(nexa_ffmpeg::ENCODER_BINARY),
                                )
                            });
                        match chosen {
                            Some(path) => this.set_chosen_ffmpeg(Some(path), window, cx),
                            None => {
                                this.toast_notice(nexa_util::i18n::text("Выберите файл ffmpeg.exe"))
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(error) => this.toast_error(nexa_util::i18n::text(&error).to_owned()),
                }
                cx.notify();
            });
        })
        .detach();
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
