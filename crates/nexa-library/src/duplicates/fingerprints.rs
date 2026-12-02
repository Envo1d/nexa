//! Streamed SHA-256 and low-frequency DCT fingerprints with revision checks.

use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{OnceLock, mpsc},
    thread,
};

use image::{RgbImage, imageops::FilterType};
use sha2::{Digest, Sha256};

const THUMBNAIL_EDGE: u32 = 256;

type VisualJob = (PathBuf, mpsc::Sender<(Option<String>, bool)>);

/// Shell image extraction needs an apartment-threaded worker; GPUI's background
/// executor is MTA, so one long-lived STA thread serves all fingerprint requests.
fn visual_worker() -> Option<&'static mpsc::Sender<VisualJob>> {
    static WORKER: OnceLock<Option<mpsc::Sender<VisualJob>>> = OnceLock::new();

    WORKER
        .get_or_init(|| {
            let (sender, receiver) = mpsc::channel::<VisualJob>();
            thread::Builder::new()
                .name("nexa-duplicate-sta".into())
                .spawn(move || {
                    for (path, reply) in receiver {
                        let (result, retry) =
                            match nexa_media::media_thumbnail::get_thumbnail(&path, THUMBNAIL_EDGE)
                            {
                                Ok(image) => {
                                    (perceptual(&image).map(|hash| format!("{hash:016x}")), false)
                                }
                                Err(_) => (None, true),
                            };

                        let _ = reply.send((result, retry));
                    }
                })
                .ok()?;

            Some(sender)
        })
        .as_ref()
}

pub(super) fn read(
    root: &Path,
    relative: &str,
    revision: Option<&str>,
    image: bool,
) -> Result<(String, Option<String>, String, bool), String> {
    let path = confined(root, relative)?;
    let before = identity(&path)?;

    if revision.is_some_and(|revision| revision != before) {
        return Err("File changed; rescan its source".into());
    }

    let mut file = File::open(&path).map_err(|_| "Cannot open file")?;
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];

    loop {
        let count = file.read(&mut buffer).map_err(|_| "Cannot hash file")?;

        if count == 0 {
            break;
        }

        hash.update(&buffer[..count]);
    }

    let (visual, retry) = if image { visual(&path) } else { (None, false) };

    // Recheck confinement and both open handle/path identities after thumbnail extraction.
    let checked = confined(root, relative)?;
    let handle = file.metadata().map_err(|_| "Cannot inspect file")?;
    let handle_identity = format!(
        "{}:{:?}",
        handle.len(),
        handle.modified().map_err(|_| "Cannot inspect revision")?
    );

    if checked != path || identity(&path)? != before || handle_identity != before {
        return Err("File changed during fingerprinting".into());
    }

    let sha256 = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();

    Ok((sha256, visual, before, retry))
}

pub(super) fn visual(path: &Path) -> (Option<String>, bool) {
    let Some(worker) = visual_worker() else {
        return (None, true);
    };
    let (reply, receive) = mpsc::channel();

    if worker.send((path.to_path_buf(), reply)).is_err() {
        return (None, true);
    }

    receive.recv().unwrap_or((None, true))
}

pub(super) fn current_revision(
    root: &Path,
    relative: &str,
    expected: Option<&str>,
) -> Result<String, String> {
    let path = confined(root, relative)?;
    let revision = identity(&path)?;

    if expected.is_some_and(|expected| revision != expected) {
        return Err("File changed; rescan its source".into());
    }

    Ok(revision)
}

fn identity(path: &Path) -> Result<String, String> {
    let metadata = path.metadata().map_err(|_| "Cannot inspect file")?;

    Ok(format!(
        "{}:{:?}",
        metadata.len(),
        metadata.modified().map_err(|_| "Cannot inspect revision")?
    ))
}

/// Resolves the stored root/relative pair and rejects paths outside the source.
fn confined(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let root = root
        .canonicalize()
        .map_err(|_| "Source directory is unavailable")?;
    let candidate = root
        .join(relative)
        .canonicalize()
        .map_err(|_| "Cannot inspect file")?;

    if !candidate.starts_with(&root) || !candidate.is_file() {
        return Err("File is outside its source".into());
    }

    Ok(candidate)
}

/// Low-frequency DCT hash. Flat/near-flat pictures lack enough signal for a match.
pub(super) fn perceptual(image: &RgbImage) -> Option<u64> {
    let small = image::imageops::resize(image, 32, 32, FilterType::Triangle);
    let pixels: Vec<f64> = small
        .pixels()
        .map(|pixel| {
            0.299 * f64::from(pixel[0]) + 0.587 * f64::from(pixel[1]) + 0.114 * f64::from(pixel[2])
        })
        .collect();
    let mean = pixels.iter().sum::<f64>() / 1_024.0;
    let variance = pixels
        .iter()
        .map(|value| (value - mean).powi(2))
        .sum::<f64>()
        / 1_024.0;

    if variance < 16.0 {
        return None;
    }

    let cosines: Vec<Vec<f64>> = (0..8)
        .map(|frequency| {
            (0..32)
                .map(|position| {
                    (std::f64::consts::PI * f64::from(2 * position + 1) * f64::from(frequency)
                        / 64.0)
                        .cos()
                })
                .collect()
        })
        .collect();
    let mut coefficients = Vec::with_capacity(63);

    for u in 0..8 {
        for v in 0..8 {
            if u == 0 && v == 0 {
                continue;
            }

            let mut sum = 0.0;

            for y in 0..32 {
                for x in 0..32 {
                    sum += pixels[y * 32 + x] * cosines[u][x] * cosines[v][y];
                }
            }

            coefficients.push(sum);
        }
    }

    let mut sorted = coefficients.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[31];

    Some(
        coefficients
            .iter()
            .enumerate()
            .fold(0, |hash, (index, value)| {
                hash | (u64::from(*value > median) << index)
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::perceptual;
    use image::RgbImage;

    #[test]
    fn flat_images_have_no_visual_fingerprint() {
        let image = RgbImage::from_pixel(32, 32, image::Rgb([90, 90, 90]));

        assert!(perceptual(&image).is_none());
    }

    #[test]
    fn textured_images_produce_a_bounded_hash() {
        let image = RgbImage::from_fn(32, 32, |x, y| {
            image::Rgb([(x * 8) as u8, (y * 8) as u8, ((x + y) * 4) as u8])
        });
        let hash = perceptual(&image).expect("texture is comparable");

        assert!(hash.count_ones() > 0);
        assert!(hash < 1 << 63);
    }
}
