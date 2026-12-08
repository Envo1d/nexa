use gpui::{BoxShadow, Context, Div, Focusable, Stateful, div, point, prelude::*, px};
use gpui_component::input::{Backspace, Input};
use nexa_appearance::{Role, paint, tint};

use super::{ACCENT, Gallery, LINE, MUTED, TEXT, motion, shell::icon};
use nexa_library::{indexing::SourceKind, taxonomy::Category};

/// Filters shown inside the field before they collapse into "+N".
const VISIBLE_CHIPS: usize = 2;

impl Gallery {
    pub(super) fn search_box(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let chips: Vec<String> = if self.stage {
            Vec::new()
        } else {
            crate::search_suggestions::terms(&self.search_suggestions.applied)
                .map(str::to_owned)
                .collect()
        };
        let typed = !self.search.read(cx).value().is_empty();
        let hidden = chips.len().saturating_sub(VISIBLE_CHIPS);

        div()
            .id("collection-search")
            .relative()
            .capture_key_down(cx.listener(|this, event, window, cx| {
                this.search_suggestion_key(event, window, cx);
            }))
            .track_focus(&self.search.focus_handle(cx))
            .capture_action(cx.listener(|this, _: &Backspace, _, cx| {
                // Backspace in an empty field removes the last filter.
                let empty = this.search.read(cx).value().is_empty();
                let count =
                    crate::search_suggestions::terms(&this.search_suggestions.applied).count();
                if !this.stage && empty && count > 0 {
                    this.remove_search_term(count - 1, cx);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .items_center()
            .h(px(36.0))
            .rounded(px(nexa_appearance::radius::MD))
            .bg(paint(Role::Surface))
            .border_1()
            .border_color(paint(LINE))
            .focus(|style| {
                style.border_color(paint(ACCENT)).shadow(vec![BoxShadow {
                    color: tint(Role::Accent, 0x1c).into(),
                    offset: point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(2.0),
                }])
            })
            .gap(px(8.0))
            .px(px(10.0))
            .child(
                icon("search")
                    .size(px(16.0))
                    .flex_shrink_0()
                    .text_color(paint(MUTED)),
            )
            .children(
                chips
                    .iter()
                    .take(VISIBLE_CHIPS)
                    .enumerate()
                    .map(|(position, term)| self.search_chip(position, term.clone(), cx)),
            )
            .when(hidden > 0, |view| {
                view.child(
                    crate::controls::chip("more-filters", false)
                        .child(format!("+{hidden}"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.filters_popover = !this.filters_popover;
                            cx.notify();
                        })),
                )
            })
            .child(
                Input::new(&self.search)
                    .appearance(false)
                    .h(px(34.0))
                    .flex_1()
                    .min_w(px(120.0))
                    .px(px(0.0))
                    .py(px(0.0))
                    .text_color(paint(TEXT))
                    .text_size(px(nexa_appearance::text::SMALL))
                    .when(typed, |input| {
                        input.suffix(
                            super::motion::button("clear-search")
                                .w(px(18.0))
                                .h(px(24.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_color(paint(MUTED))
                                .hover_colors(None, Some(paint(TEXT).into()), None)
                                .child(icon("close").size(px(14.0)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.stage {
                                        this.stage_search.clear();
                                    }
                                    this.search.update(cx, |state, cx| {
                                        state.set_value("", window, cx);
                                        state.focus(window, cx);
                                    });
                                    this.refilter(true, cx);
                                })),
                        )
                    })
                    .when(!typed, |input| {
                        input.suffix(crate::controls::key_hint("Ctrl F"))
                    }),
            )
            .when(hidden > 0 && self.filters_popover, |view| {
                view.child(self.filters_panel(&chips, cx))
            })
            .when(!self.stage && self.search_suggestions.open, |d| {
                d.children(self.search_suggestion_popup(cx))
            })
    }

    /// One applied Library filter with its dictionary icon.
    fn search_chip(
        &self,
        position: usize,
        term: String,
        cx: &mut Context<Self>,
    ) -> motion::MotionDiv {
        let key = nexa_util::naming::name_key(&term);
        let category = self
            .search_suggestions
            .catalog
            .records
            .iter()
            .find(|record| nexa_util::naming::name_key(&record.name) == key)
            .map(|record| record.category);
        let name = match category {
            Some(Category::Copyright) => "copyright",
            Some(Category::Artist) => "artist",
            Some(Category::Character) => "person",
            Some(Category::Tag) | None => "tag",
        };

        crate::controls::chip(("search-chip", position), true)
            .child(icon(name).size(px(14.0)))
            .child(term)
            .child(icon("close").size(px(12.0)))
            .on_click(cx.listener(move |this, _, _, cx| this.remove_search_term(position, cx)))
    }

    /// Every applied filter, shown when the field cannot hold them all.
    fn filters_panel(&self, chips: &[String], cx: &mut Context<Self>) -> gpui::Deferred {
        let count = chips.len();
        let heading = if nexa_util::i18n::english() {
            format!("All filters: {count}")
        } else {
            format!("Все фильтры: {count}")
        };

        gpui::deferred(
            div()
                .id("filters-panel")
                .absolute()
                .top(px(42.0))
                .left(px(120.0))
                .w(px(320.0))
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .occlude()
                .rounded(px(nexa_appearance::radius::MD))
                .bg(paint(Role::SurfaceRaised))
                .border_1()
                .border_color(paint(Role::LineStrong))
                .shadow(vec![BoxShadow {
                    color: tint(Role::Shadow, 0x8c).into(),
                    offset: point(px(0.0), px(20.0)),
                    blur_radius: px(56.0),
                    spread_radius: px(0.0),
                }])
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.filters_popover = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .text_color(paint(MUTED))
                        .child(heading)
                        .child(
                            crate::controls::button("filters-reset", "")
                                .h(px(24.0))
                                .px(px(6.0))
                                .bg(nexa_appearance::clear())
                                .border_color(nexa_appearance::clear())
                                .text_color(paint(MUTED))
                                .text_size(px(nexa_appearance::text::CAPTION))
                                .child(icon("close").size(px(14.0)))
                                .child(nexa_util::i18n::text("Сбросить все"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.filters_popover = false;
                                    this.reset_filters(window, cx);
                                })),
                        ),
                )
                .child(
                    div().flex().flex_wrap().gap(px(6.0)).children(
                        chips
                            .iter()
                            .enumerate()
                            .map(|(position, term)| self.search_chip(position, term.clone(), cx)),
                    ),
                ),
        )
        .with_priority(40)
    }

    pub(super) fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let untagged_hidden = self.tagged_only || self.hide_untagged;

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .flex_shrink_0()
            .pt(px(4.0))
            .pb(px(12.0))
            .gap(px(8.0))
            .child(
                type_chip(
                    "all",
                    nexa_util::i18n::text("Все"),
                    "files",
                    self.type_counts[0],
                    !self.videos_only && !self.images_only,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.videos_only = false;
                    this.images_only = false;
                    this.refilter(true, cx);
                })),
            )
            .child(
                type_chip(
                    "videos",
                    nexa_util::i18n::text("Видео"),
                    "video",
                    self.type_counts[1],
                    self.videos_only,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.videos_only = true;
                    this.images_only = false;
                    this.refilter(true, cx);
                })),
            )
            .child(
                type_chip(
                    "images",
                    nexa_util::i18n::text("Изображения"),
                    "image",
                    self.type_counts[2],
                    self.images_only,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.videos_only = false;
                    this.images_only = true;
                    this.refilter(true, cx);
                })),
            )
            .child(div().flex_1())
            .when(!self.stage, |view| {
                view.child(
                    crate::controls::chip("hide-untagged", untagged_hidden)
                        .child(icon("tag").size(px(14.0)))
                        .child(nexa_util::i18n::text("Скрыть без тегов"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.tagged_only = false;
                            this.hide_untagged = !untagged_hidden;
                            this.refilter(true, cx);
                        })),
                )
            })
            .when(self.stage, |view| view.child(self.scan_button(cx)))
            .child(self.sort_select(cx))
            .child(
                view_button("grid", "grid", !self.list_mode).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.list_mode = false;
                        this.marquee = None;
                        this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    },
                )),
            )
            .child(
                view_button("list", "list", self.list_mode).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.list_mode = true;
                        this.marquee = None;
                        this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    },
                )),
            )
            .child(
                view_button("previews", "eye", self.show_previews).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.show_previews = !this.show_previews;
                        cx.notify();
                    },
                )),
            )
    }
}

impl Gallery {
    fn scan_button(&self, cx: &mut Context<Self>) -> motion::MotionDiv {
        let running = self.settings.scan.running;
        let (name, label) = if running {
            ("loader", nexa_util::i18n::text("Сканирование…"))
        } else {
            ("scan", nexa_util::i18n::text("Сканировать"))
        };

        crate::controls::button("toolbar-scan", "")
            .child(icon(name).size(px(16.0)))
            .child(label.to_owned())
            .when(running, |view| view.opacity(0.6).cursor_default())
            .on_click(cx.listener(|this, _, _, cx| this.settings_scan(SourceKind::Stage, cx)))
    }

    /// Progress of a running scan above the Incoming collection.
    pub(super) fn scan_progress(&self) -> Option<Div> {
        let scan = &self.settings.scan;
        if !self.stage || !scan.running {
            return None;
        }

        let amount = if scan.scanned == 0 {
            0.0
        } else {
            (scan.extracted as f32 / scan.scanned as f32).clamp(0.0, 1.0)
        };
        let counts = if nexa_util::i18n::english() {
            format!("Files: {} · Problems: {}", scan.scanned, scan.errors)
        } else {
            format!("Файлов: {} · Проблем: {}", scan.scanned, scan.errors)
        };

        Some(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap(px(8.0))
                .mb(px(12.0))
                .px(px(14.0))
                .py(px(10.0))
                .rounded(px(nexa_appearance::radius::LG))
                .border_1()
                .border_color(paint(LINE))
                .bg(paint(Role::Surface))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(px(nexa_appearance::text::SMALL))
                        .child(nexa_util::i18n::text("Сканирование входящих…"))
                        .child(
                            div()
                                .text_size(px(nexa_appearance::text::CAPTION))
                                .text_color(paint(MUTED))
                                .child(counts),
                        ),
                )
                .child(
                    div()
                        .h(px(6.0))
                        .rounded_full()
                        .bg(paint(Role::SurfaceHover))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(amount))
                                .rounded_full()
                                .bg(paint(Role::Accent)),
                        ),
                ),
        )
    }
}

fn type_chip(
    id: &'static str,
    label: &str,
    name: &'static str,
    count: usize,
    active: bool,
) -> motion::MotionDiv {
    crate::controls::chip(id, active)
        .child(icon(name).size(px(14.0)))
        .child(format!("{label} {count}"))
}

fn view_button(id: &'static str, name: &'static str, active: bool) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(36.0))
        .rounded(px(nexa_appearance::radius::MD))
        .cursor_pointer()
        .bg(if active {
            paint(Role::AccentSoft)
        } else {
            nexa_appearance::clear()
        })
        .text_color(paint(if active { Role::Accent } else { MUTED }))
        .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
        .child(icon(name).size(px(18.0)))
}
