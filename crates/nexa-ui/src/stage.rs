use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
    time::Duration,
};

use gpui::{Context, Div, RenderImage, UniformListScrollHandle, Window, div, prelude::*, px};
use nexa_appearance::{Role, paint};

use super::{Gallery, MUTED, collection, file_operations::Action, layout, shell::icon};
use crate::reported_input::ReportedValue;
use nexa_catalog::catalog::{self, Entry, SortMode};
use nexa_catalog::catalog_db::{Kind, PAGE_SIZE, StagePage, StageQuery};

#[derive(Default)]
pub(super) struct SearchState {
    pub(super) draft: String,
    pub(super) applied: String,
    generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SearchChange {
    Unchanged,
    Applied,
    Debounced(u64),
}

impl SearchState {
    pub(super) fn edit(&mut self, value: &str) -> SearchChange {
        if self.draft == value {
            return SearchChange::Unchanged;
        }

        self.draft = value.to_owned();
        self.generation = self.generation.wrapping_add(1);
        if value.trim().is_empty() {
            self.applied.clear();
            SearchChange::Applied
        } else {
            SearchChange::Debounced(self.generation)
        }
    }

    pub(super) fn apply(&mut self, generation: u64, value: &str) -> bool {
        if generation != self.generation {
            return false;
        }

        self.applied = value.trim().to_owned();
        true
    }

    pub(super) fn clear(&mut self) -> SearchChange {
        self.edit("")
    }
}

pub(super) struct Workspace {
    pub(super) entries: Vec<Entry>,
    pub(super) previews: HashMap<usize, Arc<RenderImage>>,
    pub(super) search: SearchState,
    pub(super) selected: Option<usize>,
    pub(super) selection: BTreeSet<usize>,
    pub(super) selection_anchor: Option<usize>,
    videos_only: bool,
    images_only: bool,
    gifs_only: bool,
    sort: SortMode,
    scroll: UniformListScrollHandle,
}

impl Workspace {
    pub(super) fn incoming(entries: Vec<Entry>) -> Self {
        Self {
            entries,
            previews: HashMap::new(),
            search: SearchState::default(),
            selected: None,
            selection: BTreeSet::new(),
            selection_anchor: None,
            videos_only: false,
            images_only: false,
            gifs_only: false,
            sort: SortMode::Newest,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

/// Native Stage page binding. Pages of 500 rows are loaded with path
/// search/kind/sort applied in SQL; the queue total excludes the current filter.
#[derive(Default)]
pub(super) struct Browse {
    pub(super) total: usize,
    pub(super) queue_total: usize,
    pub(super) type_counts: [usize; 4],
    pub(super) has_more: bool,
    pub(super) loading: bool,
    pub(super) appending: bool,
    pub(super) error: Option<String>,
    pub(super) generation: u64,
    pub(super) signature: String,
}

/// Top-level destinations that Ctrl+Tab cycles through, in sidebar order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    Main,
    Favorites,
    Stage,
}

impl Section {
    const ORDER: [Section; 3] = [Section::Main, Section::Favorites, Section::Stage];

    /// The neighbour in cycle order, wrapping around. From outside the cycle
    /// (Dictionaries, Health, Duplicates) forward enters at Main and backward
    /// at Stage.
    pub(super) fn cycle(current: Option<Section>, backward: bool) -> Section {
        let count = Self::ORDER.len();
        let position = current.and_then(|section| Self::ORDER.iter().position(|s| *s == section));

        let next = match (position, backward) {
            (Some(index), false) => (index + 1) % count,
            (Some(index), true) => (index + count - 1) % count,
            (None, false) => 0,
            (None, true) => count - 1,
        };

        Self::ORDER[next]
    }
}

impl Gallery {
    /// Ctrl+Tab / Ctrl+Shift+Tab: Main -> Favorites -> Stage, wrapping.
    pub(super) fn cycle_section(
        &mut self,
        backward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let blocked = self.viewer
            || self.loading
            || self.dialog_open
            || self.settings_open
            || self.settings.workflow.modal
            || self.distribution.is_some()
            || self.file_operation.is_some()
            || self.context_menu.is_some()
            || self.compare.is_some()
            || self.compression_dialog_open()
            || self.marquee.is_some();
        if blocked {
            return;
        }

        let other_view =
            self.taxonomy_open || self.health_open || self.duplicates_open || self.large_files_open;
        let current = if other_view {
            None
        } else if self.stage {
            Some(Section::Stage)
        } else if self.favorites_only {
            Some(Section::Favorites)
        } else {
            Some(Section::Main)
        };
        let target = Section::cycle(current, backward);

        self.switch_workspace(target == Section::Stage, window, cx);
        if target != Section::Stage {
            self.favorites_only = target == Section::Favorites;
            self.refilter(true, cx);
        }

        tracing::debug!(
            operation = "cycle_section",
            target = ?target,
            backward,
            "Section changed by keyboard"
        );
    }

    pub(super) fn switch_workspace(
        &mut self,
        stage: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || self.dialog_open {
            return;
        }
        self.settings_open = false;
        self.duplicates_open = false;
        self.large_files_open = false;
        self.taxonomy_open = false;
        self.health_open = false;
        if self.stage == stage {
            cx.notify();
            return;
        }

        self.release_player(cx);
        self.marquee = None;
        self.viewer = false;
        self.sort_open = false;
        self.close_column_menu();

        self.library_generation = self.library_generation.wrapping_add(1);
        self.library_loading = false;
        self.library_appending = false;
        self.stage_browse.generation = self.stage_browse.generation.wrapping_add(1);
        self.stage_browse.loading = false;
        self.stage_browse.appending = false;
        let saved = &mut self.inactive_workspace;
        std::mem::swap(&mut self.entries, &mut saved.entries);
        std::mem::swap(&mut self.previews, &mut saved.previews);
        std::mem::swap(&mut self.stage_search, &mut saved.search);
        std::mem::swap(&mut self.selected, &mut saved.selected);
        std::mem::swap(&mut self.selection, &mut saved.selection);
        std::mem::swap(&mut self.selection_anchor, &mut saved.selection_anchor);
        std::mem::swap(&mut self.videos_only, &mut saved.videos_only);
        std::mem::swap(&mut self.images_only, &mut saved.images_only);
        std::mem::swap(&mut self.gifs_only, &mut saved.gifs_only);
        std::mem::swap(&mut self.sort, &mut saved.sort);
        std::mem::swap(&mut self.scroll, &mut saved.scroll);
        // `visible` indexes `entries`; the swapped-in workspace must never be
        // rendered with the other workspace's indices while a native page
        // reload is still in flight.
        self.visible = super::selection::reset_to_entries(
            self.entries.len(),
            &mut self.selection,
            &mut self.selected,
            &mut self.selection_anchor,
        );
        self.stage = stage;
        if self.native_catalog {
            self.type_counts = if self.stage {
                self.stage_browse.type_counts
            } else {
                self.library_type_counts
            };
        }
        self.tag_counts = if self.stage || !self.native_catalog {
            catalog::tag_counts(&self.entries)
        } else {
            self.library_tags.clone()
        };
        let draft = self.stage_search.draft.clone();
        self.search.update(cx, |state, cx| {
            state.set_value_reported(draft, window, cx);
        });
        self.focus.focus(window, cx);
        if stage && self.native_catalog {
            // The current Stage page reloads whenever the workspace opens;
            // clearing the signature forces that refresh while the restored
            // scroll anchor keeps the visible position.
            self.stage_browse.signature.clear();
        }
        self.refilter_keep_scroll(cx);

        // A refresh caused by the switch itself runs behind the cached
        // collection. Any later load announces itself again.
        self.quiet_reload = true;

        tracing::info!(
            operation = "switch_workspace",
            workspace = if stage { "stage" } else { "main" },
            records = self.entries.len(),
            "Isolated workspace opened"
        );
    }

    /// Replaces both workspace collections after an explicit catalog operation.
    pub(super) fn apply_catalog(
        &mut self,
        snapshot: nexa_catalog::catalog_db::Snapshot,
        cx: &mut Context<Self>,
    ) {
        // The snapshot holds the unfiltered first pages. When a native catalog
        // is already on screen, its filtered collection stays rendered until
        // the page reload below replaces it, so a search, filter or sort never
        // flashes the whole catalog.
        let keep_open_entries = self.native_catalog;
        let keep_library = keep_open_entries && !self.stage;
        let keep_stage = keep_open_entries && self.stage;

        self.release_previews(cx);

        for (_, image) in self.inactive_workspace.previews.drain() {
            cx.drop_image(image, None);
        }

        // Disk synchronization and ordering move content between paths, so a
        // thumbnail cached under a path may now belong to another file.
        self.thumbnails.invalidate();

        let library = snapshot.library;
        let library_total = snapshot.library_total;
        let library_counts = snapshot.library_type_counts;
        self.library_dictionary = Some(snapshot.dictionary);
        self.native_catalog = true;
        if !keep_library {
            self.library_tags = snapshot.library_tags;
            self.library_total = library_total;
            self.library_has_more = library_total > library.len();
            self.library_type_counts = library_counts;
        }
        self.library_totals = snapshot.library_totals;
        self.refresh_health_count(cx);
        self.refresh_large_files(cx);
        self.library_error = None;
        self.library_generation = self.library_generation.wrapping_add(1);
        self.library_loading = false;
        self.library_appending = false;
        self.library_signature.clear();
        self.stage_browse.queue_total = snapshot.incoming_queue_total;
        if !keep_stage {
            self.stage_browse.total = snapshot.incoming_total;
            self.stage_browse.type_counts = snapshot.incoming_type_counts;
            self.stage_browse.has_more = snapshot.incoming_total > snapshot.incoming.len();
        }
        self.stage_browse.loading = false;
        self.stage_browse.appending = false;
        self.stage_browse.error = None;
        self.stage_browse.generation = self.stage_browse.generation.wrapping_add(1);
        self.stage_browse.signature =
            nexa_catalog::catalog_db::StageQuery::default().signature(self.settings.store.config());

        if !keep_open_entries {
            if self.stage {
                self.entries = snapshot.incoming;
                self.inactive_workspace.entries = library;
            } else {
                self.entries = library;
                self.inactive_workspace.entries = snapshot.incoming;
            }
        }

        // An open viewer stays; the page reload moves it to the same file.
        let keep_viewer = keep_open_entries && self.viewer;
        self.selection.clear();
        self.selection_anchor = None;
        self.inactive_workspace.selection.clear();
        self.inactive_workspace.selected = None;
        self.inactive_workspace.selection_anchor = None;
        self.details_open = false;
        if keep_viewer {
            tracing::debug!(
                operation = "viewer_reload",
                "Viewer stays open during the catalog reload"
            );
        } else {
            self.selected = None;
            self.viewer = false;
            self.release_player(cx);
        }
        if keep_open_entries {
            // `visible` still indexes the kept entries; the page reload swaps
            // both together and keeps the first visible record in place.
            let target = self.entries.len().max(PAGE_SIZE);
            if self.stage {
                self.stage_browse.signature =
                    self.stage_query().signature(self.settings.store.config());
                self.start_stage_browse(target, false, cx);
            } else {
                self.library_signature =
                    self.library_query().signature(self.settings.store.config());
                self.start_library_browse(target, false, cx);
            }
        } else {
            self.tag_counts = if self.stage {
                catalog::tag_counts(&self.entries)
            } else {
                self.library_tags.clone()
            };

            if self.stage {
                self.type_counts = self.stage_browse.type_counts;
                self.refilter_stage_native(Some(true), cx);
            } else {
                self.type_counts = library_counts;
                let target = self.entries.len().max(PAGE_SIZE);
                self.start_library_browse(target, true, cx);
            }
        }

        tracing::info!(
            operation = "apply_catalog",
            workspace = if self.stage { "stage" } else { "main" },
            records = self.entries.len(),
            "Catalog applied after indexing"
        );
    }

    pub(super) fn select_card(&mut self, index: usize, modifiers: gpui::Modifiers) {
        super::selection::select(
            &mut self.selection,
            &mut self.selected,
            &mut self.selection_anchor,
            index,
            &self.visible,
            modifiers,
        );
    }

    pub(super) fn stage_query(&self) -> StageQuery {
        StageQuery {
            search: self.stage_search.applied.clone(),
            kind: if self.videos_only {
                Kind::Video
            } else if self.images_only {
                Kind::Image
            } else if self.gifs_only {
                Kind::Gif
            } else {
                Kind::All
            },
            sort: self.sort,
            facets: self.facets,
        }
    }

    /// Unfiltered queue total shown in the Stage sidebar.
    pub(super) fn stage_queue_total(&self) -> usize {
        if self.native_catalog {
            self.stage_browse.queue_total
        } else if self.stage {
            self.entries.len()
        } else {
            self.inactive_workspace.entries.len()
        }
    }

    /// Applies a Stage filter change. Native catalogs query the database instead
    /// of filtering a previously loaded collection.
    pub(super) fn refilter_stage_native(&mut self, scroll: Option<bool>, cx: &mut Context<Self>) {
        if !self.stage || !self.native_catalog {
            return;
        }
        let config = self.settings.store.config().clone();
        let signature = self.stage_query().signature(&config);

        if signature == self.stage_browse.signature {
            self.visible = (0..self.entries.len()).collect();
            self.type_counts = self.stage_browse.type_counts;
            if scroll == Some(true) {
                self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
            }
            cx.notify();
            return;
        }

        self.stage_browse.signature = signature;
        let target = if scroll == Some(true) {
            0
        } else {
            self.entries.len()
        };
        self.start_stage_browse(target, scroll == Some(true), cx);
    }

    pub(super) fn start_stage_browse(
        &mut self,
        target: usize,
        reset_scroll: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.native_catalog || !self.stage {
            return;
        }

        let query = self.stage_query();
        let config = self.settings.store.config().clone();
        let paths = self.settings.store.paths().clone();
        let list_layout = layout::CollectionLayout::new(self.collection_width, self.list_mode);
        let offset = f32::from(self.scroll.0.borrow().base_handle.offset().y);
        let first =
            collection::first_visible_position(offset, list_layout.columns, list_layout.row_height);
        let anchor = self
            .visible
            .get(first)
            .and_then(|&index| self.entries.get(index))
            .map(|entry| (entry.path.clone(), first));

        self.stage_browse.generation = self.stage_browse.generation.wrapping_add(1);
        let generation = self.stage_browse.generation;
        self.stage_browse.loading = true;
        self.quiet_reload = false;
        self.stage_browse.appending = false;
        self.stage_browse.error = None;

        let task = cx.background_executor().spawn(async move {
            nexa_catalog::catalog_db::stage_browse_until(&paths, &config, &query, target)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.stage_browse.generation || !this.stage {
                    return;
                }

                this.stage_browse.loading = false;
                match result {
                    Ok(page) => {
                        this.apply_stage_page(page, anchor, reset_scroll, list_layout.columns, cx);
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "stage_browse",
                            reason = %error,
                            "Stage page could not be loaded"
                        );
                        this.stage_browse.error = Some(error.clone());
                        let message = if nexa_util::i18n::english() {
                            format!("Could not load the Stage queue: {error}")
                        } else {
                            format!("Не удалось загрузить очередь: {error}")
                        };
                        this.toasts.push_action(
                            super::toasts::ToastKind::Error,
                            message,
                            super::toasts::ToastAction::RetryStage,
                        );
                    }
                }

                cx.notify();
            });
        })
        .detach();

        cx.notify();
    }

    fn apply_stage_page(
        &mut self,
        page: StagePage,
        anchor: Option<(std::path::PathBuf, usize)>,
        reset_scroll: bool,
        columns: usize,
        cx: &mut Context<Self>,
    ) {
        if self.defer_page_for_preview() {
            return;
        }

        let viewed = self.capture_viewed();
        self.release_previews(cx);
        self.entries = page.entries;
        self.visible = (0..self.entries.len()).collect();
        self.stage_browse.total = page.total;
        self.stage_browse.queue_total = page.queue_total;
        self.stage_browse.has_more = page.has_more;
        self.stage_browse.type_counts = page.type_counts;
        self.stage_browse.error = None;
        self.type_counts = page.type_counts;
        self.follow_viewed(viewed, cx);
        self.tag_counts = catalog::tag_counts(&self.entries);
        super::selection::prune(
            &mut self.selection,
            &mut self.selected,
            &mut self.selection_anchor,
            &self.visible,
        );

        if reset_scroll {
            self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
        } else if let Some(row) = collection::moved_anchor_row(
            self.entries.iter().map(|entry| entry.path.as_path()),
            anchor,
            columns,
        ) {
            self.scroll.scroll_to_item(row, gpui::ScrollStrategy::Top);
        }

        tracing::debug!(
            operation = "stage_browse",
            loaded = self.entries.len(),
            total = self.stage_browse.total,
            queue_total = self.stage_browse.queue_total,
            has_more = self.stage_browse.has_more,
            "Stage page applied"
        );
    }

    /// Appends the next database page when the rendered range reaches the end.
    pub(super) fn load_more_stage(&mut self, cx: &mut Context<Self>) {
        if !self.native_catalog
            || !self.stage
            || self.stage_browse.loading
            || self.stage_browse.appending
            || !self.stage_browse.has_more
            || self.entries.is_empty()
        {
            return;
        }

        let query = self.stage_query();
        let config = self.settings.store.config().clone();
        let paths = self.settings.store.paths().clone();
        let generation = self.stage_browse.generation;
        let offset = self.loaded_page_rows();
        self.stage_browse.appending = true;

        let task = cx.background_executor().spawn(async move {
            nexa_catalog::catalog_db::stage_browse(&paths, &config, &query, offset, PAGE_SIZE)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.stage_browse.generation || !this.stage {
                    return;
                }

                this.stage_browse.appending = false;
                match result {
                    Ok(page) => {
                        let start = this.entries.len();
                        this.entries.extend(page.entries);
                        this.visible.extend(start..this.entries.len());
                        this.stage_browse.total = page.total;
                        this.stage_browse.queue_total = page.queue_total;
                        this.stage_browse.has_more = page.has_more;
                        this.stage_browse.type_counts = page.type_counts;
                        this.type_counts = page.type_counts;
                        this.tag_counts = catalog::tag_counts(&this.entries);
                        tracing::debug!(
                            operation = "stage_browse",
                            loaded = this.entries.len(),
                            total = this.stage_browse.total,
                            has_more = this.stage_browse.has_more,
                            "Stage page appended"
                        );
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "stage_browse",
                            reason = %error,
                            "Next Stage page could not be loaded"
                        );
                        let message = if nexa_util::i18n::english() {
                            format!("Could not load more Stage files: {error}")
                        } else {
                            format!("Не удалось загрузить следующие файлы: {error}")
                        };
                        this.toasts.push_action(
                            super::toasts::ToastKind::Error,
                            message,
                            super::toasts::ToastAction::RetryStage,
                        );
                    }
                }

                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn retry_stage(&mut self, cx: &mut Context<Self>) {
        let target = self.entries.len().max(PAGE_SIZE);
        self.start_stage_browse(target, false, cx);
    }

    pub(super) fn schedule_stage_search(
        &mut self,
        generation: u64,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let scheduled_stage = self.stage;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let _ = this.update(cx, |this, cx| {
                let applied = if this.stage == scheduled_stage {
                    this.stage_search.apply(generation, &value)
                } else {
                    this.inactive_workspace.search.apply(generation, &value)
                };
                if applied && this.stage && scheduled_stage {
                    this.refilter(true, cx);
                }
            });
        })
        .detach();
    }

    /// Whether the floating selection bar is on screen.
    pub(super) fn selection_bar_visible(&self) -> bool {
        self.selection.len() >= if self.stage { 1 } else { 2 }
    }

    /// The floating bar of the selection boards. The Library keeps a single
    /// file as plain focus, so its bar starts at two.
    pub(super) fn selection_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let count = self.selection.len();
        let minimum = if self.stage { 1 } else { 2 };
        if count < minimum {
            return None;
        }

        let first = self.selection.first().copied()?;
        let selected = if nexa_util::i18n::english() {
            format!("Selected: {count}")
        } else {
            format!("Выбрано: {count}")
        };
        let hint = |keys: &str, label: &str| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(crate::controls::key_hint(keys))
                .child(
                    div()
                        .text_color(paint(MUTED))
                        .child(nexa_util::i18n::text(label).to_owned()),
                )
        };
        let action = |id: &'static str, name: &'static str, label: &str| {
            crate::controls::button(id, "")
                .child(icon(name).size(px(16.0)))
                .child(nexa_util::i18n::text(label).to_owned())
        };

        let delete = action("selection-delete", "trash", "Удалить")
            .text_color(paint(Role::Danger))
            .bg(nexa_appearance::clear())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.run_file_action(first, Action::Delete, window, cx);
            }));
        let compare = action("selection-compare", "copy", "Сравнить").on_click(
            cx.listener(move |this, _, window, cx| this.compare_files(first, window, cx)),
        );
        let favorite = action("selection-favorite", "heart", "В избранное")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_selection_favorite(cx)));

        let distribute_label = format!(
            "{} {}",
            nexa_util::i18n::text("Распределить"),
            nexa_util::i18n::files(count)
        );

        Some(
            div()
                .absolute()
                .left(px(16.0))
                .right(px(16.0))
                .bottom(px(16.0))
                .h(px(64.0))
                .px(px(16.0))
                .flex()
                .items_center()
                .gap(px(14.0))
                .occlude()
                .rounded(px(nexa_appearance::radius::LG))
                .bg(paint(Role::SurfaceRaised))
                .border_1()
                .border_color(paint(Role::LineStrong))
                .shadow(vec![gpui::BoxShadow {
                    color: nexa_appearance::tint(Role::Shadow, 0x8c).into(),
                    offset: gpui::point(px(0.0), px(20.0)),
                    blur_radius: px(56.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                .text_size(px(nexa_appearance::text::SMALL))
                .child(
                    div()
                        .text_size(px(nexa_appearance::text::BODY))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .whitespace_nowrap()
                        .child(selected),
                )
                .child(hint("Ctrl A", "все"))
                .child(hint("Esc", "снять"))
                .child(div().flex_1())
                .child(delete)
                .when(!self.stage, |view| view.child(favorite))
                .when(count == 2, |view| view.child(compare))
                .when(!self.stage, |view| {
                    let label = format!("{} ({count})", nexa_util::i18n::text("Изменить сведения"));

                    view.child(
                        crate::controls::primary(action("selection-edit", "tag", &label)).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.edit_file_metadata(first, window, cx)
                            }),
                        ),
                    )
                })
                .when(self.stage, |view| {
                    view.child(crate::controls::key_hint("Ctrl D")).child(
                        crate::controls::primary(action(
                            "stage-distribute-bar",
                            "staging",
                            &distribute_label,
                        ))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open_distribution(window, cx)),
                        ),
                    )
                }),
        )
    }
}

#[cfg(test)]
mod tests;
