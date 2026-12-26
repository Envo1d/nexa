//! Lowers the CPU, memory and I/O priority of the calling thread while it does
//! work the user is not waiting for.

use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};

/// The thread stays in Windows background mode until this value is dropped.
///
/// Do not hold a lock that other threads need across it: they would wait at
/// background priority.
pub struct BackgroundPriority {
    entered: bool,
    /// The mode belongs to the thread that entered it.
    _not_send: std::marker::PhantomData<*const ()>,
}

impl BackgroundPriority {
    pub fn enter() -> Self {
        // SAFETY: the pseudo handle of the current thread is always valid.
        let result = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };

        if let Err(error) = &result {
            tracing::debug!(reason = %error, "Background thread priority unavailable");
        }

        Self {
            entered: result.is_ok(),
            _not_send: std::marker::PhantomData,
        }
    }
}

impl Drop for BackgroundPriority {
    fn drop(&mut self) {
        if !self.entered {
            return;
        }

        // SAFETY: the same thread entered background mode; the value is not Send.
        if let Err(error) =
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) }
        {
            tracing::debug!(reason = %error, "Background thread priority could not be left");
        }
    }
}
