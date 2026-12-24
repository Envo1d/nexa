//! Keeps a closed dialog or menu on screen while it fades out.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use gpui::{Div, Window, div, prelude::*};

/// Exit of a dialog and its dimming layer.
pub(crate) const DIALOG_OUT: Duration = Duration::from_millis(150);
/// Exit of a menu or popover.
pub(crate) const MENU_OUT: Duration = Duration::from_millis(100);
/// Time for the frame without the element to reach the screen.
const PRESENT_MARGIN: Duration = Duration::from_millis(50);

/// Until when a leaving element may still be in the presented frame.
static VISIBLE_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether a capture of the window could still contain a leaving element.
pub(crate) fn leaving_visible() -> bool {
    VISIBLE_UNTIL
        .lock()
        .ok()
        .and_then(|until| *until)
        .is_some_and(|until| Instant::now() < until)
}

/// Swallows the pointer over a leaving element; add it as the last child.
pub(crate) fn blocker() -> Div {
    div().absolute().inset_0().occlude()
}

struct Departure<T> {
    value: T,
    started: Instant,
    duration: Duration,
}

impl<T> Departure<T> {
    /// Exit progress, or `None` once the animation has finished.
    fn progress(&self, now: Instant) -> Option<f32> {
        let elapsed = now.saturating_duration_since(self.started).as_secs_f32();
        let progress = elapsed / self.duration.as_secs_f32();

        // Never zero: zero means the element is open.
        (progress < 1.0).then(|| super::bezier(super::ENTER, progress).max(0.001))
    }
}

/// At most one closed value that is still fading out.
pub(crate) struct Leaving<T>(Option<Departure<T>>);

impl<T> Default for Leaving<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> Leaving<T> {
    /// Starts the exit of `value`. Without Windows animations it is dropped.
    pub(crate) fn start(&mut self, value: T, duration: Duration) {
        if !super::enabled() {
            return;
        }

        let started = Instant::now();
        if let Ok(mut until) = VISIBLE_UNTIL.lock() {
            let end = started + duration + PRESENT_MARGIN;
            *until = Some(until.map_or(end, |current| current.max(end)));
        }
        self.0 = Some(Departure {
            value,
            started,
            duration,
        });
    }

    pub(crate) fn cancel(&mut self) {
        self.0 = None;
    }

    /// Takes the value out for one frame with its exit progress; hand it back
    /// with `put_back`. Asks for the next frame while it is leaving.
    pub(crate) fn take(&mut self, window: &mut Window) -> Option<(T, f32, Ticket)> {
        let departure = self.0.take()?;
        let progress = departure.progress(Instant::now());

        // One more frame after the last one removes the element.
        window.request_animation_frame();

        progress.map(|progress| {
            let ticket = Ticket {
                started: departure.started,
                duration: departure.duration,
            };
            (departure.value, progress, ticket)
        })
    }

    pub(crate) fn put_back(&mut self, value: T, ticket: Ticket) {
        self.0 = Some(Departure {
            value,
            started: ticket.started,
            duration: ticket.duration,
        });
    }
}

pub(crate) struct Ticket {
    started: Instant,
    duration: Duration,
}

/// Follows a popover that is rebuilt from a small value, and keeps showing that
/// value for a moment after it has closed.
pub(crate) struct Trail<T> {
    open: Option<T>,
    leaving: Leaving<T>,
    shown: Option<(T, f32)>,
}

impl<T> Default for Trail<T> {
    fn default() -> Self {
        Self {
            open: None,
            leaving: Leaving::default(),
            shown: None,
        }
    }
}

impl<T: Clone> Trail<T> {
    /// Call once per frame, before the popover is built.
    pub(crate) fn follow(&mut self, open: Option<T>, window: &mut Window) {
        if open.is_some() {
            self.leaving.cancel();
        } else if let Some(closed) = self.open.take() {
            self.leaving.start(closed, MENU_OUT);
        }
        self.open = open;

        self.shown = match &self.open {
            Some(value) => Some((value.clone(), 0.0)),
            None => self.leaving.take(window).map(|(value, progress, ticket)| {
                self.leaving.put_back(value.clone(), ticket);
                (value, progress)
            }),
        };
    }

    /// The value to draw and its exit progress, zero while open.
    pub(crate) fn shown(&self) -> Option<(T, f32)> {
        self.shown.clone()
    }
}
