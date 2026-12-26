//! Running `ffmpeg.exe`: the encoder probe, file reports, encodes and single
//! frames. A child never outlives Nexa: it belongs to a kill-on-close job.

use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use crate::{
    encode::{self, Build, Codec, Encoder, MediaInfo, Progress},
    gpu,
};

/// Listing, reporting and trial encodes finish far sooner than this.
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
/// How often a running encode checks for cancellation.
const POLL: Duration = Duration::from_millis(100);
/// Lines of FFmpeg's report kept to explain a failure.
const ERROR_LINES: usize = 4;
/// The end of an encode's report held in memory, enough for those lines.
const ERROR_BYTES: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("FFmpeg could not be started: {0}")]
    Start(#[from] io::Error),
    #[error("cancelled")]
    Cancelled,
    #[error("FFmpeg did not finish in time")]
    TimedOut,
    #[error("FFmpeg failed: {0}")]
    Failed(String),
}

/// An encoder that completed a trial encode on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Available {
    pub encoder: Encoder,
    pub ten_bit: bool,
}

const CODECS: [Codec; 2] = [Codec::Av1, Codec::Hevc];

/// What one `ffmpeg.exe` can do here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub encoders: Vec<Available>,
    pub gpl: bool,
}

/// What compression can use across several programs: each codec is taken
/// from the first one, in the given order, that can encode it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    pub encoders: Vec<Available>,
    programs: Vec<(Codec, PathBuf)>,
    /// At least one program answered the probe.
    pub ran: bool,
}

impl Selection {
    /// The program that encodes `codec`.
    pub fn program(&self, codec: Codec) -> Option<&Path> {
        self.programs
            .iter()
            .find(|(taken, _)| *taken == codec)
            .map(|(_, path)| path.as_path())
    }

    /// The program that reads the files of the form.
    pub fn reader(&self) -> Option<&Path> {
        self.programs.first().map(|(_, path)| path.as_path())
    }
}

/// Probes `candidates` in order until every codec has a program. One that
/// cannot run, or cannot encode a codec, gives way to the next.
pub fn select_programs(
    candidates: &[PathBuf],
    mut probe: impl FnMut(&Path) -> Result<Capabilities, RunError>,
) -> Selection {
    let mut selection = Selection::default();

    for (position, binary) in candidates.iter().enumerate() {
        if selection.programs.len() == CODECS.len() {
            break;
        }
        let capabilities = match probe(binary) {
            Ok(capabilities) => capabilities,
            Err(error) => {
                tracing::warn!(
                    operation = "ffmpeg_select",
                    position,
                    reason = %error,
                    "FFmpeg program skipped"
                );
                continue;
            }
        };
        selection.ran = true;

        for codec in CODECS {
            if selection.program(codec).is_some() {
                continue;
            }
            let found: Vec<Available> = capabilities
                .encoders
                .iter()
                .filter(|item| item.encoder.codec() == codec)
                .cloned()
                .collect();
            if found.is_empty() {
                continue;
            }
            tracing::info!(
                operation = "ffmpeg_select",
                codec = codec.label(),
                position,
                "FFmpeg program chosen for codec"
            );
            selection.encoders.extend(found);
            selection.programs.push((codec, binary.clone()));
        }
    }

    selection
}

/// An `ffmpeg.exe` found on the system `PATH`.
pub fn find_binary_on_system() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;

    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(crate::ENCODER_BINARY))
        .find(|file| file.is_file())
}

/// Asks `binary` what it is and which known encoders it has.
pub fn describe(binary: &Path) -> Result<Build, RunError> {
    let version = capture(binary, &strings(&["-hide_banner", "-version"]))?;
    if !version.success {
        return Err(RunError::Failed(last_lines(&version.stderr)));
    }
    let listing = capture(binary, &strings(&["-hide_banner", "-encoders"]))?;

    Ok(encode::parse_build(&version.stdout, &listing.stdout))
}

/// Confirms each encoder of `binary` that the graphics adapters can run with a
/// one-frame encode, 10-bit first.
pub fn probe(binary: &Path) -> Result<Capabilities, RunError> {
    let started = Instant::now();
    let build = describe(binary)?;
    let vendors = gpu::vendors();
    let mut encoders = Vec::new();

    for encoder in gpu::select(&build.encoders, &vendors) {
        let ten_bit = if trial(binary, encoder, true)? {
            Some(true)
        } else if encoder != Encoder::SvtAv1 && trial(binary, encoder, false)? {
            Some(false)
        } else {
            None
        };
        tracing::info!(
            operation = "ffmpeg_probe",
            encoder = encoder.ffmpeg_name(),
            works = ten_bit.is_some(),
            ten_bit = ten_bit.unwrap_or_default(),
            "Encoder trial finished"
        );

        if let Some(ten_bit) = ten_bit {
            encoders.push(Available { encoder, ten_bit });
        }
    }

    tracing::info!(
        operation = "ffmpeg_probe",
        encoders = encoders.len(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Encoder probe completed"
    );

    Ok(Capabilities {
        encoders,
        gpl: build.gpl,
    })
}

fn trial(binary: &Path, encoder: Encoder, ten_bit: bool) -> Result<bool, RunError> {
    let args = strings(&[
        "-hide_banner",
        "-nostdin",
        "-f",
        "lavfi",
        "-i",
        "color=size=640x360:rate=30",
        "-frames:v",
        "1",
        "-c:v",
        encoder.ffmpeg_name(),
        "-pix_fmt",
        encoder.pixel_format(ten_bit),
        "-f",
        "null",
        "-",
    ]);

    match capture(binary, &args) {
        Ok(output) => Ok(output.success),
        // A driver that hangs the trial is an encoder that does not work.
        Err(RunError::TimedOut) => Ok(false),
        Err(error) => Err(error),
    }
}

/// The streams and duration of `file`.
pub fn media_info(binary: &Path, file: &Path) -> Result<MediaInfo, RunError> {
    let mut args = strings(&["-hide_banner", "-nostdin", "-i"]);
    args.push(file.as_os_str().to_owned());
    // Without an output FFmpeg prints the report and exits with an error.
    let output = capture(binary, &args)?;

    encode::parse_media_info(&output.stderr)
        .ok_or_else(|| RunError::Failed("the file has no readable video stream".into()))
}

/// Writes the frame at `at_ms` of `file` as a picture no taller than 720.
pub fn grab_frame(binary: &Path, file: &Path, at_ms: u64, picture: &Path) -> Result<(), RunError> {
    let at = format!("{}.{:03}", at_ms / 1000, at_ms % 1000);
    let mut args = strings(&["-hide_banner", "-nostdin", "-y", "-ss", &at, "-i"]);
    args.push(file.as_os_str().to_owned());
    args.extend(strings(&[
        "-frames:v",
        "1",
        "-vf",
        "scale=-2:min(720\\,ih)",
        "-pix_fmt",
        "rgb24",
        "-f",
        "image2",
        "-c:v",
        "png",
    ]));
    args.push(picture.as_os_str().to_owned());
    let output = capture(binary, &args)?;

    if output.success {
        Ok(())
    } else {
        Err(RunError::Failed(last_lines(&output.stderr)))
    }
}

/// Runs one encode, reporting progress from this thread until it ends or
/// `cancel` is set. The caller owns the output file, also after a failure.
pub fn encode(
    binary: &Path,
    args: &[OsString],
    cancel: &AtomicBool,
    mut report: impl FnMut(Progress),
) -> Result<(), RunError> {
    let (mut child, _job) = spawn(binary, args)?;
    let stdout = child.stdout.take();
    // A long encode of a damaged file can warn on every frame.
    let errors = drain_tail(child.stderr.take(), ERROR_BYTES);
    let (sender, receiver) = std::sync::mpsc::channel();
    let reader = thread::spawn(move || {
        let Some(stdout) = stdout else {
            return;
        };
        let mut progress = Progress::default();

        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if progress.read(&line) && sender.send(progress).is_err() {
                break;
            }
        }
    });

    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();

            return Err(RunError::Cancelled);
        }

        while let Ok(progress) = receiver.try_recv() {
            report(progress);
        }

        if let Some(status) = child.try_wait()? {
            break status;
        }

        thread::sleep(POLL);
    };
    let _ = reader.join();
    let stderr = errors.join().unwrap_or_default();

    if status.success() {
        Ok(())
    } else {
        Err(RunError::Failed(last_lines(&stderr)))
    }
}

struct Captured {
    success: bool,
    stdout: String,
    stderr: String,
}

fn capture(binary: &Path, args: &[OsString]) -> Result<Captured, RunError> {
    let (mut child, _job) = spawn(binary, args)?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let deadline = Instant::now() + PROBE_TIMEOUT;

    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }

        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();

            return Err(RunError::TimedOut);
        }

        thread::sleep(Duration::from_millis(10));
    };

    Ok(Captured {
        success: status.success(),
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }

        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// Like [`drain`], keeping only the last `limit` bytes.
fn drain_tail(
    pipe: Option<impl Read + Send + 'static>,
    limit: usize,
) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let bytes = pipe.map(|pipe| read_tail(pipe, limit)).unwrap_or_default();

        String::from_utf8_lossy(&bytes).into_owned()
    })
}

fn read_tail(mut reader: impl Read, limit: usize) -> Vec<u8> {
    let mut tail = Vec::new();
    let mut chunk = [0_u8; 8 * 1024];

    loop {
        let count = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        tail.extend_from_slice(&chunk[..count]);

        if tail.len() > limit * 2 {
            tail.drain(..tail.len() - limit);
        }
    }

    tail.drain(..tail.len().saturating_sub(limit));

    tail
}

fn strings(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

fn last_lines(report: &str) -> String {
    let lines: Vec<&str> = report
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();

    lines[lines.len().saturating_sub(ERROR_LINES)..].join(" · ")
}

fn spawn(binary: &Path, args: &[OsString]) -> Result<(Child, Job), RunError> {
    let mut command = Command::new(binary);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // Encoding must not make the interface stutter.
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }

    let child = command.spawn()?;
    let job = Job::contain(&child);

    Ok((child, job))
}

/// Holds the job object that ends the child when Nexa exits.
#[cfg(windows)]
struct Job(Option<windows::Win32::Foundation::HANDLE>);

#[cfg(windows)]
impl Job {
    fn contain(child: &Child) -> Self {
        use std::os::windows::io::AsRawHandle;

        use windows::Win32::{
            Foundation::{CloseHandle, HANDLE},
            System::JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
        };

        let process = HANDLE(child.as_raw_handle());
        // SAFETY: the handles are valid for the duration of each call and the
        // information structure matches the class it is passed with.
        let job = unsafe {
            CreateJobObjectW(None, None).and_then(|job| {
                let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let applied = SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
                .and_then(|()| AssignProcessToJobObject(job, process));

                match applied {
                    Ok(()) => Ok(job),
                    Err(error) => {
                        let _ = CloseHandle(job);
                        Err(error)
                    }
                }
            })
        };

        if let Err(error) = &job {
            tracing::warn!(reason = %error, "FFmpeg could not be tied to Nexa's lifetime");
        }

        Self(job.ok())
    }
}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        if let Some(job) = self.0.take() {
            // SAFETY: the handle was created above and is closed once.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(job) };
        }
    }
}

#[cfg(not(windows))]
struct Job;

#[cfg(not(windows))]
impl Job {
    fn contain(_child: &Child) -> Self {
        Self
    }
}

#[cfg(test)]
mod tests;
