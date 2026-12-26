//! Optional FFmpeg components, installed on the user's request.
//!
//! cadence decodes H.264 and HEVC through FFmpeg's libavcodec when the shared
//! libraries are present; Nexa never ships them. This crate owns the pinned
//! release, the check whether it is already installed, and the verified
//! download and extraction into Nexa's own storage. Loading the libraries is
//! the video engine's job (`cadence::ffmpeg::load_from`).
//!
//! One installation holds what playback loads and the `ffmpeg.exe` compression
//! runs. [`encode`] describes what to encode, [`process`] runs it and [`gpu`]
//! finds the graphics adapters.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use sha2::{Digest, Sha256};

/// The published FFmpeg build Nexa installs.
#[derive(Debug, Clone, Copy)]
pub struct Release {
    /// The exact FFmpeg build (`git describe` of the sources and its commit).
    pub build: &'static str,
    /// The FFmpeg major.minor line cadence is built against.
    pub line: &'static str,
    /// A dated, permanent release asset, never the rolling `latest`.
    pub url: &'static str,
    /// Lowercase hex SHA-256 of the archive, from the `checksums.sha256` of
    /// the same release.
    pub sha256: &'static str,
    pub license: &'static str,
}

/// FFmpeg 9.1 LGPL shared build from BtbN/FFmpeg-Builds, release
/// `autobuild-2026-11-30-12-45`. BtbN keeps month-end releases, so the link
/// stays valid. cadence is built against the 9.1 headers and accepts only
/// these library major versions; moving to another build or FFmpeg line is
/// a deliberate change here together with the cadence pin.
pub const RELEASE: Release = Release {
    build: "n9.1-7-gb19b76de55",
    line: "9.1",
    url: "https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1.zip",
    sha256: "6a8af335105d39a89a4314b03d913e5e2d37a54301ba3c88e9d4a02b04fdced7",
    license: "LGPL",
};

/// The libraries cadence loads (avcodec, its avutil and swresample dependencies).
pub const REQUIRED_LIBRARIES: [&str; 3] = ["avcodec-63.dll", "avutil-61.dll", "swresample-7.dll"];

pub mod encode;
pub mod gpu;
pub mod process;

/// The program compression runs.
pub const ENCODER_BINARY: &str = "ffmpeg.exe";

const LICENSE_FILE: &str = "LICENSE.txt";
const PARTIAL_SUFFIX: &str = "partial";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// Limit for the whole archive body, generous enough for a slow connection.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("download failed: {0}")]
    Download(String),
    #[error("the downloaded file does not match the expected checksum")]
    ChecksumMismatch,
    #[error("the archive is missing {0}")]
    MissingLibrary(&'static str),
    #[error("the archive is not valid: {0}")]
    Archive(String),
    #[error("storage error: {0}")]
    Io(#[from] io::Error),
    #[error("installation cancelled")]
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Bytes received and the expected total.
    Downloading {
        done: u64,
        total: u64,
    },
    Verifying,
    Extracting,
}

/// Where the pinned release is installed below the application's data folder.
pub fn install_dir(data_root: &Path) -> PathBuf {
    data_root
        .join("ffmpeg")
        .join(format!("{}-full", RELEASE.build))
}

/// Where earlier versions installed only the decoder libraries. Still used for
/// playback; a full installation goes beside it, because loaded libraries
/// cannot be replaced while Nexa runs.
pub fn decoder_dir(data_root: &Path) -> PathBuf {
    data_root.join("ffmpeg").join(RELEASE.build)
}

/// Whether `dir` holds the libraries and the program compression runs.
pub fn is_complete(dir: &Path) -> bool {
    is_installed(dir) && dir.join(ENCODER_BINARY).is_file()
}

/// Whether every library cadence needs is already in `dir`.
pub fn is_installed(dir: &Path) -> bool {
    REQUIRED_LIBRARIES
        .iter()
        .all(|name| dir.join(name).is_file())
}

/// A folder on the system `PATH` that holds every required library, when an
/// FFmpeg shared build is already installed there.
pub fn find_on_system() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;

    find_in(std::env::split_paths(&path))
}

fn find_in(directories: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    directories
        .into_iter()
        .filter(|dir| dir.is_absolute())
        .find(|dir| is_installed(dir))
}

/// Downloads the pinned release and installs `ffmpeg.exe` with its libraries
/// in `dir`.
///
/// The archive is verified before anything is extracted, and the folder
/// appears only when complete. Files from an earlier failed attempt are
/// replaced. `progress` is called from this thread; `cancel` is polled
/// between reads.
pub fn install(
    dir: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Result<(), Error> {
    let started = std::time::Instant::now();
    tracing::info!(
        operation = "ffmpeg_install",
        build = RELEASE.build,
        "FFmpeg installation started"
    );
    let result = download_and_install(dir, cancel, &mut progress);
    match &result {
        Ok(()) => tracing::info!(
            operation = "ffmpeg_install",
            elapsed_ms = started.elapsed().as_millis() as u64,
            "FFmpeg installed"
        ),
        Err(Error::Cancelled) => tracing::info!(
            operation = "ffmpeg_install",
            "FFmpeg installation cancelled"
        ),
        Err(error) => tracing::error!(
            operation = "ffmpeg_install",
            reason = %error,
            "FFmpeg installation failed"
        ),
    }
    result
}

fn download_and_install(
    dir: &Path,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(Progress),
) -> Result<(), Error> {
    let parent = dir
        .parent()
        .ok_or_else(|| io::Error::other("the installation folder has no parent"))?;
    fs::create_dir_all(parent)?;

    let mut archive = tempfile::tempfile_in(parent)?;
    let digest = download(RELEASE.url, &mut archive, cancel, progress)?;
    progress(Progress::Verifying);
    verify(&digest, RELEASE.sha256)?;

    progress(Progress::Extracting);
    extract(archive, dir, cancel)
}

fn download(
    url: &str,
    sink: &mut File,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(Progress),
) -> Result<String, Error> {
    // ureq has no timeouts by default, and `cancel` cannot interrupt a
    // blocked read, so a stalled server would otherwise hang the installation.
    let response = ureq::get(url)
        .config()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(CONNECT_TIMEOUT))
        .timeout_recv_body(Some(DOWNLOAD_TIMEOUT))
        .build()
        .call()
        .map_err(|error| Error::Download(error.to_string()))?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let mut reader = response.into_body().into_reader();

    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let read = reader
            .read(&mut buffer)
            .map_err(|error| Error::Download(error.to_string()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        sink.write_all(&buffer[..read])?;
        done += read as u64;
        progress(Progress::Downloading { done, total });
    }
    sink.flush()?;
    Ok(hex(&hasher.finalize()))
}

fn verify(actual: &str, expected: &str) -> Result<(), Error> {
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(Error::ChecksumMismatch)
    }
}

/// Copies `ffmpeg.exe`, the libraries beside it and the licence out of
/// `archive` into `dir`.
fn extract(archive: File, dir: &Path, cancel: &AtomicBool) -> Result<(), Error> {
    let mut zip =
        zip::ZipArchive::new(archive).map_err(|error| Error::Archive(error.to_string()))?;
    let staging = dir.with_extension(PARTIAL_SUFFIX);
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;

    let result = extract_into(&mut zip, &staging, cancel).and_then(|()| publish(&staging, dir));
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

/// Every file is written directly into `staging` under its own name, so an
/// entry path cannot leave it.
fn extract_into(
    zip: &mut zip::ZipArchive<File>,
    staging: &Path,
    cancel: &AtomicBool,
) -> Result<(), Error> {
    let mut found = Vec::new();

    for index in 0..zip.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }

        let mut entry = zip
            .by_index(index)
            .map_err(|error| Error::Archive(error.to_string()))?;
        if entry.is_dir() {
            continue;
        }

        let path = entry
            .name()
            .map_err(|error| Error::Archive(error.to_string()))?
            .replace('\\', "/");
        let mut parts = path.rsplit('/');
        let file = parts.next().unwrap_or_default().to_owned();
        let folder = parts.next().unwrap_or_default();
        // The archive also has import libraries and programs Nexa never runs.
        let program = file == ENCODER_BINARY || file.ends_with(".dll");
        let wanted = (folder == "bin" && program) || file == LICENSE_FILE;
        if !wanted || file.contains(':') {
            continue;
        }

        let mut output = File::create(staging.join(&file))?;
        io::copy(&mut entry, &mut output)?;
        output.flush()?;
        found.push(file);
    }

    let required = REQUIRED_LIBRARIES.into_iter().chain([ENCODER_BINARY]);
    for name in required {
        if !found.iter().any(|file| file == name) {
            return Err(Error::MissingLibrary(name));
        }
    }

    Ok(())
}

fn publish(staging: &Path, dir: &Path) -> Result<(), Error> {
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    fs::rename(staging, dir)?;
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests;
