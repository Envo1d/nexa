use std::time::{Duration, Instant};

use super::{answered, probe};

fn wait_for_answer(path: std::path::PathBuf) -> bool {
    let receiver = probe(path);
    let started = Instant::now();
    while !answered(&receiver) {
        if started.elapsed() > Duration::from_secs(5) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    true
}

#[test]
fn probe_answers_for_a_readable_file() {
    let path = std::env::temp_dir().join(format!("nexa-probe-{}.bin", std::process::id()));
    std::fs::write(&path, b"data").unwrap();

    assert!(wait_for_answer(path.clone()));

    std::fs::remove_file(path).unwrap();
}

#[test]
fn probe_answers_for_a_missing_file() {
    let path = std::env::temp_dir().join("nexa-probe-missing-file.bin");

    assert!(wait_for_answer(path));
}
