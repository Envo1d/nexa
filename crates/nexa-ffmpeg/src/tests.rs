use std::io::{Seek, SeekFrom, Write};

use super::*;

fn archive(entries: &[(&str, &[u8])]) -> File {
    let mut file = tempfile::tempfile().unwrap();
    {
        let mut writer = zip::ZipWriter::new(&mut file);
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }
    file.seek(SeekFrom::Start(0)).unwrap();
    file
}

fn full_archive() -> File {
    archive(&[
        (
            "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1/LICENSE.txt",
            b"license",
        ),
        (
            "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1/bin/avcodec-63.dll",
            b"codec",
        ),
        (
            "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1/bin/avutil-61.dll",
            b"util",
        ),
        (
            "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1/bin/swresample-7.dll",
            b"resample",
        ),
        (
            "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1/bin/ffmpeg.exe",
            b"exe",
        ),
        (
            "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1/lib/avcodec-63.dll",
            b"wrong folder",
        ),
    ])
}

#[test]
fn extracts_the_program_its_libraries_and_the_license() {
    let root = tempfile::tempdir().unwrap();
    let dir = install_dir(root.path());
    fs::create_dir_all(dir.parent().unwrap()).unwrap();

    extract(full_archive(), &dir, &AtomicBool::new(false)).unwrap();

    assert!(is_installed(&dir));
    assert_eq!(fs::read(dir.join("avcodec-63.dll")).unwrap(), b"codec");
    assert!(dir.join(LICENSE_FILE).is_file());
    assert!(is_complete(&dir));
    assert!(!dir.with_extension(PARTIAL_SUFFIX).exists());
}

#[test]
fn missing_library_leaves_no_installation() {
    let root = tempfile::tempdir().unwrap();
    let dir = install_dir(root.path());
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    let broken = archive(&[
        ("x/bin/ffmpeg.exe", b"exe"),
        ("x/bin/avcodec-63.dll", b"codec"),
        ("x/bin/avutil-61.dll", b"u"),
    ]);

    let error = extract(broken, &dir, &AtomicBool::new(false)).unwrap_err();

    assert!(matches!(error, Error::MissingLibrary("swresample-7.dll")));
    assert!(!dir.exists());
    assert!(!dir.with_extension(PARTIAL_SUFFIX).exists());
}

#[test]
fn replaces_an_incomplete_earlier_installation() {
    let root = tempfile::tempdir().unwrap();
    let dir = install_dir(root.path());
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("avcodec-63.dll"), b"old").unwrap();
    assert!(!is_installed(&dir));

    extract(full_archive(), &dir, &AtomicBool::new(false)).unwrap();

    assert_eq!(fs::read(dir.join("avcodec-63.dll")).unwrap(), b"codec");
    assert!(is_installed(&dir));
}

#[test]
fn cancelled_extraction_publishes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let dir = install_dir(root.path());
    fs::create_dir_all(dir.parent().unwrap()).unwrap();

    let error = extract(full_archive(), &dir, &AtomicBool::new(true)).unwrap_err();

    assert!(matches!(error, Error::Cancelled));
    assert!(!dir.exists());
}

#[test]
fn checksum_is_compared_case_insensitively() {
    assert!(verify("ABCDEF", "abcdef").is_ok());
    assert!(matches!(verify("00", "01"), Err(Error::ChecksumMismatch)));
}

#[test]
fn pinned_release_describes_the_cadence_build() {
    assert_eq!(RELEASE.sha256.len(), 64);
    assert!(RELEASE.url.starts_with("https://"));
    assert!(RELEASE.url.contains(RELEASE.build) && RELEASE.url.contains("autobuild-20"));
    assert!(!RELEASE.url.contains("latest"));
    assert!(REQUIRED_LIBRARIES.iter().all(|name| name.ends_with(".dll")));
}

#[test]
fn hex_encodes_bytes() {
    assert_eq!(hex(&[0x0a, 0xff]), "0aff");
}

fn folder_with(root: &Path, name: &str, libraries: &[&str]) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    for library in libraries {
        fs::write(dir.join(library), b"library").unwrap();
    }
    dir
}

#[test]
fn finds_the_folder_with_every_library_on_the_path() {
    let root = tempfile::tempdir().unwrap();
    let empty = folder_with(root.path(), "empty", &[]);
    let ffmpeg = folder_with(root.path(), "ffmpeg", &REQUIRED_LIBRARIES);

    assert_eq!(find_in([empty, ffmpeg.clone()]), Some(ffmpeg));
}

#[test]
fn reports_nothing_when_no_folder_has_the_libraries() {
    let root = tempfile::tempdir().unwrap();
    let empty = folder_with(root.path(), "empty", &[]);

    assert_eq!(find_in([empty, root.path().join("missing")]), None);
    assert_eq!(find_in([]), None);
}

#[test]
fn ignores_a_folder_with_only_some_libraries() {
    let root = tempfile::tempdir().unwrap();
    let partial = folder_with(root.path(), "partial", &REQUIRED_LIBRARIES[..2]);

    assert_eq!(find_in([partial]), None);
}

#[test]
fn a_decoder_only_installation_is_not_complete() {
    let root = tempfile::tempdir().unwrap();
    let dir = folder_with(root.path(), "decoder", &REQUIRED_LIBRARIES);

    assert!(is_installed(&dir));
    assert!(!is_complete(&dir));
    assert_ne!(decoder_dir(root.path()), install_dir(root.path()));
}

#[test]
fn entries_outside_bin_and_paths_that_climb_are_not_extracted() {
    let root = tempfile::tempdir().unwrap();
    let dir = install_dir(root.path());
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    let hostile = archive(&[
        ("x/bin/ffmpeg.exe", b"exe"),
        ("x/bin/avcodec-63.dll", b"c"),
        ("x/bin/avutil-61.dll", b"u"),
        ("x/bin/swresample-7.dll", b"s"),
        ("x/bin/../../escape.dll", b"e"),
        ("x/bin/ffplay.exe", b"p"),
    ]);

    extract(hostile, &dir, &AtomicBool::new(false)).unwrap();

    assert!(!dir.join("escape.dll").exists());
    assert!(!dir.parent().unwrap().join("escape.dll").exists());
    assert!(!dir.join("ffplay.exe").exists());
}
