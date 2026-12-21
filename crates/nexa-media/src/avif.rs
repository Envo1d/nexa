//! AVIF still images: the `image` crate only encodes AVIF, and GPUI cannot
//! decode it. The container is read with `avif-parse`, the AV1 pictures with rav1d, and the colours with cadence's CPU converter.
//!
//! Decoding is blocking work for a background thread. Not supported: grid
//! (tiled) images, the `clap` crop and embedded ICC profiles. An animated file
//! shows its still primary image.

use std::{
    fs::File,
    io::Read,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};

use avif_parse::{AvifData, read_avif};
use engine_core::{ColorRange, MatrixCoefficients};
use engine_video::to_bgra;
use image::{RgbImage, RgbaImage, imageops};

use container::{Properties, Transform};

mod av1;
mod container;

#[cfg(test)]
mod tests;

/// Larger files are refused before they are read.
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// The largest texture side GPUI can upload.
const MAX_EDGE: u32 = 16_384;
const MAX_PIXELS: u64 = 100_000_000;

#[derive(Debug, thiserror::Error)]
pub enum AvifError {
    #[error("Could not read the image file")]
    File(#[from] std::io::Error),
    #[error("The image file is too large")]
    FileTooLarge,
    #[error("The image dimensions are too large")]
    TooLarge,
    #[error("The AVIF container is invalid or unsupported: {0}")]
    Container(&'static str),
    #[error("The AV1 picture could not be decoded")]
    Decode,
}

/// Whether the file name claims AVIF.
pub fn is_avif(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("avif"))
}

/// Displayed width and height, read from the headers without decoding pixels.
pub fn dimensions(path: &Path) -> Result<(u32, u32), AvifError> {
    let bytes = read(path)?;

    guarded(|| {
        let (data, properties) = parse(bytes)?;
        let (mut width, mut height) = bounded_size(&data)?;

        for transform in &properties.transforms {
            if matches!(transform, Transform::Rotate(1 | 3)) {
                std::mem::swap(&mut width, &mut height);
            }
        }

        Ok((width, height))
    })
}

/// The displayed picture in GPUI's channel order: **BGRA**, straight alpha.
pub fn decode_bgra(path: &Path) -> Result<RgbaImage, AvifError> {
    let bytes = read(path)?;

    guarded(|| decode_bytes(bytes))
}

/// An opaque RGB picture that fits `edge` x `edge`, never upscaled.
/// Transparent areas are shown on black, as Shell thumbnails are.
pub fn thumbnail(path: &Path, edge: u32) -> Result<RgbImage, AvifError> {
    let image = decode_bgra(path)?;
    let (width, height) = image.dimensions();

    let longest = width.max(height);
    let image = if longest > edge {
        let scaled = |side: u32| {
            let value = u64::from(side) * u64::from(edge) / u64::from(longest);
            (value as u32).max(1)
        };
        imageops::thumbnail(&image, scaled(width), scaled(height))
    } else {
        image
    };

    Ok(RgbImage::from_fn(image.width(), image.height(), |x, y| {
        let [b, g, r, a] = image.get_pixel(x, y).0;
        let blend = |value: u8| (u16::from(value) * u16::from(a) / 255) as u8;

        image::Rgb([blend(r), blend(g), blend(b)])
    }))
}

fn read(path: &Path) -> Result<Vec<u8>, AvifError> {
    let file = File::open(path)?;
    if file.metadata()?.len() > MAX_FILE_BYTES {
        return Err(AvifError::FileTooLarge);
    }

    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES).read_to_end(&mut bytes)?;

    Ok(bytes)
}

/// Turns a parser or decoder panic on a damaged file into an error.
fn guarded<T>(work: impl FnOnce() -> Result<T, AvifError>) -> Result<T, AvifError> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or(Err(AvifError::Decode))
}

fn parse(mut bytes: Vec<u8>) -> Result<(AvifData, Properties), AvifError> {
    let properties = container::properties(&bytes);
    container::prefer_avif_brand(&mut bytes);

    let data = read_avif(&mut bytes.as_slice()).map_err(|error| {
        let reason = match error {
            avif_parse::Error::InvalidData(reason) | avif_parse::Error::Unsupported(reason) => {
                reason
            }
            _ => "truncated or unreadable",
        };
        AvifError::Container(reason)
    })?;

    Ok((data, properties))
}

fn bounded_size(data: &AvifData) -> Result<(u32, u32), AvifError> {
    let metadata = data
        .primary_item_metadata()
        .map_err(|_| AvifError::Container("missing AV1 sequence header"))?;
    let width = metadata.max_frame_width.get();
    let height = metadata.max_frame_height.get();

    let too_wide = width > MAX_EDGE || height > MAX_EDGE;
    if too_wide || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(AvifError::TooLarge);
    }

    Ok((width, height))
}

fn decode_bytes(bytes: Vec<u8>) -> Result<RgbaImage, AvifError> {
    let (data, properties) = parse(bytes)?;
    bounded_size(&data)?;

    let mut frame = av1::decode(&data.primary_item)?;

    // The container's colour description wins over the bitstream's.
    if let Some(color) = properties.color {
        frame.color = color.or(frame.color);
    }
    // AVIF readers assume BT.601 when neither says, unlike video players.
    if frame.color.matrix == MatrixCoefficients::Unspecified {
        frame.color.matrix = MatrixCoefficients::Bt601;
    }

    let (width, height) = (frame.width, frame.height);
    let mut pixels = to_bgra(&frame, width, height).map_err(|_| AvifError::Decode)?;

    if let Some(alpha) = data.alpha_item.as_ref() {
        apply_alpha(&mut pixels, width, height, alpha, data.premultiplied_alpha)?;
    }

    let image = RgbaImage::from_raw(width, height, pixels).ok_or(AvifError::Decode)?;

    Ok(properties.transforms.iter().fold(image, transformed))
}

/// Copies the luma plane of the auxiliary alpha picture into `pixels`.
fn apply_alpha(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    item: &[u8],
    premultiplied: bool,
) -> Result<(), AvifError> {
    let frame = av1::decode(item)?;
    if frame.width != width || frame.height != height {
        return Err(AvifError::Container("alpha size differs from the picture"));
    }

    let depth = frame.format.bit_depth();
    let sample_bytes = frame.format.bytes_per_sample();
    let luma = frame
        .planes()
        .and_then(|planes| planes.first())
        .ok_or(AvifError::Decode)?;
    let unit = f32::from(1u16 << (depth - 8));
    let (offset, span) = if frame.color.range == ColorRange::Limited {
        (16.0 * unit, 219.0 * unit)
    } else {
        (0.0, f32::from(u16::MAX >> (16 - depth)))
    };

    for (y, row) in pixels.chunks_exact_mut(width as usize * 4).enumerate() {
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let at = y * luma.stride + x * sample_bytes;
            let sample = luma
                .data
                .get(at..at + sample_bytes)
                .ok_or(AvifError::Decode)?;
            let value = match sample {
                [low] => u16::from(*low),
                [low, high, ..] => u16::from_le_bytes([*low, *high]),
                [] => 0,
            };
            let alpha = ((f32::from(value) - offset) / span * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;

            if premultiplied && alpha > 0 {
                for channel in &mut pixel[..3] {
                    let straight = u16::from(*channel) * 255 / u16::from(alpha);
                    *channel = straight.min(255) as u8;
                }
            }
            pixel[3] = alpha;
        }
    }

    Ok(())
}

fn transformed(image: RgbaImage, transform: &Transform) -> RgbaImage {
    match transform {
        // `irot` counts anticlockwise quarter turns; `imageops` turns clockwise.
        Transform::Rotate(1) => imageops::rotate270(&image),
        Transform::Rotate(2) => imageops::rotate180(&image),
        Transform::Rotate(3) => imageops::rotate90(&image),
        Transform::Rotate(_) => image,
        Transform::Mirror(0) => imageops::flip_vertical(&image),
        Transform::Mirror(_) => imageops::flip_horizontal(&image),
    }
}
