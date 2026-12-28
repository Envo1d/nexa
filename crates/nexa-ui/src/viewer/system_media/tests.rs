use std::time::{Duration, Instant};

use super::{Report, adjacent_video};

fn report(playing: bool, position: u64, at: Instant) -> Report {
    Report {
        playing,
        position: Duration::from_secs(position),
        length: Duration::from_secs(100),
        rate: 1.0,
        at,
    }
}

#[test]
fn reports_a_position_only_when_windows_would_be_wrong() {
    let start = Instant::now();
    let later = |seconds| start + Duration::from_secs(seconds);
    let playing = report(true, 10, start);

    assert!(!playing.outdated_by(&report(true, 12, later(2))));
    assert!(playing.outdated_by(&report(true, 40, later(2))));
    assert!(playing.outdated_by(&report(false, 12, later(2))));
    assert!(playing.outdated_by(&report(true, 15, later(5))));

    let paused = report(false, 10, start);

    assert!(!paused.outdated_by(&report(false, 10, later(60))));
    assert!(paused.outdated_by(&report(false, 30, later(60))));
}

#[test]
fn moves_between_videos_past_images() {
    let order = [4, 2, 7, 1];
    let video = |index| index != 2;

    assert_eq!(adjacent_video(&order, 4, 1, video), Some(7));
    assert_eq!(adjacent_video(&order, 7, -1, video), Some(4));
    assert_eq!(adjacent_video(&order, 1, 1, video), None);
    assert_eq!(adjacent_video(&order, 4, -1, video), None);
    assert_eq!(adjacent_video(&order, 9, 1, video), None);
}
