//! Bounded, disk-backed Shell thumbnails for collection cards.
//!
//! Extraction runs on dedicated STA threads because GPUI's background workers
//! are MTA and the Shell provider requires apartment-threaded COM. Results are
//! delivered to the UI through an async channel; only the UI thread mutates
//! visible image state.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use gpui::{App, Context, RenderImage};

use nexa_media::media_thumbnail::{ThumbnailError, get_thumbnail};
use nexa_media::preview_cache::{PreviewCache, PreviewOrigin};

pub mod pregeneration;

/// Set when budget maintenance finds the cache full (`cache-limit-reached`).
pub static LIMIT_REACHED: AtomicBool = AtomicBool::new(false);
pub(crate) const PREVIEW_EDGE: u32 = 512;

const MAX_IN_MEMORY: usize = 256;
const MAX_WORKERS: usize = 4;
const PRUNE_INTERVAL: u64 = 64;

/// How one card thumbnail was obtained.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    elapsed: Duration,
    generated: bool,
}

pub enum Event {
    Ready {
        path: PathBuf,
        image: Arc<RenderImage>,
        generation: u64,
        timing: Timing,
    },
    Failed {
        path: PathBuf,
        reason: String,
        generation: u64,
    },
}

/// Totals of the thumbnails loaded since the workers were last idle, logged so
/// that worker counts and disks can be compared.
#[derive(Default)]
struct Batch {
    started: Option<Instant>,
    cached: u32,
    generated: u32,
    failed: u32,
    generation_total: Duration,
    generation_max: Duration,
}

impl Batch {
    fn record(&mut self, timing: Timing) {
        if timing.generated {
            self.generated += 1;
            self.generation_total += timing.elapsed;
            self.generation_max = self.generation_max.max(timing.elapsed);
        } else {
            self.cached += 1;
        }
    }
}

pub struct Thumbnails {
    cache: Arc<PreviewCache>,
    images: HashMap<PathBuf, Arc<RenderImage>>,
    /// Cached paths, the least recently shown first.
    order: VecDeque<PathBuf>,
    queue: VecDeque<PathBuf>,
    pending: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
    /// Paths whose in-memory image may belong to a different file than the one
    /// now stored at the path (disk synchronization renames files). Such an
    /// image keeps showing until the next request replaces it, so cards do not
    /// flash a placeholder.
    stale: HashSet<PathBuf>,
    /// Bumped by `invalidate`; results of jobs started earlier are discarded.
    generation: u64,
    running: usize,
    workers: usize,
    generated: Arc<AtomicU64>,
    /// Limit of the disk cache.
    max_bytes: Arc<AtomicU64>,
    /// Set while a card is being loaded; background preparation waits for it.
    busy: Arc<AtomicBool>,
    batch: Batch,
    sender: async_channel::Sender<Event>,
}

impl Thumbnails {
    pub fn new(cache: Arc<PreviewCache>, max_bytes: u64) -> (Self, async_channel::Receiver<Event>) {
        let (sender, receiver) = async_channel::unbounded();

        (
            Self {
                cache,
                images: HashMap::new(),
                order: VecDeque::new(),
                queue: VecDeque::new(),
                pending: HashSet::new(),
                failed: HashSet::new(),
                stale: HashSet::new(),
                generation: 0,
                running: 0,
                workers: worker_count(),
                generated: Arc::new(AtomicU64::new(0)),
                max_bytes: Arc::new(AtomicU64::new(max_bytes)),
                busy: Arc::new(AtomicBool::new(false)),
                batch: Batch::default(),
                sender,
            },
            receiver,
        )
    }

    pub fn set_max_bytes(&self, max_bytes: u64) {
        self.max_bytes.store(max_bytes, Ordering::Relaxed);
    }

    /// Whether a card thumbnail is being loaded, readable from other threads.
    pub fn busy_flag(&self) -> Arc<AtomicBool> {
        self.busy.clone()
    }

    pub fn image(&self, path: &Path) -> Option<Arc<RenderImage>> {
        self.images.get(path).cloned()
    }

    pub fn failed(&self, path: &Path) -> bool {
        self.failed.contains(path)
    }

    /// Whether each of these cards has its picture or has given up on it.
    pub fn settled<'a>(&self, paths: impl IntoIterator<Item = &'a Path>) -> bool {
        paths
            .into_iter()
            .all(|path| self.images.contains_key(path) || self.failed.contains(path))
    }

    pub fn request(&mut self, path: PathBuf) {
        let refresh = self.stale.contains(&path);
        if (self.images.contains_key(&path) && !refresh)
            || self.pending.contains(&path)
            || self.failed.contains(&path)
            || self.queue.iter().any(|queued| queued == &path)
        {
            return;
        }

        self.queue.push_back(path);
        self.pump();
    }

    /// Serves the cards now on screen: their queued requests move ahead of
    /// those scrolled past, keeping the order given, and their cached images
    /// become the last to be evicted.
    pub fn prioritize<'a>(&mut self, visible: impl IntoIterator<Item = &'a Path>) {
        let mut front = VecDeque::new();

        for path in visible {
            if self.images.contains_key(path) {
                move_to_back(&mut self.order, path);
            }

            let position = self.queue.iter().position(|queued| queued == path);
            front.extend(position.and_then(|position| self.queue.remove(position)));
        }

        front.append(&mut self.queue);
        self.queue = front;
    }

    /// Drops a session failure so the same source can be extracted again.
    pub fn retry(&mut self, path: &Path) {
        self.failed.remove(path);

        if self.images.remove(path).is_some() {
            self.order.retain(|cached| cached != path);
        }

        self.request(path.to_path_buf());
    }

    fn pump(&mut self) {
        while self.running < self.workers {
            let Some(path) = self.queue.pop_front() else {
                break;
            };

            let refresh = self.stale.contains(&path);
            if (self.images.contains_key(&path) && !refresh)
                || self.pending.contains(&path)
                || self.failed.contains(&path)
            {
                continue;
            }

            self.pending.insert(path.clone());
            self.running += 1;
            self.batch.started.get_or_insert_with(Instant::now);
            let generation = self.generation;

            let cache = self.cache.clone();
            let generated = self.generated.clone();
            let max_bytes = self.max_bytes.clone();
            let sender = self.sender.clone();
            let job_path = path.clone();
            let spawned = thread::Builder::new()
                .name("nexa-card-thumbnail".into())
                .spawn(move || {
                    let max_bytes = max_bytes.load(Ordering::Relaxed);
                    let event = match generate(&cache, &generated, max_bytes, &job_path) {
                        Ok((image, timing)) => Event::Ready {
                            path: job_path,
                            image,
                            generation,
                            timing,
                        },
                        Err(reason) => Event::Failed {
                            path: job_path,
                            reason,
                            generation,
                        },
                    };

                    let _ = sender.try_send(event);
                });

            if let Err(error) = spawned {
                self.pending.remove(&path);
                self.failed.insert(path);
                self.running -= 1;
                tracing::warn!(reason = %error, "Card thumbnail worker could not start");
            }
        }

        self.busy.store(self.running > 0, Ordering::Release);
    }

    /// Logs the totals once no card is left to load.
    fn report_batch(&mut self) {
        if self.running > 0 || !self.queue.is_empty() {
            return;
        }

        let batch = std::mem::take(&mut self.batch);
        let Some(started) = batch.started else {
            return;
        };

        let generation_average = batch
            .generation_total
            .checked_div(batch.generated)
            .unwrap_or_default();

        tracing::info!(
            operation = "thumbnail_batch",
            workers = self.workers,
            generated = batch.generated,
            cached = batch.cached,
            failed = batch.failed,
            elapsed_ms = started.elapsed().as_millis() as u64,
            generation_average_ms = generation_average.as_millis() as u64,
            generation_max_ms = batch.generation_max.as_millis() as u64,
            "Card thumbnails loaded"
        );
    }

    pub fn apply<V: 'static>(
        &mut self,
        event: Event,
        cx: &mut Context<V>,
    ) -> Option<(PathBuf, String)> {
        match event {
            Event::Ready {
                path,
                image,
                generation,
                timing,
            } => {
                self.pending.remove(&path);
                self.running = self.running.saturating_sub(1);
                self.batch.record(timing);

                if generation != self.generation {
                    // The file at this path may have been replaced while the
                    // job ran; the next request extracts it again.
                    cx.drop_image(image, None);
                    self.pump();
                    self.report_batch();
                    cx.notify();
                    return None;
                }

                self.stale.remove(&path);
                match self.images.insert(path.clone(), image) {
                    Some(previous) => cx.drop_image(previous, None),
                    None => self.order.push_back(path.clone()),
                }

                while self.order.len() > MAX_IN_MEMORY {
                    let Some(oldest) = self.order.pop_front() else {
                        break;
                    };

                    if let Some(image) = self.images.remove(&oldest) {
                        cx.drop_image(image, None);
                    }
                }

                tracing::debug!(
                    path = %path.display(),
                    in_memory = self.images.len(),
                    elapsed_ms = timing.elapsed.as_millis() as u64,
                    generated = timing.generated,
                    "Card thumbnail ready"
                );
                self.pump();
                self.report_batch();
                cx.notify();
                None
            }
            Event::Failed {
                path,
                reason,
                generation,
            } => {
                self.pending.remove(&path);
                self.running = self.running.saturating_sub(1);
                self.batch.failed += 1;

                if generation != self.generation {
                    self.pump();
                    self.report_batch();
                    cx.notify();
                    return None;
                }

                self.failed.insert(path.clone());
                tracing::warn!(
                    path = %path.display(),
                    reason,
                    "Card thumbnail unavailable"
                );
                self.pump();
                self.report_batch();
                cx.notify();
                Some((path, reason))
            }
        }
    }

    /// Marks every cached image as possibly belonging to another file after a
    /// catalog reload (a reorder or rename moves content between paths). The
    /// images stay on screen and are replaced as cards request them again;
    /// earlier session failures are retried.
    pub fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.stale = self.images.keys().cloned().collect();
        self.failed.clear();
        self.queue.clear();
        tracing::debug!(
            operation = "thumbnail_invalidate",
            images = self.stale.len(),
            "Card thumbnails marked for refresh"
        );
    }

    pub fn clear(&mut self, cx: &mut App) {
        for (_, image) in self.images.drain() {
            cx.drop_image(image, None);
        }

        self.order.clear();
        self.queue.clear();
        self.stale.clear();
        self.generation = self.generation.wrapping_add(1);
    }
}

/// One extraction per core up to four; more would mostly make a hard drive seek.
fn worker_count() -> usize {
    let cores = thread::available_parallelism().map_or(1, usize::from);
    let workers = cores.min(MAX_WORKERS);

    // Debug builds can compare worker counts on the same files.
    #[cfg(debug_assertions)]
    if let Some(chosen) = std::env::var("NEXA_THUMBNAIL_WORKERS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
    {
        return chosen.clamp(1, MAX_WORKERS);
    }

    workers
}

fn move_to_back(order: &mut VecDeque<PathBuf>, path: &Path) {
    let position = order.iter().position(|cached| cached == path);

    if let Some(path) = position.and_then(|position| order.remove(position)) {
        order.push_back(path);
    }
}

fn generate(
    cache: &PreviewCache,
    generated: &AtomicU64,
    max_bytes: u64,
    path: &Path,
) -> Result<(Arc<RenderImage>, Timing), String> {
    generate_with(cache, generated, max_bytes, path, get_thumbnail)
}

/// `generate` with an explicit thumbnail provider (the Windows Shell in the app).
fn generate_with(
    cache: &PreviewCache,
    generated: &AtomicU64,
    max_bytes: u64,
    path: &Path,
    provider: impl FnOnce(&Path, u32) -> Result<image::RgbImage, ThumbnailError>,
) -> Result<(Arc<RenderImage>, Timing), String> {
    let started = Instant::now();
    let preview = cache
        .load_with(path, PREVIEW_EDGE, provider)
        .map_err(|error| describe(&error))?;
    let timing = Timing {
        elapsed: started.elapsed(),
        generated: preview.origin == PreviewOrigin::Generated,
    };

    if let Some(error) = preview.persistence_error {
        tracing::warn!(
            path = %path.display(),
            reason = %error,
            "Card thumbnail generated without cache persistence"
        );
    }

    if preview.origin == PreviewOrigin::Generated {
        let count = generated.fetch_add(1, Ordering::Relaxed) + 1;

        if count.is_multiple_of(PRUNE_INTERVAL) {
            enforce_budget(cache, max_bytes);
        }
    }

    let mut image = image::DynamicImage::ImageRgb8(preview.image).into_rgba8();

    // Shell output is opaque; GPUI expects premultiplied BGRA.
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2);
    }

    let image = Arc::new(RenderImage::new(vec![image::Frame::new(image)]));

    Ok((image, timing))
}

/// Removes the oldest entries until the cache is within `max_bytes`.
pub fn enforce_budget(cache: &PreviewCache, max_bytes: u64) {
    let report = match cache.prune(max_bytes) {
        Ok(report) => report,
        Err(error) => {
            tracing::warn!(
                reason = %error,
                "Preview cache budget maintenance unavailable"
            );
            return;
        }
    };

    tracing::info!(
        operation = "preview_cache_prune",
        removed = report.removed.entries,
        remaining_bytes = report.remaining.bytes,
        max_bytes,
        "Preview cache budget enforced"
    );

    let bytes = report.remaining.bytes.saturating_add(report.removed.bytes);

    if bytes >= max_bytes {
        tracing::info!(bytes, max_bytes, "Preview cache budget reached");
        LIMIT_REACHED.store(true, Ordering::Relaxed);
    }
}

fn describe(error: &nexa_media::preview_cache::CacheError) -> String {
    let mut message = error.to_string();
    let mut source = std::error::Error::source(error);

    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }

    message
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUDGET: u64 = 512 * 1024 * 1024;

    fn thumbnails(cache: Arc<PreviewCache>) -> Thumbnails {
        Thumbnails::new(cache, BUDGET).0
    }

    fn picture() -> Arc<RenderImage> {
        let frame = image::Frame::new(image::RgbaImage::new(1, 1));

        Arc::new(RenderImage::new(vec![frame]))
    }

    #[test]
    fn visible_requests_move_ahead_of_scrolled_past_ones() {
        let temporary = tempfile::tempdir().unwrap();
        let cache = Arc::new(PreviewCache::new(temporary.path().join("cache")));
        let mut thumbnails = thumbnails(cache);
        thumbnails.queue = ["a", "b", "c", "d"].map(PathBuf::from).into();

        thumbnails.prioritize([Path::new("c"), Path::new("missing"), Path::new("d")]);

        assert_eq!(thumbnails.queue, ["c", "d", "a", "b"].map(PathBuf::from));
    }

    #[test]
    fn shown_images_are_evicted_last() {
        let temporary = tempfile::tempdir().unwrap();
        let cache = Arc::new(PreviewCache::new(temporary.path().join("cache")));
        let mut thumbnails = thumbnails(cache);

        for name in ["a", "b", "c"] {
            thumbnails.images.insert(PathBuf::from(name), picture());
            thumbnails.order.push_back(PathBuf::from(name));
        }

        thumbnails.prioritize([Path::new("a"), Path::new("missing")]);

        assert_eq!(thumbnails.order, ["b", "c", "a"].map(PathBuf::from));
    }

    #[test]
    fn cards_are_settled_once_each_has_a_picture_or_a_failure() {
        let temporary = tempfile::tempdir().unwrap();
        let cache = Arc::new(PreviewCache::new(temporary.path().join("cache")));
        let mut thumbnails = thumbnails(cache);
        let shown = [Path::new("a"), Path::new("b")];

        assert!(!thumbnails.settled(shown));
        thumbnails.images.insert(PathBuf::from("a"), picture());
        assert!(!thumbnails.settled(shown));
        thumbnails.failed.insert(PathBuf::from("b"));
        assert!(thumbnails.settled(shown));
    }

    /// Deterministic provider: the cache and card pipeline without Shell.
    fn solid(_: &Path, size: u32) -> Result<image::RgbImage, ThumbnailError> {
        Ok(image::RgbImage::from_pixel(
            size.min(32),
            size.min(16),
            image::Rgb([200, 40, 90]),
        ))
    }

    #[test]
    fn generates_and_persists_a_card_thumbnail() {
        let temporary = tempfile::tempdir().unwrap();
        let source = temporary.path().join("card.webp");
        std::fs::write(&source, b"source bytes").unwrap();
        let cache = PreviewCache::new(temporary.path().join("cache"));
        let generated = AtomicU64::new(0);

        let (first, first_timing) =
            generate_with(&cache, &generated, BUDGET, &source, solid).unwrap();
        let (second, second_timing) =
            generate_with(&cache, &generated, BUDGET, &source, |_: &Path, _| {
                panic!("a persisted thumbnail must not be generated again")
            })
            .unwrap();

        assert!(first_timing.generated);
        assert!(!second_timing.generated);
        assert_eq!(cache.usage().unwrap().entries, 1);
        assert_eq!(generated.load(Ordering::Relaxed), 1);
        assert_eq!(first.size(0), second.size(0));
        // Opaque RGB becomes premultiplied BGRA for GPUI.
        let pixel = &first.as_bytes(0).unwrap()[..4];
        assert_eq!(pixel, &[90, 40, 200, 255]);
    }

    #[test]
    fn provider_failure_is_reported_without_a_cache_entry() {
        let temporary = tempfile::tempdir().unwrap();
        let source = temporary.path().join("card.webp");
        std::fs::write(&source, b"source bytes").unwrap();
        let cache = PreviewCache::new(temporary.path().join("cache"));
        let generated = AtomicU64::new(0);

        let error = generate_with(&cache, &generated, BUDGET, &source, |_: &Path, _| {
            Err(ThumbnailError::InvalidBitmap)
        })
        .unwrap_err();

        assert!(error.contains("invalid or oversized bitmap"), "{error}");
        assert_eq!(cache.usage().unwrap().entries, 0);
        assert_eq!(generated.load(Ordering::Relaxed), 0);
    }

    /// The real Shell provider through the card pipeline, with BMP, which every
    /// Windows edition (including the Server CI runner) thumbnails natively.
    #[cfg(windows)]
    #[test]
    fn shell_generates_a_card_thumbnail_for_a_built_in_format() {
        let temporary = tempfile::tempdir().unwrap();
        let source = temporary.path().join("card.bmp");
        image::RgbImage::from_pixel(8, 4, image::Rgb([10, 200, 30]))
            .save(&source)
            .unwrap();
        let cache = PreviewCache::new(temporary.path().join("cache"));
        let generated = AtomicU64::new(0);

        generate(&cache, &generated, BUDGET, &source).unwrap();

        assert_eq!(cache.usage().unwrap().entries, 1);
    }

    /// Demo previews are WebP; the Shell needs the WebP Image Extension for
    /// them, which Windows Server (the GitHub runner) lacks. Only that
    /// provider-missing result (WTS_E_FAILEDEXTRACTION) is tolerated.
    #[cfg(windows)]
    #[test]
    fn shell_thumbnails_the_embedded_webp_demo_preview_when_a_provider_exists() {
        const WTS_E_FAILEDEXTRACTION: i32 = 0x8004_B200_u32 as i32;

        match get_thumbnail(&nexa_catalog::demo_assets::preview_path(0), PREVIEW_EDGE) {
            Ok(image) => assert!(image.width() > 0 && image.height() > 0),
            Err(ThumbnailError::Windows { hresult, .. }) if hresult == WTS_E_FAILEDEXTRACTION => {
                eprintln!(
                    "skipped: no Shell WebP thumbnail provider on this system (WTS_E_FAILEDEXTRACTION)"
                );
            }
            Err(error) => panic!("unexpected Shell thumbnail failure: {error}"),
        }
    }
}
