//! Serializes catalog-writing background work (scans, synchronization, restore).

use std::sync::{Mutex, MutexGuard, TryLockError};

static OPERATIONS: Mutex<()> = Mutex::new(());

pub(crate) fn lock() -> Result<MutexGuard<'static, ()>, String> {
    OPERATIONS
        .lock()
        .map_err(|_| "Another catalog operation was interrupted".to_string())
}

/// Takes the operation lock only when no catalog work is running.
pub(crate) fn try_lock() -> Option<MutexGuard<'static, ()>> {
    match OPERATIONS.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(error)) => Some(error.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}
