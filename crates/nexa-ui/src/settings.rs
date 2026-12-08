use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::{AppContext, Context, Entity, ScrollHandle, Subscription, Window, point, px};
use gpui_component::input::{InputEvent, InputState};

use super::{ACCENT, Gallery, LINE, MUTED, SURFACE, TEXT, motion, shell::icon};
use nexa_library::indexing::{ScanStatus, SourceKind};
use nexa_media::preview_cache::CacheUsage;
use nexa_platform::config::{Config, Locale, Store, Theme};

mod backup;
mod cards;
mod dialogs;
mod presentation;
mod select;
mod text;

pub use dialogs::run_update_window;
use text::text;

const SECTIONS: [(&str, &str, &str); 6] = [
    ("folders", "folder", "foldersDescription"),
    ("structure", "git-branch", "structureDescription"),
    ("indexing", "scan", "indexingDescription"),
    ("data", "database", "dataDescription"),
    ("updates", "reset", "updatesDescription"),
    ("appearance", "nav-settings", "appearanceDescription"),
];
pub(super) const INDEXING_SECTION: usize = 2;
pub(super) const DATA_SECTION: usize = 3;
pub(super) const UPDATES_SECTION: usize = 4;
const LANGUAGES: [&str; 3] = ["Системный", "English", "Русский"];
const THEMES: [&str; nexa_appearance::THEMES] = [
    "themeName",
    "theme-arctic-blue",
    "theme-forest",
    "theme-aurora",
    "theme-sunset",
    "theme-mist",
];

#[derive(Clone, Copy)]
pub(super) enum SettingsAction {
    OpenLogs,
    ClearCache,
}

pub(super) struct Settings {
    pub(super) store: Store,
    cache: Arc<nexa_media::preview_cache::PreviewCache>,
    cache_usage: Option<CacheUsage>,
    cache_error: bool,
    cache_clearing: bool,
    cache_limit_reached: bool,
    cache_alerted: bool,
    cache_generation: u64,
    toggles: [bool; 5],
    paths: [Option<String>; 2],
    saved_paths: [Option<String>; 2],
    pub(super) workflow: dialogs::Workflow,
    fields: [Entity<InputState>; 3],
    language: usize,
    theme: usize,
    saved_appearance: [usize; 2],
    select_open: [bool; 2],
    select_active: [usize; 2],
    select_focus: [gpui::FocusHandle; 2],
    message: Option<String>,
    saved: bool,
    cache_message: Option<String>,
    scroll: ScrollHandle,
    positions: [Rc<Cell<f32>>; SECTIONS.len()],
    pending_section: Option<usize>,
    pending_attempts: u8,
    pub(super) scan: ScanStatus,
    _subscriptions: Vec<Subscription>,
}

impl Settings {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<Gallery>,
        store: Store,
        cache: Arc<nexa_media::preview_cache::PreviewCache>,
    ) -> Self {
        let config = store.config();
        let values = [
            config.character_separator.clone(),
            config.video_subfolder.clone(),
            config.gif_subfolder.clone(),
        ];
        let fields =
            values.map(|value| cx.new(|cx| InputState::new(window, cx).default_value(value)));
        let subscriptions = fields
            .iter()
            .map(|field| {
                cx.subscribe(field, |_, _, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
            })
            .collect();

        let paths = [config.library_path.clone(), config.staging_path.clone()];
        let toggles = [
            config.copyright_directory,
            config.artist_directory,
            config.sync_structure,
            config.auto_scan,
            config.auto_update_check,
        ];
        let language = config.locale.index();
        let theme = config.theme.index();

        Self {
            store,
            cache,
            cache_usage: None,
            cache_error: false,
            cache_clearing: false,
            cache_limit_reached: false,
            cache_alerted: false,
            cache_generation: 0,
            toggles,
            paths: paths.clone(),
            saved_paths: paths,
            workflow: dialogs::Workflow::new(cx),
            fields,
            language,
            theme,
            saved_appearance: [language, theme],
            select_open: [false; 2],
            select_active: [0; 2],
            select_focus: std::array::from_fn(|_| cx.focus_handle()),
            message: None,
            saved: false,
            cache_message: None,
            scroll: ScrollHandle::new(),
            positions: std::array::from_fn(|_| Rc::new(Cell::new(f32::INFINITY))),
            pending_section: None,
            pending_attempts: 0,
            scan: ScanStatus::default(),
            _subscriptions: subscriptions,
        }
    }

    fn active_section(&self) -> usize {
        let offset = -f32::from(self.scroll.offset().y);
        let maximum = f32::from(self.scroll.max_offset().height);
        let positions = self.positions.each_ref().map(|position| position.get());

        section_at_offset(offset, maximum, &positions)
    }
}

fn section_at_offset(offset: f32, maximum: f32, positions: &[f32; SECTIONS.len()]) -> usize {
    if maximum > 0.0 && offset >= maximum - 2.0 {
        return SECTIONS.len() - 1;
    }

    positions
        .iter()
        .rposition(|position| *position <= offset + 80.0)
        .unwrap_or(0)
}

/// Scroll target matching the reference navigation offset; unmeasured sections
/// report `None` until the first layout pass records their position.
fn section_scroll_offset(position: f32) -> Option<f32> {
    position.is_finite().then(|| (position - 24.0).max(0.0))
}

impl Gallery {
    /// The `--demo` counterpart of the previous version's `isNativeData() === false`: the session
    /// keeps the demo catalog and storage-backed actions only announce a preview.
    pub(super) fn demo_session(&self) -> bool {
        !self.settings.store.persistent()
    }

    /// Returns true after announcing the reference preview toast in a demo session.
    fn settings_demo_preview(&mut self, action: &str, operation: &'static str) -> bool {
        if !self.demo_session() {
            return false;
        }

        tracing::info!(
            operation,
            demo = true,
            "Storage-backed settings action skipped in demo session"
        );
        self.toast_notice(
            nexa_util::i18n::text(
                "{action} — предпросмотр интерфейса. Настройки и файлы не изменяются.",
            )
            .replace("{action}", action),
        );

        true
    }

    fn apply_interface_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.saved_appearance = [self.settings.language, self.settings.theme];
        let locale = nexa_util::i18n::apply(self.settings.language);
        nexa_appearance::apply(self.settings.theme, cx);
        self.shell_background = super::background::shell_image();
        self.search.update(cx, |state, cx| {
            state.set_placeholder(
                nexa_util::i18n::text("Метаданные через точку с запятой"),
                window,
                cx,
            );
        });
        self.refresh_taxonomy_locale(window, cx);
        self.refresh_viewer_locale(window, cx);
        self.refresh_health_locale();
        self.refresh_duplicates_locale();
        tracing::info!(
            operation = "interface_preferences",
            locale,
            theme = self.settings.theme,
            storage = "gpui_settings",
            "Saved language and theme applied to all windows"
        );
    }

    fn settings_draft(&self, cx: &Context<Self>) -> Config {
        let field = |index: usize| self.settings.fields[index].read(cx).value().to_string();

        Config {
            library_path: self.settings.paths[0].clone(),
            staging_path: self.settings.paths[1].clone(),
            copyright_directory: self.settings.toggles[0],
            artist_directory: self.settings.toggles[1],
            character_separator: field(0),
            video_subfolder: field(1),
            gif_subfolder: field(2),
            sync_structure: self.settings.toggles[2],
            auto_scan: self.settings.toggles[3],
            auto_update_check: self.settings.toggles[4],
            locale: Locale::from_index(self.settings.language),
            theme: Theme::from_index(self.settings.theme),
        }
    }

    fn settings_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog_open {
            return;
        }
        let config = self.settings_draft(cx);
        match self.settings.store.save(config) {
            Ok(()) => {
                self.settings.saved_paths = self.settings.paths.clone();
                self.apply_interface_preferences(window, cx);
                self.settings.message = None;
                self.settings.saved = true;
                self.library_signature.clear();
                self.stage_browse.signature.clear();
                if self.native_catalog {
                    if self.stage {
                        self.retry_stage(cx);
                    } else {
                        self.retry_library(cx);
                    }
                }
                tracing::info!(
                    operation = "save_settings",
                    storage = "gpui_settings",
                    "Settings saved to the active configuration"
                );
                self.request_disk_sync(cx);
            }
            Err(error) => {
                self.settings.saved = false;
                self.settings_result(Err(error), "save_settings");
            }
        }
        cx.notify();
    }

    fn settings_reset_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog_open {
            return;
        }
        let defaults = Config::default();
        self.settings.toggles = [
            defaults.copyright_directory,
            defaults.artist_directory,
            defaults.sync_structure,
            defaults.auto_scan,
            defaults.auto_update_check,
        ];
        self.settings.paths = [defaults.library_path.clone(), defaults.staging_path.clone()];
        self.settings.language = defaults.locale.index();
        self.settings.theme = defaults.theme.index();
        self.settings.saved = false;
        let values = [
            defaults.character_separator,
            defaults.video_subfolder,
            defaults.gif_subfolder,
        ];
        for (field, value) in self.settings.fields.iter().zip(values) {
            field.update(cx, |field, cx| field.set_value(value, window, cx));
        }
        cx.notify();
    }

    fn settings_open_logs(&mut self, cx: &mut Context<Self>) {
        if self.dialog_open {
            return;
        }
        if self.settings_demo_preview(text("openLogs"), "open_logs") {
            cx.notify();
            return;
        }
        let path = self.settings.store.paths().logs.clone();
        // The Shell needs a single-threaded apartment, which GPUI's workers
        // cannot enter, and it may block, which the UI thread must not.
        let task = cx.background_executor().spawn(async move {
            std::thread::spawn(move || nexa_platform::config::open_directory(&path))
                .join()
                .unwrap_or_else(|_| Err("Windows could not open the logs directory".into()))
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        tracing::info!(operation = "open_logs", "Logs directory open requested")
                    }
                    Err(error) => this.settings_result(Err(error), "open_logs"),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn settings_clear_cache(&mut self, cx: &mut Context<Self>) {
        if self.settings.cache_clearing || self.dialog_open {
            return;
        }
        if self.settings_demo_preview(text("clearCache"), "preview_cache_clear") {
            cx.notify();
            return;
        }

        self.settings.cache_clearing = true;
        self.settings.cache_generation += 1;
        self.settings.cache_message = None;
        self.release_previews(cx);
        self.thumbnails.clear(cx);

        for (_, image) in self.inactive_workspace.previews.drain() {
            cx.drop_image(image, None);
        }

        let cache = self.settings.cache.clone();
        let task = cx.background_executor().spawn(async move { cache.clear() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.settings.cache_clearing = false;
                this.settings.cache_generation += 1;
                match result {
                    Ok(report) => {
                        this.settings.cache_usage = Some(report.remaining);
                        this.settings.cache_error = false;
                        this.settings.cache_limit_reached =
                            report.remaining.bytes >= nexa_library::thumbnails::CACHE_MAX_BYTES;
                        tracing::info!(
                            operation = "clear_cache",
                            removed = report.removed.entries,
                            remaining_bytes = report.remaining.bytes,
                            failed_removals = report.failed_removals,
                            "Preview cache cleared"
                        );
                        this.settings.cache_message = Some(if report.failed_removals > 0 {
                            nexa_util::i18n::text(
                                "Не удалось удалить записи кэша: {count}. Повторите очистку.",
                            )
                            .replace("{count}", &report.failed_removals.to_string())
                        } else {
                            nexa_util::i18n::text("Кэш миниатюр очищен.").to_owned()
                        });
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "clear_cache",
                            reason = %error,
                            "Settings operation failed"
                        );
                        this.settings.cache_message = Some(
                            nexa_util::i18n::text(
                                "Не удалось очистить кэш миниатюр. Попробуйте ещё раз.",
                            )
                            .to_owned(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn settings_refresh_cache_usage(&mut self, cx: &mut Context<Self>) {
        // A demo session shows the reference "desktop only" label instead.
        if self.settings.cache_clearing || self.demo_session() {
            return;
        }

        let generation = self.settings.cache_generation;
        let cache = self.settings.cache.clone();
        let task = cx.background_executor().spawn(async move { cache.usage() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.settings.cache_clearing || this.settings.cache_generation != generation {
                    return;
                }

                match result {
                    Ok(usage) => {
                        this.settings.cache_usage = Some(usage);
                        this.settings.cache_error = false;
                        let max = nexa_library::thumbnails::CACHE_MAX_BYTES;

                        if usage.bytes >= max {
                            this.cache_limit_alert();
                        } else {
                            this.settings.cache_limit_reached = false;

                            if usage.bytes < max / 10 * 9 {
                                this.settings.cache_alerted = false;
                            }
                        }
                    }
                    Err(error) => {
                        tracing::warn!(reason = %error, "Preview cache usage unavailable");
                        this.settings.cache_usage = None;
                        this.settings.cache_error = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `useCacheUsage.connect`: polls the cache every 5 s and announces a full cache.
    pub fn start_cache_monitor(&mut self, cx: &mut Context<Self>) {
        self.settings_refresh_cache_usage(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(5))
                    .await;

                let alive = this.update(cx, |this, cx| {
                    if nexa_library::thumbnails::LIMIT_REACHED
                        .swap(false, std::sync::atomic::Ordering::Relaxed)
                    {
                        this.cache_limit_alert();
                        cx.notify();
                    }

                    this.settings_refresh_cache_usage(cx);
                });

                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn cache_limit_alert(&mut self) {
        self.settings.cache_limit_reached = true;

        if !self.settings.cache_alerted {
            self.toasts.push_keyed(
                "cache-limit",
                super::toasts::ToastKind::Info,
                nexa_util::i18n::text("Кэш миниатюр достиг 512 МБ. Старые миниатюры автоматически удаляются для освобождения места."),
                None,
                Some(super::toasts::ToastAction::ManageCache),
                false,
            );
        }

        self.settings.cache_alerted = true;
    }

    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_section(None, window, cx);
    }

    /// Opens Settings at a specific section, matching the reference
    /// `sectionRequest` navigation from other workspaces.
    pub(super) fn open_settings_at(
        &mut self,
        section: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings_section(Some(section.min(SECTIONS.len() - 1)), window, cx);
    }

    fn open_settings_section(
        &mut self,
        section: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || self.dialog_open {
            return;
        }

        self.switch_workspace(false, window, cx);
        self.settings_open = true;
        self.settings_load_draft(window, cx);
        self.settings.pending_section = section;
        self.settings.pending_attempts = 0;
        self.player = None;
        self.viewer = false;
        self.marquee = None;
        self.details_open = false;
        self.drawer_transition = motion::Transition::new(0.0, 220);
        self.sort_open = false;
        self.settings.scroll.set_offset(point(px(0.0), px(0.0)));
        self.settings.message = None;
        self.settings.saved = false;
        self.settings.cache_message = None;
        self.settings.select_open = [false; 2];
        self.focus.focus(window);
        self.settings_refresh_cache_usage(cx);
        tracing::info!(
            operation = "open_settings",
            storage = "gpui_settings",
            section,
            "Settings opened"
        );
        cx.notify();
    }

    /// Discards the previous draft the way the reference panel does on mount.
    fn settings_load_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let config = self.settings.store.config().clone();
        self.settings.paths = [config.library_path.clone(), config.staging_path.clone()];
        self.settings.saved_paths = self.settings.paths.clone();
        self.settings.toggles = [
            config.copyright_directory,
            config.artist_directory,
            config.sync_structure,
            config.auto_scan,
            config.auto_update_check,
        ];
        let values = [
            config.character_separator.clone(),
            config.video_subfolder.clone(),
            config.gif_subfolder.clone(),
        ];
        for (field, value) in self.settings.fields.iter().zip(values) {
            field.update(cx, |field, cx| field.set_value(value, window, cx));
        }
        self.settings.language = config.locale.index();
        self.settings.theme = config.theme.index();
        self.settings.saved_appearance = [self.settings.language, self.settings.theme];
    }

    /// Applies a deferred section navigation once layout has measured it.
    pub(super) fn settings_scroll_to_pending(&mut self, cx: &mut Context<Self>) {
        let Some(section) = self.settings.pending_section else {
            return;
        };
        let Some(top) = section_scroll_offset(self.settings.positions[section].get()) else {
            if self.settings.pending_attempts >= 3 {
                tracing::debug!(
                    operation = "open_settings",
                    section,
                    "Section target still unmeasured; navigation request dropped"
                );
                self.settings.pending_section = None;

                return;
            }

            self.settings.pending_attempts += 1;
            let entity = cx.entity_id();
            cx.defer(move |cx| cx.notify(entity));

            return;
        };

        self.settings.scroll.set_offset(point(px(0.0), px(-top)));
        self.settings.pending_section = None;
        self.settings.pending_attempts = 0;
    }

    pub(super) fn settings_scan(&mut self, kind: SourceKind, cx: &mut Context<Self>) {
        if self.dialog_open {
            return;
        }
        let action = match kind {
            SourceKind::Library => text("scanLibrary"),
            SourceKind::Stage => text("scanStage"),
        };
        if self.settings_demo_preview(action, "media_scan") {
            cx.notify();
            return;
        }
        self.run_media_scan(vec![kind], cx);
    }

    pub fn auto_scan(&mut self, cx: &mut Context<Self>) {
        let config = self.settings.store.config();

        if !config.auto_scan || self.demo_session() {
            return;
        }

        let kinds = [SourceKind::Library, SourceKind::Stage]
            .into_iter()
            .filter(|kind| kind.configured_root(config).is_some())
            .collect::<Vec<_>>();

        if !kinds.is_empty() {
            self.run_media_scan(kinds, cx);
        }
    }

    fn run_media_scan(&mut self, kinds: Vec<SourceKind>, cx: &mut Context<Self>) {
        if self.settings.scan.running {
            return;
        }

        let config = self.settings.store.config().clone();
        let paths = self.settings.store.paths().clone();
        let requested = kinds.iter().map(|kind| kind.as_str()).collect::<Vec<_>>();

        self.settings.message = None;
        self.settings.scan = ScanStatus {
            running: true,
            message: format!("Scanning {}…", requested.join(", ")),
            ..Default::default()
        };
        tracing::info!(
            operation = "media_scan",
            source_kinds = ?requested,
            "Media scan requested"
        );

        let (sender, receiver) = async_channel::unbounded();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            let mut last = ScanStatus::default();
            let mut failure = None;

            for kind in kinds {
                match nexa_library::indexing::scan_with_progress(&paths, &config, kind, |status| {
                    let _ = sender.try_send(status.clone());
                }) {
                    Ok(status) => last = status,
                    Err(error) => {
                        if failure.is_none() {
                            failure = Some(error);
                        }
                    }
                }
            }

            drop(sender);

            match failure {
                Some(error) => Err(error),
                None => Ok(last),
            }
        });
        cx.spawn(async move |this, cx| {
            while let Ok(status) = receiver.recv().await {
                let _ = this.update(cx, |this, cx| {
                    this.settings.scan = status;
                    cx.notify();
                });
            }

            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.finish_media_scan(result, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_media_scan(&mut self, result: Result<ScanStatus, String>, cx: &mut Context<Self>) {
        match result {
            Ok(status) => {
                tracing::info!(
                    operation = "media_scan",
                    scanned = status.scanned,
                    extracted = status.extracted,
                    errors = status.errors,
                    "Media scan finished"
                );
                self.settings.scan = status;
                self.settings.message = None;
                self.reload_catalog(cx);
                self.request_disk_sync(cx);
            }
            Err(error) => {
                self.settings.scan = ScanStatus {
                    running: false,
                    errors: 1,
                    message: error.clone(),
                    ..Default::default()
                };
                self.settings_result(Err(error), "media_scan");
            }
        }
        cx.notify();
    }

    pub(super) fn reload_catalog(&mut self, cx: &mut Context<Self>) {
        if self.demo_session() {
            // Backstop: a demo session must never open the catalog database
            // or switch its collections to the native catalog.
            tracing::warn!(
                operation = "reload_catalog",
                demo = true,
                "Catalog reload ignored in demo session"
            );
            return;
        }

        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        self.reload_generation = self.reload_generation.wrapping_add(1);
        let generation = self.reload_generation;
        let task = cx
            .background_executor()
            .spawn(async move { nexa_catalog::catalog_db::reload(&paths, &config) });

        cx.spawn(async move |this, cx| {
            let snapshot = task.await;
            let _ = this.update(cx, |this, cx| {
                // A newer reload owns the result.
                if generation != this.reload_generation {
                    return;
                }

                if let Some(error) = snapshot.error.clone() {
                    this.toast_error(error);
                    cx.notify();

                    return;
                }

                this.apply_catalog(snapshot, cx);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
