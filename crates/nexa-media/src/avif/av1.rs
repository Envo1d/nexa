//! One AV1 still picture through rav1d's dav1d-compatible C API.
//!
//! cadence's `codec-av1` is built for video and refuses monochrome pictures,
//! which is what AVIF alpha planes are. Everything unsafe in this crate's AVIF
//! support is here.

use std::{mem::MaybeUninit, ptr::NonNull};

use engine_core::{
    ColorInfo, ColorPrimaries, ColorRange, MatrixCoefficients, Rational, TransferFunction,
};
use engine_video::{FrameData, PixelFormat, Plane, VideoFrame};
use rav1d::{
    include::dav1d::{
        data::Dav1dData,
        dav1d::{Dav1dContext, Dav1dLogger, Dav1dSettings},
        headers::{
            DAV1D_PIXEL_LAYOUT_I400, DAV1D_PIXEL_LAYOUT_I420, DAV1D_PIXEL_LAYOUT_I422,
            DAV1D_PIXEL_LAYOUT_I444,
        },
        picture::Dav1dPicture,
    },
    src::lib::{
        dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings,
        dav1d_get_picture, dav1d_open, dav1d_picture_unref, dav1d_send_data,
    },
};

use super::{AvifError, MAX_PIXELS};

/// A still picture is out after a few requests; this only bounds a bad stream.
const ATTEMPTS: usize = 16;

struct Decoder(Option<Dav1dContext>);

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: from `dav1d_open` and closed once; `None` is accepted.
        unsafe { dav1d_close(Some(NonNull::from(&mut self.0))) };
    }
}

struct Data(Dav1dData);

impl Drop for Data {
    fn drop(&mut self) {
        // SAFETY: empty, or holding the reference of `dav1d_data_create`.
        unsafe { dav1d_data_unref(Some(NonNull::from(&mut self.0))) };
    }
}

struct Picture(Dav1dPicture);

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: empty, or filled by `dav1d_get_picture` and released once.
        unsafe { dav1d_picture_unref(Some(NonNull::from(&mut self.0))) };
    }
}

fn open() -> Result<Decoder, AvifError> {
    let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
    // SAFETY: writes a complete value and reads nothing.
    let mut settings = unsafe {
        dav1d_default_settings(NonNull::new_unchecked(settings.as_mut_ptr()));
        settings.assume_init()
    };
    settings.max_frame_delay = 1;
    settings.frame_size_limit = u32::try_from(MAX_PIXELS).unwrap_or(u32::MAX);
    // SAFETY: a null callback is never called; errors come back as codes.
    settings.logger = unsafe { Dav1dLogger::new(None, None) };

    let mut context = None;
    // SAFETY: both pointers are to live locals.
    let result = unsafe {
        dav1d_open(
            Some(NonNull::from(&mut context)),
            Some(NonNull::from(&mut settings)),
        )
    };
    let decoder = Decoder(context);
    if result.0 != 0 || decoder.0.is_none() {
        return Err(AvifError::Decode);
    }

    Ok(decoder)
}

/// Decodes the only picture of an AVIF item.
pub(super) fn decode(item: &[u8]) -> Result<VideoFrame, AvifError> {
    if item.is_empty() {
        return Err(AvifError::Decode);
    }
    let decoder = open()?;

    let mut data = Data(Dav1dData::default());
    // SAFETY: a live local; the result is a writable buffer of `item.len()`.
    let buffer = unsafe { dav1d_data_create(Some(NonNull::from(&mut data.0)), item.len()) };
    if buffer.is_null() {
        return Err(AvifError::Decode);
    }
    // SAFETY: `buffer` is a fresh allocation of exactly `item.len()` bytes.
    unsafe { std::ptr::copy_nonoverlapping(item.as_ptr(), buffer, item.len()) };

    for _ in 0..ATTEMPTS {
        if data.0.sz > 0 {
            // SAFETY: open context and live data.
            let sent = unsafe { dav1d_send_data(decoder.0, Some(NonNull::from(&mut data.0))) };
            let again = sent.0 == -libc::EAGAIN;
            if sent.0 != 0 && !again {
                return Err(AvifError::Decode);
            }
        }

        let mut picture = Picture(Dav1dPicture::default());
        // SAFETY: open context and a live local that receives its own references.
        let got = unsafe { dav1d_get_picture(decoder.0, Some(NonNull::from(&mut picture.0))) };
        if got.0 == 0 {
            return frame(&picture.0);
        }
        if got.0 != -libc::EAGAIN {
            return Err(AvifError::Decode);
        }
    }

    Err(AvifError::Decode)
}

/// Copies a picture out of the decoder's buffers.
fn frame(picture: &Dav1dPicture) -> Result<VideoFrame, AvifError> {
    let width = u32::try_from(picture.p.w).map_err(|_| AvifError::Decode)?;
    let height = u32::try_from(picture.p.h).map_err(|_| AvifError::Decode)?;
    if width == 0 || height == 0 {
        return Err(AvifError::Decode);
    }

    let depth = u32::try_from(picture.p.bpc).map_err(|_| AvifError::Decode)?;
    let (format, shift_x, shift_y) = match picture.p.layout {
        DAV1D_PIXEL_LAYOUT_I400 | DAV1D_PIXEL_LAYOUT_I420 => (
            PixelFormat::planar(engine_video::ChromaSubsampling::Yuv420, depth),
            1,
            1,
        ),
        DAV1D_PIXEL_LAYOUT_I422 => (
            PixelFormat::planar(engine_video::ChromaSubsampling::Yuv422, depth),
            1,
            0,
        ),
        DAV1D_PIXEL_LAYOUT_I444 => (
            PixelFormat::planar(engine_video::ChromaSubsampling::Yuv444, depth),
            0,
            0,
        ),
        _ => return Err(AvifError::Decode),
    };
    let format = format.ok_or(AvifError::Decode)?;
    let sample_bytes = if depth > 8 { 2 } else { 1 };
    let monochrome = picture.p.layout == DAV1D_PIXEL_LAYOUT_I400;

    let mut planes = Vec::with_capacity(3);
    for index in 0..3_usize {
        let (shift_x, shift_y) = if index == 0 {
            (0, 0)
        } else {
            (shift_x, shift_y)
        };
        let columns = (width as usize + shift_x) >> shift_x;
        let rows = (height as usize + shift_y) >> shift_y;
        let row_bytes = columns * sample_bytes;

        // Grayscale gets neutral chroma, so that it converts like colour.
        if index > 0 && monochrome {
            let middle = (1_u16 << (depth - 1)).to_le_bytes();
            planes.push(Plane {
                data: middle[..sample_bytes]
                    .repeat(columns * rows)
                    .into_iter()
                    .collect(),
                stride: row_bytes,
            });
            continue;
        }

        let stride = usize::try_from(picture.stride[usize::from(index > 0)])
            .ok()
            .filter(|&stride| stride >= row_bytes)
            .ok_or(AvifError::Decode)?;
        let base = picture.data[index].ok_or(AvifError::Decode)?;

        let mut copy = Vec::with_capacity(row_bytes * rows);
        for row in 0..rows {
            // SAFETY: rav1d keeps `rows` rows of at least `row_bytes` bytes,
            // `stride` apart, alive while the picture is held.
            let line = unsafe {
                std::slice::from_raw_parts(base.as_ptr().cast::<u8>().add(row * stride), row_bytes)
            };
            copy.extend_from_slice(line);
        }
        planes.push(Plane {
            data: copy,
            stride: row_bytes,
        });
    }

    let mut color = ColorInfo::default();
    if let Some(sequence) = picture.seq_hdr {
        // SAFETY: the header lives as long as the picture and is only read.
        let sequence = unsafe { sequence.as_ref() };
        color.primaries = ColorPrimaries::from_h273(u64::from(sequence.pri));
        color.transfer = TransferFunction::from_h273(u64::from(sequence.trc));
        color.matrix = MatrixCoefficients::from_h273(u64::from(sequence.mtrx));
        color.range = if sequence.color_range != 0 {
            ColorRange::Full
        } else {
            ColorRange::Limited
        };
    }

    Ok(VideoFrame {
        pts: None,
        time_base: Rational::NANOSECOND,
        width,
        height,
        format,
        data: FrameData::Cpu(planes),
        color,
    })
}
