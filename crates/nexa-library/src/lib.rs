//! Catalog operations and library services: indexing, disk synchronization,
//! replacement, compression, health, duplicates, metadata, taxonomy, presets and card
//! thumbnails.

pub mod compression;
pub mod disk_sync;
pub mod duplicates;
pub mod health;
pub mod indexing;
pub mod library_metadata;
pub mod media_files;
pub mod metadata_presets;
pub mod replacement;
pub mod taxonomy;
pub mod thumbnails;
