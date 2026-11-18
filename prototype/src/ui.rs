use std::{
    collections::HashMap,
    sync::{Arc, atomic::AtomicBool},
};

use gpui::{
    App, Context, Div, Entity, FocusHandle, ObjectFit, PathPromptOptions, Render, RenderImage,
    Subscription, UniformListScrollHandle, Window, div, img, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState};

mod assets;
mod background;
mod collection;
mod context_menu;
mod details;
mod disk_sync;
mod distribution;
mod duplicates;
mod file_operations;
mod file_tags;
mod filters;
mod health;
mod layout;
mod library;
mod modal_backdrop;
mod motion;
mod search_suggestions;
mod selection;
mod settings;
mod shell;
mod sort_select;
mod stage;
mod taxonomy;
mod toasts;
mod toolbar;
mod viewer;

pub(crate) use assets::Assets;

gpui::actions!(nexa, [FocusSearch, CloseDetails, NextFocus, PreviousFocus]);

pub(super) fn init(cx: &mut App) {
    context_menu::init(cx);
    tracing::debug!(
        operation = "window_controls",
        drag_backend = "native_caption_hit_test",
        focus_scope = "workspace",
        "Custom titlebar drag regions configured"
    );

    cx.bind_keys([
        gpui::KeyBinding::new("ctrl-f", FocusSearch, Some("NexaGallery")),
        gpui::KeyBinding::new("escape", CloseDetails, Some("NexaGallery")),
        gpui::KeyBinding::new("tab", NextFocus, Some("NexaGallery")),
        gpui::KeyBinding::new("shift-tab", PreviousFocus, Some("NexaGallery")),
    ]);
}

use crate::appearance::rgb;
use crate::catalog::{self, Entry};

const BACKGROUND: u32 = 0x080910;
const SHELL: u32 = 0x0b0b13;
const SURFACE: u32 = 0x141420;
const LINE: u32 = 0x252434;
const TEXT: u32 = 0xeeedf6;
const MUTED: u32 = 0xa39bb5;
const ACCENT: u32 = 0xa786ff;

pub(super) struct Gallery {
    mode: crate::config::Mode,
    context_menu: Option<context_menu::Menu>,
    file_operation: Option<file_operations::Draft>,
    file_action_busy: bool,
    tag_editor: Option<file_tags::Editor>,
    distribution: Option<distribution::Wizard>,
    duplicates_open: bool,
    duplicates: duplicates::Duplicates,
    settings_open: bool,
    settings: settings::Settings,
    health_open: bool,
    health: health::Health,
    taxonomy_open: bool,
    taxonomy: taxonomy::Editor,
    stage: bool,
    stage_browse: stage::Browse,
    inactive_workspace: stage::Workspace,
    selection: std::collections::BTreeSet<usize>,
    selection_anchor: Option<usize>,
    marquee: Option<selection::Marquee>,
    marquee_frame_pending: bool,
    collection_bounds: gpui::Bounds<gpui::Pixels>,
    entries: Vec<Entry>,
    tag_counts: Vec<(String, usize)>,
    native_catalog: bool,
    library_dictionary: Option<crate::catalog_db::Dictionary>,
    library_total: usize,
    library_has_more: bool,
    library_type_counts: [usize; 3],
    library_loading: bool,
    library_appending: bool,
    library_error: Option<String>,
    library_generation: u64,
    library_signature: String,
    library_tags: Vec<(String, usize)>,
    favorite_busy: std::collections::BTreeSet<i64>,
    visible: Vec<usize>,
    scroll: UniformListScrollHandle,
    details_scroll: gpui::ScrollHandle,
    tags_scroll: gpui::ScrollHandle,
    details_motion: Option<details::ScrollMotion>,
    details_frame_pending: bool,
    collection_width: f32,
    previews: HashMap<usize, Arc<RenderImage>>,
    thumbnails: crate::thumbnails::Thumbnails,
    disk_sync_running: bool,
    disk_sync_pending: bool,
    disk_sync_allowed: Arc<AtomicBool>,
    disk_sync_config: Option<crate::config::Config>,
    shell_background: Arc<RenderImage>,
    search: Entity<InputState>,
    stage_search: stage::SearchState,
    search_suggestions: search_suggestions::Suggestions,
    focus: FocusHandle,
    selected: Option<usize>,
    videos_only: bool,
    images_only: bool,
    favorites_only: bool,
    tagged_only: bool,
    hide_untagged: bool,
    show_previews: bool,
    show_all_tags: bool,
    sidebar_expanded: bool,
    list_mode: bool,
    sort: catalog::SortMode,
    sort_open: bool,
    sort_active: usize,
    sort_focus: FocusHandle,
    type_counts: [usize; 3],
    details_open: bool,
    drawer_transition: motion::Transition,
    sort_transition: motion::Transition,
    loading: bool,
    dialog_open: bool,
    viewer: bool,
    viewer_state: viewer::Viewer,
    player: Option<Entity<alhazen_gpui::VideoPlayer>>,
    status: String,
    toasts: toasts::Toasts,
    toast_timer_pending: bool,
    collection_focus: FocusHandle,
    _search_subscription: Subscription,
}

impl Gallery {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        mode: crate::config::Mode,
        store: crate::config::Store,
        catalog_seed: Option<crate::catalog_db::Snapshot>,
    ) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(crate::i18n::text("Метаданные через точку с запятой"))
        });
        let focus = cx.focus_handle();
        focus.focus(window);
        let subscription =
            cx.subscribe_in(&search, window, |this: &mut Self, _, event, window, cx| {
                match event {
                    InputEvent::Change => {
                        this.search_suggestions.open = true;
                        this.search_suggestions.active = None;
                        if this.stage {
                            let value = this.search.read(cx).value().to_string();
                            match this.stage_search.edit(&value) {
                                stage::SearchChange::Unchanged => {}
                                stage::SearchChange::Applied => this.refilter(true, cx),
                                stage::SearchChange::Debounced(generation) => {
                                    this.schedule_stage_search(generation, value, cx);
                                }
                            }
                        } else {
                            this.stage_search.draft = this.search.read(cx).value().to_string();
                            this.refresh_search_catalog();
                        }
                    }
                    InputEvent::Focus => this.search_suggestions.open = true,
                    InputEvent::Blur => {
                        this.search_suggestions.open = false;
                        this.search_suggestions.active = None;
                    }
                    InputEvent::PressEnter { .. } => this.commit_search_suggestion(window, cx),
                }
                cx.notify();
            });
        let gallery = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = gallery.update(cx, |this, _| {
                // Release the media entity before the native window is destroyed.
                this.player = None;
            });
            if cx.windows().len() == 1 {
                // GPUI 0.2.2 otherwise destroys HWND in default WM_CLOSE before
                // deferred activation/OLE/destructor work has finished with it.
                tracing::info!(operation = "shutdown", "Main window close requested");
                cx.quit();
                false
            } else {
                true
            }
        });
        let demo_catalog = catalog_seed.is_none();
        let native_catalog = !demo_catalog;
        let initial_config = store.config().clone();
        let library_signature = if native_catalog {
            crate::catalog_db::BrowseQuery::default().signature(&initial_config)
        } else {
            String::new()
        };
        let stage_signature = if native_catalog {
            crate::catalog_db::StageQuery::default().signature(&initial_config)
        } else {
            String::new()
        };
        let (
            entries,
            incoming_entries,
            catalog_error,
            library_dictionary,
            library_total,
            library_type_counts,
            library_tags,
            library_has_more,
            stage_total,
            stage_queue_total,
            stage_type_counts,
            stage_has_more,
        ) = match catalog_seed {
            Some(snapshot) => {
                let total = snapshot.library_total;
                let has_more = total > snapshot.library.len();
                let stage_has_more = snapshot.incoming_total > snapshot.incoming.len();
                (
                    snapshot.library,
                    snapshot.incoming,
                    snapshot.error,
                    Some(snapshot.dictionary),
                    total,
                    snapshot.library_type_counts,
                    snapshot.library_tags,
                    has_more,
                    snapshot.incoming_total,
                    snapshot.incoming_queue_total,
                    snapshot.incoming_type_counts,
                    stage_has_more,
                )
            }
            None => {
                let entries = catalog::demo_entries();
                let total = entries.len();
                let videos = entries.iter().filter(|entry| entry.video).count();
                let tags = catalog::tag_counts(&entries);
                let incoming = catalog::incoming_demo_entries();
                let incoming_total = incoming.len();
                let incoming_videos = incoming.iter().filter(|entry| entry.video).count();
                (
                    entries,
                    incoming,
                    None,
                    None,
                    total,
                    [total, videos, total - videos],
                    tags,
                    false,
                    incoming_total,
                    incoming_total,
                    [
                        incoming_total,
                        incoming_videos,
                        incoming_total - incoming_videos,
                    ],
                    false,
                )
            }
        };
        if demo_catalog {
            tracing::info!(records = entries.len(), "Demo gallery initialized");
        } else {
            tracing::info!(
                library = entries.len(),
                library_total,
                incoming = incoming_entries.len(),
                "Catalog initialized"
            );
        }

        let tag_counts = library_tags.clone();
        let type_counts = library_type_counts;
        let visible_count = entries.len();
        let mut toasts = toasts::Toasts::default();
        if let Some(error) = catalog_error {
            toasts.push(toasts::ToastKind::Error, error);
        }
        let cache = Arc::new(crate::preview_cache::PreviewCache::new(
            store.paths().cache.clone(),
        ));
        let (thumbnails, thumbnail_events) = crate::thumbnails::Thumbnails::new(cache.clone());
        let thumbnail_gallery = cx.weak_entity();

        cx.spawn(async move |_this, cx| {
            while let Ok(event) = thumbnail_events.recv().await {
                let _ = thumbnail_gallery.update(cx, |gallery, cx| {
                    let failed = gallery.thumbnails.apply(event, cx);
                    if let Some((path, reason)) = failed {
                        gallery.record_preview_failure(&path, &reason, cx);
                    }
                });
            }
        })
        .detach();

        Self {
            mode,
            context_menu: None,
            file_operation: None,
            file_action_busy: false,
            tag_editor: None,
            distribution: None,
            duplicates_open: false,
            duplicates: duplicates::Duplicates::new(demo_catalog),
            settings_open: false,
            settings: settings::Settings::new(window, cx, store, cache),
            health_open: false,
            health: health::Health::new(),
            taxonomy_open: false,
            taxonomy: taxonomy::Editor::new(window, cx),
            stage: false,
            stage_browse: stage::Browse {
                total: stage_total,
                queue_total: stage_queue_total,
                type_counts: stage_type_counts,
                has_more: stage_has_more,
                signature: stage_signature,
                ..Default::default()
            },
            inactive_workspace: stage::Workspace::incoming(incoming_entries),
            selection: Default::default(),
            selection_anchor: None,
            marquee: None,
            marquee_frame_pending: false,
            collection_bounds: Default::default(),
            entries,
            tag_counts,
            native_catalog,
            library_dictionary,
            library_total,
            library_has_more,
            library_type_counts: type_counts,
            library_loading: false,
            library_appending: false,
            library_error: None,
            library_generation: 0,
            library_signature,
            library_tags,
            favorite_busy: std::collections::BTreeSet::new(),
            visible: (0..visible_count).collect(),
            scroll: UniformListScrollHandle::new(),
            details_scroll: gpui::ScrollHandle::new(),
            tags_scroll: gpui::ScrollHandle::new(),
            details_motion: None,
            details_frame_pending: false,
            collection_width: 0.0,
            previews: HashMap::new(),
            thumbnails,
            disk_sync_running: false,
            disk_sync_pending: false,
            disk_sync_allowed: Arc::new(AtomicBool::new(false)),
            disk_sync_config: None,
            shell_background: background::shell_image(),
            search,
            stage_search: Default::default(),
            search_suggestions: Default::default(),
            focus,
            selected: None,
            videos_only: false,
            images_only: false,
            favorites_only: false,
            tagged_only: false,
            hide_untagged: false,
            show_previews: true,
            show_all_tags: false,
            sidebar_expanded: false,
            list_mode: false,
            sort: catalog::SortMode::Newest,
            sort_open: false,
            sort_active: 0,
            sort_focus: cx.focus_handle(),
            type_counts,
            details_open: false,
            drawer_transition: motion::Transition::new(0.0, 220),
            sort_transition: motion::Transition::new(0.0, 150),
            loading: false,
            dialog_open: false,
            viewer: false,
            viewer_state: viewer::Viewer::new(window, cx),
            player: None,
            status: "Ready".into(),
            toasts,
            toast_timer_pending: false,
            collection_focus: cx.focus_handle(),
            _search_subscription: subscription,
        }
    }

    fn refresh_search_catalog(&mut self) {
        self.search_suggestions.catalog = crate::taxonomy::Catalog::default();
        if !self.stage {
            if let Some(dictionary) = &self.library_dictionary {
                self.search_suggestions
                    .catalog
                    .seed(dictionary.suggestions());
            } else {
                self.search_suggestions.catalog.refresh(self.entries.iter());
            }
            if !self.native_catalog {
                self.search_suggestions
                    .catalog
                    .records
                    .extend(self.taxonomy.catalog.records.iter().cloned());
            }
        }
    }

    fn collection_query(&self) -> String {
        if self.stage {
            self.stage_search.applied.clone()
        } else {
            self.search_suggestions.applied.clone()
        }
    }

    fn refilter(&mut self, reset_scroll: bool, cx: &mut Context<Self>) {
        self.refilter_with(Some(reset_scroll), cx);
    }

    fn refilter_keep_scroll(&mut self, cx: &mut Context<Self>) {
        self.refilter_with(None, cx);
    }

    fn refilter_with(&mut self, scroll: Option<bool>, cx: &mut Context<Self>) {
        self.marquee = None;
        self.search_suggestions.active = None;
        self.refresh_search_catalog();
        if !self.stage && self.native_catalog {
            self.refilter_library_native(scroll, cx);
            return;
        }
        if self.stage && self.native_catalog {
            self.refilter_stage_native(scroll, cx);
            return;
        }
        let layout = layout::CollectionLayout::new(self.collection_width, self.list_mode);
        let offset = f32::from(self.scroll.0.borrow().base_handle.offset().y);
        let previous = std::mem::take(&mut self.visible);
        let (visible, type_counts) = catalog::browse_with_counts(
            &self.entries,
            &self.collection_query(),
            catalog::BrowseFilter {
                path_search: self.stage,
                videos_only: self.videos_only,
                images_only: self.images_only,
                favorites_only: !self.stage && self.favorites_only,
                tagged_only: !self.stage && (self.tagged_only || self.hide_untagged),
                sort: self.sort,
            },
        );
        let scroll_row = if scroll == Some(false) {
            collection::preserved_scroll_row(
                &previous,
                &visible,
                offset,
                layout.columns,
                layout.row_height,
            )
        } else {
            None
        };
        self.visible = visible;
        self.type_counts = type_counts;
        selection::prune(
            &mut self.selection,
            &mut self.selected,
            &mut self.selection_anchor,
            &self.visible,
        );
        match scroll {
            Some(true) => self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top),
            Some(false) => {
                if let Some(row) = scroll_row {
                    self.scroll.scroll_to_item(row, gpui::ScrollStrategy::Top);
                }
            }
            None => {}
        }
        tracing::debug!(
            operation = "browse",
            results = self.visible.len(),
            scroll = match scroll {
                Some(true) => "reset",
                Some(false) => "anchor",
                None => "keep",
            },
            "Session collection filtered"
        );
        cx.notify();
    }

    fn add_search(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.collection_query();
        let mut terms: Vec<_> = current
            .split(';')
            .map(str::trim)
            .filter(|term| !term.is_empty())
            .map(str::to_owned)
            .collect();
        if !terms
            .iter()
            .any(|term| term.to_lowercase() == value.to_lowercase())
        {
            terms.push(value.to_owned());
        }
        let query = terms.join("; ");
        self.search_suggestions.applied = query.clone();
        self.search
            .update(cx, |state, cx| state.set_value(query, window, cx));
        self.refilter(true, cx);
    }

    fn fail(&mut self, message: String) {
        if self.status == message {
            return;
        }
        if message.starts_with("Playback command ") {
            tracing::error!(reason = %message, "Playback input failed");
        } else {
            tracing::error!("Prototype operation failed; details shown in UI");
        }
        self.status = message;
        let status = self.status.clone();
        self.toast_error(status);
    }

    fn release_previews(&mut self, cx: &mut App) {
        for (_, image) in self.previews.drain() {
            cx.drop_image(image, None);
        }
    }

    fn request_thumbnail(&mut self, index: usize) {
        if !self.show_previews || self.previews.contains_key(&index) {
            return;
        }

        let Some(entry) = self.entries.get(index) else {
            return;
        };

        if entry.demo {
            return;
        }

        self.thumbnails.request(entry.path.clone());
    }

    fn choose_files(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.loading || self.dialog_open {
            return;
        }
        self.loading = true;
        self.dialog_open = true;
        let prompt = crate::dialogs::open(
            window,
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: true,
                prompt: Some("Open media read-only".into()),
            },
            "open_media",
        );
        cx.spawn(async move |this, cx| {
            let paths = match prompt.await {
                Ok(Some(paths)) => paths,
                Ok(None) => {
                    let _ = this.update(cx, |this, cx| {
                        this.loading = false;
                        this.dialog_open = false;
                        cx.notify();
                    });
                    return;
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.loading = false;
                        this.dialog_open = false;
                        this.fail(error);
                        cx.notify();
                    });
                    return;
                }
            };
            let _ = this.update(cx, |this, _| this.dialog_open = false);
            let truncated = paths.len() > catalog::MAX_OPEN_FILES;
            tracing::info!(
                selected = paths.len(),
                truncated,
                "Read-only media preparation started"
            );
            let task = cx
                .background_executor()
                .spawn(async move { crate::previews::prepare(paths) });
            let prepared = task.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                let prepared = match prepared {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        this.fail(error);
                        cx.notify();
                        return;
                    }
                };
                let crate::previews::Prepared { entries, previews } = prepared;

                if entries.is_empty() {
                    this.status =
                        "No supported media selected. The current library is unchanged.".into();
                    this.toast_error(crate::i18n::text(
                        "Поддерживаемые файлы не выбраны. Текущая библиотека сохранена.",
                    ));
                } else {
                    this.player = None;
                    this.viewer = false;
                    this.taxonomy_open = false;
                    this.selected = None;
                    this.selection.clear();
                    this.selection_anchor = None;
                    this.release_previews(cx);
                    this.entries = entries;
                    this.tag_counts = catalog::tag_counts(&this.entries);
                    this.previews = previews;
                    this.status = format!(
                        "{} read-only files · {} previews{}",
                        this.entries.len(),
                        this.previews.len(),
                        if truncated {
                            " · selection limited to 64 files"
                        } else {
                            ""
                        }
                    );
                    this.refilter(true, cx);
                    tracing::info!(
                        files = this.entries.len(),
                        previews = this.previews.len(),
                        "Read-only media preparation completed"
                    );
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dialog_open && self.selected.is_some() {
            self.open_viewer(window, cx);
        }
    }

    fn picture_fitted(&self, index: usize, cover: bool) -> Div {
        self.picture_with_corners(index, cover, None)
    }

    fn picture_with_corners(&self, index: usize, cover: bool, card_list: Option<bool>) -> Div {
        let entry = &self.entries[index];
        let loaded = self.previews.get(&index).cloned();
        let thumbnail = if loaded.is_none() {
            self.thumbnails.image(&entry.path)
        } else {
            None
        };
        let preview = loaded.or(thumbnail);
        let thumbnail_ready = preview.is_some();
        let thumbnail_failed = self.thumbnails.failed(&entry.path);

        div()
            .size_full()
            .overflow_hidden()
            .bg(rgb(BACKGROUND))
            .when(card_list.is_none() && cover, |view| view.rounded(px(5.0)))
            .when(entry.demo, |this| {
                this.child(
                    img(entry.path.clone())
                        .size_full()
                        .when(card_list.is_none() && cover, |image| image.rounded(px(5.0)))
                        .when(card_list == Some(false), |image| image.rounded_t(px(7.0)))
                        .when(card_list == Some(true), |image| image.rounded_l(px(7.0)))
                        .object_fit(if cover {
                            ObjectFit::Cover
                        } else {
                            ObjectFit::Contain
                        }),
                )
            })
            .when_some(preview, |this, preview| {
                this.child(
                    img(preview)
                        .size_full()
                        .when(card_list.is_none() && cover, |image| image.rounded(px(5.0)))
                        .when(card_list == Some(false), |image| image.rounded_t(px(7.0)))
                        .when(card_list == Some(true), |image| image.rounded_l(px(7.0)))
                        .object_fit(if cover {
                            ObjectFit::Cover
                        } else {
                            ObjectFit::Contain
                        }),
                )
            })
            .when(!entry.demo && !thumbnail_ready, |this| {
                this.flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(MUTED))
                    .child(shell::icon(if entry.video { "video" } else { "image" }).size(px(32.0)))
                    .when(thumbnail_failed, |this| {
                        this.child(
                            div()
                                .mt(px(6.0))
                                .text_size(px(11.0))
                                .child(crate::i18n::text("Превью недоступно")),
                        )
                    })
            })
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.viewer || !window.is_window_active() {
            self.marquee = None;
        }
        self.schedule_toasts(cx);
        let now = std::time::Instant::now();
        self.drawer_transition.retarget(
            if self.details_open && !self.viewer {
                1.0
            } else {
                0.0
            },
            now,
        );
        self.sort_transition
            .retarget(if self.sort_open { 1.0 } else { 0.0 }, now);
        let (mut drawer_amount, drawer_moving) = self.drawer_transition.sample(now);
        let (_, sort_moving) = self.sort_transition.sample(now);
        if !motion::enabled() {
            drawer_amount = if self.details_open { 1.0 } else { 0.0 };
        }
        if motion::enabled() && (drawer_moving || sort_moving) {
            window.request_animation_frame();
        }

        if self.viewer {
            return self.viewer_workspace(window, cx).into_any_element();
        }
        if self.settings_open {
            self.settings_scroll_to_pending(cx);
        }
        let content = {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(self.collection(window, cx))
                .into_any_element()
        };

        div()
            .key_context("NexaGallery")
            .on_action(cx.listener(|this, _: &NextFocus, window, cx| {
                if this.settings.workflow.modal {
                    this.settings_modal_tab(false, window, cx);
                } else if this.file_operation.is_some() && !this.viewer {
                    this.file_operation_tab(false, window, cx);
                } else if this.tag_editor.is_some() {
                    this.file_tags_tab(false, window, cx);
                } else {
                    this.distribution_tab(false, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousFocus, window, cx| {
                if this.settings.workflow.modal {
                    this.settings_modal_tab(true, window, cx);
                } else if this.file_operation.is_some() && !this.viewer {
                    this.file_operation_tab(true, window, cx);
                } else if this.tag_editor.is_some() {
                    this.file_tags_tab(true, window, cx);
                } else {
                    this.distribution_tab(true, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                if this.health_open
                    || this.settings_open
                    || this.duplicates_open
                    || this.distribution.is_some()
                    || this.tag_editor.is_some()
                    || this.file_operation.is_some()
                {
                    return;
                }
                let search = if this.taxonomy_open {
                    &this.taxonomy.search
                } else {
                    &this.search
                };
                search.update(cx, |state, cx| state.focus(window, cx));
            }))
            .on_action(cx.listener(|this, _: &CloseDetails, window, cx| {
                if this.settings.workflow.modal {
                    this.settings_close_modal(window, cx);
                    return;
                } else if this.file_operation.is_some() && !this.viewer {
                    this.close_file_operation(window, cx);
                    return;
                }
                if this.tag_editor.is_some() {
                    this.close_file_tags(window, cx);
                    return;
                }
                if this.distribution.is_some() {
                    this.distribution_escape(window, cx);
                    return;
                }
                if this.duplicates_open {
                    this.cancel_duplicate_confirmation();
                }
                if this.taxonomy_open {
                    this.reset_taxonomy(window, cx);
                }
                this.marquee = None;
                this.details_open = false;
                cx.notify();
            }))
            .size_full()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(rgb(SHELL))
            .text_color(rgb(TEXT))
            .text_size(px(13.0))
            .font_family("Segoe UI")
            .child(
                div().absolute().size_full().child(
                    img(self.shell_background.clone())
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                ),
            )
            .child(self.titlebar(window, cx))
            .child(
                div()
                    // A focused titlebar ancestor prevents the default native
                    // caption action in GPUI's Windows mouse-down dispatcher.
                    .track_focus(&self.focus)
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .px_2()
                    .pb_2()
                    .gap(px(2.0))
                    .child(self.navigation(cx))
                    .when(self.duplicates_open, |view| {
                        view.child(self.duplicates_workspace(window, cx))
                    })
                    .when(self.settings_open, |view| {
                        view.child(self.settings_workspace(window, cx))
                    })
                    .when(self.health_open, |view| {
                        view.child(self.health_workspace(cx))
                    })
                    .when(
                        !self.settings_open
                            && !self.duplicates_open
                            && !self.health_open
                            && !self.taxonomy_open
                            && !self.viewer
                            && !self.stage,
                        |view| view.child(self.filters(window, cx)),
                    )
                    .when(
                        !self.settings_open
                            && !self.duplicates_open
                            && !self.health_open
                            && !self.taxonomy_open
                            && !self.viewer
                            && self.stage,
                        |view| view.child(self.stage_sidebar(window, cx)),
                    )
                    .when(self.taxonomy_open, |view| {
                        view.child(self.taxonomy_workspace(cx))
                    })
                    .when(
                        !self.settings_open
                            && !self.health_open
                            && !self.taxonomy_open
                            && !self.duplicates_open,
                        |view| {
                            view.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .border_1()
                                    .border_color(rgb(LINE))
                                    .rounded_lg()
                                    .bg(rgb(0x10101a))
                                    .when(!self.stage || self.viewer, |view| view.px_4())
                                    .pb(px(12.0))
                                    .child(
                                        div()
                                            .when(self.stage && !self.viewer, |view| view.px_4())
                                            .child(self.toolbar(cx)),
                                    )
                                    .when(self.stage && !self.viewer, |view| {
                                        view.child(
                                            div()
                                                .px_4()
                                                .flex_shrink_0()
                                                .child(self.selection_bar(cx)),
                                        )
                                    })
                                    .child(content),
                            )
                        },
                    ),
            )
            .when(
                (self.details_open || drawer_amount > 0.0) && !self.viewer,
                |view| {
                    view.child(
                        div()
                            .absolute()
                            .top(px(layout::DRAWER_TOP))
                            .right(px(8.0 - 367.0 * (1.0 - drawer_amount)))
                            .bottom(px(8.0))
                            .w(px(360.0))
                            .opacity(drawer_amount)
                            .when(!self.details_open, |view| {
                                view.capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
                                    .capture_any_mouse_up(|_, _, cx| cx.stop_propagation())
                            })
                            .child(self.details(window, cx)),
                    )
                },
            )
            .child(self.toasts_layer(cx))
            .when(self.settings.workflow.modal, |view| {
                view.child(self.settings_update_dialog(window, cx))
            })
            .when(self.file_operation.is_some() && !self.viewer, |view| {
                view.child(self.file_operation_dialog(window, cx))
            })
            .when(self.tag_editor.is_some(), |view| {
                view.child(self.file_tags_dialog(window, cx))
            })
            .when(self.distribution.is_some(), |view| {
                view.child(self.distribution_dialog(window, cx))
            })
            .when(self.context_menu.is_some(), |view| {
                view.child(self.card_context_menu(window, cx))
            })
            .into_any_element()
    }
}

fn button(id: impl Into<gpui::ElementId>, title: &str) -> motion::MotionDiv {
    button_with_hover(id, title, 0x242034)
}

fn button_with_hover(
    id: impl Into<gpui::ElementId>,
    title: &str,
    hover_background: u32,
) -> motion::MotionDiv {
    motion::button(id)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(LINE))
        .cursor_pointer()
        .hover_colors(Some(rgb(hover_background).into()), None, None)
        .when(!title.is_empty(), |view| view.child(title.to_owned()))
}
