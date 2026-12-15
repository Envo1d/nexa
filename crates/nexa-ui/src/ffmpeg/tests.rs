use std::path::Path;

use nexa_platform::config::{Paths, Store};

use super::*;

fn state(directory: &Path) -> State {
    let paths = Paths {
        config: directory.join("settings.json"),
        database: directory.join("db").join("vault.db"),
        logs: directory.join("logs"),
        cache: directory.join("cache"),
    };

    State::new(&Store::in_memory(paths))
}

#[test]
fn missing_libraries_are_not_installed() {
    let directory = tempfile::tempdir().unwrap();
    let state = state(directory.path());

    assert!(!state.installed());
    assert!(state.installed_dir().is_none());
    assert!(!state.busy());
}

#[test]
fn installed_libraries_are_detected_below_the_data_root() {
    let directory = tempfile::tempdir().unwrap();
    let install = nexa_ffmpeg::install_dir(directory.path());
    std::fs::create_dir_all(&install).unwrap();
    for name in nexa_ffmpeg::REQUIRED_LIBRARIES {
        std::fs::write(install.join(name), b"library").unwrap();
    }
    let state = state(directory.path());

    assert!(state.installed());
    assert_eq!(state.installed_dir(), Some(install));
}

#[test]
fn progress_moves_through_the_installation_phases() {
    let directory = tempfile::tempdir().unwrap();
    let mut state = state(directory.path());

    state.apply(Progress::Downloading { done: 5, total: 10 });
    assert!(state.busy());
    assert_eq!(state.phase, Phase::Downloading { done: 5, total: 10 });
    state.apply(Progress::Verifying);
    assert_eq!(state.phase, Phase::Verifying);
    state.apply(Progress::Extracting);
    assert_eq!(state.phase, Phase::Extracting);

    state.phase = Phase::Failed("error".into());
    assert!(!state.busy());
}

#[test]
fn a_system_copy_counts_as_available_without_an_own_install() {
    let directory = tempfile::tempdir().unwrap();
    let mut state = state(directory.path());
    state.system = Some(directory.path().join("system"));

    assert!(!state.installed());
    assert!(state.on_system());
    assert!(state.available());
    assert_eq!(state.source(), Some(Source::System));
}

#[test]
fn the_own_copy_is_loaded_before_the_system_one() {
    let directory = tempfile::tempdir().unwrap();
    let install = nexa_ffmpeg::install_dir(directory.path());
    std::fs::create_dir_all(&install).unwrap();
    for name in nexa_ffmpeg::REQUIRED_LIBRARIES {
        std::fs::write(install.join(name), b"library").unwrap();
    }
    let mut state = state(directory.path());
    state.system = Some(directory.path().join("system"));

    assert!(state.available());
    assert_eq!(state.source(), Some(Source::Own(install)));
}

#[test]
fn nothing_is_available_without_either_copy() {
    let directory = tempfile::tempdir().unwrap();
    let mut state = state(directory.path());
    state.system = None;

    assert!(!state.available());
    assert_eq!(state.source(), None);
}
