//! Stable gradient fills for cards and rows shown while previews are hidden.

use std::path::Path;

use gpui::{Background, Div, div, linear_color_stop, linear_gradient, prelude::*, px};
use nexa_appearance::{Role, paint};

use crate::shell::icon;

/// Gradient pairs of the redesign mockup (`art` palette); the same on every theme.
const GRADIENTS: [(Role, Role); 6] = [
    (Role::Placeholder1From, Role::Placeholder1To),
    (Role::Placeholder2From, Role::Placeholder2To),
    (Role::Placeholder3From, Role::Placeholder3To),
    (Role::Placeholder4From, Role::Placeholder4To),
    (Role::Placeholder5From, Role::Placeholder5To),
    (Role::Placeholder6From, Role::Placeholder6To),
];

/// Index of the gradient for a file; FNV-1a keeps it identical across runs.
pub(super) fn gradient_index(path: &Path) -> usize {
    let hash = path
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });

    (hash % GRADIENTS.len() as u64) as usize
}

/// Gradient fill with the file-kind icon that stands in for a hidden preview.
/// Positioned over its parent, which must be `relative`.
pub(crate) fn fill(path: &Path, video: bool, icon_size: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(gradient(path))
        .text_color(paint(Role::OnAccent))
        .child(icon(if video { "video" } else { "image" }).size(px(icon_size)))
}

/// Plain gradient tile without an icon, for small preview strips.
pub(crate) fn gradient_fill(path: &Path) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(gradient(path))
}

/// Linear gradient (160 degrees, like the mockup) picked by the file path.
pub(crate) fn gradient(path: &Path) -> Background {
    let (from, to) = GRADIENTS[gradient_index(path)];

    linear_gradient(
        160.0,
        linear_color_stop(paint(from), 0.0),
        linear_color_stop(paint(to), 1.0),
    )
}
