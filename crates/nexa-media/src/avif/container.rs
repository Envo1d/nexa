//! The few container properties `avif-parse` does not expose.

use engine_core::{ColorInfo, ColorPrimaries, ColorRange, MatrixCoefficients, TransferFunction};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Transform {
    /// Anticlockwise quarter turns.
    Rotate(u8),
    /// 0 swaps top and bottom, 1 swaps left and right.
    Mirror(u8),
}

#[derive(Debug, Default)]
pub(super) struct Properties {
    /// In the order the file asks for them to be applied.
    pub(super) transforms: Vec<Transform>,
    pub(super) color: Option<ColorInfo>,
}

/// Properties of the primary item. A malformed box ends the search: the
/// picture is then shown untransformed, and `avif-parse` judges the file.
pub(super) fn properties(file: &[u8]) -> Properties {
    find_properties(file).unwrap_or_default()
}

/// `avif-parse` requires the major brand `avif`; files that only list it as a
/// compatible brand (`mif1`, animations) are still readable.
pub(super) fn prefer_avif_brand(file: &mut [u8]) {
    let Some(("ftyp", body, _)) = next_box(file).map(|found| (found.0, found.1, found.2)) else {
        return;
    };
    let compatible = body
        .get(8..)
        .is_some_and(|brands| brands.as_chunks::<4>().0.contains(b"avif"));

    if compatible && let Some(major) = file.get_mut(8..12) {
        major.copy_from_slice(b"avif");
    }
}

/// The first box of `data` as its type, its body and the bytes after it.
fn next_box(data: &[u8]) -> Option<(&str, &[u8], &[u8])> {
    let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?);
    let kind = std::str::from_utf8(data.get(4..8)?).unwrap_or("");

    let (start, end) = match size {
        0 => (8, data.len()),
        1 => {
            let large = u64::from_be_bytes(data.get(8..16)?.try_into().ok()?);
            (16, usize::try_from(large).ok()?)
        }
        size => (8, size as usize),
    };

    Some((kind, data.get(start..end)?, data.get(end..)?))
}

fn child<'a>(mut data: &'a [u8], wanted: &str) -> Option<&'a [u8]> {
    while let Some((kind, body, rest)) = next_box(data) {
        if kind == wanted {
            return Some(body);
        }
        data = rest;
    }

    None
}

/// A big-endian integer of `length` bytes taken from the front of `data`.
fn take(data: &mut &[u8], length: usize) -> Option<u32> {
    let (head, rest) = data.split_at_checked(length)?;
    *data = rest;

    Some(
        head.iter()
            .fold(0, |value, &byte| (value << 8) | u32::from(byte)),
    )
}

fn find_properties(file: &[u8]) -> Option<Properties> {
    // `meta` and `pitm` are full boxes: a version byte and 24 flag bits.
    let meta = child(file, "meta")?.get(4..)?;

    let mut pitm = child(meta, "pitm")?;
    let version = take(&mut pitm, 4)? >> 24;
    let primary = take(&mut pitm, if version == 0 { 2 } else { 4 })?;

    let iprp = child(meta, "iprp")?;
    let mut list = child(iprp, "ipco")?;
    let mut boxes = Vec::new();
    while let Some((kind, body, rest)) = next_box(list) {
        boxes.push((kind, body));
        list = rest;
    }

    let mut ipma = child(iprp, "ipma")?;
    let header = take(&mut ipma, 4)?;
    let id_length = if header >> 24 == 0 { 2 } else { 4 };
    let index_length = if header & 1 == 0 { 1 } else { 2 };

    let mut properties = Properties::default();
    for _ in 0..take(&mut ipma, 4)? {
        let item = take(&mut ipma, id_length)?;

        for _ in 0..take(&mut ipma, 1)? {
            // The top bit marks an essential property.
            let index = take(&mut ipma, index_length)? & ((1 << (index_length * 8 - 1)) - 1);
            if item != primary {
                continue;
            }

            let found = (index as usize)
                .checked_sub(1)
                .and_then(|index| boxes.get(index));
            match found {
                Some(&("irot", [angle, ..])) => {
                    properties.transforms.push(Transform::Rotate(angle & 3));
                }
                Some(&("imir", [axis, ..])) => {
                    properties.transforms.push(Transform::Mirror(axis & 1));
                }
                Some(&("colr", body)) => {
                    if let Some(color) = nclx(body) {
                        properties.color = Some(color);
                    }
                }
                _ => {}
            }
        }
    }

    Some(properties)
}

fn nclx(body: &[u8]) -> Option<ColorInfo> {
    let mut rest = body.strip_prefix(b"nclx")?;

    let primaries = take(&mut rest, 2)?;
    let transfer = take(&mut rest, 2)?;
    let matrix = take(&mut rest, 2)?;
    let full_range = take(&mut rest, 1)? & 0x80 != 0;

    Some(ColorInfo {
        primaries: ColorPrimaries::from_h273(u64::from(primaries)),
        transfer: TransferFunction::from_h273(u64::from(transfer)),
        matrix: MatrixCoefficients::from_h273(u64::from(matrix)),
        range: if full_range {
            ColorRange::Full
        } else {
            ColorRange::Limited
        },
        ..ColorInfo::default()
    })
}
