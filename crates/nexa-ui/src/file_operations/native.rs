use std::path::Path;

/// Runs Shell work on a fresh thread that can enter a single-threaded
/// apartment. GPUI's background workers are already multithreaded, where
/// `CoInitializeEx` returns `RPC_E_CHANGED_MODE`.
fn on_shell_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    std::thread::Builder::new()
        .name("nexa-shell-action".into())
        .spawn(work)
        .map_err(|_| "Cannot start the Windows Shell thread")?
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

pub(super) fn open(path: &Path, reveal: bool) -> Result<(), String> {
    let path = path.to_path_buf();

    on_shell_thread(move || open_in_apartment(&path, reveal))
}

fn open_in_apartment(path: &Path, reveal: bool) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::UI::{
            Shell::{SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
        core::PCWSTR,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    if wide[..wide.len() - 1].contains(&0) {
        return Err("Invalid file path".into());
    }
    let _apartment = nexa_platform::windows_com::Apartment::initialize()
        .map_err(|_| "Cannot initialize Windows Shell")?;

    // SAFETY: The NUL-terminated path and PIDL remain valid through each Shell call.
    unsafe {
        if reveal {
            let mut item = std::ptr::null_mut();
            SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut item, 0, None)
                .map_err(|_| "Cannot locate the file in Explorer")?;
            let result = SHOpenFolderAndSelectItems(item, None, 0);
            windows::Win32::System::Com::CoTaskMemFree(Some(item.cast()));
            result.map_err(|_| "Cannot reveal the file".into())
        } else {
            let result = ShellExecuteW(
                None,
                windows::core::w!("open"),
                PCWSTR(wide.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            );
            if result.0 as isize <= 32 {
                Err("Windows could not open the file".into())
            } else {
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

    use super::on_shell_thread;

    #[test]
    fn shell_work_enters_an_apartment_from_a_multithreaded_caller() {
        std::thread::spawn(|| {
            // SAFETY: balanced below on this same thread.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                .ok()
                .unwrap();

            let result = on_shell_thread(|| {
                nexa_platform::windows_com::Apartment::initialize()
                    .map(drop)
                    .map_err(|error| error.to_string())
            });

            unsafe { CoUninitialize() };
            assert_eq!(result, Ok(()));
        })
        .join()
        .unwrap();
    }
}
