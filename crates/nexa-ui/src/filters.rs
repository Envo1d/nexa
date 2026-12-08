use gpui::{Context, Div, Stateful, Window, div, prelude::*, px};
use gpui_component::scroll::{Scrollbar, ScrollbarShow};
use nexa_appearance::{Role, paint, tint};

use super::{ACCENT, Gallery, LINE, MUTED, SURFACE, shell::control};

mod switch;
pub(super) use switch::Switch;

impl Gallery {
    pub(super) fn filters(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let viewport = f32::from(window.viewport_size().width);
        let compact = f32::from(window.viewport_size().height) <= 760.0;
        let row_height = if compact { 36.0 } else { 44.0 };
        // `.filter-tag` columns: 4.5rem / 2.4rem with 8px gaps, 2.5rem / 2rem
        // with 5px gaps at a viewport width of 1100px or less.
        let narrow = viewport <= 1100.0;
        let (usage_width, count_width, tag_gap) = if narrow {
            (32.5, 26.0, 5.0)
        } else {
            (58.5, 31.2, 8.0)
        };
        let section_padding = if compact {
            12.0
        } else if viewport >= 1450.0 {
            20.0
        } else {
            16.0
        };
        let mut tags = self.tag_counts.clone();
        let maximum = tags.first().map_or(1, |tag| tag.1).max(1);
        if !self.show_all_tags {
            tags.truncate(8);
        } else {
            tags.sort_by(|left, right| left.0.cmp(&right.0));
        }

        let tags_height = tags.len() as f32 * row_height;
        // Panel border (2), section `px_4` (32), scroll padding (2 + 8) and
        // row padding (16) around the `minmax(0, 1fr)` name column.
        let name_width = (super::layout::filter_width(viewport)
            - 60.0
            - usage_width
            - count_width
            - 2.0 * tag_gap)
            .max(0.0);

        div()
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_hidden()
            .w(px(super::layout::filter_width(viewport)))
            .flex_shrink_0()
            .rounded(px(10.0))
            .border_1()
            .border_color(paint(LINE))
            .bg(gpui::linear_gradient(
                120.0,
                gpui::linear_color_stop(paint(SURFACE), 0.0),
                gpui::linear_color_stop(paint(Role::SurfaceAlt), 1.0),
            ))
            .child(
                div()
                    .h(px(52.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .p_4()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(px(14.0))
                    .child(nexa_util::i18n::text("Теги"))
                    .justify_between()
                    .when(self.active_filter_count() > 0, |view| {
                        // `.filter-count`
                        view.child(
                            div()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(paint(Role::SurfaceRaised))
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::NORMAL)
                                .text_color(paint(MUTED))
                                .child(self.active_filter_count().to_string()),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .pt(px(4.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .h(px(tags_height + 62.25))
                            .px_4()
                            .pb_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .mb_3()
                                    .p(px(2.0))
                                    .border_1()
                                    .border_color(paint(LINE))
                                    .rounded(px(7.0))
                                    .bg(paint(Role::SurfaceInput))
                                    .child(
                                        tag_mode(
                                            "frequent",
                                            nexa_util::i18n::text("Частые"),
                                            !self.show_all_tags,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.show_all_tags = false;
                                                this.tags_scroll
                                                    .set_offset(gpui::point(px(0.0), px(0.0)));
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        tag_mode(
                                            "all-tags",
                                            nexa_util::i18n::text("Все"),
                                            self.show_all_tags,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.show_all_tags = true;
                                                this.tags_scroll
                                                    .set_offset(gpui::point(px(0.0), px(0.0)));
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .child(
                                        div()
                                            .id("filter-tags-scroll")
                                            .h_full()
                                            .track_scroll(&self.tags_scroll)
                                            .overflow_y_scroll()
                                            .pl(px(2.0))
                                            .pr(px(8.0))
                                            .children(tags.into_iter().enumerate().map(
                                                |(index, (tag, count))| {
                                                    let text = tag.clone();
                                                    super::motion::button(index)
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(tag_gap))
                                                        .h(px(row_height))
                                                        .flex_shrink_0()
                                                        .line_height(px(16.25))
                                                        .px(px(8.0))
                                                        .border_b_1()
                                                        .border_color(paint(LINE))
                                                        .cursor_pointer()
                                                        .hover_colors(
                                                            Some(tint(Role::Text, 0x0a).into()),
                                                            Some(paint(Role::TextAccent).into()),
                                                            None,
                                                        )
                                                        .child(
                                                            // A definite width lets GPUI apply the
                                                            // `.filter-tag-name` ellipsis instead of clipping.
                                                            div()
                                                                .w(px(name_width))
                                                                .flex_shrink_0()
                                                                .min_w_0()
                                                                .truncate()
                                                                .text_size(px(13.0))
                                                                .child(tag),
                                                        )
                                                        .child(
                                                            div()
                                                                .w(px(usage_width))
                                                                .flex_shrink_0()
                                                                .h(px(4.0))
                                                                .rounded_md()
                                                                .bg(paint(Role::SurfaceHover))
                                                                .child(
                                                                    div()
                                                                        .w(px(usage_width
                                                                            * count as f32
                                                                            / maximum as f32))
                                                                        .h_full()
                                                                        .rounded_md()
                                                                        .bg(paint(ACCENT)),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .w(px(count_width))
                                                                .flex_shrink_0()
                                                                .text_right()
                                                                .text_size(px(
                                                                    nexa_appearance::text::CAPTION,
                                                                ))
                                                                .text_color(paint(MUTED))
                                                                .child(count.to_string()),
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.add_search(&text, window, cx);
                                                            },
                                                        ))
                                                },
                                            )),
                                    )
                                    .child(
                                        div().absolute().top_0().right_0().bottom_0().child(
                                            Scrollbar::vertical(&self.tags_scroll)
                                                .scrollbar_show(ScrollbarShow::Scrolling),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_4()
                            .py(px(section_padding))
                            .child(
                                div()
                                    .mb_0()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .line_height(px(18.0))
                                    .child(nexa_util::i18n::text("Дополнительно")),
                            )
                            .child(
                                toggle(
                                    "tagged",
                                    nexa_util::i18n::text("Только с тегами"),
                                    self.tagged_only,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.tagged_only = !this.tagged_only;
                                        this.refilter(true, cx);
                                    },
                                )),
                            )
                            .child(
                                toggle(
                                    "hide-untagged",
                                    nexa_util::i18n::text("Скрыть без тегов"),
                                    self.hide_untagged,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.hide_untagged = !this.hide_untagged;
                                        this.refilter(true, cx);
                                    },
                                )),
                            )
                            .child(
                                toggle(
                                    "previews",
                                    nexa_util::i18n::text("Показывать миниатюры"),
                                    self.show_previews,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.show_previews = !this.show_previews;
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .px_4()
                    .py(px(if compact { 8.0 } else { 16.0 }))
                    .gap_2()
                    .border_t_1()
                    .border_color(paint(LINE))
                    .child(
                        control(
                            "reset",
                            nexa_util::i18n::text("Сбросить фильтры"),
                            "reset",
                            false,
                        )
                        .h(px(32.0))
                        .py_0()
                        .justify_center()
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.reset_filters(window, cx);
                        })),
                    ),
            )
    }
}

fn tag_mode(id: &'static str, label: &str, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .flex_basis(px(0.0))
        .min_w_0()
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.25))
        .px_1()
        .rounded(px(5.0))
        .text_size(px(13.0))
        .line_height(px(16.25))
        .text_color(paint(if active { Role::OnAccent } else { MUTED }))
        .when(active, |view| view.bg(paint(Role::AccentFill)))
        .cursor_pointer()
        .child(label.to_owned())
}

pub(super) fn toggle(id: &'static str, label: &str, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .mt(px(12.0))
        .h(px(18.0))
        .line_height(px(16.5))
        .cursor_pointer()
        .child(switch::Switch { active })
        .child(
            div()
                .text_size(px(nexa_appearance::text::CAPTION))
                .child(label.to_owned()),
        )
}
