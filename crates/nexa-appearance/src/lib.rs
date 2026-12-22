//! Themes and design tokens. [`palette`] holds every color of the application;
//! [`radius`] and [`text`] hold the shared shape and type scales.

use gpui::{App, Rgba};
use gpui_component::{Theme, ThemeMode};

mod palette;

pub use palette::{Role, THEMES};

thread_local! {
    static SELECTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Builds media surfaces with a dark palette even in the light theme.
pub fn in_dark<T>(build: impl FnOnce() -> T) -> T {
    let selected = SELECTED.get();
    if !is_light(selected) {
        return build();
    }

    SELECTED.set(0);
    let result = build();
    SELECTED.set(selected);

    result
}

/// Persisted indices of the light themes.
const MIST: usize = 1;
const SAND: usize = 5;

/// Radial glow opacity behind the shell per theme, as in the redesign mockup.
const GLOW_STRENGTH: [f32; THEMES] = [0.16, 0.12, 0.20, 0.20, 0.18, 0.12];

fn is_light(theme: usize) -> bool {
    matches!(theme, MIST | SAND)
}

/// Whether the selected theme is a light one (picks the light application icon).
pub fn selected_is_light() -> bool {
    is_light(SELECTED.get())
}

/// Whether the persisted theme index is a light theme.
pub fn is_light_theme(index: usize) -> bool {
    is_light(index.min(THEMES - 1))
}

/// Corner radii in logical pixels.
pub mod radius {
    pub const SM: f32 = 4.0;
    pub const MD: f32 = 8.0;
    pub const LG: f32 = 12.0;
}

/// Type scale in logical pixels. No interface text is smaller than `CAPTION`.
pub mod text {
    pub const CAPTION: f32 = 12.0;
    pub const SMALL: f32 = 13.0;
    pub const BODY: f32 = 14.0;
    pub const TITLE: f32 = 16.0;
    pub const HEADING: f32 = 20.0;
    pub const DISPLAY: f32 = 24.0;
}

/// Packed `0xRRGGBB` value of a role in the selected theme.
pub fn value(role: Role) -> u32 {
    value_in(SELECTED.get(), role)
}

fn value_in(theme: usize, role: Role) -> u32 {
    role.values()[theme.min(THEMES - 1)]
}

/// Backdrop and accent of a theme, for its picker swatch.
pub fn swatch(theme: usize) -> (Rgba, Rgba) {
    (
        gpui::rgb(value_in(theme, Role::Shell)),
        gpui::rgb(value_in(theme, Role::Accent)),
    )
}

/// Opaque color of a role.
pub fn paint(role: Role) -> Rgba {
    gpui::rgb(value(role))
}

/// A role with the given alpha. The light theme softens drop shadows.
pub fn tint(role: Role, alpha: u8) -> Rgba {
    let softened = role == Role::Shadow && is_light(SELECTED.get());
    let alpha = if softened {
        (f32::from(alpha) * 0.4).round() as u8
    } else {
        alpha
    };

    gpui::rgba((value(role) << 8) | u32::from(alpha))
}

/// Fully transparent color.
pub fn clear() -> Rgba {
    gpui::rgba(0)
}

/// `base` moved toward `toward` by `amount` (0 to 1), for derived hover states.
pub fn blend(base: Role, toward: Role, amount: f32) -> Rgba {
    let (base, toward) = (paint(base), paint(toward));
    let channel = |from: f32, to: f32| from + (to - from) * amount;

    Rgba {
        r: channel(base.r, toward.r),
        g: channel(base.g, toward.g),
        b: channel(base.b, toward.b),
        a: 1.0,
    }
}

pub fn shell_glow_strength() -> f32 {
    GLOW_STRENGTH[SELECTED.get().min(THEMES - 1)]
}

/// How strongly a modal backdrop dims the window behind it.
pub fn backdrop_strength() -> f32 {
    if is_light(SELECTED.get()) { 0.35 } else { 0.67 }
}

pub fn apply(index: usize, cx: &mut App) {
    let index = index.min(THEMES - 1);
    SELECTED.set(index);
    Theme::change(
        if is_light(index) {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
    // `update` also rewrites the theme tokens and the projection the
    // scrollbars paint from; editing the global in place leaves both stale.
    Theme::update(cx, |theme| {
        theme.font_family = "Segoe UI".into();
        theme.background = paint(Role::SurfaceRaised).into();
        theme.foreground = paint(Role::Text).into();
        theme.border = paint(Role::Line).into();
        theme.input = paint(Role::Line).into();
        theme.ring = paint(Role::Accent).into();
        theme.muted_foreground = paint(Role::Muted).into();
        theme.popover = paint(Role::SurfaceRaised).into();
        theme.primary = paint(Role::AccentFill).into();
        theme.scrollbar_thumb = paint(Role::ScrollThumb).into();
        theme.scrollbar_thumb_hover = paint(Role::ScrollThumb).into();
    });
    cx.refresh_windows();
}

#[cfg(test)]
mod tests;
