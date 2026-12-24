use std::time::{Duration, Instant};

use super::{ToastKind, Toasts};

const EXIT: Duration = Duration::from_millis(180);

#[test]
fn closed_toast_stays_until_its_exit_ends() {
    let mut toasts = Toasts::default();
    let id = toasts.push(ToastKind::Info, "one");
    let now = Instant::now();

    toasts.close(id, now, EXIT);

    assert!(!toasts.contains(id));
    assert_eq!(toasts.items.len(), 1);
    assert_eq!(toasts.next_delay(now, EXIT), Some(EXIT));
    assert!(toasts.expire(now + EXIT, EXIT));
    assert!(toasts.items.is_empty());
}

#[test]
fn closing_without_an_exit_removes_the_toast_at_once() {
    let mut toasts = Toasts::default();
    let id = toasts.push(ToastKind::Info, "one");

    toasts.close(id, Instant::now(), Duration::ZERO);

    assert!(toasts.items.is_empty());
}

#[test]
fn hovering_holds_timers_but_not_an_exit() {
    let mut toasts = Toasts::default();
    let closed = toasts.push(ToastKind::Info, "closed");
    let kept = toasts.push(ToastKind::Info, "kept");
    let now = Instant::now();
    toasts.close(closed, now, EXIT);
    toasts.set_paused(true);

    let later = now + Duration::from_secs(60);

    assert!(toasts.expire(later, EXIT));
    assert!(toasts.contains(kept));
    assert_eq!(toasts.items.len(), 1);
    assert_eq!(toasts.next_delay(later, EXIT), None);
}

#[test]
fn expired_toast_starts_its_exit() {
    let mut toasts = Toasts::default();
    let id = toasts.push(ToastKind::Info, "one");
    let later = Instant::now() + Duration::from_secs(5);

    assert!(toasts.expire(later, EXIT));

    assert!(!toasts.contains(id));
    assert_eq!(toasts.items.len(), 1);
}
