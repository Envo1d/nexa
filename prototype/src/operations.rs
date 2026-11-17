//! Serializes catalog-writing background work (scans, synchronization, restore).

use std::sync::{Mutex, MutexGuard};

static OPERATIONS: Mutex<()> = Mutex::new(());

pub(crate) fn lock() -> Result<MutexGuard<'static, ()>, String> {
    OPERATIONS
        .lock()
        .map_err(|_| "Another catalog operation was interrupted".to_string())
}
