use std::sync::Arc;

use gpui::{AppContext, Context, Entity, ScrollHandle, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};

use super::{ACCENT, Gallery, LINE, MUTED, SURFACE, TEXT, motion, shell::icon};
use crate::reported_input::ReportedValue;
use nexa_library::indexing::{ScanStatus, SourceKind};
use nexa_media::preview_cache::CacheUsage;
use nexa_platform::config::{Config, Locale, Store, Theme, WindowBackground};

mod backup;
mod cards;
mod dialogs;
mod ffmpeg;
mod presentation;
mod select;
mod text;

pub(crate) use cards::cache_size_label;
pub use dialogs::run_update_window;
pub(crate) use presentation::section_top;
use text::text;

const SECTIONS: [(&str, &str, &str); 6] = [
    ("folders", "folder", "foldersDescription"),
    ("structure", "layout-grid", "structureDescription"),
    ("indexing", "scan", "indexingDescription"),
    ("data", "database", "dataDescription"),
    ("updates", "download", "updatesDescription"),
    ("appearance", "eye", "appearanceDescription"),
];
pub(super) const INDEXING_SECTION: usize = 2;
pub(super) const DATA_SECTION: usize = 3;
pub(super) const UPDATES_SECTION: usize = 4;
const LANGUAGES: [&str; 3] = ["Системный", "English", "Русский"];
const THEMES: [&str; nexa_appearance::THEMES] = [
    "themeName",
    "theme-mist",
    "theme-aurora",
    "theme-sunset",
    "theme-amber",
    "theme-sand",
];

#[derive(Clone, Copy)]
pub(super) enum SettingsAction {
    OpenLogs,
    ClearCache,
}

pub(super) struct Settings {
    pub(super) store: Store,
    pub(super) cache: Arc<nexa_media::preview_cache::PreviewCache>,
    /// Draft of the thumbnail cache limit, in megabytes.
    cache_mb: u64,
    cache_usage: Option<CacheUsage>,
    cache_error: bool,
    cache_clearing: bool,
    cache_limit_reached: bool,
    cache_alerted: bool,
    cache_generation: u64,
    toggles: [bool; 6],
    paths: [Option<String>; 2],
    saved_paths: [Option<String>; 2],
    pub(super) workflow: dialogs::Workflow,
    fields: [Entity<InputState>; 3],
    language: usize,
    theme: usize,
    /// Index into `WindowBackground::ALL`, saved outside `settings.json`.
    background: usize,
    saved_appearance: [usize; 2],
    select_open: [bool; 2],
    select_active: [usize; 2],
    select_focus: [gpui::FocusHandle; 2],
    message: Option<String>,
    saved: bool,
    cache_message: Option<String>,
    scroll: ScrollHandle,
    pub(super) section: usize,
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
            config.thumbnail_pregeneration,
        ];
        let cache_mb = config.thumbnail_cache_mb;
        let language = config.locale.index();
        let theme = config.theme.index();
        let background = config.window_background.index();

        Self {
            background,
            store,
            cache,
            cache_mb,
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
            section: 0,
            scan: ScanStatus::default(),
            _subscriptions: subscriptions,
        }
    }

    /// The window background of the draft.
    pub(super) fn window_background(&self) -> WindowBackground {
        WindowBackground::ALL[self.background]
    }
}

impl Settings {
    /// The backup awaiting confirmation, as the settings page shows it.
    pub(super) fn restore_summary(&self) -> Option<crate::closing::RestoreSummary> {
        self.workflow.summary()
    }
}

impl Gallery {
    /// Whether this is a `--demo` session: it
    /// keeps the demo catalog and storage-backed actions only announce a preview.
    pub(super) fn demo_session(&self) -> bool {
        !self.settings.store.persistent()
    }

    /// Returns true after announcing the preview toast in a demo session.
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

    pub(super) fn apply_interface_preferences(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.saved_appearance = [self.settings.language, self.settings.theme];
        let locale = nexa_util::i18n::apply(self.settings.language);
        if motion::enabled() {
            nexa_appearance::crossfade(self.settings.theme, cx);
        } else {
            nexa_appearance::apply(self.settings.theme, cx);
        }
        crate::sync_window_icon(window);
        crate::window_material::apply(window, self.settings.window_background(), cx);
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

    pub(super) fn settings_draft(&self, cx: &Context<Self>) -> Config {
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
            window_background: self.settings.window_background(),
            thumbnail_cache_mb: self.settings.cache_mb,
            thumbnail_pregeneration: self.settings.toggles[5],
        }
    }

    pub(super) fn settings_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog_open {
            return;
        }
        let config = self.settings_draft(cx);
        let before = self.settings.store.config().clone();
        let saved = self.settings.store.save(config);
        match saved {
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

                if before.same_disk_structure(self.settings.store.config()) {
                    tracing::debug!(
                        operation = "disk_sync",
                        "Disk synchronization skipped after settings save: disk structure unchanged"
                    );
                } else {
                    self.request_disk_sync(cx);
                }

                self.apply_thumbnail_settings(&before, cx);
            }
            Err(error) => {
                self.settings.saved = false;
                self.settings_result(Err(error), "save_settings");
            }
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
        // Preparation would fill the cache again right away.
        self.stop_thumbnail_preparation(cx);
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
                        this.settings.cache_limit_reached = report.remaining.bytes
                            >= this.settings.store.config().thumbnail_cache_bytes();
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
        // A demo session shows the "desktop only" label instead.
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
                        let max = this.settings.store.config().thumbnail_cache_bytes();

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

    /// Polls the cache every 5 s and announces a full cache.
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
            let limit = cards::cache_size_label(self.settings.store.config().thumbnail_cache_mb);
            let message = nexa_util::i18n::text(
                "Кэш миниатюр достиг {limit}. Старые миниатюры автоматически удаляются для освобождения места.",
            )
            .replace("{limit}", &limit);

            self.toasts.push_keyed(
                "cache-limit",
                super::toasts::ToastKind::Info,
                message,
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

    /// Opens Settings at a specific section, for navigation from other
    /// workspaces.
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
        if let Some(section) = section {
            self.settings.section = section;
        }
        self.release_player(cx);
        self.viewer = false;
        self.marquee = None;
        self.details_open = false;
        self.drawer_transition = motion::Transition::new(0.0, 220);
        self.sort_open = false;
        self.settings
            .scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.settings.message = None;
        self.settings.saved = false;
        self.settings.cache_message = None;
        self.settings.select_open = [false; 2];
        self.focus.focus(window, cx);
        self.settings_refresh_cache_usage(cx);
        tracing::info!(
            operation = "open_settings",
            storage = "gpui_settings",
            section,
            "Settings opened"
        );
        cx.notify();
    }

    /// Discards the previous draft when the panel opens.
    pub(super) fn settings_load_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let config = self.settings.store.config().clone();
        self.settings.paths = [config.library_path.clone(), config.staging_path.clone()];
        self.settings.saved_paths = self.settings.paths.clone();
        self.settings.toggles = [
            config.copyright_directory,
            config.artist_directory,
            config.sync_structure,
            config.auto_scan,
            config.auto_update_check,
            config.thumbnail_pregeneration,
        ];
        self.settings.cache_mb = config.thumbnail_cache_mb;
        let values = [
            config.character_separator.clone(),
            config.video_subfolder.clone(),
            config.gif_subfolder.clone(),
        ];
        for (field, value) in self.settings.fields.iter().zip(values) {
            field.update(cx, |field, cx| field.set_value_reported(value, window, cx));
        }
        self.settings.language = config.locale.index();
        self.settings.theme = config.theme.index();
        self.settings.saved_appearance = [self.settings.language, self.settings.theme];
        self.settings.background = config.window_background.index();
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
                self.restart_thumbnail_preparation(cx);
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
mod tests {
    use nexa_platform::config::{Config, Theme};

    #[test]
    fn theme_and_update_preferences_do_not_change_disk_structure() {
        let before = Config::default();
        let after = Config {
            theme: Theme::Mist,
            auto_scan: !before.auto_scan,
            auto_update_check: !before.auto_update_check,
            ..before.clone()
        };

        assert!(before.same_disk_structure(&after));
    }

    #[test]
    fn disk_layout_changes_are_detected() {
        let before = Config::default();
        let after = Config {
            sync_structure: !before.sync_structure,
            ..before.clone()
        };

        assert!(!before.same_disk_structure(&after));
    }
}
