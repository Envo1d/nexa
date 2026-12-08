use gpui::{BoxShadow, Context, Div, Focusable, Window, div, point, prelude::*, px};
use gpui_component::input::Input;
use nexa_appearance::{Role, clear, paint, tint};

use super::{
    ACCENT, Gallery, LINE, MUTED, TEXT,
    shell::{control, icon},
};

impl Gallery {
    pub(super) fn toolbar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let search_empty = self.search.read(cx).value().is_empty();
        // `@media (max-width: 1100px)` compacts the type filters.
        let narrow = f32::from(window.viewport_size().width) <= 1100.0;

        div()
            .flex()
            .flex_col()
            .py(px(16.0))
            .gap(px(12.0))
            .flex_shrink_0()
            .child(
                div()
                    .id("collection-search")
                    .relative()
                    .capture_key_down(cx.listener(|this, event, window, cx| {
                        this.search_suggestion_key(event, window, cx);
                    }))
                    .track_focus(&self.search.focus_handle(cx))
                    .flex()
                    .items_center()
                    .h(px(40.0))
                    .rounded(px(6.0))
                    .bg(paint(Role::SurfaceRaised))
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
                    .child(
                        Input::new(&self.search)
                            .appearance(false)
                            .h(px(38.0))
                            .flex_shrink_0()
                            .px(px(12.0))
                            .py(px(0.0))
                            .gap(px(8.0))
                            .text_color(paint(TEXT))
                            .prefix(icon("search").size(px(17.0)).text_color(paint(MUTED)))
                            .text_size(px(12.0))
                            .when(!search_empty, |input| {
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
                                            } else {
                                                this.search_suggestions.applied.clear();
                                            }
                                            this.search.update(cx, |state, cx| {
                                                state.set_value("", window, cx);
                                                state.focus(window, cx);
                                            });
                                            this.refilter(true, cx);
                                        })),
                                )
                            })
                            .when(search_empty, |input| {
                                input.suffix(
                                    div()
                                        .px_1()
                                        .py(px(2.0))
                                        .rounded(px(3.0))
                                        .bg(paint(Role::SurfaceHover))
                                        .text_color(paint(MUTED))
                                        .text_size(px(nexa_appearance::text::CAPTION))
                                        .child("Ctrl F"),
                                )
                            }),
                    )
                    .when(!self.stage && self.search_suggestions.open, |d| {
                        d.children(self.search_suggestion_popup(cx))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .gap_2()
                            .child(
                                type_control(
                                    "all",
                                    nexa_util::i18n::text("Все файлы"),
                                    "files",
                                    narrow,
                                    self.type_counts[0],
                                    !self.videos_only && !self.images_only,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.videos_only = false;
                                        this.images_only = false;
                                        this.refilter(true, cx);
                                    },
                                )),
                            )
                            .child(
                                type_control(
                                    "videos",
                                    nexa_util::i18n::text("Видео"),
                                    "video",
                                    narrow,
                                    self.type_counts[1],
                                    self.videos_only,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.videos_only = true;
                                        this.images_only = false;
                                        this.refilter(true, cx);
                                    },
                                )),
                            )
                            .child(
                                type_control(
                                    "images",
                                    nexa_util::i18n::text("Изображения"),
                                    "image",
                                    narrow,
                                    self.type_counts[2],
                                    self.images_only,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.videos_only = false;
                                        this.images_only = true;
                                        this.refilter(true, cx);
                                    },
                                )),
                            ),
                    )
                    .child(self.sort_select(cx))
                    .child(
                        div()
                            .flex()
                            .p(px(3.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(paint(LINE))
                            .bg(paint(Role::SurfaceAlt))
                            .child(
                                control("grid", "", "grid", !self.list_mode)
                                    .border_0()
                                    .bg(paint(if self.list_mode {
                                        Role::SurfaceAlt
                                    } else {
                                        Role::AccentSoft
                                    }))
                                    .text_color(paint(if self.list_mode {
                                        MUTED
                                    } else {
                                        super::TEXT
                                    }))
                                    .h(px(28.0))
                                    .w(px(34.0))
                                    .justify_center()
                                    .rounded(px(5.0))
                                    .px_2()
                                    .py_1()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.list_mode = false;
                                        this.marquee = None;
                                        this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                control("list", "", "list", self.list_mode)
                                    .border_0()
                                    .bg(paint(if self.list_mode {
                                        Role::AccentSoft
                                    } else {
                                        Role::SurfaceAlt
                                    }))
                                    .text_color(paint(if self.list_mode {
                                        super::TEXT
                                    } else {
                                        MUTED
                                    }))
                                    .h(px(28.0))
                                    .w(px(34.0))
                                    .justify_center()
                                    .rounded(px(5.0))
                                    .px_2()
                                    .py_1()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.list_mode = true;
                                        this.marquee = None;
                                        this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        // `.details-toggle`: transparent icon button; the open
                        // state uses text-accent on a 10% accent wash.
                        control("details", "", "info", false)
                            .size(px(34.0))
                            .rounded(px(8.0))
                            .bg(if self.details_open {
                                tint(Role::Accent, 0x1a)
                            } else {
                                clear()
                            })
                            .border_color(paint(if self.details_open {
                                Role::AccentLine
                            } else {
                                LINE
                            }))
                            .text_color(paint(if self.details_open {
                                Role::TextAccent
                            } else {
                                MUTED
                            }))
                            .px(px(7.0))
                            .py(px(7.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.details_open = !this.details_open;
                                cx.notify();
                            })),
                    ),
            )
    }
}

fn type_control(
    id: &'static str,
    label: &str,
    name: &'static str,
    narrow: bool,
    count: usize,
    active: bool,
) -> super::motion::MotionDiv {
    // The collection filters have their own transparent/selected surfaces;
    // shared shell controls use a raised background and different active colors.
    super::button_with_hover(id, "", Role::SurfaceHover)
        .flex()
        .items_center()
        .flex_shrink_0()
        .h(px(if narrow { 39.0 } else { 43.0 }))
        .px(px(if narrow { 8.0 } else { 12.0 }))
        .py(px(if narrow { 8.0 } else { 10.0 }))
        .gap(px(if narrow { 5.0 } else { 8.0 }))
        .rounded(px(7.0))
        .text_size(px(12.0))
        .line_height(px(if narrow { 13.75 } else { 15.0 }))
        .text_color(paint(TEXT))
        .bg(if active {
            paint(Role::AccentSoft)
        } else {
            clear()
        })
        .border_color(paint(if active { Role::AccentLine } else { LINE }))
        .when(!narrow, |view| view.child(icon(name).size(px(17.0))))
        .child(label.to_owned())
        .child(
            div()
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .text_size(px(12.0))
                .line_height(px(15.0))
                .text_color(paint(if active { Role::Accent } else { MUTED }))
                .bg(paint(if active {
                    Role::AccentSoft
                } else {
                    Role::SurfaceRaised
                }))
                .child(count.to_string()),
        )
}
