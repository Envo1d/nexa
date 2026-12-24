//! Themes and design tokens. [`palette`] holds every color of the application;
//! [`radius`] and [`text`] hold the shared shape and type scales.

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use gpui::{App, Rgba};
use gpui_component::{Theme, ThemeMode};

mod palette;

pub use palette::{Role, THEMES};

thread_local! {
    static SELECTED: Cell<usize> = const { Cell::new(0) };
    /// The theme being faded out, and when the fade began.
    static FADE: Cell<Option<(usize, Instant)>> = const { Cell::new(None) };
    static MATERIAL: Cell<Material> = const { Cell::new(Material::Solid) };
}

/// What shows behind the interface: an opaque fill, or a system material that
/// the window and its panes let through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Material {
    #[default]
    Solid,
    Acrylic,
    Mica,
}

/// Opacity of the window fill and of the panes over it.
fn material_alphas(material: Material, light: bool) -> [f32; 2] {
    match (material, light) {
        (Material::Solid, _) => [1.0, 1.0],
        (Material::Acrylic, false) => [0.80, 0.50],
        (Material::Acrylic, true) => [0.86, 0.65],
        (Material::Mica, false) => [0.86, 0.70],
        (Material::Mica, true) => [0.92, 0.80],
    }
}

/// Tells the interface which material the window now has.
pub fn set_material(material: Material, cx: &mut App) {
    MATERIAL.set(material);
    restyle(cx);
}

pub fn material() -> Material {
    MATERIAL.get()
}

/// Fill of the whole window.
pub fn window_fill() -> Rgba {
    match material() {
        Material::Solid => paint(Role::Shell),
        material => {
            let [window, _] = material_alphas(material, is_light(SELECTED.get()));
            tint(Role::Surface, alpha_byte(window))
        }
    }
}

/// Fill of a card or panel, which lets a window material through.
pub fn pane(role: Role) -> Rgba {
    match material() {
        Material::Solid => paint(role),
        material => {
            let [_, pane] = material_alphas(material, is_light(SELECTED.get()));
            tint(role, alpha_byte(pane))
        }
    }
}

fn alpha_byte(alpha: f32) -> u8 {
    (alpha * 255.0).round() as u8
}

/// Time the colors of one theme take to turn into another's.
const FADE_DURATION: Duration = Duration::from_millis(250);
const FADE_FRAME: Duration = Duration::from_millis(16);

/// Builds media surfaces with a dark palette even in the light theme, and
/// opaque even when the window has a material.
pub fn in_dark<T>(build: impl FnOnce() -> T) -> T {
    let selected = SELECTED.get();
    let material = MATERIAL.replace(Material::Solid);
    let fade = is_light(selected).then(|| FADE.take()).flatten();
    if is_light(selected) {
        SELECTED.set(0);
    }

    let result = build();

    SELECTED.set(selected);
    MATERIAL.set(material);
    if is_light(selected) {
        FADE.set(fade);
    }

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
    let value = value_in(SELECTED.get(), role);

    match fading() {
        Some((from, amount)) => mix(value_in(from, role), value, amount),
        None => value,
    }
}

/// The theme still being faded out and how far the fade has come.
fn fading() -> Option<(usize, f32)> {
    let (from, since) = FADE.get()?;
    let amount = since.elapsed().as_secs_f32() / FADE_DURATION.as_secs_f32();

    (amount < 1.0).then_some((from, amount))
}

/// Packed color `amount` of the way from `from` to `to`.
fn mix(from: u32, to: u32, amount: f32) -> u32 {
    let channel = |shift: u32| {
        let from = ((from >> shift) & 0xff) as f32;
        let to = ((to >> shift) & 0xff) as f32;

        ((from + (to - from) * amount).round() as u32) << shift
    };

    channel(16) | channel(8) | channel(0)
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
    let strength = GLOW_STRENGTH[SELECTED.get().min(THEMES - 1)];

    match fading() {
        Some((from, amount)) => {
            let previous = GLOW_STRENGTH[from.min(THEMES - 1)];
            previous + (strength - previous) * amount
        }
        None => strength,
    }
}

/// How strongly a modal backdrop dims the window behind it.
pub fn backdrop_strength() -> f32 {
    if is_light(SELECTED.get()) { 0.35 } else { 0.67 }
}

/// Switches the theme at once.
pub fn apply(index: usize, cx: &mut App) {
    let index = index.min(THEMES - 1);
    FADE.set(None);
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
    restyle(cx);
}

/// Switches the theme, blending the colors over from the previous one.
pub fn crossfade(index: usize, cx: &mut App) {
    let previous = SELECTED.get();
    apply(index, cx);
    if previous == SELECTED.get() {
        return;
    }

    let fade = (previous, Instant::now());
    FADE.set(Some(fade));
    restyle(cx);

    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(FADE_FRAME).await;
            let running = cx.update(|cx| {
                // A newer switch has its own loop.
                if FADE.get() != Some(fade) {
                    return false;
                }

                let running = fading().is_some();
                if !running {
                    FADE.set(None);
                }
                restyle(cx);

                running
            });
            if !running {
                break;
            }
        }
    })
    .detach();
}

/// Copies the current colors into the component theme and repaints.
fn restyle(cx: &mut App) {
    // `update` also rewrites the theme tokens and the projection the
    // scrollbars paint from; editing the global in place leaves both stale.
    Theme::update(cx, |theme| {
        theme.font_family = "Segoe UI".into();
        // The window root paints this under everything.
        theme.background = match MATERIAL.get() {
            Material::Solid => paint(Role::SurfaceRaised).into(),
            _ => clear().into(),
        };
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
