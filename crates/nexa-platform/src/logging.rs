use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

use chrono::{Duration, Local, NaiveDate};
use tracing_subscriber::fmt::writer::{BoxMakeWriter, MakeWriterExt};

use crate::config::Mode;

/// Dated log files kept besides the current one.
const RETENTION_DAYS: i64 = 14;
const DATE_FORMAT: &str = "%Y-%m-%d";
const EXTENSION: &str = "log";

/// `None` keeps logs on stderr only, as the reference native demo does.
pub fn init(mode: Mode, directory: Option<&Path>) {
    let prefix = match mode {
        Mode::Dev => "prototype",
        Mode::Production => "nexa-gpui",
    };
    let file = directory.and_then(|directory| {
        fs::create_dir_all(directory).ok()?;
        Some(DailyFile::new(directory.to_path_buf(), prefix))
    });
    let writer = match file {
        Some(file) => BoxMakeWriter::new(Mutex::new(file).and(std::io::stderr)),
        None => BoxMakeWriter::new(std::io::stderr),
    };

    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(writer)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,nexa=info".into()),
        )
        .init();

    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(operation = "panic", panic = %info, "Prototype panicked");
        previous(info);
    }));
}

/// Appends to `<prefix>-YYYY-MM-DD.log`, switching to a new file when the
/// local date changes so a long session does not keep writing to yesterday's.
struct DailyFile {
    directory: PathBuf,
    prefix: &'static str,
    date: NaiveDate,
    file: Option<File>,
}

impl DailyFile {
    fn new(directory: PathBuf, prefix: &'static str) -> Self {
        let date = today();
        let file = open(&directory, prefix, date);
        prune(&directory, prefix, date);

        Self {
            directory,
            prefix,
            date,
            file,
        }
    }

    fn rotate_if_needed(&mut self) {
        let date = today();
        if date == self.date {
            return;
        }

        self.date = date;
        self.file = open(&self.directory, self.prefix, date);
        prune(&self.directory, self.prefix, date);
    }
}

impl Write for DailyFile {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.rotate_if_needed();

        // Logging to stderr continues when the file is unavailable.
        match self.file.as_mut() {
            Some(file) => file.write(buffer),
            None => Ok(buffer.len()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.file.as_mut() {
            Some(file) => file.flush(),
            None => Ok(()),
        }
    }
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn file_name(prefix: &str, date: NaiveDate) -> String {
    format!("{prefix}-{}.{EXTENSION}", date.format(DATE_FORMAT))
}

/// The date of a file this writer created, or `None` for any other name.
fn parse_date(prefix: &str, name: &str) -> Option<NaiveDate> {
    let date = name
        .strip_prefix(prefix)?
        .strip_prefix('-')?
        .strip_suffix(EXTENSION)?
        .strip_suffix('.')?;

    NaiveDate::parse_from_str(date, DATE_FORMAT).ok()
}

fn open(directory: &Path, prefix: &str, date: NaiveDate) -> Option<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join(file_name(prefix, date)))
        .ok()
}

/// Removes dated files older than the retention window; other files, such as
/// the undated log of earlier versions, are left alone.
fn prune(directory: &Path, prefix: &str, today: NaiveDate) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let oldest = today - Duration::days(RETENTION_DAYS);

    for entry in entries.flatten() {
        let name = entry.file_name();
        let expired = name
            .to_str()
            .and_then(|name| parse_date(prefix, name))
            .is_some_and(|date| date < oldest);

        if expired {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn names_files_by_prefix_and_date() {
        assert_eq!(
            file_name("nexa-gpui", date(2026, 12, 8)),
            "nexa-gpui-2026-12-08.log"
        );
    }

    #[test]
    fn parses_only_its_own_dated_names() {
        assert_eq!(
            parse_date("nexa-gpui", "nexa-gpui-2026-12-08.log"),
            Some(date(2026, 12, 8))
        );
        assert_eq!(parse_date("nexa-gpui", "nexa-gpui.log"), None);
        assert_eq!(parse_date("nexa-gpui", "prototype-2026-12-08.log"), None);
        assert_eq!(parse_date("nexa-gpui", "nexa-gpui-2026-13-40.log"), None);
    }

    #[test]
    fn prunes_only_expired_dated_files() {
        let directory = tempfile::tempdir().unwrap();
        let today = date(2026, 12, 20);
        let old = directory.path().join("prototype-2026-12-01.log");
        let recent = directory.path().join("prototype-2026-12-10.log");
        let legacy = directory.path().join("prototype.log");
        let other_mode = directory.path().join("nexa-gpui-2026-12-01.log");
        for path in [&old, &recent, &legacy, &other_mode] {
            fs::write(path, b"x").unwrap();
        }

        prune(directory.path(), "prototype", today);

        assert!(!old.exists());
        assert!(recent.exists());
        assert!(legacy.exists());
        assert!(other_mode.exists());
    }

    #[test]
    fn writes_into_the_file_of_the_current_date() {
        let directory = tempfile::tempdir().unwrap();
        let mut file = DailyFile::new(directory.path().to_path_buf(), "prototype");

        file.write_all(b"first\n").unwrap();
        // A date change switches to a new file instead of reusing the old one.
        file.date = date(2000, 1, 1);
        file.write_all(b"second\n").unwrap();

        let current = directory.path().join(file_name("prototype", today()));
        assert_eq!(fs::read_to_string(current).unwrap(), "first\nsecond\n");
        assert_eq!(file.date, today());
    }
}
