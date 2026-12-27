//! Catalog-backed Library paging, favorites and filter state.
//!
//! Pages of 500 rows are loaded with scope/search/kind/tag filters applied in
//! SQL. Demo mode keeps the in-memory filter path. All background requests
//! carry a generation so a stale page cannot replace a newer filter result.

use std::path::PathBuf;

use gpui::{Context, Window};

use super::{Gallery, collection, layout};
use crate::reported_input::ReportedValue;
use nexa_catalog::catalog::SortMode;
use nexa_catalog::catalog_db::{self, BrowseQuery, Kind, PAGE_SIZE, Scope};

impl Gallery {
    pub(super) fn library_query(&self) -> BrowseQuery {
        BrowseQuery {
            scope: if self.favorites_only {
                Scope::Favorites
            } else {
                Scope::Gallery
            },
            search: self.search_suggestions.applied.clone(),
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
            columns: self.table_filters(),
        }
    }

    /// The column filters, which only the Library table offers.
    pub(super) fn table_filters(&self) -> nexa_catalog::columns::ColumnFilters {
        if self.stage {
            Default::default()
        } else {
            self.column_filters.clone()
        }
    }

    /// Applies a Library filter change. Native catalogs query the database
    /// instead of filtering a previously loaded collection.
    pub(super) fn refilter_library_native(&mut self, scroll: Option<bool>, cx: &mut Context<Self>) {
        if self.stage || !self.native_catalog {
            return;
        }
        let config = self.settings.store.config().clone();
        let signature = self.library_query().signature(&config);

        if signature == self.library_signature {
            self.visible = (0..self.entries.len()).collect();
            self.type_counts = self.library_type_counts;
            if scroll == Some(true) {
                self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
            }
            cx.notify();
            return;
        }

        self.library_signature = signature;
        let target = if scroll == Some(true) {
            0
        } else {
            self.entries.len()
        };
        self.start_library_browse(target, scroll == Some(true), cx);
    }

    pub(super) fn start_library_browse(
        &mut self,
        target: usize,
        reset_scroll: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.native_catalog || self.stage {
            return;
        }

        let query = self.library_query();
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

        self.library_generation = self.library_generation.wrapping_add(1);
        let generation = self.library_generation;
        self.library_loading = true;
        self.quiet_reload = false;
        self.library_appending = false;
        self.library_error = None;

        let task = cx
            .background_executor()
            .spawn(async move { catalog_db::browse_until(&paths, &config, &query, target) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.library_generation || this.stage {
                    return;
                }

                this.library_loading = false;
                match result {
                    Ok(page) => {
                        this.apply_library_page(page, anchor, reset_scroll, list_layout.columns, cx)
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "library_browse",
                            reason = %error,
                            "Library page could not be loaded"
                        );
                        this.library_error = Some(error.clone());
                        let message = if nexa_util::i18n::english() {
                            format!("Could not load the Library: {error}")
                        } else {
                            format!("Не удалось загрузить библиотеку: {error}")
                        };
                        this.toasts.push_action(
                            super::toasts::ToastKind::Error,
                            message,
                            super::toasts::ToastAction::RetryLibrary,
                        );
                    }
                }

                cx.notify();
            });
        })
        .detach();

        cx.notify();
    }

    fn apply_library_page(
        &mut self,
        page: catalog_db::Page,
        anchor: Option<(PathBuf, usize)>,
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
        self.library_total = page.total;
        self.library_totals = page.totals;
        self.library_has_more = page.has_more;
        self.library_type_counts = page.type_counts;
        self.type_counts = page.type_counts;
        self.library_tags = page.tags.clone();
        self.tag_counts = page.tags;
        self.library_error = None;
        self.follow_viewed(viewed, cx);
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
            operation = "library_browse",
            loaded = self.entries.len(),
            total = self.library_total,
            has_more = self.library_has_more,
            "Library page applied"
        );
    }

    /// Appends the next database page when the rendered range reaches the end.
    pub(super) fn load_more_library(&mut self, cx: &mut Context<Self>) {
        if !self.native_catalog
            || self.stage
            || self.library_loading
            || self.library_appending
            || !self.library_has_more
            || self.entries.is_empty()
        {
            return;
        }

        let query = self.library_query();
        let config = self.settings.store.config().clone();
        let paths = self.settings.store.paths().clone();
        let generation = self.library_generation;
        let offset = self.loaded_page_rows();
        self.library_appending = true;

        let task = cx
            .background_executor()
            .spawn(async move { catalog_db::browse(&paths, &config, &query, offset, PAGE_SIZE) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.library_generation || this.stage {
                    return;
                }

                this.library_appending = false;
                match result {
                    Ok(page) => {
                        let start = this.entries.len();
                        this.entries.extend(page.entries);
                        this.visible.extend(start..this.entries.len());
                        this.library_total = page.total;
                        this.library_totals = page.totals;
                        this.library_has_more = page.has_more;
                        this.library_type_counts = page.type_counts;
                        this.type_counts = page.type_counts;
                        this.library_tags = page.tags.clone();
                        this.tag_counts = page.tags;
                        tracing::debug!(
                            operation = "library_browse",
                            loaded = this.entries.len(),
                            total = this.library_total,
                            has_more = this.library_has_more,
                            "Library page appended"
                        );
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "library_browse",
                            reason = %error,
                            "Next Library page could not be loaded"
                        );
                        let message = if nexa_util::i18n::english() {
                            format!("Could not load more Library files: {error}")
                        } else {
                            format!("Не удалось загрузить следующие файлы: {error}")
                        };
                        this.toasts.push_action(
                            super::toasts::ToastKind::Error,
                            message,
                            super::toasts::ToastAction::RetryLibrary,
                        );
                    }
                }

                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn retry_library(&mut self, cx: &mut Context<Self>) {
        let target = self.entries.len().max(PAGE_SIZE);
        self.start_library_browse(target, false, cx);
    }

    pub(super) fn refresh_library_after_write(&mut self, cx: &mut Context<Self>) {
        if self.stage || !self.native_catalog {
            return;
        }
        let target = self.entries.len().max(PAGE_SIZE);
        self.start_library_browse(target, false, cx);
    }

    /// Persists a Library favorite. Demo entries and session-only records keep
    /// the previous in-memory behavior.
    pub(super) fn toggle_favorite(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.get_mut(index) else {
            return;
        };
        let favorite = !entry.favorite;
        let native_id = entry.native_id;
        entry.favorite = favorite;

        let Some(id) = native_id else {
            tracing::debug!(operation = "local_favorite", "Session favorite toggled");
            self.search_suggestions.active = None;
            self.refilter(false, cx);
            return;
        };

        if !self.favorite_busy.insert(id) {
            return;
        }

        tracing::info!(
            operation = "library_favorite",
            favorite,
            "Library favorite change requested"
        );
        let paths = self.settings.store.paths().clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            catalog_db::set_favorite(&paths, id, favorite)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.favorite_busy.remove(&id);
                match result {
                    Ok(()) => this.refresh_library_after_write(cx),
                    Err(error) => {
                        tracing::error!(
                            operation = "library_favorite",
                            reason = %error,
                            "Library favorite could not be saved"
                        );
                        if let Some(entry) = this
                            .entries
                            .iter_mut()
                            .find(|entry| entry.native_id == Some(id))
                        {
                            entry.favorite = !favorite;
                        }
                        let message = if nexa_util::i18n::english() {
                            format!("Could not save the favorite: {error}")
                        } else {
                            format!("Не удалось сохранить избранное: {error}")
                        };
                        this.toast_error(message);
                        cx.notify();
                    }
                }
            });
        })
        .detach();

        cx.notify();
    }

    /// Adds every selected file to Favorites, or removes them all when each
    /// of them is there already.
    pub(super) fn toggle_selection_favorite(&mut self, cx: &mut Context<Self>) {
        let selected: Vec<usize> = self.selection.iter().copied().collect();
        self.set_favorites(&selected, cx);
    }

    pub(super) fn set_favorites(&mut self, indices: &[usize], cx: &mut Context<Self>) {
        let add = indices
            .iter()
            .any(|&index| self.entries.get(index).is_some_and(|entry| !entry.favorite));
        // Toggling refilters the demo collection, so choose the files first.
        let changing: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&index| {
                self.entries
                    .get(index)
                    .is_some_and(|entry| entry.favorite != add)
            })
            .collect();

        for index in changing {
            self.toggle_favorite(index, cx);
        }
    }

    pub(super) fn reset_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.videos_only = false;
        self.images_only = false;
        self.gifs_only = false;
        self.facets = Default::default();
        self.column_filters = Default::default();
        if !self.stage {
            self.sort = SortMode::Newest;
        }

        if self.stage {
            self.stage_search.clear();
        } else {
            self.search_suggestions.applied.clear();
        }
        self.search
            .update(cx, |state, cx| state.set_value_reported("", window, cx));
        self.refilter(true, cx);
    }

    /// Keyboard grid navigation used by the collection focus scope: full
    /// keyboard selection and activation. No accessibility-tree semantics are
    /// attached to the collection.
    pub(super) fn keyboard_navigate(
        &mut self,
        key: &str,
        modifiers: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list_layout = layout::CollectionLayout::new(self.collection_width, self.list_mode);
        let columns = list_layout.columns.max(1);
        let count = self.visible.len();
        if count == 0 {
            return;
        }

        let current = self
            .selected
            .and_then(|index| self.visible.iter().position(|&item| item == index))
            .unwrap_or(0);
        let page = (f32::from(self.collection_bounds.size.height) / list_layout.row_height.max(1.0))
            .max(1.0) as usize
            * columns;

        let next = match key {
            "left" => current.saturating_sub(1),
            "right" => (current + 1).min(count - 1),
            "up" => current.saturating_sub(columns),
            "down" => (current + columns).min(count - 1),
            "home" => 0,
            "end" => count - 1,
            "pageup" => current.saturating_sub(page.max(columns)),
            "pagedown" => (current + page.max(columns)).min(count - 1),
            "space" => {
                if let Some(&index) = self.visible.get(current) {
                    self.select_card(index, modifiers);
                }
                cx.notify();
                return;
            }
            "enter" => {
                if let Some(&index) = self.visible.get(current) {
                    self.selected = Some(index);
                    self.open_viewer(window, cx);
                }
                return;
            }
            _ => return,
        };

        self.selection.clear();
        self.selection.insert(self.visible[next]);
        self.selected = Some(self.visible[next]);
        self.selection_anchor = Some(self.visible[next]);
        self.scroll
            .scroll_to_item(next / columns, gpui::ScrollStrategy::Center);
        cx.notify();
    }
}
