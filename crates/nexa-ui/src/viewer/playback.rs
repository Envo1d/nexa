//! Continuing a video from where it was left.

use std::time::Duration;

use gpui::Context;
use nexa_platform::config::TrackMemory;

use crate::{
    Gallery,
    toasts::{ToastAction, ToastKind},
};

/// How far playback moves before the position is written again, so that
/// closing Nexa loses little.
const SAVE_STEP: Duration = Duration::from_secs(10);
const TOAST_KEY: &str = "resume-video";

impl Gallery {
    fn playing_file_key(&self) -> Option<u64> {
        let entry = self.entries.get(self.selected?)?;

        (entry.video && !entry.demo).then(|| TrackMemory::file_key(&entry.path))
    }

    /// Seeks a just opened video to where it was left and offers to start over.
    /// A slideshow plays every video from the start.
    pub(super) fn resume_playback(&mut self, cx: &mut Context<Self>) {
        self.viewer_state.saved_position = Duration::ZERO;

        if self.slideshow.is_some() {
            return;
        }
        let Some(key) = self.playing_file_key() else {
            return;
        };
        let Some(position) = self.settings.store.playback_memory().position(key) else {
            return;
        };

        tracing::info!(operation = "viewer_resume", "Resuming video");
        self.viewer_state.saved_position = position;
        self.seek_video_to(position, cx);

        let message = nexa_util::i18n::text("Продолжено с {time}")
            .replace("{time}", &super::video::time(position.as_secs_f64()));
        self.toasts.push_keyed(
            TOAST_KEY,
            ToastKind::Info,
            message,
            None,
            Some(ToastAction::RestartVideo(key)),
            false,
        );
    }

    pub(crate) fn restart_video(&mut self, key: u64, cx: &mut Context<Self>) {
        if self.viewer && self.playing_file_key() == Some(key) {
            self.seek_video_to(Duration::ZERO, cx);
        }
    }

    /// Writes the position once playback has moved far enough.
    pub(super) fn track_playback(&mut self, cx: &mut Context<Self>) {
        let Some(player) = &self.player else {
            return;
        };

        let moved = player
            .read(cx)
            .elapsed(cx)
            .abs_diff(self.viewer_state.saved_position);
        if moved >= SAVE_STEP {
            self.remember_playback(cx);
        }
    }

    /// Keeps the position of the open video for its next opening.
    pub(super) fn remember_playback(&mut self, cx: &mut Context<Self>) {
        // Before the first frame, or while a seek is pending, the player does
        // not yet report where the viewer is.
        let settling = self.viewer_state.loading || self.viewer_state.seek_started.is_some();
        if settling || self.slideshow.is_some() {
            return;
        }
        let Some(key) = self.playing_file_key() else {
            return;
        };
        let Some(player) = &self.player else {
            return;
        };
        let player = player.read(cx);
        let Some(duration) = player.total_duration(cx) else {
            return;
        };
        let position = player.elapsed(cx);

        let mut memory = self.settings.store.playback_memory().clone();
        memory.remember(key, position, duration);
        self.viewer_state.saved_position = position;

        // The store logs a failed save.
        let _ = self.settings.store.save_playback_memory(memory);
    }
}
