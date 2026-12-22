//! Controls shared by every screen, matching the redesign component board.

use gpui::{BoxShadow, Div, ElementId, FontWeight, div, point, prelude::*, px};
use nexa_appearance::{Role, clear, paint, radius, text, tint};

use crate::motion;

/// Height of a regular button.
pub(crate) const BUTTON_HEIGHT: f32 = 36.0;

/// Secondary button: the default look that every other variant starts from.
pub(crate) fn button(id: impl Into<ElementId>, title: &str) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .focus_ring(paint(Role::Surface))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .h(px(BUTTON_HEIGHT))
        .px(px(14.0))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(paint(Role::Line))
        .bg(paint(Role::Surface))
        .text_color(paint(Role::Text))
        .text_size(px(text::SMALL))
        .line_height(px(16.0))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover_colors(
            Some(paint(Role::SurfaceHover).into()),
            None,
            Some(paint(Role::AccentLine).into()),
        )
        .when(!title.is_empty(), |view| view.child(title.to_owned()))
}

/// Turns a button into the primary action of its group.
pub(crate) fn primary(button: motion::MotionDiv) -> motion::MotionDiv {
    button
        .bg(motion::Surface::gradient(
            140.0,
            paint(Role::AccentFill),
            paint(Role::AccentEnd),
        ))
        .border_color(clear())
        .text_color(paint(Role::OnAccent))
        .hover_colors(Some(paint(Role::AccentHover).into()), None, None)
}

/// Pill used for filters.
pub(crate) fn chip(id: impl Into<ElementId>, active: bool) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(4.0))
        .h(px(24.0))
        .px(px(8.0))
        .rounded_full()
        .border_1()
        .border_color(if active { clear() } else { paint(Role::Line) })
        .bg(if active {
            paint(Role::AccentSoft)
        } else {
            clear()
        })
        .text_color(paint(if active { Role::Accent } else { Role::Muted }))
        .text_size(px(text::CAPTION))
        .line_height(px(16.0))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
}

/// Square button that shows only a glyph; the label is its tooltip.
pub(crate) fn icon_button(
    id: impl Into<ElementId>,
    name: &'static str,
    label: &str,
) -> motion::MotionDiv {
    let tooltip = nexa_util::i18n::text(label).to_owned();

    button(id, "")
        .w(px(BUTTON_HEIGHT))
        .px(px(0.0))
        .border_color(clear())
        .bg(clear())
        .text_color(paint(Role::Muted))
        .child(crate::shell::icon(name).size(px(18.0)))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
        })
}

/// Surface of a modal window.
pub(crate) fn dialog() -> Div {
    div()
        .flex()
        .flex_col()
        .overflow_hidden()
        .occlude()
        .rounded(px(radius::LG))
        .border_1()
        .border_color(paint(Role::Line))
        .bg(paint(Role::Surface))
        .shadow(vec![BoxShadow {
            color: tint(Role::Shadow, 0x80).into(),
            offset: point(px(0.0), px(20.0)),
            blur_radius: px(56.0),
            spread_radius: px(0.0),
            inset: false,
        }])
}

/// Keyboard shortcut hint.
pub(crate) fn key_hint(keys: &str) -> Div {
    div()
        .flex_shrink_0()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(radius::SM))
        .border_1()
        .border_color(paint(Role::LineStrong))
        .font_family("Consolas")
        .text_size(px(text::CAPTION))
        .line_height(px(16.0))
        .text_color(paint(Role::Muted))
        .child(keys.to_owned())
}

/// Title, note and actions that open a full-page screen.
pub(crate) fn page_head(title: &str, note: &str, actions: Div) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(12.0))
        .pt(px(4.0))
        .pb(px(16.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(text::HEADING))
                        .line_height(px(28.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(text::SMALL))
                        .text_color(paint(Role::Muted))
                        .child(note.to_owned()),
                ),
        )
        .child(actions)
}

/// Bordered panel of a full-page screen.
pub(crate) fn page_panel() -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .rounded(px(radius::LG))
        .border_1()
        .border_color(paint(Role::Line))
        .bg(paint(Role::Surface))
}

/// Body of a full-page screen beside the sidebar.
pub(crate) fn page() -> Div {
    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        // The shell already pads the workspace by 8px (and spaces it 2px from
        // the sidebar), which leaves the board's 16px page margin.
        .pl(px(6.0))
        .pr(px(8.0))
        .pt(px(4.0))
        .pb(px(8.0))
}
