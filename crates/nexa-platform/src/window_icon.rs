//! Native window/taskbar icon that follows the selected theme.
//!
//! GPUI 0.2.2 has no runtime icon API, so the icon handles are built from the
//! embedded `.ico` files and sent to the window with `WM_SETICON`.

use std::{ffi::c_void, sync::Mutex};

use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, GetSystemMetrics, HICON, ICON_BIG, ICON_SMALL, LR_DEFAULTCOLOR,
        SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
    },
};

const DARK_ICO: &[u8] = include_bytes!("../../../assets/icon.ico");
const LIGHT_ICO: &[u8] = include_bytes!("../../../assets/icon-light.ico");

const ICON_DIR_SIZE: usize = 6;
const ICON_ENTRY_SIZE: usize = 16;

/// Handles live for the whole process: [dark big, dark small, light big, light small].
static HANDLES: Mutex<[isize; 4]> = Mutex::new([0; 4]);

/// Sets the big and small icon of the native window. Failures keep the
/// previous icon.
pub fn apply(hwnd: isize, light: bool) {
    let big = handle(light, false);
    let small = handle(light, true);
    let window = HWND(hwnd as *mut c_void);

    for (kind, icon) in [(ICON_BIG, big), (ICON_SMALL, small)] {
        let Some(icon) = icon else {
            continue;
        };

        // SAFETY: `window` belongs to this process and `icon` is a live icon
        // handle that is never destroyed.
        unsafe {
            SendMessageW(
                window,
                WM_SETICON,
                Some(WPARAM(kind as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
    }

    tracing::debug!(light, "Native window icon applied");
}

fn handle(light: bool, small: bool) -> Option<HICON> {
    let slot = usize::from(light) * 2 + usize::from(small);
    let mut cache = HANDLES.lock().unwrap_or_else(|poison| poison.into_inner());

    if cache[slot] != 0 {
        return Some(HICON(cache[slot] as *mut c_void));
    }

    // SAFETY: plain metric queries.
    let size = unsafe { GetSystemMetrics(if small { SM_CXSMICON } else { SM_CXICON }) };
    let ico = if light { LIGHT_ICO } else { DARK_ICO };
    let Some(frame) = nearest_frame(ico, u32::try_from(size).unwrap_or(32)) else {
        tracing::warn!(
            light,
            small,
            "Embedded application icon has no usable frame"
        );

        return None;
    };

    // SAFETY: `frame` is the PNG payload of one `.ico` entry.
    let created =
        unsafe { CreateIconFromResourceEx(frame, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR) };

    match created {
        Ok(icon) => {
            cache[slot] = icon.0 as isize;

            Some(icon)
        }
        Err(error) => {
            tracing::warn!(%error, light, small, "Application icon handle creation failed");

            None
        }
    }
}

/// Image bytes of the frame whose width is the smallest one not below
/// `wanted`, or the largest frame when all are smaller.
fn nearest_frame(ico: &[u8], wanted: u32) -> Option<&[u8]> {
    let count = usize::from(u16::from_le_bytes([*ico.get(4)?, *ico.get(5)?]));
    let mut best: Option<(u32, &[u8])> = None;

    for index in 0..count {
        let start = ICON_DIR_SIZE + index * ICON_ENTRY_SIZE;
        let entry = ico.get(start..start + ICON_ENTRY_SIZE)?;
        let width = if entry[0] == 0 {
            256
        } else {
            u32::from(entry[0])
        };
        let length = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        let image = ico.get(offset..offset.checked_add(length)?)?;

        let better = match best {
            None => true,
            Some((current, _)) => {
                let fits = width >= wanted;
                let current_fits = current >= wanted;

                (fits && (!current_fits || width < current))
                    || (!fits && !current_fits && width > current)
            }
        };

        if better {
            best = Some((width, image));
        }
    }

    best.map(|(_, image)| image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_smallest_frame_that_covers_the_requested_size() {
        let width = |ico: &[u8], wanted| {
            let frame = nearest_frame(ico, wanted).unwrap();
            // PNG IHDR width, big endian.
            u32::from_be_bytes(frame[16..20].try_into().unwrap())
        };

        for ico in [DARK_ICO, LIGHT_ICO] {
            assert_eq!(width(ico, 16), 16);
            assert_eq!(width(ico, 20), 24);
            assert_eq!(width(ico, 32), 32);
            assert_eq!(width(ico, 1000), 256);
        }
    }

    #[test]
    fn rejects_truncated_icon_data() {
        assert!(nearest_frame(&[0, 0, 1, 0], 32).is_none());
    }

    #[test]
    fn dark_and_light_icons_differ() {
        assert_ne!(DARK_ICO, LIGHT_ICO);
    }
}
