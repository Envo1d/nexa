//! Main window size/position persistence, matching the Tauri reference
//! `tauri-plugin-window-state` (`SIZE | POSITION`) for the GPUI host.
//!
//! Geometry is stored in GPUI logical pixels together with the display it was
//! on. GPUI expresses a window's logical coordinates with the scale factor of
//! its current display, so restoring onto that same display keeps the
//! physical placement exact under any DPI. A saved state is saved on main
//! window close/quit and before the updater restart, and is restored only when
//! it still lands on a connected display; otherwise the centered default is used.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

use gpui::{App, Bounds, DisplayId, Pixels, Window, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

pub(crate) const DEFAULT_WIDTH: f32 = 1680.0;
pub(crate) const DEFAULT_HEIGHT: f32 = 1000.0;
pub(crate) const MIN_WIDTH: f32 = 960.0;
pub(crate) const MIN_HEIGHT: f32 = 600.0;

/// Persisted geometry of the main window in logical pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WindowState {
    /// Stable GPUI display identifier the window was on.
    #[serde(default)]
    pub(crate) display: Option<String>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    #[serde(default)]
    pub(crate) maximized: bool,
}

impl WindowState {
    fn bounds(&self) -> Option<Bounds<Pixels>> {
        let values = [self.x, self.y, self.width, self.height];
        let usable =
            values.iter().all(|value| value.is_finite()) && self.width > 0.0 && self.height > 0.0;

        usable.then(|| {
            Bounds::new(
                point(px(self.x), px(self.y)),
                size(px(self.width), px(self.height)),
            )
        })
    }
}

/// Picks the display for a saved state and clamps the bounds into it.
///
/// `displays` pairs each display's stable identifier with its logical bounds.
/// Returns the chosen display index and the clamped bounds, or `None` when the
/// state is invalid or no connected display can host it.
pub(crate) fn placement(
    state: &WindowState,
    displays: &[(Option<String>, Bounds<Pixels>)],
) -> Option<(usize, Bounds<Pixels>)> {
    let saved = state.bounds()?;
    let by_identifier = state.display.as_deref().and_then(|identifier| {
        displays
            .iter()
            .position(|(display, _)| display.as_deref() == Some(identifier))
    });
    let index = by_identifier.or_else(|| {
        displays
            .iter()
            .position(|(_, area)| area.contains(&saved.center()))
    })?;

    Some((index, clamp(saved, displays[index].1)))
}

/// Keeps the window at least the minimum size, no larger than the display and
/// fully inside it.
fn clamp(saved: Bounds<Pixels>, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let area_x = f32::from(area.origin.x);
    let area_y = f32::from(area.origin.y);
    let area_width = f32::from(area.size.width);
    let area_height = f32::from(area.size.height);
    let width = f32::from(saved.size.width).max(MIN_WIDTH).min(area_width);
    let height = f32::from(saved.size.height)
        .max(MIN_HEIGHT)
        .min(area_height);
    let x = f32::from(saved.origin.x).clamp(area_x, area_x + area_width - width);
    let y = f32::from(saved.origin.y).clamp(area_y, area_y + area_height - height);

    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

/// Converts the live window bounds into a persistable state. Fullscreen keeps
/// its restore bounds, matching the reference which stores only size/position.
pub(crate) fn state_from(bounds: WindowBounds, display: Option<String>) -> WindowState {
    let (bounds, maximized) = match bounds {
        WindowBounds::Windowed(bounds) | WindowBounds::Fullscreen(bounds) => (bounds, false),
        WindowBounds::Maximized(bounds) => (bounds, true),
    };

    WindowState {
        display,
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
        maximized,
    }
}

pub(crate) fn default_bounds(cx: &App) -> WindowBounds {
    WindowBounds::Windowed(Bounds::centered(
        None,
        size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)),
        cx,
    ))
}

/// Startup geometry: the saved state when it still fits a display, otherwise
/// the centered default. `path` is `None` for sessions without storage.
pub(crate) fn initial_bounds(path: Option<&Path>, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let Some(path) = path else {
        return (default_bounds(cx), None);
    };
    let _span = tracing::info_span!("restore_window_state", window = "main").entered();

    tracing::info!("Restoring saved window position and size");

    let Some(state) = read(path) else {
        return (default_bounds(cx), None);
    };
    let displays = cx.displays();
    let areas: Vec<_> = displays
        .iter()
        .map(|display| {
            let identifier = display.uuid().ok().map(|uuid| uuid.to_string());

            (identifier, display.bounds())
        })
        .collect();

    match placement(&state, &areas) {
        Some((index, bounds)) => {
            tracing::info!(
                maximized = state.maximized,
                "Window geometry initialized from saved state"
            );

            let bounds = if state.maximized {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            };

            (bounds, Some(displays[index].id()))
        }
        None => {
            tracing::info!("Saved window geometry is off-screen; centered default used");

            (default_bounds(cx), None)
        }
    }
}

fn read(path: &Path) -> Option<WindowState> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            tracing::debug!("No saved window geometry; centered default used");

            return None;
        }
        Err(error) => {
            tracing::warn!(%error, "Saved window geometry could not be read; centered default used");

            return None;
        }
    };

    match serde_json::from_slice(&bytes) {
        Ok(state) => Some(state),
        Err(error) => {
            tracing::warn!(%error, "Saved window geometry is invalid; centered default used");

            None
        }
    }
}

fn write(path: &Path, state: &WindowState) -> Result<(), String> {
    let parent = path.parent().ok_or("Invalid window state path")?;
    fs::create_dir_all(parent).map_err(|error| format!("Cannot create directory: {error}"))?;

    let mut file = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Cannot create temporary file: {error}"))?;
    let json = serde_json::to_vec_pretty(state).map_err(|error| error.to_string())?;

    file.write_all(&json)
        .map_err(|error| format!("Cannot write window state: {error}"))?;
    file.as_file()
        .sync_all()
        .map_err(|error| format!("Cannot flush window state: {error}"))?;
    file.persist(path)
        .map_err(|error| format!("Cannot commit window state: {error}"))?;

    Ok(())
}

struct Tracker {
    path: PathBuf,
    latest: Option<WindowState>,
    saved: Option<WindowState>,
}

static TRACKER: Mutex<Option<Tracker>> = Mutex::new(None);

/// Enables persistence for this process; not called for `--demo`.
pub(crate) fn enable(path: PathBuf) {
    if let Ok(mut tracker) = TRACKER.lock() {
        *tracker = Some(Tracker {
            path,
            latest: None,
            saved: None,
        });
    }
}

/// Records the main window's current geometry. Minimized windows keep the
/// previous record so the maximized flag survives closing from the taskbar.
pub(crate) fn observe(window: &Window, cx: &App) {
    if minimized(window) {
        return;
    }

    let display = window
        .display(cx)
        .and_then(|display| display.uuid().ok())
        .map(|uuid| uuid.to_string());
    let state = state_from(window.window_bounds(), display);

    if let Ok(mut tracker) = TRACKER.lock()
        && let Some(tracker) = tracker.as_mut()
    {
        tracker.latest = Some(state);
    }
}

/// Writes the latest geometry when it changed since the last save.
pub(crate) fn save() {
    let Ok(mut tracker) = TRACKER.lock() else {
        return;
    };
    let Some(tracker) = tracker.as_mut() else {
        return;
    };
    let Some(latest) = tracker.latest.clone() else {
        return;
    };

    if tracker.saved.as_ref() == Some(&latest) {
        return;
    }

    let _span = tracing::info_span!("save_window_state", window = "main").entered();

    tracing::info!("Saving window position and size");

    match write(&tracker.path, &latest) {
        Ok(()) => {
            tracing::info!("Window position and size saved");
            tracker.saved = Some(latest);
        }
        Err(error) => tracing::warn!(
            %error,
            "Window state could not be saved; previous geometry may be restored next launch"
        ),
    }
}

#[cfg(windows)]
fn minimized(window: &Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsIconic};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return false;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return false;
    };

    // SAFETY: the HWND belongs to the live GPUI window on this thread.
    unsafe { IsIconic(HWND(handle.hwnd.get() as *mut std::ffi::c_void)) }.as_bool()
}

#[cfg(not(windows))]
fn minimized(_window: &Window) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use gpui::{Bounds, Pixels, WindowBounds, point, px, size};

    use super::{WindowState, placement, read, state_from, write};

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    fn state(display: Option<&str>, x: f32, y: f32, width: f32, height: f32) -> WindowState {
        WindowState {
            display: display.map(str::to_owned),
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    fn displays() -> Vec<(Option<String>, Bounds<Pixels>)> {
        vec![
            (Some("primary".into()), area(0.0, 0.0, 1920.0, 1080.0)),
            (Some("right".into()), area(1920.0, 0.0, 1280.0, 720.0)),
        ]
    }

    #[test]
    fn restores_on_the_saved_display_unchanged_when_it_fits() {
        let saved = state(Some("right"), 2000.0, 50.0, 1000.0, 600.0);

        let (index, bounds) = placement(&saved, &displays()).unwrap();

        assert_eq!(index, 1);
        assert_eq!(bounds, area(2000.0, 50.0, 1000.0, 600.0));
    }

    #[test]
    fn clamps_size_and_position_into_the_display() {
        let saved = state(Some("right"), 2900.0, -40.0, 2000.0, 400.0);

        let (_, bounds) = placement(&saved, &displays()).unwrap();

        // Width shrinks to the display, height grows to the minimum and the
        // window is pulled fully on-screen.
        assert_eq!(bounds, area(1920.0, 0.0, 1280.0, 600.0));
    }

    #[test]
    fn falls_back_to_the_display_containing_the_center() {
        let saved = state(Some("disconnected"), 100.0, 100.0, 1200.0, 800.0);

        let (index, bounds) = placement(&saved, &displays()).unwrap();

        assert_eq!(index, 0);
        assert_eq!(bounds, area(100.0, 100.0, 1200.0, 800.0));
    }

    #[test]
    fn rejects_off_screen_or_invalid_geometry() {
        let off_screen = state(Some("disconnected"), -5000.0, -5000.0, 1200.0, 800.0);
        let invalid = state(Some("primary"), f32::NAN, 0.0, 1200.0, 800.0);
        let empty = state(Some("primary"), 0.0, 0.0, 0.0, 800.0);

        assert!(placement(&off_screen, &displays()).is_none());
        assert!(placement(&invalid, &displays()).is_none());
        assert!(placement(&empty, &displays()).is_none());
        assert!(placement(&state(None, 0.0, 0.0, 1200.0, 800.0), &[]).is_none());
    }

    #[test]
    fn records_maximized_and_fullscreen_restore_bounds() {
        let bounds = area(10.0, 20.0, 1300.0, 900.0);

        let maximized = state_from(WindowBounds::Maximized(bounds), Some("primary".into()));
        let fullscreen = state_from(WindowBounds::Fullscreen(bounds), None);

        assert!(maximized.maximized);
        assert_eq!((maximized.x, maximized.width), (10.0, 1300.0));
        assert!(!fullscreen.maximized);
        assert_eq!(fullscreen.height, 900.0);
    }

    #[test]
    fn round_trips_through_an_atomic_file_and_ignores_invalid_json() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested").join("window-state.json");
        let mut saved = state(Some("primary"), 40.0, 60.0, 1400.0, 900.0);
        saved.maximized = true;

        write(&path, &saved).unwrap();
        assert_eq!(read(&path), Some(saved));

        std::fs::write(&path, b"{ not json").unwrap();
        assert_eq!(read(&path), None);
        assert_eq!(read(&directory.path().join("missing.json")), None);
    }

    #[test]
    fn missing_optional_fields_use_defaults() {
        let parsed: WindowState =
            serde_json::from_str(r#"{"x":1,"y":2,"width":1000,"height":700}"#).unwrap();

        assert_eq!(parsed, state(None, 1.0, 2.0, 1000.0, 700.0));
    }
}
