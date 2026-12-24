//! The DWM side of the window materials that GPUI does not cover: the Windows
//! build that offers Mica, removing Mica again and the theme of the frame.

use std::{ffi::c_void, sync::OnceLock};

use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{
            DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
        },
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    },
    core::{s, w},
};

/// The first build whose DWM draws a system backdrop (Windows 11 22H2).
const MICA_BUILD: u32 = 22621;

/// `RTL_OSVERSIONINFOW`
#[repr(C)]
struct VersionInfo {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform: u32,
    service_pack: [u16; 128],
}

pub fn mica_supported() -> bool {
    windows_build() >= MICA_BUILD
}

/// Zero when Windows does not tell.
fn windows_build() -> u32 {
    static BUILD: OnceLock<u32> = OnceLock::new();

    *BUILD.get_or_init(|| {
        let build = read_build().unwrap_or(0);
        if build == 0 {
            tracing::warn!("Windows build number unavailable");
        }

        build
    })
}

fn read_build() -> Option<u32> {
    type GetVersion = unsafe extern "system" fn(*mut VersionInfo) -> i32;

    // SAFETY: `ntdll.dll` is loaded into every process and `RtlGetVersion`
    // has the declared signature; it only fills the structure it is given.
    unsafe {
        let module = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let address = GetProcAddress(module, s!("RtlGetVersion"))?;
        let get_version: GetVersion = std::mem::transmute(address);
        let mut info = VersionInfo {
            size: size_of::<VersionInfo>() as u32,
            major: 0,
            minor: 0,
            build: 0,
            platform: 0,
            service_pack: [0; 128],
        };

        (get_version(&mut info) == 0).then_some(info.build)
    }
}

/// Takes Mica off the window; GPUI leaves it there when the background changes.
pub fn remove_system_backdrop(hwnd: isize) {
    if mica_supported() {
        set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &DWMSBT_NONE);
    }
}

/// Draws the frame and the materials for a dark or light theme. GPUI follows
/// the Windows theme, which may differ from the theme of the application.
pub fn set_dark_frame(hwnd: isize, dark: bool) {
    set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &i32::from(dark));
}

fn set_attribute<T>(hwnd: isize, attribute: DWMWINDOWATTRIBUTE, value: &T) {
    // SAFETY: `value` lives across the call and its size is passed with it.
    let result = unsafe {
        DwmSetWindowAttribute(
            HWND(hwnd as *mut c_void),
            attribute,
            std::ptr::from_ref(value).cast(),
            size_of::<T>() as u32,
        )
    };

    if let Err(error) = result {
        tracing::warn!(%error, attribute = attribute.0, "Window attribute not applied");
    }
}
