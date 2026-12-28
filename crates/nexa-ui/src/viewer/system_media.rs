//! Reports the viewer's video to the Windows media panel and obeys its
//! buttons. Images, comparisons and demo records are not reported.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use gpui::{Context, Task, Window};
use nexa_platform::media_controls::{Artwork, Command, MediaControls, PlaybackState};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::Gallery;

/// The longest a playing position goes unreported.
const REFRESH: Duration = Duration::from_secs(5);

/// A position this far from the expected one was moved by a seek.
const DRIFT: Duration = Duration::from_secs(1);

/// How often the player is read; a minimized window draws no frames that
/// would tell about changes.
const TICK: Duration = Duration::from_millis(500);

/// Edge of the panel's picture, the size the cards already cache.
const ARTWORK_EDGE: u32 = 512;

#[derive(Default)]
pub(super) struct SystemMedia {
    controls: Option<MediaControls>,
    /// Windows refused once; it is not asked again this session.
    unavailable: bool,
    /// The file in the panel.
    file: Option<PathBuf>,
    reported: Option<Report>,
    navigation: Option<(bool, bool)>,
    ticker: Option<Task<()>>,
    listener: Option<Task<()>>,
}

#[derive(Clone, Copy)]
struct Report {
    playing: bool,
    position: Duration,
    length: Duration,
    rate: f64,
    at: Instant,
}

impl Report {
    /// Whether Windows, moving the position on from `self`, would now be wrong.
    fn outdated_by(&self, next: &Report) -> bool {
        let changed =
            self.playing != next.playing || self.length != next.length || self.rate != next.rate;
        if changed {
            return true;
        }

        let since = next.at.saturating_duration_since(self.at);
        let expected = if self.playing {
            self.position + since.mul_f64(self.rate.max(0.0))
        } else {
            self.position
        };
        let moved = next.position.abs_diff(expected) > DRIFT && next.position != self.length;

        moved || (next.playing && since >= REFRESH)
    }
}

/// The nearest video before or after `current` in `order`.
fn adjacent_video(
    order: &[usize],
    current: usize,
    direction: isize,
    video: impl Fn(usize) -> bool,
) -> Option<usize> {
    let position = order.iter().position(|index| *index == current)?;

    if direction > 0 {
        order[position + 1..].iter().copied().find(|&i| video(i))
    } else {
        order[..position].iter().rev().copied().find(|&i| video(i))
    }
}

/// A failed report only leaves the panel behind; playback goes on.
fn report(result: windows::core::Result<()>) {
    if let Err(error) = result {
        tracing::warn!(
            operation = "system_media",
            code = error.code().0,
            "Windows media panel update failed"
        );
    }
}

impl Gallery {
    /// Connects the window to the media panel the first time a video opens.
    pub(super) fn prepare_system_media(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let media = &self.viewer_state.system_media;
        if media.controls.is_some() || media.unavailable {
            return;
        }

        let handle = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw());
        let Ok(RawWindowHandle::Win32(handle)) = handle else {
            tracing::warn!(operation = "system_media", "Window handle unavailable");
            return;
        };

        let (sender, receiver) = async_channel::unbounded();
        let controls = MediaControls::new(handle.hwnd.get(), move |command| {
            // Fails only once the window is closing.
            let _ = sender.try_send(command);
        });
        let controls = match controls {
            Ok(controls) => controls,
            Err(error) => {
                tracing::warn!(
                    operation = "system_media",
                    code = error.code().0,
                    "Windows media panel is unavailable"
                );
                self.viewer_state.system_media.unavailable = true;
                return;
            }
        };

        tracing::info!(operation = "system_media", "Windows media panel connected");
        let listener = cx.spawn_in(window, async move |this, cx| {
            while let Ok(command) = receiver.recv().await {
                let handled = this.update_in(cx, |this, window, cx| {
                    this.run_media_command(command, window, cx)
                });
                if handled.is_err() {
                    break;
                }
            }
        });
        self.viewer_state.system_media.controls = Some(controls);
        self.viewer_state.system_media.listener = Some(listener);
    }

    /// Puts the just opened video in the panel.
    pub(super) fn show_system_media(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected.and_then(|index| self.entries.get(index)) else {
            return;
        };
        if !entry.video || entry.demo {
            return;
        }
        let Some(controls) = &self.viewer_state.system_media.controls else {
            return;
        };

        let title = self
            .player
            .as_ref()
            .and_then(|player| player.read(cx).media_title(cx))
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| entry.title.clone());
        let path = entry.path.clone();
        report(controls.show(&title, entry.details.artist.as_deref()));

        let ticker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this
                    .update(cx, |this, cx| this.sync_system_media(cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let media = &mut self.viewer_state.system_media;
        media.file = Some(path.clone());
        media.reported = None;
        media.navigation = None;
        media.ticker = Some(ticker);

        self.load_media_artwork(path, cx);
        self.sync_system_media(cx);
    }

    fn load_media_artwork(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let cache = self.settings.cache.clone();
        let (sender, receiver) = async_channel::bounded(1);
        let source = path.clone();

        // Not a GPUI worker: Shell thumbnails need their own COM apartment.
        let spawned = std::thread::Builder::new()
            .name("nexa-media-artwork".into())
            .spawn(move || {
                let _ = sender.send_blocking(artwork(&cache, &source));
            });
        if let Err(error) = spawned {
            tracing::warn!(
                operation = "system_media",
                reason = %error,
                "Artwork thread could not start"
            );
            return;
        }

        cx.spawn(async move |this, cx| {
            let Ok(Some(artwork)) = receiver.recv().await else {
                return;
            };
            let _ = this.update(cx, |this, _| {
                let media = &this.viewer_state.system_media;
                let current = media.file.as_ref() == Some(&path);
                if let Some(controls) = media.controls.as_ref().filter(|_| current) {
                    report(controls.set_artwork(&artwork));
                }
            });
        })
        .detach();
    }

    /// Passes on what changed since the last report.
    pub(super) fn sync_system_media(&mut self, cx: &mut Context<Self>) {
        if self.viewer_state.system_media.file.is_none() {
            return;
        }
        let Some(player) = &self.player else {
            return;
        };
        let player = player.read(cx);
        let next = Report {
            playing: player.playing(cx),
            position: player.elapsed(cx),
            length: player.total_duration(cx).unwrap_or_default(),
            rate: player.rate(cx),
            at: Instant::now(),
        };
        let navigation = (
            self.media_neighbor(-1).is_some(),
            self.media_neighbor(1).is_some() || self.media_has_more(),
        );

        let media = &mut self.viewer_state.system_media;
        let Some(controls) = &media.controls else {
            return;
        };
        if media.navigation != Some(navigation) {
            media.navigation = Some(navigation);
            report(controls.set_navigation(navigation.0, navigation.1));
        }
        let outdated = media
            .reported
            .is_none_or(|previous| previous.outdated_by(&next));
        if outdated {
            media.reported = Some(next);
            report(controls.set_state(if next.playing {
                PlaybackState::Playing
            } else {
                PlaybackState::Paused
            }));
            report(controls.set_timeline(next.position, next.length, next.rate));
        }
    }

    /// Called whenever the player is released. The entry stays while another
    /// video is opening, so the panel does not blink between two files.
    pub(super) fn system_media_released(&mut self, cx: &mut Context<Self>) {
        if self.viewer_state.system_media.file.is_none() {
            return;
        }
        self.viewer_state.system_media.file = None;
        self.viewer_state.system_media.ticker = None;

        let gallery = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = gallery.update(cx, |this, cx| this.settle_system_media(cx));
        });
    }

    /// Marks the entry as changing or removes it, by what the viewer does now.
    pub(super) fn settle_system_media(&mut self, _: &mut Context<Self>) {
        let opening_video = self.viewer
            && self.viewer_state.loading
            && self
                .selected
                .and_then(|index| self.entries.get(index))
                .is_some_and(|entry| entry.video && !entry.demo);
        let Some(controls) = &self.viewer_state.system_media.controls else {
            return;
        };

        if opening_video {
            report(controls.set_state(PlaybackState::Changing));
        } else if self.player.is_none() {
            report(controls.hide());
        }
    }

    fn media_order(&self) -> Vec<usize> {
        match self
            .slideshow
            .as_ref()
            .and_then(|slideshow| slideshow.files())
        {
            Some(files) => files
                .iter()
                .filter_map(|file| self.entries.iter().position(|entry| entry.path == *file))
                .collect(),
            None => self.visible.clone(),
        }
    }

    fn media_neighbor(&self, direction: isize) -> Option<usize> {
        adjacent_video(&self.media_order(), self.selected?, direction, |index| {
            self.entries.get(index).is_some_and(|entry| entry.video)
        })
    }

    fn media_has_more(&self) -> bool {
        let selection = self
            .slideshow
            .as_ref()
            .is_some_and(|slideshow| slideshow.files().is_some());
        let more = if self.stage {
            self.stage_browse.has_more
        } else {
            self.library_has_more
        };

        more && !selection
    }

    fn run_media_command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if !self.viewer || self.player.is_none() {
            return;
        }
        tracing::debug!(operation = "system_media", ?command, "Media panel command");

        match command {
            Command::Play => self.set_media_playing(true, window, cx),
            Command::Pause => self.set_media_playing(false, window, cx),
            Command::Seek(to) => self.seek_video_to(to, cx),
            Command::Next => self.move_to_video(1, window, cx),
            Command::Previous => self.move_to_video(-1, window, cx),
        }
        self.sync_system_media(cx);
    }

    fn set_media_playing(&mut self, play: bool, window: &mut Window, cx: &mut Context<Self>) {
        let slideshow_paused = self.slideshow.as_ref().map(|slideshow| slideshow.paused());
        if slideshow_paused == Some(play) {
            self.toggle_slideshow_pause(window, cx);
        }

        let playing = self
            .player
            .as_ref()
            .is_some_and(|player| player.read(cx).playing(cx));
        if playing != play {
            self.toggle_video(cx);
        }
    }

    /// Images are passed over: they would take the entry out of the panel and
    /// its buttons with it.
    fn move_to_video(&mut self, direction: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.viewer_state.saving {
            return;
        }
        let Some(next) = self.media_neighbor(direction) else {
            if direction > 0 && self.media_has_more() {
                if self.stage {
                    self.load_more_stage(cx);
                } else {
                    self.load_more_library(cx);
                }
            }
            return;
        };

        self.selected = Some(next);
        self.open_viewer(window, cx);
    }
}

/// The card picture of a video as PNG, which every Windows can show.
fn artwork(
    cache: &nexa_media::preview_cache::PreviewCache,
    path: &std::path::Path,
) -> Option<Artwork> {
    // A missing picture is logged by the cache; the panel does without it.
    let preview = cache.load_or_generate(path, ARTWORK_EDGE).ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    preview
        .image
        .write_to(&mut png, image::ImageFormat::Png)
        .ok()?;

    Artwork::from_encoded(png.get_ref())
        .inspect_err(|error| {
            tracing::warn!(
                operation = "system_media",
                code = error.code().0,
                "Artwork could not be prepared"
            );
        })
        .ok()
}

#[cfg(test)]
mod tests;
