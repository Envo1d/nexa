use std::{cell::Cell, path::PathBuf};

use super::*;

fn solid(_: &Path, size: u32) -> Result<image::RgbImage, ThumbnailError> {
    Ok(image::RgbImage::from_pixel(
        size.min(32),
        size.min(16),
        image::Rgb([200, 40, 90]),
    ))
}

fn source(path: PathBuf) -> PreviewSource {
    PreviewSource {
        path,
        revision: "1".into(),
    }
}

fn sources(directory: &Path, count: usize) -> Vec<PreviewSource> {
    (0..count)
        .map(|index| {
            let path = directory.join(format!("{index}.bin"));
            std::fs::write(&path, b"source").unwrap();
            source(path)
        })
        .collect()
}

fn outcome(
    cache: &PreviewCache,
    sources: &[PreviewSource],
    max_bytes: u64,
    control: &Control,
) -> (Outcome, Progress) {
    outcome_with(cache, sources, max_bytes, control, solid)
}

fn outcome_with(
    cache: &PreviewCache,
    sources: &[PreviewSource],
    max_bytes: u64,
    control: &Control,
    provider: impl Fn(&Path, u32) -> Result<image::RgbImage, ThumbnailError>,
) -> (Outcome, Progress) {
    let mut finished = None;

    run(
        cache,
        sources,
        max_bytes,
        control,
        || false,
        provider,
        |update| {
            if let Update::Finished(outcome, progress) = update {
                finished = Some((outcome, progress));
            }
        },
    );

    finished.expect("a finished update")
}

#[test]
fn prepares_only_the_thumbnails_that_are_missing() {
    let temporary = tempfile::tempdir().unwrap();
    let cache = PreviewCache::new(temporary.path().join("cache"));
    let mut files = sources(temporary.path(), 3);
    cache
        .load_with(&files[0].path, PREVIEW_EDGE, solid)
        .unwrap();
    files.push(source(temporary.path().join("missing.bin")));

    let (result, progress) = outcome(&cache, &files, 1 << 20, &Control::new());

    assert_eq!(result, Outcome::Completed);
    assert_eq!(
        progress,
        Progress {
            done: 4,
            total: 4,
            generated: 2,
            failed: 1,
        }
    );
    assert_eq!(cache.usage().unwrap().entries, 3);
}

#[test]
fn stops_before_the_cache_limit_instead_of_evicting() {
    let temporary = tempfile::tempdir().unwrap();
    let cache = PreviewCache::new(temporary.path().join("cache"));
    let files = sources(temporary.path(), 8);
    cache
        .load_with(&files[0].path, PREVIEW_EDGE, solid)
        .unwrap();
    let entry = cache.usage().unwrap().bytes;
    let limit = entry * 4;

    let (result, progress) = outcome(&cache, &files, limit, &Control::new());

    assert_eq!(result, Outcome::CacheFull { announce: true });
    assert!(progress.done < files.len());
    assert!(cache.usage().unwrap().bytes <= limit);

    // The same full cache is announced once, another limit again.
    let (result, _) = outcome(&cache, &files, limit, &Control::new());
    assert_eq!(result, Outcome::CacheFull { announce: false });

    let (result, _) = outcome(&cache, &files, limit - 1, &Control::new());
    assert_eq!(result, Outcome::CacheFull { announce: true });
}

#[test]
fn settled_sources_are_not_read_again() {
    let temporary = tempfile::tempdir().unwrap();
    let cache = PreviewCache::new(temporary.path().join("cache"));
    let files = sources(temporary.path(), 3);
    outcome(&cache, &files, 1 << 20, &Control::new());
    // Reading any of them would now be counted as a failure.
    for file in &files {
        std::fs::remove_file(&file.path).unwrap();
    }

    let (result, progress) = outcome(&cache, &files, 1 << 20, &Control::new());

    assert_eq!(result, Outcome::Completed);
    assert_eq!(
        (progress.done, progress.generated, progress.failed),
        (3, 0, 0)
    );
}

#[test]
fn a_new_revision_or_a_removed_entry_is_prepared_again() {
    let temporary = tempfile::tempdir().unwrap();
    let cache = PreviewCache::new(temporary.path().join("cache"));
    let mut files = sources(temporary.path(), 3);
    outcome(&cache, &files, 1 << 20, &Control::new());

    std::fs::write(&files[0].path, b"changed source").unwrap();
    files[0].revision = "2".into();
    let entry = cache.entry(&files[1].path, PREVIEW_EDGE).unwrap();
    std::fs::remove_file(temporary.path().join("cache").join(entry.name)).unwrap();
    let (_, progress) = outcome(&cache, &files, 1 << 20, &Control::new());

    assert_eq!(progress.generated, 2);
}

#[test]
fn a_failed_file_is_retried_after_it_changes_or_the_cache_is_cleared() {
    let temporary = tempfile::tempdir().unwrap();
    let cache = PreviewCache::new(temporary.path().join("cache"));
    let mut files = sources(temporary.path(), 1);
    let calls = Cell::new(0);
    let broken = |_: &Path, _: u32| {
        calls.set(calls.get() + 1);
        Err(ThumbnailError::NotAFile)
    };
    let pass = |files: &[PreviewSource]| {
        outcome_with(&cache, files, 1 << 20, &Control::new(), broken);
        calls.get()
    };

    assert_eq!(pass(&files), 1);
    assert_eq!(pass(&files), 1);

    files[0].revision = "2".into();
    assert_eq!(pass(&files), 2);

    cache.clear().unwrap();
    assert_eq!(pass(&files), 3);
}

#[test]
fn cancellation_stops_before_the_next_file() {
    let temporary = tempfile::tempdir().unwrap();
    let cache = PreviewCache::new(temporary.path().join("cache"));
    let files = sources(temporary.path(), 3);
    let control = Control::new();
    control.cancel();

    let (result, progress) = outcome(&cache, &files, 1 << 20, &control);

    assert_eq!(result, Outcome::Cancelled);
    assert_eq!(progress.done, 0);
    assert_eq!(cache.usage().unwrap().entries, 0);
}

#[test]
fn waits_while_the_disk_is_needed_elsewhere() {
    let control = Control::new();
    let checks = Cell::new(0);
    let busy = || {
        checks.set(checks.get() + 1);
        checks.get() < 3
    };
    let started = Instant::now();

    assert!(wait_until_idle(&control, &busy));

    assert!(checks.get() > 3);
    assert!(started.elapsed() >= QUIET);
}
