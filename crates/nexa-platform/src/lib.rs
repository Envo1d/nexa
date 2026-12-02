//! Host services: storage paths and settings, logging, single-instance
//! activation and COM apartment handling.

pub mod config;
pub mod logging;
pub mod single_instance;
#[cfg(windows)]
pub mod windows_com;
