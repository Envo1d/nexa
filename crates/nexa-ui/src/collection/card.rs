//! The grid card of the Library and Incoming boards.

use gpui::{BoxShadow, Context, Div, FontWeight, Stateful, div, point, prelude::*, px};
use gpui_component::tooltip::Tooltip;
use nexa_appearance::{Role, paint, pane, radius, text, tint};

use crate::{Gallery, motion, shell::icon};

/// Label drawn over a preview.
pub(super) fn badge() -> Div {
    div()
        .absolute()
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(radius::SM))
        .bg(tint(Role::MediaScrim, 0xc2))
        .text_color(paint(Role::OnAccent))
        .text_size(px(text::CAPTION))
        .line_height(px(16.0))
}

impl Gallery {
    pub(super) fn card(
        &self,
        index: usize,
        preview_height: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let entry = &self.entries[index];
        let selected = self.selection.contains(&index);
        let pinned = self
            .compare_pin
            .as_ref()
            .is_some_and(|pin| pin.is_for(&entry.path));
        let title = entry.title.clone();
        let tooltip = if self.stage {
            entry.details.relative_path.clone()
        } else {
            entry.title.clone()
        };
        let date = crate::layout::compact_date(entry.date_label.as_deref());

        // Incoming files show their size, Library files who is in them.
        let note = if self.stage {
            entry.details.size.map(crate::details::format_size)
        } else if !entry.characters.is_empty() {
            Some(entry.characters.clone())
        } else {
            entry.details.artist.clone()
        };
        let note_icon = if self.stage { "files" } else { "person" };

        let preview = div()
            .relative()
            .overflow_hidden()
            .rounded_t(px(radius::MD - 1.0))
            .flex_shrink_0()
            .w_full()
            .h(px(preview_height))
            .when(self.show_previews, |view| {
                view.child(self.picture_with_corners(index, true, Some(false)))
            })
            .when(!self.show_previews, |view| {
                view.flex()
                    .items_center()
                    .justify_center()
                    .bg(super::placeholder::gradient(&entry.path))
                    .text_color(paint(Role::OnAccent))
                    .child(icon(if entry.video { "video" } else { "image" }).size(px(28.0)))
            })
            .child(
                badge()
                    .top(px(8.0))
                    .left(px(8.0))
                    .child(entry.extension.clone()),
            )
            .when_some(entry.duration.clone(), |view, duration| {
                view.child(badge().right(px(8.0)).bottom(px(8.0)).child(duration))
            })
            .when(entry.favorite || pinned, |view| {
                view.child(
                    div()
                        .absolute()
                        .left(px(8.0))
                        .bottom(px(8.0))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .when(entry.favorite, |row| {
                            row.child(
                                div()
                                    .size(px(24.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .bg(tint(Role::MediaScrim, 0xc2))
                                    .text_color(paint(Role::MediaAccent))
                                    .child(icon("viewer-heart-filled").size(px(14.0))),
                            )
                        })
                        .when(pinned, |row| {
                            row.child(
                                badge()
                                    .relative()
                                    .child(nexa_util::i18n::text("Для сравнения")),
                            )
                        }),
                )
            })
            .when(selected, |view| {
                let check = div()
                    .absolute()
                    .top(px(8.0))
                    .right(px(8.0))
                    .size(px(26.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(gpui::linear_gradient(
                        140.0,
                        gpui::linear_color_stop(paint(Role::AccentFill), 0.0),
                        gpui::linear_color_stop(paint(Role::AccentEnd), 1.0),
                    ))
                    .text_color(paint(Role::OnAccent))
                    .child(icon("check").size(px(15.0)));

                view.child(motion::mark_in(check, "card-check"))
            })
            .when(!selected, |view| {
                view.child(
                    badge()
                        .id("card-details-hint")
                        .top(px(8.0))
                        .right(px(8.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .gap(px(6.0))
                        .rounded_full()
                        .cursor_pointer()
                        .invisible()
                        .group_hover("card", |style| style.visible())
                        .child(icon("info").size(px(14.0)))
                        .child(nexa_util::i18n::text("Сведения · I"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.show_details(index, cx);
                        })),
                )
            });

        let body = div()
            .flex()
            .flex_col()
            .min_w_0()
            .px(px(12.0))
            .pt(px(8.0))
            .pb(px(10.0))
            .gap(px(4.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(18.0))
                    .child(
                        div()
                            .id("card-title")
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(text::SMALL))
                            .line_height(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title)
                            .tooltip(move |window, cx| {
                                Tooltip::new(tooltip.clone()).build(window, cx)
                            }),
                    )
                    .child(self.file_actions(index, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(17.0))
                    .text_size(px(text::CAPTION))
                    .line_height(px(17.0))
                    .text_color(paint(Role::Muted))
                    .child(div().flex_shrink_0().child(date))
                    .child(div().flex_1())
                    .when_some(note, |row, note| {
                        row.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .min_w_0()
                                .child(icon(note_icon).size(px(12.0)).flex_shrink_0())
                                .child(div().min_w_0().truncate().child(note)),
                        )
                    }),
            );

        // The visible card moves on its own, so the item keeps its place for
        // clicks and dragging.
        let surface = div()
            .flex()
            .flex_col()
            .size_full()
            .rounded(px(radius::MD))
            .border_1()
            .border_color(paint(if selected { Role::Accent } else { Role::Line }))
            .bg(pane(Role::Surface))
            .when(selected, |view| {
                view.shadow(vec![BoxShadow {
                    color: tint(Role::Shadow, 0x8c).into(),
                    offset: point(px(0.0), px(6.0)),
                    blur_radius: px(20.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
            })
            .group_hover("card", move |view| {
                view.border_color(paint(if selected {
                    Role::Accent
                } else {
                    Role::LineStrong
                }))
            })
            .child(preview)
            .child(body);

        let mut item = self
            .collection_item(index, cx)
            .group("card")
            .h_full()
            .child(motion::lift(surface));
        // The lifted card and its shadow reach outside the item.
        item.style().overflow = Default::default();

        item
    }

    /// Selection, opening and the context menu shared by cards and list rows.
    pub(super) fn collection_item(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(index)
            .relative()
            .min_w_0()
            .overflow_hidden()
            .cursor_pointer()
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    this.collection_focus.focus(window, cx);
                    this.select_card(index, event.modifiers());
                    if event.click_count() == 2 {
                        this.open_selected(window, cx);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    this.open_card_context_menu(index, event.position, window, cx);
                    cx.stop_propagation();
                }),
            )
    }
}
