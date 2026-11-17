use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
    time::Duration,
};

use gpui::{Context, Div, RenderImage, UniformListScrollHandle, Window, div, prelude::*, px};

use super::{Gallery, LINE, MUTED, SURFACE, TEXT, shell::control};
use crate::appearance::rgb;
use crate::catalog::{self, Entry, SortMode};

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
            sort: SortMode::Newest,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

impl Gallery {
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
        self.taxonomy_open = false;
        self.health_open = false;
        if self.stage == stage {
            cx.notify();
            return;
        }

        self.player = None;
        self.marquee = None;
        self.viewer = false;
        self.sort_open = false;
        self.details_motion = None;
        self.library_generation = self.library_generation.wrapping_add(1);
        self.library_loading = false;
        self.library_appending = false;
        let saved = &mut self.inactive_workspace;
        std::mem::swap(&mut self.entries, &mut saved.entries);
        std::mem::swap(&mut self.previews, &mut saved.previews);
        std::mem::swap(&mut self.stage_search, &mut saved.search);
        std::mem::swap(&mut self.selected, &mut saved.selected);
        std::mem::swap(&mut self.selection, &mut saved.selection);
        std::mem::swap(&mut self.selection_anchor, &mut saved.selection_anchor);
        std::mem::swap(&mut self.videos_only, &mut saved.videos_only);
        std::mem::swap(&mut self.images_only, &mut saved.images_only);
        std::mem::swap(&mut self.sort, &mut saved.sort);
        std::mem::swap(&mut self.scroll, &mut saved.scroll);
        self.stage = stage;
        self.tag_counts = if self.stage || !self.native_library {
            catalog::tag_counts(&self.entries)
        } else {
            self.library_tags.clone()
        };
        let draft = self.stage_search.draft.clone();
        self.search.update(cx, |state, cx| {
            state.set_placeholder(
                if stage {
                    crate::i18n::text("Поиск по имени файла или пути")
                } else {
                    crate::i18n::text("Метаданные через точку с запятой")
                },
                window,
                cx,
            );
            state.set_value(draft, window, cx);
        });
        self.focus.focus(window);
        self.refilter_keep_scroll(cx);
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
        snapshot: crate::catalog_db::Snapshot,
        cx: &mut Context<Self>,
    ) {
        self.release_previews(cx);

        for (_, image) in self.inactive_workspace.previews.drain() {
            cx.drop_image(image, None);
        }

        let library = snapshot.library;
        let library_total = snapshot.library_total;
        let library_counts = snapshot.library_type_counts;
        self.library_tags = snapshot.library_tags;
        self.library_dictionary = Some(snapshot.dictionary);
        self.native_library = true;
        self.library_total = library_total;
        self.library_has_more = library_total > library.len();
        self.library_type_counts = library_counts;
        self.library_error = None;
        self.library_generation = self.library_generation.wrapping_add(1);
        self.library_loading = false;
        self.library_appending = false;
        self.library_signature.clear();

        if self.stage {
            self.entries = snapshot.incoming;
            self.inactive_workspace.entries = library;
        } else {
            self.entries = library;
            self.inactive_workspace.entries = snapshot.incoming;
        }

        self.selection.clear();
        self.selected = None;
        self.selection_anchor = None;
        self.inactive_workspace.selection.clear();
        self.inactive_workspace.selected = None;
        self.inactive_workspace.selection_anchor = None;
        self.details_open = false;
        self.viewer = false;
        self.player = None;
        self.tag_counts = if self.stage {
            catalog::tag_counts(&self.entries)
        } else {
            self.library_tags.clone()
        };
        self.type_counts = if self.stage {
            let videos = self.entries.iter().filter(|entry| entry.video).count();
            [self.entries.len(), videos, self.entries.len() - videos]
        } else {
            library_counts
        };

        if self.stage {
            self.refilter(true, cx);
        } else {
            let target = self.entries.len().max(crate::catalog_db::PAGE_SIZE);
            self.start_library_browse(target, true, cx);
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

    pub(super) fn stage_sidebar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let count = self.selection.len();

        let summary = div()
            .flex()
            .flex_col()
            .px_4()
            .pt(px(16.0))
            .pb(px(24.0))
            .gap_3()
            .text_color(rgb(MUTED))
            .child(
                div()
                    .text_size(px(32.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .child(self.entries.len().to_string()),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .child(crate::i18n::text("файлов ждут распределения")),
            )
            .child(
                div()
                    .mt(px(6.0))
                    .text_size(px(12.0))
                    .line_height(px(19.2))
                    .child(crate::i18n::text(
                        "Выберите файлы, чтобы назначить метаданные и перенести их в библиотеку.",
                    )),
            );
        let previews = super::filters::toggle(
            "stage-previews",
            crate::i18n::text("Показывать превью"),
            self.show_previews,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.show_previews = !this.show_previews;
            cx.notify();
        }));
        let reset = control(
            "stage-reset",
            crate::i18n::text("Сбросить фильтры"),
            "reset",
            false,
        )
        .justify_center()
        .text_size(px(11.0))
        .on_click(cx.listener(|this, _, window, cx| {
            this.videos_only = false;
            this.images_only = false;
            this.stage_search.clear();
            this.search
                .update(cx, |state, cx| state.set_value("", window, cx));
            this.refilter(true, cx);
        }));

        div()
            .flex()
            .flex_col()
            .min_h_0()
            .w(px(super::layout::filter_width(f32::from(
                window.viewport_size().width,
            ))))
            .flex_shrink_0()
            .rounded(px(10.0))
            .border_1()
            .border_color(rgb(LINE))
            .bg(gpui::linear_gradient(
                120.0,
                gpui::linear_color_stop(rgb(SURFACE), 0.0),
                gpui::linear_color_stop(rgb(0x10101a), 1.0),
            ))
            .child(
                div()
                    .h(px(52.0))
                    .flex_shrink_0()
                    .p_4()
                    .text_size(px(14.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(crate::i18n::text("Очередь входящих")),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(summary)
                    .child(div().px_4().py_4().child(previews)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p_4()
                    .gap_2()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(
                        self.distribution_button(
                            "stage-distribute",
                            &(if crate::i18n::english() {
                                format!("Distribute selected ({count})")
                            } else {
                                format!("Распределить выбранные ({count})")
                            }),
                            cx,
                        )
                        .w_full()
                        .h_auto()
                        .min_h(px(36.0))
                        .whitespace_normal(),
                    )
                    .child(reset),
            )
    }

    pub(super) fn selection_bar(&self, cx: &mut Context<Self>) -> Div {
        let count = self.selection.len();

        div()
            .flex()
            .items_center()
            .h(px(56.0))
            .flex_shrink_0()
            .mb_3()
            .gap(px(10.0))
            .border_y_1()
            .border_color(rgb(LINE))
            .text_size(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(rgb(MUTED))
                    .child(if count == 0 {
                        crate::i18n::text("Выберите файлы для распределения").to_owned()
                    } else {
                        if crate::i18n::english() {
                            format!("Selected: {count}")
                        } else {
                            format!("Выбрано: {count}")
                        }
                    }),
            )
            .child(
                super::button("stage-clear", crate::i18n::text("Снять выделение"))
                    .opacity(if count == 0 { 0.45 } else { 1.0 })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selection.clear();
                        this.selected = None;
                        this.selection_anchor = None;
                        cx.notify();
                    })),
            )
            .child(self.distribution_button(
                "stage-distribute-bar",
                crate::i18n::text("Распределить"),
                cx,
            ))
    }

    pub(super) fn distribution_button(
        &self,
        id: &'static str,
        label: &str,
        cx: &mut Context<Self>,
    ) -> super::motion::MotionDiv {
        control(id, label, "staging", true)
            .text_size(px(12.0))
            .justify_center()
            .opacity(if self.selection.is_empty() { 0.45 } else { 1.0 })
            .on_click(cx.listener(|this, _, window, cx| this.open_distribution(window, cx)))
    }
}

#[cfg(test)]
mod tests;
