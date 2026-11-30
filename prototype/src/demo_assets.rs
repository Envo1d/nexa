//! Demo preview images embedded in the executable.
//!
//! The demo catalog, thumbnails and viewer work with file paths, so the
//! embedded images are written once per version into a per-user temporary
//! directory and the demo records point there. An installed executable needs
//! no source tree, and nothing is written to the application storage.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const PREVIEWS: [&[u8]; 12] = [
    include_bytes!("../assets/previews/scene-0.webp"),
    include_bytes!("../assets/previews/scene-1.webp"),
    include_bytes!("../assets/previews/scene-2.webp"),
    include_bytes!("../assets/previews/scene-3.webp"),
    include_bytes!("../assets/previews/scene-4.webp"),
    include_bytes!("../assets/previews/scene-5.webp"),
    include_bytes!("../assets/previews/scene-6.webp"),
    include_bytes!("../assets/previews/scene-7.webp"),
    include_bytes!("../assets/previews/scene-8.webp"),
    include_bytes!("../assets/previews/scene-9.webp"),
    include_bytes!("../assets/previews/scene-10.webp"),
    include_bytes!("../assets/previews/scene-11.webp"),
];

pub(crate) const PREVIEW_COUNT: usize = PREVIEWS.len();

static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();

/// Directory holding `scene-N.webp`, materialized on first use.
pub(crate) fn preview_directory() -> &'static Path {
    DIRECTORY.get_or_init(|| {
        let directory =
            std::env::temp_dir().join(format!("nexa-demo-previews-{}", env!("CARGO_PKG_VERSION")));

        match materialize(&directory) {
            Ok(written) => tracing::debug!(written, "Demo previews ready"),
            Err(error) => tracing::warn!(
                %error,
                "Demo previews could not be prepared; demo cards show as unavailable"
            ),
        }

        directory
    })
}

pub(crate) fn preview_path(index: usize) -> PathBuf {
    preview_directory().join(file_name(index % PREVIEW_COUNT))
}

fn file_name(index: usize) -> String {
    format!("scene-{index}.webp")
}

/// Writes every missing or different preview atomically; returns how many
/// files were written.
fn materialize(directory: &Path) -> std::io::Result<usize> {
    fs::create_dir_all(directory)?;

    let mut written = 0;

    for (index, bytes) in PREVIEWS.iter().enumerate() {
        let path = directory.join(file_name(index));
        let current = fs::read(&path).ok();

        if current.as_deref() == Some(*bytes) {
            continue;
        }

        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(bytes)?;
        file.persist(&path).map_err(|error| error.error)?;
        written += 1;
    }

    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::{PREVIEW_COUNT, PREVIEWS, materialize, preview_path};

    #[test]
    fn materializes_identical_embedded_previews_once() {
        let directory = tempfile::tempdir().unwrap();

        assert_eq!(materialize(directory.path()).unwrap(), PREVIEW_COUNT);
        assert_eq!(materialize(directory.path()).unwrap(), 0);

        std::fs::write(directory.path().join("scene-3.webp"), b"stale").unwrap();
        assert_eq!(materialize(directory.path()).unwrap(), 1);

        for (index, bytes) in PREVIEWS.iter().enumerate() {
            let path = directory.path().join(format!("scene-{index}.webp"));
            assert_eq!(std::fs::read(path).unwrap(), *bytes);
        }
    }

    #[test]
    fn preview_paths_cycle_through_decodable_webp_files() {
        let first = preview_path(0);

        assert_eq!(preview_path(PREVIEW_COUNT), first);
        assert!(image::open(&first).is_ok());
        assert!(image::open(preview_path(11)).is_ok());
    }
}
