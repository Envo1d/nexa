//! Host services: storage paths and settings, logging, single-instance
//! activation, the theme-aware window icon, COM apartment handling and
//! background thread priority.

#[cfg(windows)]
pub mod background_priority;
pub mod config;
pub mod logging;
pub mod single_instance;
pub mod window_backdrop;
pub mod window_icon;
#[cfg(windows)]
pub mod windows_com;
