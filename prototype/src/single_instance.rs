//! Single main-window instance per storage mode, matching the Tauri reference
//! `tauri-plugin-single-instance` behavior: a repeated launch activates the
//! existing main window and exits without opening configuration or the catalog.
//!
//! The first instance owns a mode-scoped named mutex and runs a hidden
//! message-only listener window. A repeated launch finds the listener, grants
//! it foreground rights and asks it to show, restore and focus the main window.
//! The separate `--nexa-update-ui` process never participates.

use crate::config::Mode;

const IDENTIFIER: &str = "com.envo1d.nexanew.gpui";

/// Session-local mutex name; dev and production may run side by side, like
/// the Tauri production host and its unregistered native demo.
pub(crate) fn mutex_name(mode: Mode) -> String {
    format!("Local\\{IDENTIFIER}.{}", mode.label())
}

/// Window class of the first instance's activation listener.
pub(crate) fn listener_class(mode: Mode) -> String {
    format!("{IDENTIFIER}.{}.activation", mode.label())
}

/// Outcome of the startup check.
pub(crate) enum Startup {
    /// This process is the main instance; keep the guard alive until exit.
    Primary(Guard),
    /// Another instance was activated (or owns the mode); exit immediately.
    Secondary,
}

pub(crate) use platform::{Guard, acquire, register_main_window};

#[cfg(windows)]
mod platform {
    use std::{
        ffi::c_void,
        sync::atomic::{AtomicIsize, Ordering},
        time::{Duration, Instant},
    };

    use windows::{
        Win32::{
            Foundation::{
                CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WAIT_ABANDONED, WAIT_EVENT,
                WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM,
            },
            System::{
                LibraryLoader::GetModuleHandleW,
                Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
            },
            UI::WindowsAndMessaging::{
                AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW,
                FindWindowExW, GetMessageW, GetWindowThreadProcessId, HWND_MESSAGE, IsIconic, MSG,
                RegisterClassW, SMTO_ABORTIFHUNG, SMTO_BLOCK, SW_RESTORE, SW_SHOW,
                SendMessageTimeoutW, SetForegroundWindow, ShowWindowAsync, TranslateMessage,
                WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WNDCLASSW,
            },
        },
        core::{HSTRING, PCWSTR},
    };

    use super::{Mode, Startup, listener_class, mutex_name};

    /// Private message asking the listener to activate the main window.
    const ACTIVATE_MESSAGE: u32 = WM_APP + 0x4E;
    /// How long a repeated launch waits for the owner to answer or exit. The
    /// updater restarts Nexa only after Velopack observed the old PID exit,
    /// so the mutex is normally free; the wait covers slow shutdowns.
    const OWNER_TIMEOUT: Duration = Duration::from_secs(5);
    const POLL_INTERVAL_MS: u32 = 250;
    const SEND_TIMEOUT_MS: u32 = 2_000;

    static MAIN_WINDOW: AtomicIsize = AtomicIsize::new(0);

    /// Owns the mode mutex for the process lifetime.
    pub(crate) struct Guard {
        mutex: Option<HANDLE>,
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            if let Some(mutex) = self.mutex.take() {
                // SAFETY: the handle was created by `acquire` and is owned by
                // the main thread, which also drops the guard.
                unsafe {
                    let _ = ReleaseMutex(mutex);
                    let _ = CloseHandle(mutex);
                }
            }
        }
    }

    /// Records the main window so a repeated launch can activate it.
    pub(crate) fn register_main_window(hwnd: isize) {
        MAIN_WINDOW.store(hwnd, Ordering::SeqCst);
    }

    pub(crate) fn acquire(mode: Mode) -> Startup {
        let _span = tracing::info_span!("single_instance", mode = mode.label()).entered();
        let name = HSTRING::from(mutex_name(mode));
        let class = HSTRING::from(listener_class(mode));

        // SAFETY: the name is a valid NUL-terminated wide string for the call.
        let mutex = match unsafe { CreateMutexW(None, false, &name) } {
            Ok(mutex) => mutex,
            Err(error) => {
                tracing::warn!(%error, "Single-instance mutex unavailable; continuing without it");

                return Startup::Primary(Guard { mutex: None });
            }
        };

        let deadline = Instant::now() + OWNER_TIMEOUT;
        let mut timeout = 0;

        loop {
            // SAFETY: `mutex` is a live handle owned by this function.
            let wait = unsafe { WaitForSingleObject(mutex, timeout) };

            if owns(wait) {
                if wait == WAIT_ABANDONED {
                    tracing::warn!("Previous instance ended without releasing its lock");
                }
                start_listener(class);
                tracing::debug!("Single-instance lock acquired");

                return Startup::Primary(Guard { mutex: Some(mutex) });
            }

            if wait != WAIT_TIMEOUT {
                tracing::warn!("Single-instance lock could not be checked; continuing without it");
                // SAFETY: the handle is not used after closing.
                unsafe {
                    let _ = CloseHandle(mutex);
                }

                return Startup::Primary(Guard { mutex: None });
            }

            if activate_existing(&class) {
                tracing::info!("Repeated launch handed to the running instance");
                // SAFETY: the handle is not used after closing.
                unsafe {
                    let _ = CloseHandle(mutex);
                }

                return Startup::Secondary;
            }

            if Instant::now() >= deadline {
                tracing::warn!(
                    "Running instance did not answer the repeated launch; exiting without opening the catalog"
                );
                // SAFETY: the handle is not used after closing.
                unsafe {
                    let _ = CloseHandle(mutex);
                }

                return Startup::Secondary;
            }

            // Wait for the owner to exit (updater restart) or create its listener.
            timeout = POLL_INTERVAL_MS;
        }
    }

    fn owns(wait: WAIT_EVENT) -> bool {
        wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED
    }

    /// Asks the first instance's listener to activate its main window.
    fn activate_existing(class: &HSTRING) -> bool {
        // SAFETY: the class name lives through the call; message-only windows
        // are searched under `HWND_MESSAGE`.
        let Ok(listener) =
            (unsafe { FindWindowExW(Some(HWND_MESSAGE), None, class, PCWSTR::null()) })
        else {
            return false;
        };

        let mut process = 0;
        // SAFETY: `listener` is a window handle and `process` outlives the call.
        unsafe { GetWindowThreadProcessId(listener, Some(&mut process)) };

        // A launching process normally holds foreground rights; pass them on
        // so the existing window may come to the front.
        if process != 0
            && let Err(error) = unsafe { AllowSetForegroundWindow(process) }
        {
            tracing::debug!(%error, "Foreground rights could not be granted");
        }

        let mut result = 0usize;
        // SAFETY: plain message without pointers; bounded by the timeout.
        let sent = unsafe {
            SendMessageTimeoutW(
                listener,
                ACTIVATE_MESSAGE,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                SEND_TIMEOUT_MS,
                Some(&mut result),
            )
        };

        sent.0 != 0
    }

    fn start_listener(class: HSTRING) {
        let spawned = std::thread::Builder::new()
            .name("single-instance".into())
            .spawn(move || run_listener(&class));

        if let Err(error) = spawned {
            tracing::warn!(%error, "Repeated-launch listener could not start");
        }
    }

    fn run_listener(class: &HSTRING) {
        // SAFETY: standard message-only window creation on this thread; the
        // class name and procedure outlive the window, which lives until exit.
        unsafe {
            let instance = match GetModuleHandleW(None) {
                Ok(instance) => instance,
                Err(error) => {
                    tracing::warn!(%error, "Repeated-launch listener unavailable");

                    return;
                }
            };
            let window_class = WNDCLASSW {
                lpfnWndProc: Some(listener_proc),
                hInstance: instance.into(),
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            };

            if RegisterClassW(&window_class) == 0 {
                tracing::warn!("Repeated-launch listener class could not be registered");

                return;
            }

            if let Err(error) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance.into()),
                None,
            ) {
                tracing::warn!(%error, "Repeated-launch listener window could not be created");

                return;
            }

            let mut message = MSG::default();

            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    unsafe extern "system" fn listener_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == ACTIVATE_MESSAGE {
            activate_main_window();

            return LRESULT(1);
        }

        // SAFETY: default processing for every other message.
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    }

    fn activate_main_window() {
        let _span = tracing::info_span!("activate_existing_instance").entered();

        tracing::info!("Repeated launch detected");

        let raw = MAIN_WINDOW.load(Ordering::SeqCst);

        if raw == 0 {
            // Two launches raced: this instance is still opening its window,
            // which appears in front on its own.
            tracing::info!("Main window still opening; repeated launch needs no activation");

            return;
        }

        let hwnd = HWND(raw as *mut c_void);
        // SAFETY: the HWND was registered by the main thread; the async show
        // avoids blocking on the GPUI thread.
        let minimized = unsafe { IsIconic(hwnd) }.as_bool();
        let command = if minimized { SW_RESTORE } else { SW_SHOW };
        let shown = unsafe { ShowWindowAsync(hwnd, command) }.as_bool();
        let focused = unsafe { SetForegroundWindow(hwnd) }.as_bool();

        tracing::debug!(minimized, shown, "Window activation step completed");

        if !focused {
            tracing::warn!(operation = "focus", "Could not activate the main window");
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{Mode, Startup};

    pub(crate) struct Guard;

    pub(crate) fn register_main_window(_hwnd: isize) {}

    pub(crate) fn acquire(_mode: Mode) -> Startup {
        Startup::Primary(Guard)
    }
}

#[cfg(test)]
mod tests {
    use super::{Mode, listener_class, mutex_name};

    #[test]
    fn lock_names_are_scoped_per_mode() {
        assert_eq!(mutex_name(Mode::Dev), "Local\\com.envo1d.nexanew.gpui.dev");
        assert_eq!(
            mutex_name(Mode::Production),
            "Local\\com.envo1d.nexanew.gpui.production"
        );
        assert_ne!(listener_class(Mode::Dev), listener_class(Mode::Production));
        assert!(!listener_class(Mode::Production).contains('\\'));
    }
}
