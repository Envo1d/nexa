//! Puts the chosen background on the main window and tells the interface which
//! fills let it through.

use gpui::{App, Window, WindowBackgroundAppearance};
use nexa_appearance::Material;
use nexa_platform::{config::WindowBackground, window_backdrop};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub(crate) fn apply(window: &Window, requested: WindowBackground, cx: &mut App) {
    let unsupported = requested == WindowBackground::Mica && !window_backdrop::mica_supported();
    if unsupported {
        tracing::warn!(
            operation = "window_background",
            "Mica needs a newer Windows; the solid background is used"
        );
    }

    let background = if unsupported {
        WindowBackground::Solid
    } else {
        requested
    };
    let (appearance, material) = match background {
        WindowBackground::Solid => (WindowBackgroundAppearance::Opaque, Material::Solid),
        WindowBackground::Acrylic => (WindowBackgroundAppearance::Blurred, Material::Acrylic),
        WindowBackground::Mica => (WindowBackgroundAppearance::MicaBackdrop, Material::Mica),
    };
    let changed = nexa_appearance::material() != material;

    if changed {
        // GPUI only clears the acrylic effect when the window turns opaque.
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        if let Some(hwnd) = hwnd(window)
            && material != Material::Mica
        {
            window_backdrop::remove_system_backdrop(hwnd);
        }
        window.set_background_appearance(appearance);
        nexa_appearance::set_material(material, cx);

        tracing::info!(
            operation = "window_background",
            material = ?material,
            "Window background applied"
        );
    }

    sync_frame(window);
}

/// Keeps the frame and the material in the light or dark look of the theme.
pub(crate) fn sync_frame(window: &Window) {
    if let Some(hwnd) = hwnd(window) {
        window_backdrop::set_dark_frame(hwnd, !nexa_appearance::selected_is_light());
    }
}

fn hwnd(window: &Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => Some(handle.hwnd.get()),
        _ => {
            tracing::warn!(operation = "window_background", "Window handle unavailable");
            None
        }
    }
}
