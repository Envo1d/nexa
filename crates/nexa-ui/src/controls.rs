//! Controls shared by every screen, matching the redesign component board.

use gpui::{Div, ElementId, FontWeight, div, prelude::*, px};
use nexa_appearance::{Role, clear, paint, radius, text};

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
        .h(px(28.0))
        .px(px(10.0))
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
