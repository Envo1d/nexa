//! Turns a captured window frame into the blurred picture drawn under a modal.
//! It lives apart from the interface so that debug builds can optimize it: the
//! loops visit every pixel of the window while a dialog is waiting to open.

use image::RgbaImage;

/// The picture is blurred anyway, so it is processed at a quarter of the frame
/// size to keep dialog opening responsive.
pub const DOWNSCALE: u32 = 4;

/// Colors are `0xRRGGBB`; the frame and the result use BGRA.
pub struct Look {
    /// Laid under the translucent parts of the frame.
    pub base: u32,
    /// Mixed into the blurred picture.
    pub tint: u32,
    /// Share of `tint`, from zero to one.
    pub strength: f32,
    pub sigma: f32,
}

pub fn prepare(mut frame: RgbaImage, look: &Look) -> RgbaImage {
    flatten(&mut frame, look.base);
    let mut picture = image::imageops::fast_blur(&downscale(&frame), look.sigma);

    let [_, red, green, blue] = look.tint.to_be_bytes();
    for pixel in picture.pixels_mut() {
        for (channel, tint) in pixel.0[..3].iter_mut().zip([blue, green, red]) {
            let mixed =
                f32::from(*channel) * (1. - look.strength) + f32::from(tint) * look.strength;
            *channel = mixed.round() as u8;
        }
        pixel.0[3] = 255;
    }

    picture
}

/// A window with a material is captured translucent, with premultiplied
/// colors. Lays it over `base`; opaque pixels stay as they are.
fn flatten(frame: &mut RgbaImage, base: u32) {
    let [_, red, green, blue] = base.to_be_bytes();
    for pixel in frame.pixels_mut() {
        if pixel.0[3] == 255 {
            continue;
        }

        let through = u16::from(255 - pixel.0[3]);
        for (channel, base) in pixel.0[..3].iter_mut().zip([blue, green, red]) {
            let added = (u16::from(base) * through + 127) / 255;
            *channel = channel.saturating_add(added as u8);
        }
        pixel.0[3] = 255;
    }
}

/// Averages four samples of every `DOWNSCALE` sized block.
fn downscale(source: &RgbaImage) -> RgbaImage {
    let width = (source.width() / DOWNSCALE).max(1);
    let height = (source.height() / DOWNSCALE).max(1);

    RgbaImage::from_fn(width, height, |x, y| {
        let mut sum = [0_u16; 4];
        for (dx, dy) in [(1, 1), (3, 1), (1, 3), (3, 3)] {
            let sample = source.get_pixel(
                (x * DOWNSCALE + dx).min(source.width() - 1),
                (y * DOWNSCALE + dy).min(source.height() - 1),
            );
            for (total, channel) in sum.iter_mut().zip(sample.0) {
                *total += u16::from(channel);
            }
        }

        image::Rgba(sum.map(|total| (total / 4) as u8))
    })
}

#[cfg(test)]
mod tests {
    use super::{Look, prepare};

    fn look(base: u32, strength: f32) -> Look {
        Look {
            base,
            tint: 0x000000,
            strength,
            sigma: 0.1,
        }
    }

    #[test]
    fn lays_translucent_pixels_over_the_base_color() {
        let frame = image::RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 0]));

        let picture = prepare(frame, &look(0x102030, 0.0));

        assert_eq!(picture.dimensions(), (2, 2));
        assert_eq!(picture.get_pixel(0, 0).0, [0x30, 0x20, 0x10, 255]);
    }

    #[test]
    fn mixes_the_tint_into_opaque_pixels() {
        let frame = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 100, 50, 255]));

        let picture = prepare(frame, &look(0xffffff, 0.5));

        assert_eq!(picture.get_pixel(1, 1).0, [100, 50, 25, 255]);
    }
}
