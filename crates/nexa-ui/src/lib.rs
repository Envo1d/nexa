//! The GPUI interface: the gallery view, its feature panels, window geometry
//! persistence and native dialog handoff.

use std::{
    collections::HashMap,
    sync::{Arc, atomic::AtomicBool},
};

use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, ObjectFit, Render, RenderImage,
    Subscription, UniformListScrollHandle, Window, div, img, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState};
use nexa_appearance::{Role, paint};

use crate::reported_input::ReportedValue;

mod assets;
mod background;
mod closing;
mod collection;
mod compare;
mod compression;
mod context_menu;
mod controls;
mod details;
mod dialogs;
mod disk_sync;
mod distribution;
mod duplicates;
mod ffmpeg;
mod file_operations;
mod filters;
mod health;
mod large_files;
mod layout;
mod library;
mod media_image;
mod metadata_options;
mod modal_backdrop;
mod motion;
mod preparation;
mod reported_input;
mod search_suggestions;
mod selection;
mod settings;
mod shell;
mod sort_select;
mod stage;
mod startup;
mod taxonomy;
mod toasts;
mod toolbar;
mod viewer;
mod window_material;
pub mod window_state;

pub use assets::Assets;
pub(crate) use assets::app_icon;
pub use settings::run_update_window;
pub use startup::CatalogSource;

/// Gives the native window the application icon of the selected theme: the
/// light icon on light themes, the dark one otherwise.
pub fn sync_window_icon(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw());

    match handle {
        Ok(RawWindowHandle::Win32(handle)) => {
            nexa_platform::window_icon::apply(
                handle.hwnd.get(),
                nexa_appearance::selected_is_light(),
            );
        }
        _ => tracing::warn!("Window handle unavailable for the application icon"),
    }
}

gpui::actions!(
    nexa,
    [
        FocusSearch,
        CloseDetails,
        NextFocus,
        PreviousFocus,
        SelectAllIncoming,
        DistributeSelected,
        NextSection,
        PreviousSection
    ]
);

pub fn init(cx: &mut App) {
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
        // Text inputs bind Ctrl+A in a deeper context, which takes precedence.
        gpui::KeyBinding::new("ctrl-a", SelectAllIncoming, Some("NexaGallery")),
        gpui::KeyBinding::new("ctrl-d", DistributeSelected, Some("NexaGallery")),
        gpui::KeyBinding::new("ctrl-tab", NextSection, Some("NexaGallery")),
        gpui::KeyBinding::new("ctrl-shift-tab", PreviousSection, Some("NexaGallery")),
    ]);
}

use nexa_catalog::catalog::{self, Entry};

const BACKGROUND: Role = Role::Background;
const SURFACE: Role = Role::Surface;
const LINE: Role = Role::Line;
const TEXT: Role = Role::Text;
const MUTED: Role = Role::Muted;
const ACCENT: Role = Role::Accent;

pub struct Gallery {
    /// Version of the application package, shown in Settings.
    app_version: &'static str,
    context_menu: Option<context_menu::Menu>,
    compare: Option<compare::Compare>,
    /// Toast id and snapshot of the distribution that can still be reverted.
    distribution_undo: Option<(u64, nexa_library::library_metadata::Undo)>,
    /// The first file of a comparison that spans Library and Incoming.
    compare_pin: Option<compare::Side>,
    file_operation: Option<file_operations::Draft>,
    file_action_busy: bool,
    distribution: Option<distribution::Wizard>,
    duplicates_open: bool,
    duplicates: duplicates::Duplicates,
    large_files_open: bool,
    large_files: large_files::LargeFilesView,
    compression: compression::State,
    settings_open: bool,
    settings: settings::Settings,
    health_open: bool,
    health: health::Health,
    /// Number of catalog issues shown in the sidebar.
    health_count: usize,
    filters_popover: bool,
    /// The cancelled dialog or menu that is still fading out.
    leaving: motion::Leaving<closing::Closing>,
    popovers: closing::Popovers,
    /// Exit progress of the element being built; zero for anything open.
    exit: f32,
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
    library_dictionary: Option<nexa_catalog::catalog_db::Dictionary>,
    library_total: usize,
    /// Unfiltered Library and Favorites sizes of a native catalog.
    library_totals: [usize; 2],
    library_has_more: bool,
    library_type_counts: [usize; 4],
    library_loading: bool,
    /// The running page load was started by a workspace switch, so the cached
    /// collection stays on screen without any loading presentation.
    quiet_reload: bool,
    library_appending: bool,
    library_error: Option<String>,
    library_generation: u64,
    library_signature: String,
    library_tags: Vec<(String, usize)>,
    favorite_busy: std::collections::BTreeSet<i64>,
    visible: Vec<usize>,
    scroll: UniformListScrollHandle,
    tags_scroll: gpui::ScrollHandle,
    collection_width: f32,
    previews: HashMap<usize, Arc<RenderImage>>,
    thumbnails: nexa_library::thumbnails::Thumbnails,
    startup: startup::Startup,
    preparation: preparation::Preparation,
    disk_sync_running: bool,
    disk_sync_pending: bool,
    disk_sync_allowed: Arc<AtomicBool>,
    disk_sync_config: Option<nexa_platform::config::Config>,
    /// Latest `disk-sync-status` snapshot shown by the synchronization toast.
    disk_sync_status: nexa_library::disk_sync::Status,
    disk_sync_error: Option<String>,
    shell_background: Arc<RenderImage>,
    /// The colors `shell_background` was made from.
    shell_key: (u32, u32, u32),
    search: Entity<InputState>,
    /// Placeholder currently set on the search input.
    search_placeholder: &'static str,
    stage_search: stage::SearchState,
    search_suggestions: search_suggestions::Suggestions,
    focus: FocusHandle,
    selected: Option<usize>,
    videos_only: bool,
    images_only: bool,
    gifs_only: bool,
    favorites_only: bool,
    show_previews: bool,
    list_mode: bool,
    sort: catalog::SortMode,
    facets: nexa_catalog::facets::Facets,
    facets_open: bool,
    /// The catalog could not be opened at startup.
    catalog_failed: bool,
    /// Name filters of the Library table columns.
    column_filters: nexa_catalog::columns::ColumnFilters,
    column_menu: Option<collection::ColumnMenu>,
    heading_focus: collection::HeadingFocus,
    /// The press that closed the column menu began on its own button.
    column_menu_closing: bool,
    slideshow: Option<viewer::Slideshow>,
    /// Seconds an image stays on screen in a slideshow.
    slideshow_interval: u64,
    sort_open: bool,
    sort_active: usize,
    sort_focus: FocusHandle,
    type_counts: [usize; 4],
    details_open: bool,
    drawer_transition: motion::Transition,
    sort_transition: motion::Transition,
    /// Tops of the sliding marks of the application and Settings sidebars.
    navigation_marker: motion::Transition,
    section_marker: motion::Transition,
    loading: bool,
    dialog_open: bool,
    /// Identifies the newest background catalog reload.
    reload_generation: u64,
    viewer: bool,
    viewer_state: viewer::Viewer,
    player: Option<Entity<viewer::Player>>,
    toasts: toasts::Toasts,
    ffmpeg: ffmpeg::State,
    /// When the earliest running toast timer fires.
    toast_timer_due: Option<std::time::Instant>,
    collection_focus: FocusHandle,
    _search_subscription: Subscription,
}

impl Gallery {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        app_version: &'static str,
        _mode: nexa_platform::config::Mode,
        store: nexa_platform::config::Store,
        source: CatalogSource,
    ) -> Self {
        let ffmpeg = ffmpeg::State::new(&store);
        if store.persistent() {
            viewer::prewarm(ffmpeg.source());
        }

        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(nexa_util::i18n::text("Метаданные через точку с запятой"))
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let subscription =
            cx.subscribe_in(&search, window, |this: &mut Self, _, event, window, cx| {
                match event {
                    InputEvent::Change => {
                        // Programmatic value changes, such as restoring the
                        // other workspace's draft, must not open suggestions.
                        this.search_suggestions.open =
                            this.search.focus_handle(cx).is_focused(window);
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
        window.on_window_should_close(cx, move |window, cx| {
            let close = gallery.update(cx, |this, cx| {
                if !this.request_close(window, cx) {
                    return false;
                }
                // Release the media entity before the native window is destroyed.
                this.release_player(cx);
                true
            });
            if matches!(close, Ok(false)) {
                // The question must be visible when closing from the taskbar.
                window.activate_window();
                return false;
            }
            if cx.windows().len() == 1 {
                // Quit instead of closing the last window, so the HWND outlives
                // deferred activation/OLE/destructor work. GPUI 0.2.2 needed
                // this; 0.3 leaves destruction to the window's drop, but the
                // shutdown path has not been re-verified without it.
                tracing::info!(operation = "shutdown", "Main window close requested");
                cx.quit();
                false
            } else {
                true
            }
        });
        let (catalog_seed, startup) = match source {
            CatalogSource::Demo => (None, startup::Startup::default()),
            CatalogSource::Opening(catalog) => (
                // Empty until the loader thread sends the records.
                Some(nexa_catalog::catalog_db::Snapshot::empty(None)),
                startup::Startup::opening(catalog),
            ),
        };
        let demo_catalog = catalog_seed.is_none();
        let native_catalog = !demo_catalog;
        let initial_config = store.config().clone();
        let library_signature = if native_catalog {
            nexa_catalog::catalog_db::BrowseQuery::default().signature(&initial_config)
        } else {
            String::new()
        };
        let stage_signature = if native_catalog {
            nexa_catalog::catalog_db::StageQuery::default().signature(&initial_config)
        } else {
            String::new()
        };
        let library_totals = catalog_seed
            .as_ref()
            .map(|snapshot| snapshot.library_totals)
            .unwrap_or_default();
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
                let gifs = entries
                    .iter()
                    .filter(|entry| catalog::is_gif(entry))
                    .count();
                let tags = catalog::tag_counts(&entries);
                let incoming = catalog::incoming_demo_entries();
                let incoming_total = incoming.len();
                let incoming_videos = incoming.iter().filter(|entry| entry.video).count();
                let incoming_gifs = incoming
                    .iter()
                    .filter(|entry| catalog::is_gif(entry))
                    .count();
                (
                    entries,
                    incoming,
                    None,
                    None,
                    total,
                    [total, videos, total - videos - gifs, gifs],
                    tags,
                    false,
                    incoming_total,
                    incoming_total,
                    [
                        incoming_total,
                        incoming_videos,
                        incoming_total - incoming_videos - incoming_gifs,
                        incoming_gifs,
                    ],
                    false,
                )
            }
        };
        if demo_catalog {
            tracing::info!(records = entries.len(), "Demo gallery initialized");
        }

        let tag_counts = library_tags.clone();
        let type_counts = library_type_counts;
        let visible_count = entries.len();
        let mut toasts = toasts::Toasts::default();
        if let Some(error) = catalog_error {
            toasts.push(toasts::ToastKind::Error, error);
        }
        let cache = Arc::new(nexa_media::preview_cache::PreviewCache::new(
            store.paths().cache.clone(),
        ));
        let (thumbnails, thumbnail_events) = nexa_library::thumbnails::Thumbnails::new(
            cache.clone(),
            initial_config.thumbnail_cache_bytes(),
        );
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

        let mut gallery = Self {
            app_version,
            context_menu: None,
            compare: None,
            distribution_undo: None,
            compare_pin: None,
            file_operation: None,
            file_action_busy: false,
            distribution: None,
            duplicates_open: false,
            duplicates: duplicates::Duplicates::new(demo_catalog),
            large_files_open: false,
            large_files: large_files::LargeFilesView::new(cx),
            compression: Default::default(),
            settings_open: false,
            settings: settings::Settings::new(window, cx, store, cache),
            health_open: false,
            health: health::Health::new(),
            health_count: 0,
            filters_popover: false,
            leaving: Default::default(),
            popovers: Default::default(),
            exit: 0.0,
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
            library_totals,
            library_has_more,
            library_type_counts: type_counts,
            library_loading: false,
            quiet_reload: false,
            library_appending: false,
            library_error: None,
            library_generation: 0,
            library_signature,
            library_tags,
            favorite_busy: std::collections::BTreeSet::new(),
            visible: (0..visible_count).collect(),
            scroll: UniformListScrollHandle::new(),
            tags_scroll: gpui::ScrollHandle::new(),
            collection_width: 0.0,
            previews: HashMap::new(),
            thumbnails,
            startup,
            preparation: Default::default(),
            disk_sync_running: false,
            disk_sync_pending: false,
            disk_sync_allowed: Arc::new(AtomicBool::new(false)),
            disk_sync_config: None,
            disk_sync_status: nexa_library::disk_sync::Status::default(),
            disk_sync_error: None,
            shell_background: background::shell_image(),
            shell_key: background::shell_key(),
            search,
            search_placeholder: "",
            stage_search: Default::default(),
            search_suggestions: Default::default(),
            focus,
            selected: None,
            videos_only: false,
            images_only: false,
            gifs_only: false,
            favorites_only: false,
            show_previews: true,
            list_mode: false,
            sort: catalog::SortMode::Newest,
            facets: Default::default(),
            facets_open: false,
            catalog_failed: false,
            column_filters: Default::default(),
            column_menu: None,
            heading_focus: collection::HeadingFocus::new(cx),
            column_menu_closing: false,
            slideshow: None,
            slideshow_interval: viewer::DEFAULT_INTERVAL,
            sort_open: false,
            sort_active: 0,
            sort_focus: cx.focus_handle(),
            type_counts,
            details_open: false,
            drawer_transition: motion::Transition::new(0.0, 180),
            sort_transition: motion::Transition::new(0.0, 150),
            navigation_marker: motion::Transition::new(0.0, 200).with_curve(motion::SLIDE),
            section_marker: motion::Transition::new(settings::section_top(0), 200)
                .with_curve(motion::SLIDE),
            loading: false,
            dialog_open: false,
            reload_generation: 0,
            viewer: false,
            viewer_state: viewer::Viewer::new(window, cx),
            player: None,
            toasts,
            ffmpeg,
            toast_timer_due: None,
            collection_focus: cx.focus_handle(),
            _search_subscription: subscription,
        };
        window_material::apply(window, gallery.settings.window_background(), cx);
        // GPUI puts the frame back into the Windows theme when that changes.
        cx.observe_window_appearance(window, |_, window, _| window_material::sync_frame(window))
            .detach();

        // A catalog that is still opening starts these in `start`.
        if demo_catalog {
            gallery.refresh_health_count(cx);
            gallery.refresh_large_files(cx);
            gallery.recover_compression(cx);
            gallery.describe_ffmpeg(cx);
        }

        gallery
    }

    fn sync_search_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = if self.stage {
            nexa_util::i18n::text("Имя файла или путь")
        } else if self.search_suggestions.applied.is_empty() {
            nexa_util::i18n::text("Метаданные через точку с запятой")
        } else {
            nexa_util::i18n::text("Добавить фильтр…")
        };
        if self.search_placeholder == placeholder {
            return;
        }

        self.search_placeholder = placeholder;
        self.search.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
        });
    }

    fn refresh_search_catalog(&mut self) {
        self.search_suggestions.catalog = if self.stage {
            nexa_library::taxonomy::Catalog::default()
        } else {
            self.suggestion_catalog()
        };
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
        let (visible, type_counts) = catalog::browse_with_columns(
            &self.entries,
            &self.collection_query(),
            catalog::BrowseFilter {
                path_search: self.stage,
                videos_only: self.videos_only,
                images_only: self.images_only,
                gifs_only: self.gifs_only,
                favorites_only: !self.stage && self.favorites_only,
                sort: self.sort,
                facets: self.facets,
            },
            &self.table_filters(),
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
        if !self.stage {
            self.search_suggestions.applied =
                search_suggestions::append(&self.search_suggestions.applied, value);
            self.refilter(true, cx);
            return;
        }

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
        self.search
            .update(cx, |state, cx| state.set_value_reported(query, window, cx));
        self.refilter(true, cx);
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

    /// Extracts the thumbnails of these visible positions before queued ones.
    fn prioritize_thumbnails(&mut self, shown: std::ops::Range<usize>) {
        self.startup.shown = shown.clone();

        let paths = shown
            .filter_map(|position| self.visible.get(position))
            .filter_map(|&index| self.entries.get(index))
            .map(|entry| entry.path.as_path());

        self.thumbnails.prioritize(paths);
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
        self.picture_sized(index, cover, card_list, None)
    }

    /// `frame` gives the image a fixed layout size. GPUI puts the source aspect
    /// ratio on the image element, so a percentage height alone can let it grow
    /// past a small tile.
    fn picture_sized(
        &self,
        index: usize,
        cover: bool,
        card_list: Option<bool>,
        frame: Option<(f32, f32)>,
    ) -> Div {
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
            .bg(paint(BACKGROUND))
            .when(card_list.is_none() && cover, |view| view.rounded(px(5.0)))
            // The backing fill must follow the card corners too, or it shows
            // square behind the rounded picture.
            .when(card_list == Some(false), |view| view.rounded_t(px(7.0)))
            .when(card_list == Some(true), |view| view.rounded_l(px(7.0)))
            .when(entry.demo, |this| {
                this.child(
                    img(entry.path.clone())
                        .size_full()
                        .when_some(frame, |image, (width, height)| {
                            image.w(px(width)).h(px(height))
                        })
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
                        .when_some(frame, |image, (width, height)| {
                            image.w(px(width)).h(px(height))
                        })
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
                    .text_color(paint(MUTED))
                    .child(shell::icon(if entry.video { "video" } else { "image" }).size(px(32.0)))
                    .when(thumbnail_failed, |this| {
                        this.child(
                            div()
                                .mt(px(6.0))
                                .text_size(px(nexa_appearance::text::CAPTION))
                                .child(nexa_util::i18n::text("Превью недоступно")),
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
        self.sync_search_placeholder(window, cx);
        self.follow_popovers(window);

        if self.startup.opening {
            return self.opening_screen(window, cx);
        }

        let closing = self.closing_layer(window, cx);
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

        let entry_top = self.navigation_index() as f32 * shell::ENTRY_STEP;
        self.navigation_marker.retarget(entry_top, now);
        self.section_marker
            .retarget(settings::section_top(self.settings.section), now);
        self.navigation_marker.animate(window);
        self.section_marker.animate(window);

        let shell_key = background::shell_key();
        if shell_key != self.shell_key {
            let previous = std::mem::replace(&mut self.shell_background, background::shell_image());
            cx.drop_image(previous, Some(window));
            self.shell_key = shell_key;
        }

        if self.viewer {
            return nexa_appearance::in_dark(|| self.viewer_workspace(window, cx))
                .into_any_element();
        }
        let narrow_toolbar =
            f32::from(window.viewport_size().width) < toolbar::NARROW_TOOLBAR_BELOW;
        let content = {
            // A table filtered to nothing keeps the headers that filtered it.
            let filtered = !self.stage && self.active_filters() > 0;
            let list = self.list_mode
                && (!self.visible.is_empty() || filtered || self.column_menu.is_some());

            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .when(list, |view| {
                    view.rounded(px(nexa_appearance::radius::LG))
                        .border_1()
                        .border_color(paint(LINE))
                        .bg(nexa_appearance::pane(SURFACE))
                        .overflow_hidden()
                        .child(self.list_header(window, cx))
                })
                .child(self.collection(window, cx))
                .into_any_element()
        };

        div()
            .key_context("NexaGallery")
            .on_action(cx.listener(|this, _: &NextFocus, window, cx| {
                this.dismiss_column_menu(window, cx);
                if this.settings.workflow.modal {
                    this.settings_modal_tab(false, window, cx);
                } else if this.file_operation.is_some() && !this.viewer {
                    this.file_operation_tab(false, window, cx);
                } else {
                    this.distribution_tab(false, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousFocus, window, cx| {
                this.dismiss_column_menu(window, cx);
                if this.settings.workflow.modal {
                    this.settings_modal_tab(true, window, cx);
                } else if this.file_operation.is_some() && !this.viewer {
                    this.file_operation_tab(true, window, cx);
                } else {
                    this.distribution_tab(true, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NextSection, window, cx| {
                this.cycle_section(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousSection, window, cx| {
                this.cycle_section(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                if this.health_open
                    || this.settings_open
                    || this.duplicates_open
                    || this.large_files_open
                    || this.distribution.is_some()
                    || this.file_operation.is_some()
                    || this.compression_dialog_open()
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
            .on_action(cx.listener(|this, _: &SelectAllIncoming, window, cx| {
                if this.accepts_incoming_shortcut(window) {
                    this.select_all_incoming(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &DistributeSelected, window, cx| {
                if this.accepts_incoming_shortcut(window) {
                    this.open_distribution(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CloseDetails, window, cx| {
                // The column menu is the innermost layer.
                if this.dismiss_column_menu(window, cx) {
                    return;
                }
                if this.compression_dialog_open() {
                    this.close_compression(cx);
                    return;
                }
                if this.compare.is_some() {
                    this.cancel_compare(window, cx);
                    return;
                }
                if this.settings.workflow.modal {
                    this.settings_close_modal(window, cx);
                    return;
                } else if this.file_operation.is_some() && !this.viewer {
                    this.close_file_operation(window, cx);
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
                let nothing_else_open = !this.details_open
                    && !this.filters_popover
                    && !this.duplicates_open
                    && !this.large_files_open
                    && !this.taxonomy_open
                    && !this.health_open
                    && !this.settings_open;
                if nothing_else_open {
                    this.selection.clear();
                    this.selected = None;
                    this.selection_anchor = None;
                }
                this.filters_popover = false;
                this.marquee = None;
                this.details_open = false;
                cx.notify();
            }))
            .size_full()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(nexa_appearance::window_fill())
            .text_color(paint(TEXT))
            .text_size(px(13.0))
            .font_family("Segoe UI")
            // A window material replaces the gradient. Stretched edge texels
            // mix with neighboring pictures of GPUI's texture atlas, so the
            // gradient is oversized to keep them off screen.
            .when(
                nexa_appearance::material() == nexa_appearance::Material::Solid,
                |view| {
                    view.child(
                        div()
                            .absolute()
                            .top(gpui::relative(-0.01))
                            .left(gpui::relative(-0.01))
                            .w(gpui::relative(1.02))
                            .h(gpui::relative(1.02))
                            .child(
                                img(self.shell_background.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Fill),
                            ),
                    )
                },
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
                    .child(self.navigation(window, cx))
                    .when(self.duplicates_open, |view| {
                        view.child(self.duplicates_workspace(window, cx))
                    })
                    .when(self.large_files_open, |view| {
                        view.child(self.large_files_workspace(cx))
                    })
                    .when(self.settings_open, |view| {
                        view.child(self.settings_workspace(window, cx))
                    })
                    .when(self.health_open, |view| {
                        view.child(self.health_workspace(cx))
                    })
                    .when(self.taxonomy_open, |view| {
                        view.child(self.taxonomy_workspace(cx))
                    })
                    .when(
                        !self.settings_open
                            && !self.health_open
                            && !self.taxonomy_open
                            && !self.duplicates_open
                            && !self.large_files_open,
                        |view| {
                            view.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .when(!self.stage || self.viewer, |view| view.px_4())
                                    .pb(px(12.0))
                                    .when(!self.first_run(), |view| {
                                        view.child(
                                            div()
                                                .when(self.stage && !self.viewer, |view| {
                                                    view.px_4()
                                                })
                                                .child(self.toolbar(narrow_toolbar, cx)),
                                        )
                                    })
                                    .relative()
                                    .child(content)
                                    .children(self.collection_status(cx))
                                    .children(self.selection_bar(cx)),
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
                            .top(px(layout::TITLEBAR_HEIGHT))
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(drawer_amount)
                            .when(!self.details_open, |view| {
                                view.capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
                                    .capture_any_mouse_up(|_, _, cx| cx.stop_propagation())
                            })
                            .child(
                                div()
                                    .id("details-backdrop")
                                    .absolute()
                                    .inset_0()
                                    .occlude()
                                    .bg(nexa_appearance::tint(Role::Backdrop, 0xad))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.details_open = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                // Rises into place, and sinks a shorter way out.
                                div()
                                    .relative()
                                    .top(px((1.0 - drawer_amount)
                                        * if self.details_open { 10.0 } else { 6.0 }))
                                    .child(self.details(window, cx)),
                            ),
                    )
                },
            )
            .when(self.settings.workflow.modal, |view| {
                view.child(self.settings_update_dialog(window, cx))
            })
            .when(self.file_operation.is_some() && !self.viewer, |view| {
                view.child(self.file_operation_dialog(window, cx))
            })
            .when(self.distribution.is_some(), |view| {
                view.child(self.distribution_dialog(window, cx))
            })
            .when(self.compare.is_some(), |view| {
                view.child(self.compare_dialog(window, cx))
            })
            .when(self.compression.dialog_shown(), |view| {
                view.child(self.compression_dialog(window, cx))
            })
            .when(self.compression.review_shown(), |view| {
                view.child(self.compression_review(cx))
            })
            .when(self.compression.close_shown(), |view| {
                view.child(self.compression_close_dialog(cx))
            })
            .when(self.context_menu.is_some(), |view| {
                view.child(self.card_context_menu(window, cx))
            })
            .children(closing)
            // Last, so a notice raised under an open dialog stays visible.
            .child(self.toasts_layer(cx))
            .into_any_element()
    }
}

fn button(id: impl Into<gpui::ElementId>, title: &str) -> motion::MotionDiv {
    button_with_hover(id, title, Role::SurfaceHover)
}

fn button_with_hover(
    id: impl Into<gpui::ElementId>,
    title: &str,
    hover_background: Role,
) -> motion::MotionDiv {
    motion::button(id)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(paint(SURFACE))
        .border_1()
        .border_color(paint(LINE))
        .cursor_pointer()
        .hover_colors(Some(paint(hover_background).into()), None, None)
        .when(!title.is_empty(), |view| view.child(title.to_owned()))
}
