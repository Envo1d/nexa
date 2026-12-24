use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, Rgba, RgbaImage};

use nexa_appearance::Role;

/// The colors the shell texture is made of; it is rebuilt when they change,
/// including on every step of a theme crossfade.
pub(super) fn shell_key() -> (u32, u32, u32) {
    (
        nexa_appearance::value(Role::Shell),
        nexa_appearance::value(Role::Glow),
        nexa_appearance::shell_glow_strength().to_bits(),
    )
}

/// One normalized, opaque texture behind both titlebar and workspace. The
/// reference ellipse's percentage center/radii scale with the shell, so resizing
/// only stretches this cached smooth gradient rather than regenerating pixels.
pub(super) fn shell_image() -> Arc<RenderImage> {
    const EDGE: u32 = 256;
    let shell = nexa_appearance::value(Role::Shell);
    let accent = nexa_appearance::value(Role::Glow);

    let image = RgbaImage::from_fn(EDGE, EDGE, |x, y| {
        let x = x as f32 / (EDGE - 1) as f32;
        let y = y as f32 / (EDGE - 1) as f32;
        let amount = glow_amount(x, y) * nexa_appearance::shell_glow_strength();
        let channel = |shift: u32| {
            let base = ((shell >> shift) & 0xff) as f32;
            let accent = ((accent >> shift) & 0xff) as f32;

            (base + (accent - base) * amount).round() as u8
        };

        // RenderImage uses premultiplied BGRA; the opaque shell needs no alpha
        // conversion. Keep the texture below all native caption hit regions.
        Rgba([channel(0), channel(8), channel(16), 255])
    });

    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

fn glow_amount(x: f32, y: f32) -> f32 {
    // Mockup: `radial-gradient(900px 440px at 50% -60px, color, transparent)`
    // on a 1440x900 shell, normalized so the texture scales with the window.
    let dx = (x - 0.5) / (900.0 / 1440.0);
    let dy = (y + 60.0 / 900.0) / (440.0 / 900.0);
    let distance = dx.hypot(dy);

    (1.0 - distance).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests;
