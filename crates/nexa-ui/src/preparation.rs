//! Background thumbnail preparation as the interface controls it: it starts
//! when enabled, yields to other work and can be stopped.

use std::time::Duration;

use gpui::Context;
use nexa_library::thumbnails::{
    enforce_budget,
    pregeneration::{self, Control, Outcome, Progress, Update},
};
use nexa_platform::config::Config;

use super::{
    Gallery,
    settings::cache_size_label,
    toasts::{ToastAction, ToastKind},
};

/// How often the interface tells the worker whether it has to wait.
const PAUSE_POLL: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(crate) struct Preparation {
    control: Option<Control>,
    /// Set from the request until the run ends.
    running: bool,
    /// Latest report of the running preparation.
    pub(crate) progress: Option<Progress>,
    pub(crate) paused: bool,
    /// Stopped by the user until the settings change or Nexa restarts.
    stopped: bool,
    /// Identifies the current run; reports of earlier ones are ignored.
    run: u64,
}

impl Preparation {
    fn cancel(&mut self) {
        if let Some(control) = self.control.take() {
            control.cancel();
        }

        self.run = self.run.wrapping_add(1);
        self.running = false;
        self.progress = None;
    }
}

impl Gallery {
    pub(crate) fn start_thumbnail_preparation(&mut self, cx: &mut Context<Self>) {
        let config = self.settings.store.config().clone();
        let unwanted = self.demo_session()
            || !config.thumbnail_pregeneration
            || self.preparation.stopped
            // It starts with the other postponed work.
            || self.startup.waiting
            || self.preparation.running;

        if unwanted {
            return;
        }

        self.preparation.running = true;
        self.preparation.run = self.preparation.run.wrapping_add(1);
        let run = self.preparation.run;
        let paths = self.settings.store.paths().clone();
        let max_bytes = config.thumbnail_cache_bytes();
        let task = cx
            .background_executor()
            .spawn(async move { nexa_catalog::catalog_db::preview_sources(&paths, &config) });

        cx.spawn(async move |this, cx| {
            let sources = task.await;
            let started = this.update(cx, |this, _| {
                if this.preparation.run != run {
                    return None;
                }

                let started = sources.and_then(|sources| {
                    pregeneration::start(
                        this.settings.cache.clone(),
                        sources,
                        max_bytes,
                        this.thumbnails.busy_flag(),
                    )
                    .map_err(|error| error.to_string())
                });

                match started {
                    Ok((control, updates)) => {
                        this.preparation.paused = this.disk_is_needed();
                        control.set_paused(this.preparation.paused);
                        this.preparation.control = Some(control);
                        Some(updates)
                    }
                    Err(error) => {
                        tracing::warn!(
                            operation = "thumbnail_preparation",
                            reason = %error,
                            "Thumbnail preparation could not start"
                        );
                        this.preparation.running = false;
                        None
                    }
                }
            });
            let Ok(Some(updates)) = started else {
                return;
            };

            Self::follow_pauses(this.clone(), run, cx);

            while let Ok(update) = updates.recv().await {
                let applied = this.update(cx, |this, cx| {
                    if this.preparation.run != run {
                        return;
                    }

                    match update {
                        Update::Progress(progress) => this.preparation.progress = Some(progress),
                        Update::Finished(outcome, _) => {
                            this.preparation.cancel();

                            if outcome == (Outcome::CacheFull { announce: true }) {
                                this.announce_full_preparation();
                            }
                        }
                    }
                    cx.notify();
                });

                if applied.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn follow_pauses(this: gpui::WeakEntity<Self>, run: u64, cx: &mut gpui::AsyncApp) {
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(PAUSE_POLL).await;

                let current = this.update(cx, |this, cx| {
                    if this.preparation.run != run || !this.preparation.running {
                        return false;
                    }

                    let paused = this.disk_is_needed();
                    if let Some(control) = &this.preparation.control {
                        control.set_paused(paused);
                    }
                    if paused != this.preparation.paused {
                        this.preparation.paused = paused;
                        cx.notify();
                    }
                    true
                });

                if !matches!(current, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Work of the interface that preparation must not compete with. Card
    /// loading and catalog operations are watched by the worker itself.
    fn disk_is_needed(&self) -> bool {
        self.settings.scan.running
            || self.disk_sync_running
            || self.viewer
            || self.dialog_open
            || self.compression_busy()
    }

    /// Says why the rest of the collection stays unprepared.
    fn announce_full_preparation(&mut self) {
        let limit = cache_size_label(self.settings.store.config().thumbnail_cache_mb);
        let message = nexa_util::i18n::text("Подготовка миниатюр остановлена: кэш почти заполнен");
        let detail = nexa_util::i18n::text(
            "Занято 90% от {limit}. Чтобы подготовить остальные, увеличьте лимит кэша.",
        )
        .replace("{limit}", &limit);

        self.toasts.push_keyed(
            "preparation-full",
            ToastKind::Warning,
            message,
            Some(detail),
            Some(ToastAction::ManageCache),
            true,
        );
    }

    /// Starts over after files were added, removed or moved.
    pub(crate) fn restart_thumbnail_preparation(&mut self, cx: &mut Context<Self>) {
        self.preparation.cancel();
        self.start_thumbnail_preparation(cx);
    }

    pub(crate) fn stop_thumbnail_preparation(&mut self, cx: &mut Context<Self>) {
        self.preparation.cancel();
        self.preparation.stopped = true;
        tracing::info!(
            operation = "thumbnail_preparation",
            "Thumbnail preparation stopped for this session"
        );
        cx.notify();
    }

    /// Applies a saved change of the cache limit or of preparation.
    pub(crate) fn apply_thumbnail_settings(&mut self, before: &Config, cx: &mut Context<Self>) {
        let config = self.settings.store.config();
        let limit_changed = before.thumbnail_cache_mb != config.thumbnail_cache_mb;
        let preparation_changed = before.thumbnail_pregeneration != config.thumbnail_pregeneration;
        let roots_changed = before.library_path != config.library_path
            || before.staging_path != config.staging_path;

        if !limit_changed && !preparation_changed && !roots_changed {
            return;
        }

        let max_bytes = config.thumbnail_cache_bytes();
        let lowered = config.thumbnail_cache_mb < before.thumbnail_cache_mb;
        self.thumbnails.set_max_bytes(max_bytes);
        self.preparation.cancel();

        if limit_changed || preparation_changed {
            self.preparation.stopped = false;
        }

        if lowered && !self.demo_session() {
            let cache = self.settings.cache.clone();
            cx.background_executor()
                .spawn(async move { enforce_budget(&cache, max_bytes) })
                .detach();
        }

        self.start_thumbnail_preparation(cx);
    }
}
