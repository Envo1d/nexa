//! Video compression: the dialog, the queue of one encode at a time and the
//! review of results.
//!
//! `nexa_ffmpeg` describes and runs encodes; `nexa_library::compression` owns
//! the files and the catalog. Nothing replaces an original without the user's
//! choice in the review.

use super::closing::Closing;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui::{Context, Entity, Subscription, Window, prelude::*};
use gpui_component::input::{InputEvent, InputState};
use nexa_ffmpeg::{
    encode::{self, MediaInfo, Progress, Settings},
    process::{self, RunError, Selection},
};
use nexa_library::compression::{self as files, Job, Output, Source};
use nexa_platform::config::Paths;

use super::{
    Gallery,
    toasts::{ToastAction, ToastKind},
};
use crate::reported_input::ReportedValue;

mod choices;
mod close;
mod dialog;
mod queue;
mod review;

#[cfg(test)]
mod tests;

use choices::Choices;

/// A file of the dialog, with what FFmpeg reports about it.
#[derive(Clone)]
struct Item {
    source: Source,
    info: MediaInfo,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Select {
    Encoder,
    Audio,
}

struct Form {
    files: Vec<Item>,
    selection: Selection,
    choices: Choices,
    open: Option<Select>,
}

enum Stage {
    Preparing,
    Setup {
        names: Vec<String>,
        note: Option<String>,
    },
    Form(Box<Form>),
    Starting,
}

pub(crate) struct Dialog {
    generation: u64,
    ids: Vec<i64>,
    stage: Stage,
    custom: Entity<InputState>,
    _subscription: Subscription,
}

enum Prepared {
    Setup {
        names: Vec<String>,
        note: Option<String>,
    },
    Ready {
        files: Vec<Item>,
        candidates: Vec<PathBuf>,
        selection: Selection,
    },
}

#[derive(Clone)]
struct Plan {
    binary: PathBuf,
    settings: Settings,
    info: MediaInfo,
}

enum Status {
    Queued(Box<Plan>),
    Running(Box<Plan>, Progress),
    /// Waits for the user's decision.
    Ready,
}

struct Entry {
    job: Job,
    status: Status,
}

pub(crate) struct Review {
    job: Box<Job>,
    /// Frames of the original and the result, when they could be extracted.
    frames: [Option<PathBuf>; 2],
    comparing: bool,
    busy: bool,
}

#[derive(Default)]
pub(super) struct State {
    pub(crate) dialog: Option<Dialog>,
    pub(crate) review: Option<Review>,
    entries: Vec<Entry>,
    /// The last selection, so the dialog opens without trial encodes.
    probed: Option<(Vec<PathBuf>, Selection)>,
    /// Stops the running encode.
    cancel: Arc<AtomicBool>,
    generation: u64,
    /// The window asks whether closing may interrupt the encodes.
    confirm_close: bool,
    /// The application quits once the running encode has stopped.
    closing: bool,
}

impl State {
    /// The drop-down list that is open in the form.
    pub(super) fn open_select(&self) -> Option<Select> {
        match self.dialog.as_ref().map(|dialog| &dialog.stage) {
            Some(Stage::Form(form)) => form.open,
            _ => None,
        }
    }

    pub(super) fn dialog_shown(&self) -> bool {
        self.dialog.is_some()
    }

    pub(super) fn review_shown(&self) -> bool {
        self.review.is_some()
    }
}

#[derive(Clone, Copy)]
enum Decision {
    Replace,
    KeepBoth,
    Delete,
}

fn message(text: &str) -> String {
    nexa_util::i18n::text(text).to_owned()
}

/// Reads the files, finds a program and asks it what works. Runs off the
/// interface thread.
fn prepare(
    paths: &Paths,
    ids: &[i64],
    candidates: Vec<PathBuf>,
    probed: Option<(Vec<PathBuf>, Selection)>,
) -> Result<Prepared, String> {
    let sources = files::sources(paths, ids)?;
    if sources.is_empty() {
        return Err(message("Среди выбранных файлов нет видео для сжатия"));
    }

    let names = sources.iter().map(Source::name).collect();
    if candidates.is_empty() {
        return Ok(Prepared::Setup { names, note: None });
    }
    let selection = match probed {
        Some((probed, selection)) if probed == candidates => selection,
        _ => process::select_programs(&candidates, process::probe),
    };
    let Some(binary) = selection.reader().map(Path::to_path_buf) else {
        let note = if selection.ran {
            "Ни один из найденных FFmpeg не может кодировать AV1 или HEVC."
        } else {
            "Не удалось запустить FFmpeg."
        };

        return Ok(Prepared::Setup {
            names,
            note: Some(message(note)),
        });
    };

    let mut items = Vec::with_capacity(sources.len());
    for source in sources {
        let info = process::media_info(&binary, &source.path).map_err(|error| {
            tracing::warn!(
                operation = "compression_prepare",
                media_id = source.id,
                reason = %error,
                "Video could not be read by FFmpeg"
            );
            message("FFmpeg не смог прочитать видео")
        })?;
        items.push(Item { source, info });
    }

    Ok(Prepared::Ready {
        files: items,
        candidates,
        selection,
    })
}

/// Encodes one registered job and publishes its result. Blocking.
fn run_job(
    paths: &Paths,
    job: &Job,
    plan: &Plan,
    cancel: &AtomicBool,
    report: impl FnMut(Progress),
) -> Result<Job, RunError> {
    let args = encode::arguments(&job.source.path, &job.partial, &plan.settings, &plan.info);
    process::encode(&plan.binary, &args, cancel, report)?;

    let info = process::media_info(&plan.binary, &job.partial)?;
    let output = Output {
        size: 0,
        width: info.width,
        height: info.height,
        fps: info.fps.map(|fps| (fps.num, fps.den)),
        duration_ms: info.duration_ms,
        codec: plan.settings.encoder.codec().label().to_owned(),
        lost_subtitles: plan.info.loses_subtitles(),
    };

    files::complete(paths, job.source.id, output).map_err(RunError::Failed)
}

impl Gallery {
    /// Restores results that wait for review and cleans up after an
    /// interrupted run.
    pub(super) fn recover_compression(&mut self, cx: &mut Context<Self>) {
        if !self.native_catalog {
            return;
        }

        let paths = self.settings.store.paths().clone();
        let task = cx
            .background_executor()
            .spawn(async move { files::recover(&paths) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(jobs) => {
                        for job in jobs {
                            this.compression.entries.push(Entry {
                                job,
                                status: Status::Ready,
                            });
                        }
                    }
                    Err(error) => {
                        tracing::warn!(
                            operation = "compression_recover",
                            reason = %error,
                            "Compression jobs could not be recovered"
                        );
                        this.toast_error(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Why compression cannot start, shown on its disabled controls.
    pub(super) fn compression_hint(&self) -> Option<&'static str> {
        self.ffmpeg
            .candidates()
            .is_empty()
            .then(|| nexa_util::i18n::text("Чтобы сжимать видео, установите FFmpeg в настройках"))
    }

    pub(super) fn compression_dialog_open(&self) -> bool {
        self.compression.dialog.is_some()
            || self.compression.review.is_some()
            || self.compression.confirm_close
    }

    pub(super) fn open_compression(
        &mut self,
        ids: Vec<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let unavailable = self.compression_hint().is_some();
        if !self.native_catalog || unavailable || self.compression_dialog_open() || self.dialog_open
        {
            return;
        }

        let fresh: Vec<i64> = ids
            .iter()
            .copied()
            .filter(|&id| {
                !self
                    .compression
                    .entries
                    .iter()
                    .any(|entry| entry.job.source.id == id)
            })
            .collect();
        if fresh.is_empty() {
            self.toast_notice(message("Для этих файлов уже есть задачи сжатия"));
            cx.notify();
            return;
        }

        let custom = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe(&custom, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        self.compression.generation = self.compression.generation.wrapping_add(1);
        self.compression.dialog = Some(Dialog {
            generation: self.compression.generation,
            ids: fresh,
            stage: Stage::Preparing,
            custom,
            _subscription: subscription,
        });
        self.focus.focus(window, cx);
        self.prepare_compression(window, cx);
    }

    fn prepare_compression(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.compression.dialog else {
            return;
        };
        dialog.stage = Stage::Preparing;
        let generation = dialog.generation;
        let ids = dialog.ids.clone();
        let paths = self.settings.store.paths().clone();
        let candidates = self.ffmpeg.candidates().to_vec();
        let probed = self.compression.probed.clone();
        let task = cx
            .background_executor()
            .spawn(async move { prepare(&paths, &ids, candidates, probed) });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.compression_prepared(generation, result, window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn compression_prepared(
        &mut self,
        generation: u64,
        result: Result<Prepared, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = &mut self.compression.dialog else {
            return;
        };
        if dialog.generation != generation {
            return;
        }

        let failure = match result {
            Ok(Prepared::Setup { names, note }) => {
                dialog.stage = Stage::Setup { names, note };
                None
            }
            Ok(Prepared::Ready {
                files,
                candidates,
                selection,
            }) => {
                let available = selection.encoders.clone();
                self.compression.probed = Some((candidates, selection.clone()));
                let infos: Vec<&MediaInfo> = files.iter().map(|item| &item.info).collect();

                match Choices::initial(&infos, &available) {
                    Some((choices, custom)) => {
                        dialog.custom.update(cx, |state, cx| {
                            state.set_value_reported(custom, window, cx);
                        });
                        dialog.stage = Stage::Form(Box::new(Form {
                            files,
                            selection,
                            choices,
                            open: None,
                        }));
                        None
                    }
                    None => Some(message(
                        "В этом FFmpeg нет рабочего кодировщика AV1 или HEVC.",
                    )),
                }
            }
            Err(error) => Some(error),
        };

        if let Some(error) = failure {
            self.compression.dialog = None;
            self.toast_error(error);
        }
        cx.notify();
    }

    pub(super) fn close_compression(&mut self, cx: &mut Context<Self>) {
        if self.compression.confirm_close {
            self.compression.confirm_close = false;
            self.leave(Closing::CompressionClose);
        } else if let Some(review) = &mut self.compression.review {
            if review.comparing {
                review.comparing = false;
            } else if !review.busy
                && let Some(review) = self.compression.review.take()
            {
                self.leave(Closing::CompressionReview(Box::new(review)));
            }
        } else if let Some(dialog) = &mut self.compression.dialog {
            if let Stage::Form(form) = &mut dialog.stage
                && form.open.take().is_some()
            {
                cx.notify();
                return;
            }
            // Jobs being registered appear in the queue on their own.
            if !matches!(dialog.stage, Stage::Starting)
                && let Some(dialog) = self.compression.dialog.take()
            {
                self.leave(Closing::Compression(Box::new(dialog)));
            }
        }
        cx.notify();
    }

    /// The dialog must ask the new program again.
    pub(super) fn compression_program_changed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.compression.probed = None;
        self.describe_ffmpeg(cx);
        let waiting = self
            .compression
            .dialog
            .as_ref()
            .is_some_and(|dialog| matches!(dialog.stage, Stage::Setup { .. } | Stage::Form(_)));
        if waiting {
            self.prepare_compression(window, cx);
        }
    }

    /// Registers a job for every file of the form and starts the first.
    fn start_compression(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.compression.dialog else {
            return;
        };
        let custom = dialog.custom.read(cx).value().to_string();
        let Stage::Form(form) = &dialog.stage else {
            return;
        };
        let Some(settings) = form.choices.settings(&form.selection.encoders, &custom) else {
            return;
        };

        let program = form.selection.program(settings.encoder.codec());
        let Some(binary) = program.map(Path::to_path_buf) else {
            return;
        };
        let items = form.files.clone();
        dialog.stage = Stage::Starting;
        let paths = self.settings.store.paths().clone();
        let task = cx.background_executor().spawn(async move {
            items
                .into_iter()
                .map(|item| {
                    files::begin(
                        &paths,
                        &item.source,
                        settings.container.extension(),
                        settings.encoder.codec().label(),
                    )
                    .map(|job| {
                        let plan = Plan {
                            binary: binary.clone(),
                            settings,
                            info: item.info,
                        };
                        Entry {
                            job,
                            status: Status::Queued(Box::new(plan)),
                        }
                    })
                })
                .collect::<Vec<_>>()
        });

        cx.spawn(async move |this, cx| {
            let results = task.await;
            let _ = this.update(cx, |this, cx| {
                this.compression.dialog = None;
                let mut added = 0;
                for result in results {
                    match result {
                        Ok(entry) => {
                            this.compression.entries.push(entry);
                            added += 1;
                        }
                        Err(error) => this.toast_error(error),
                    }
                }
                if added > 0 {
                    if this.large_files_open {
                        this.large_files.clear_ticks();
                    } else {
                        this.toast_notice(message(
                            "Сжатие запущено. Ход виден на экране «Большие файлы».",
                        ));
                    }
                }
                this.start_next_encode(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn start_next_encode(&mut self, cx: &mut Context<Self>) {
        if self.compression.closing {
            return;
        }

        let running = self
            .compression
            .entries
            .iter()
            .any(|entry| matches!(entry.status, Status::Running(..)));
        if running {
            return;
        }
        let Some(entry) = self
            .compression
            .entries
            .iter_mut()
            .find(|entry| matches!(entry.status, Status::Queued(_)))
        else {
            return;
        };
        let Status::Queued(plan) = std::mem::replace(&mut entry.status, Status::Ready) else {
            return;
        };

        let job = entry.job.clone();
        let id = job.source.id;
        entry.status = Status::Running(plan.clone(), Progress::default());
        let cancel = Arc::new(AtomicBool::new(false));
        self.compression.cancel = cancel.clone();
        let paths = self.settings.store.paths().clone();
        let (sender, receiver) = async_channel::unbounded::<Progress>();
        tracing::info!(
            operation = "compression",
            media_id = id,
            encoder = plan.settings.encoder.ffmpeg_name(),
            "Encode started"
        );

        cx.spawn(async move |this, cx| {
            while let Ok(progress) = receiver.recv().await {
                let updated = this.update(cx, |this, cx| {
                    let entry = this
                        .compression
                        .entries
                        .iter_mut()
                        .find(|entry| entry.job.source.id == id);
                    if let Some(Entry {
                        status: Status::Running(_, current),
                        ..
                    }) = entry
                    {
                        *current = progress;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        let task = cx.background_executor().spawn(async move {
            let result = run_job(&paths, &job, &plan, &cancel, move |progress| {
                let _ = sender.try_send(progress);
            });
            if result.is_err()
                && let Err(error) = files::abandon(&paths, id)
            {
                tracing::warn!(
                    operation = "compression",
                    media_id = id,
                    reason = %error,
                    "Unfinished job could not be removed"
                );
            }

            result
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| this.encode_finished(id, result, cx));
        })
        .detach();
    }

    fn encode_finished(&mut self, id: i64, result: Result<Job, RunError>, cx: &mut Context<Self>) {
        let position = self
            .compression
            .entries
            .iter()
            .position(|entry| entry.job.source.id == id);
        let Some(position) = position else {
            return;
        };
        let closing = self.compression.closing;

        match result {
            Ok(job) => {
                let name = job.source.name();
                let entry = &mut self.compression.entries[position];
                entry.job = job;
                entry.status = Status::Ready;
                let free =
                    !self.compression_dialog_open() && self.large_files_open && !self.dialog_open;
                if free {
                    self.open_review(id, cx);
                } else {
                    let text = message("Сжатие завершено: {name}").replace("{name}", &name);
                    self.toasts.push_action(
                        ToastKind::Success,
                        text,
                        ToastAction::ReviewCompression(id),
                    );
                }
            }
            Err(error) => {
                let entry = self.compression.entries.remove(position);
                if !matches!(error, RunError::Cancelled) {
                    tracing::error!(
                        operation = "compression",
                        media_id = id,
                        reason = %error,
                        "Encode failed"
                    );
                    let text = message("Не удалось сжать {name}: {error}")
                        .replace("{name}", &entry.job.source.name())
                        .replace("{error}", &error.to_string());
                    self.toast_error(text);
                }
            }
        }

        if closing {
            self.quit_after_compression(cx);
            return;
        }
        self.start_next_encode(cx);
        cx.notify();
    }

    /// Stops the running encode or drops a queued one.
    fn cancel_compression(&mut self, id: i64, cx: &mut Context<Self>) {
        let position = self
            .compression
            .entries
            .iter()
            .position(|entry| entry.job.source.id == id);
        let Some(position) = position else {
            return;
        };

        match self.compression.entries[position].status {
            Status::Running(..) => self.compression.cancel.store(true, Ordering::Relaxed),
            Status::Queued(_) => {
                self.compression.entries.remove(position);
                let paths = self.settings.store.paths().clone();
                cx.background_executor()
                    .spawn(async move {
                        if let Err(error) = files::abandon(&paths, id) {
                            tracing::warn!(
                                operation = "compression",
                                media_id = id,
                                reason = %error,
                                "Queued job could not be removed"
                            );
                        }
                    })
                    .detach();
            }
            Status::Ready => {}
        }
        cx.notify();
    }

    fn cancel_all_compression(&mut self, cx: &mut Context<Self>) {
        let mut ids: Vec<i64> = self
            .compression
            .entries
            .iter()
            .filter(|entry| !matches!(entry.status, Status::Ready))
            .map(|entry| entry.job.source.id)
            .collect();
        // Queued jobs go first, so none starts when the running one stops.
        ids.reverse();
        for id in ids {
            self.cancel_compression(id, cx);
        }
    }

    pub(super) fn open_review(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.compression_dialog_open() {
            return;
        }
        let Some(entry) = self
            .compression
            .entries
            .iter()
            .find(|entry| entry.job.source.id == id && matches!(entry.status, Status::Ready))
        else {
            return;
        };

        let job = entry.job.clone();
        self.compression.review = Some(Review {
            job: Box::new(job.clone()),
            frames: [None, None],
            comparing: false,
            busy: false,
        });

        let candidates = self.ffmpeg.candidates().to_vec();
        let paths = self.settings.store.paths().clone();
        let task = cx.background_executor().spawn(async move {
            let folder = paths.cache.join("compression");
            if let Err(error) = std::fs::create_dir_all(&folder) {
                tracing::warn!(reason = %error, "Frame folder could not be created");
                return [None, None];
            }
            let frame = |file: &Path, label: &str| {
                let picture = folder.join(format!("{id}-{}-{label}.png", job.output.size));
                let at = job.output.duration_ms / 2;

                let grabbed = candidates.iter().any(|binary| {
                    process::grab_frame(binary, file, at, &picture)
                        .map_err(|error| {
                            tracing::warn!(reason = %error, "Frame could not be extracted");
                        })
                        .is_ok()
                });

                grabbed.then_some(picture)
            };

            [
                frame(&job.source.path, "original"),
                frame(&job.result, "result"),
            ]
        });
        cx.spawn(async move |this, cx| {
            let frames = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(review) = &mut this.compression.review
                    && review.job.source.id == id
                {
                    review.frames = frames;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn decide_compression(&mut self, decision: Decision, cx: &mut Context<Self>) {
        let Some(review) = &mut self.compression.review else {
            return;
        };
        if review.busy {
            return;
        }

        review.busy = true;
        let id = review.job.source.id;
        // The original must not be held open while it moves.
        self.release_player(cx);
        let paths = self.settings.store.paths().clone();
        let task = cx.background_executor().spawn(async move {
            match decision {
                Decision::Replace => files::replace(&paths, id),
                Decision::KeepBoth => files::keep_both(&paths, id),
                Decision::Delete => files::discard(&paths, id),
            }
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.compression.review = None;
                        this.compression
                            .entries
                            .retain(|entry| entry.job.source.id != id);
                        this.toast_notice(message(match decision {
                            Decision::Replace => "Оригинал заменён. Он в корзине.",
                            Decision::KeepBoth => "Результат добавлен в библиотеку",
                            Decision::Delete => "Результат удалён",
                        }));
                        if !matches!(decision, Decision::Delete) {
                            this.reload_catalog(cx);
                            this.refresh_large_files(cx);
                        }
                    }
                    Err(error) => {
                        if let Some(review) = &mut this.compression.review {
                            review.busy = false;
                        }
                        this.toast_error(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
