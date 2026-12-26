//! Prepares card thumbnails ahead of time on one low-priority thread.
//!
//! It waits whenever a card, a catalog operation or the interface needs the
//! disk, and it only fills the cache up to [`FILL_PERCENT`] of its limit, so it
//! never pushes out entries it would then have to make again. A source whose
//! revision the catalog still reports, and which was prepared or failed before,
//! is not read again.

mod notes;

use std::{
    collections::HashSet,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use nexa_catalog::catalog_db::PreviewSource;
use nexa_media::media_thumbnail::{ThumbnailError, get_thumbnail};
use nexa_media::preview_cache::{CacheError, PreviewCache};
use nexa_platform::background_priority::BackgroundPriority;

use self::notes::{Notes, Settled};
use super::PREVIEW_EDGE;

/// Share of the cache limit that preparation may fill. The rest is left for
/// the cards the user opens.
const FILL_PERCENT: u64 = 90;
/// Entries generated between two measurements of the cache, which other
/// thumbnails also fill.
const USAGE_INTERVAL: u64 = 64;
/// Time between two writes of new records, so that a closed window loses
/// little and a large collection does not rewrite its notes constantly.
const NOTES_INTERVAL: Duration = Duration::from_secs(30);
/// How long everything else has to stay idle before work resumes.
const QUIET: Duration = Duration::from_secs(1);
const WAIT_STEP: Duration = Duration::from_millis(100);
const REPORT_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// Files looked at, including those already cached.
    pub done: usize,
    pub total: usize,
    pub generated: usize,
    pub failed: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    /// `announce` is set the first time the cache is found full at this limit.
    CacheFull {
        announce: bool,
    },
    Cancelled,
}

#[derive(Clone, Copy, Debug)]
pub enum Update {
    Progress(Progress),
    Finished(Outcome, Progress),
}

/// Controls a running preparation. Dropping it does not stop the thread.
#[derive(Clone)]
pub struct Control {
    cancelled: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
}

impl Control {
    fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
    }

    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }
}

/// Starts preparing `sources` in the given order. `cards_busy` is
/// [`super::Thumbnails::busy_flag`].
pub fn start(
    cache: Arc<PreviewCache>,
    sources: Vec<PreviewSource>,
    max_bytes: u64,
    cards_busy: Arc<AtomicBool>,
) -> Result<(Control, async_channel::Receiver<Update>), std::io::Error> {
    let control = Control::new();
    let worker = control.clone();
    let (sender, receiver) = async_channel::unbounded();

    thread::Builder::new()
        .name("nexa-thumbnail-preparation".into())
        .spawn(move || {
            let cards = cards_busy;
            let busy = || {
                worker.paused()
                    || cards.load(Ordering::Acquire)
                    || nexa_util::operations::try_lock().is_none()
            };
            let provider = |path: &Path, size: u32| {
                // Only the source is read at background priority: the cache
                // locks are shared with the cards on screen.
                let _priority = BackgroundPriority::enter();

                get_thumbnail(path, size)
            };
            let report = |update| {
                let _ = sender.try_send(update);
            };

            run(&cache, &sources, max_bytes, &worker, busy, provider, report);
        })?;

    Ok((control, receiver))
}

fn run(
    cache: &PreviewCache,
    sources: &[PreviewSource],
    max_bytes: u64,
    control: &Control,
    busy: impl Fn() -> bool,
    provider: impl Fn(&Path, u32) -> Result<image::RgbImage, ThumbnailError>,
    mut report: impl FnMut(Update),
) {
    let started = Instant::now();
    let fill_limit = max_bytes / 100 * FILL_PERCENT;
    let mut progress = Progress {
        total: sources.len(),
        ..Progress::default()
    };
    let mut reported = Instant::now();
    let mut outcome = Outcome::Completed;

    tracing::info!(
        operation = "thumbnail_preparation",
        files = sources.len(),
        max_bytes,
        "Thumbnail preparation started"
    );
    report(Update::Progress(progress));

    let (generation, text) = cache.read_notes().unwrap_or_else(|error| {
        tracing::warn!(reason = %error, "Preparation notes unavailable");
        (0, None)
    });
    let mut notes = Notes::parse(&text.unwrap_or_default(), PREVIEW_EDGE);
    // Listing the cache reads none of the source files.
    let (stored, usage) = cache.contents().unwrap_or_else(|error| {
        tracing::warn!(reason = %error, "Preview cache contents unavailable");
        Default::default()
    });
    let mut used = usage.bytes;
    let mut since_measured = 0;
    let mut unsaved = 0;
    let mut saved = Instant::now();
    let mut remembered = 0;

    for source in sources {
        if control.cancelled() {
            outcome = Outcome::Cancelled;
            break;
        }

        let key = notes::key(&source.path);
        let settled = notes.settled(&key, &source.revision, &stored);

        if let Some(settled) = settled {
            remembered += usize::from(settled == Settled::Failed);
        } else {
            if !wait_until_idle(control, &busy) {
                outcome = Outcome::Cancelled;
                break;
            }

            // An unreadable or vanished file is counted and tried again later.
            match cache.entry(&source.path, PREVIEW_EDGE) {
                Ok(entry) if entry.bytes.is_some() => {
                    notes.record(key, &source.revision, Some(entry.name));
                    unsaved += 1;
                }
                Ok(entry) => {
                    if since_measured >= USAGE_INTERVAL {
                        match cache.usage() {
                            Ok(usage) => used = usage.bytes,
                            Err(error) => tracing::warn!(
                                reason = %error,
                                "Preview cache usage unavailable"
                            ),
                        }
                        since_measured = 0;
                    }

                    if used >= fill_limit {
                        let announce = notes.announced_limit != Some(max_bytes);
                        notes.announced_limit = Some(max_bytes);
                        unsaved += u64::from(announce);
                        outcome = Outcome::CacheFull { announce };
                        break;
                    }

                    since_measured += 1;
                    match cache.load_with(&source.path, PREVIEW_EDGE, &provider) {
                        Ok(preview) => {
                            progress.generated += 1;

                            if preview.persistence_error.is_none() {
                                let written = cache.entry(&source.path, PREVIEW_EDGE);
                                used += written
                                    .ok()
                                    .and_then(|written| written.bytes)
                                    .unwrap_or_default();
                                notes.record(key, &source.revision, Some(entry.name));
                                unsaved += 1;
                            }
                        }
                        Err(error) => {
                            progress.failed += 1;
                            tracing::debug!(reason = %error, "Thumbnail could not be prepared");

                            // Only the file itself is to blame while it can
                            // still be read.
                            let unreadable_content = matches!(error, CacheError::Thumbnail(_))
                                && cache.entry(&source.path, PREVIEW_EDGE).is_ok();

                            if unreadable_content {
                                notes.record(key, &source.revision, None);
                                unsaved += 1;
                            }
                        }
                    }
                }
                Err(error) => {
                    progress.failed += 1;
                    tracing::debug!(reason = %error, "Thumbnail source unavailable");
                }
            }
        }

        progress.done += 1;

        if unsaved > 0 && saved.elapsed() >= NOTES_INTERVAL {
            save(cache, generation, &notes);
            saved = Instant::now();
            unsaved = 0;
        }

        if reported.elapsed() >= REPORT_INTERVAL {
            reported = Instant::now();
            report(Update::Progress(progress));
        }
    }

    if outcome == Outcome::Completed {
        let listed: HashSet<String> = sources
            .iter()
            .map(|source| notes::key(&source.path))
            .collect();
        let dropped = notes.retain(&listed);
        let was_full = notes.announced_limit.take().is_some();
        unsaved += u64::from(dropped || was_full);
    }

    if unsaved > 0 {
        save(cache, generation, &notes);
    }

    tracing::info!(
        operation = "thumbnail_preparation",
        outcome = ?outcome,
        files = progress.total,
        examined = progress.done,
        generated = progress.generated,
        failed = progress.failed,
        failed_earlier = remembered,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Thumbnail preparation finished"
    );
    report(Update::Finished(outcome, progress));
}

fn save(cache: &PreviewCache, generation: u64, notes: &Notes) {
    if let Err(error) = cache.write_notes(generation, &notes.serialize(PREVIEW_EDGE)) {
        tracing::warn!(reason = %error, "Preparation notes could not be saved");
    }
}

/// Returns false once cancelled. Work that was interrupted resumes only after
/// a quiet period.
fn wait_until_idle(control: &Control, busy: &impl Fn() -> bool) -> bool {
    let mut idle_since = None;

    loop {
        if control.cancelled() {
            return false;
        }

        if busy() {
            idle_since = Some(Instant::now() + WAIT_STEP);
        } else if idle_since.is_none_or(|since: Instant| since.elapsed() >= QUIET) {
            return true;
        }

        thread::sleep(WAIT_STEP);
    }
}

#[cfg(test)]
mod tests;
