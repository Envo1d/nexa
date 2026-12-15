//! The viewer's video player, over `cadence-gpui` (ADR-174).
//!
//! cadence opens a file synchronously, so opening runs on its own thread
//! while the viewer keeps its loading state. It has no mute, so the player
//! keeps the chosen volume. The volume, repeat and speed
//! come from the saved preferences.

use std::{path::PathBuf, time::Duration, time::Instant};

use cadence_gpui::{
    VideoPlayer, VideoPlayerEvent,
    cadence::{Player as Engine, PlayerError, TagKey},
};
use gpui::{
    App, AppContext, Context, Entity, EventEmitter, IntoElement, Render, Styled, Subscription,
    Window,
};
use nexa_platform::config::PlayerPrefs;

use crate::Gallery;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FrameStats {
    pub(super) dropped: u64,
    pub(super) total: u64,
}

pub(crate) struct Player {
    inner: Entity<VideoPlayer>,
    volume: f32,
    muted: bool,
    _subscriptions: [Subscription; 2],
}

pub(super) fn open(gallery: &mut Gallery, path: PathBuf, cx: &mut Context<Gallery>) {
    let generation = gallery.viewer_state.generation;
    let started = Instant::now();
    let (sender, receiver) = async_channel::bounded(1);

    // Not a GPUI worker: the audio backend initializes COM on this thread.
    let spawned = std::thread::Builder::new()
        .name("nexa-video-open".into())
        .spawn(move || {
            let _ = sender.send_blocking(Engine::open(path));
        });
    if let Err(error) = spawned {
        tracing::error!(
            operation = "media_viewer",
            reason = %error,
            "Video open thread could not start"
        );
        gallery.fail_video(cx);
        return;
    }

    cx.spawn(async move |this, cx| {
        let opened = receiver.recv().await;

        let _ = this.update(cx, |this, cx| {
            let superseded = generation != this.viewer_state.generation || !this.viewer;
            if superseded {
                tracing::debug!(
                    operation = "media_viewer",
                    "Discarding a video opened for a closed view"
                );
                return;
            }

            match opened {
                // A skipped video stream would leave the viewer loading forever.
                Ok(Ok(engine)) if engine.video_stream().is_some() => {
                    tracing::info!(
                        operation = "media_viewer",
                        elapsed_ms = started.elapsed().as_millis() as u64,
                        "Video opened"
                    );
                    let prefs = this.settings.store.player_prefs();
                    let player = cx.new(|cx| Player::new(engine, prefs, true, cx));
                    this.attach_video_player(player, cx);
                }
                Ok(Ok(_)) => {
                    tracing::error!(operation = "media_viewer", "No playable video stream");
                    this.fail_video(cx);
                }
                // Engine errors can name files, so only their kind is logged.
                Ok(Err(error)) => {
                    tracing::error!(
                        operation = "media_viewer",
                        kind = error_kind(&error),
                        "Video could not be opened"
                    );
                    this.fail_video(cx);
                }
                Err(_) => {
                    tracing::error!(
                        operation = "media_viewer",
                        "Video open thread stopped without a result"
                    );
                    this.fail_video(cx);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// Opens a video for the comparison dialog; the result goes to `side`.
pub(crate) fn open_compare(
    gallery: &mut Gallery,
    side: usize,
    generation: u64,
    path: PathBuf,
    cx: &mut Context<Gallery>,
) {
    let prefs = gallery.settings.store.player_prefs();
    let (sender, receiver) = async_channel::bounded(1);

    // Not a GPUI worker: the audio backend initializes COM on this thread.
    let spawned = std::thread::Builder::new()
        .name("nexa-compare-open".into())
        .spawn(move || {
            let _ = sender.send_blocking(Engine::open(path));
        });
    if let Err(error) = spawned {
        tracing::error!(
            operation = "file_compare",
            reason = %error,
            "Video open thread could not start"
        );
        gallery.attach_compare_player(side, generation, None, cx);
        return;
    }

    cx.spawn(async move |this, cx| {
        let opened = receiver.recv().await;

        let _ = this.update(cx, |this, cx| {
            let player = match opened {
                Ok(Ok(engine)) if engine.video_stream().is_some() => {
                    // Both files play together, so only the first is audible.
                    let player = cx.new(|cx| Player::new(engine, prefs, false, cx));
                    if side != 0 {
                        player.update(cx, |player, cx| player.change_muted(true, cx));
                    }
                    Some(player)
                }
                Ok(Err(error)) => {
                    tracing::error!(
                        operation = "file_compare",
                        kind = error_kind(&error),
                        "Video could not be opened"
                    );
                    None
                }
                _ => {
                    tracing::error!(operation = "file_compare", "No playable video stream");
                    None
                }
            };
            this.attach_compare_player(side, generation, player, cx);
        });
    })
    .detach();
}

fn error_kind(error: &PlayerError) -> &'static str {
    match error {
        PlayerError::Pipeline(_) => "pipeline",
        PlayerError::Output(_) => "audio_output",
        PlayerError::Subtitle(_) => "subtitle",
    }
}

fn report_control(result: Result<(), PlayerError>) {
    if let Err(error) = result {
        tracing::warn!(
            operation = "media_viewer",
            kind = error_kind(&error),
            "Playback control failed"
        );
    }
}

impl Player {
    fn new(engine: Engine, prefs: PlayerPrefs, autoplay: bool, cx: &mut Context<Self>) -> Self {
        let inner = cx.new(|cx| VideoPlayer::new(engine, cx));
        let subscriptions = [
            cx.observe(&inner, |_, _, cx| cx.notify()),
            cx.subscribe(&inner, |_, _, event: &VideoPlayerEvent, cx| {
                cx.emit(event.clone());
            }),
        ];

        let player = Self {
            inner,
            volume: prefs.volume,
            muted: false,
            _subscriptions: subscriptions,
        };
        // Saved choices apply before the first sound and frame.
        player.apply_volume(cx);
        player.change_saved_rate(prefs.speed, cx);
        if autoplay {
            player.play(cx);
        }
        player
    }

    pub(crate) fn play(&self, cx: &mut Context<Self>) {
        let result = self.inner.update(cx, |inner, cx| inner.play(cx));
        report_control(result);
    }

    /// Pauses the engine so its audio stops at once; dropping the player
    /// afterwards then joins the decoder threads in silence.
    pub(crate) fn silence(&self, cx: &mut Context<Self>) {
        let result = self.inner.update(cx, |inner, cx| inner.pause(cx));
        report_control(result);
    }

    fn apply_volume(&self, cx: &mut Context<Self>) {
        let audible = if self.muted { 0.0 } else { self.volume };
        self.inner
            .update(cx, |inner, cx| inner.set_volume(audible, cx));
        cx.notify();
    }

    pub(crate) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        let result = self.inner.update(cx, |inner, cx| inner.toggle_pause(cx));
        report_control(result);
    }

    /// Plays again from the beginning.
    pub(super) fn restart(&mut self, cx: &mut Context<Self>) {
        self.seek_to(Duration::ZERO, cx);
        self.play(cx);
    }

    pub(crate) fn seek_to(&mut self, to: Duration, cx: &mut Context<Self>) {
        self.inner.update(cx, |inner, cx| inner.seek(to, cx));
    }

    pub(super) fn change_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        self.volume = volume;
        self.apply_volume(cx);
    }

    pub(crate) fn change_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        self.muted = muted;
        self.apply_volume(cx);
    }

    fn change_saved_rate(&self, rate: f64, cx: &mut Context<Self>) {
        self.inner.update(cx, |inner, cx| inner.set_speed(rate, cx));
    }

    pub(super) fn change_rate(&mut self, rate: f64, cx: &mut Context<Self>) {
        self.inner.update(cx, |inner, cx| inner.set_speed(rate, cx));
    }

    pub(crate) fn playing(&self, cx: &App) -> bool {
        self.inner.read(cx).is_playing()
    }

    pub(super) fn muted(&self) -> bool {
        self.muted
    }

    pub(super) fn level(&self) -> f32 {
        self.volume
    }

    pub(super) fn rate(&self, cx: &App) -> f64 {
        self.inner.read(cx).speed()
    }

    pub(crate) fn elapsed(&self, cx: &App) -> Duration {
        self.inner.read(cx).position()
    }

    pub(crate) fn total_duration(&self, cx: &App) -> Option<Duration> {
        self.inner.read(cx).duration()
    }

    pub(super) fn media_title(&self, cx: &App) -> Option<String> {
        self.inner
            .read(cx)
            .player()
            .tags()
            .get(&TagKey::Title)
            .map(str::to_owned)
    }

    /// The picture size as shown, after the container's rotation.
    pub(crate) fn frame_size(&self, cx: &App) -> Option<(u32, u32)> {
        let engine = self.inner.read(cx).player();
        engine
            .video_size()
            .map(|size| engine.video_rotation().apply(size))
    }

    pub(super) fn frame_stats(&self, cx: &App) -> FrameStats {
        let stats = self.inner.read(cx).player().stats();
        FrameStats {
            dropped: stats.frames_dropped,
            total: stats.frames_shown + stats.frames_dropped,
        }
    }

    pub(super) fn decoder_name(&self, cx: &App) -> Option<String> {
        self.inner
            .read(cx)
            .video_decoder()
            .map(|decoder| decoder.backend.to_owned())
    }
}

impl EventEmitter<VideoPlayerEvent> for Player {}

impl Render for Player {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        cadence_gpui::video_view(self.inner.clone()).size_full()
    }
}

/// Pays the one-time costs of the first open in the background.
///
/// With `ffmpeg`, the available FFmpeg libraries are loaded first so the
/// first video can already use them.
pub(crate) fn prewarm(ffmpeg: Option<crate::ffmpeg::Source>) {
    // Not a GPUI worker: the audio backend initializes COM on this thread.
    let spawned = std::thread::Builder::new()
        .name("nexa-video-prewarm".into())
        .spawn(move || {
            if let Some(source) = ffmpeg {
                // A failure is logged there; the platform decoders still work.
                let _ = crate::ffmpeg::load(&source);
            }
            let started = Instant::now();
            match cadence_gpui::cadence::prewarm(&Default::default()) {
                Ok(()) => tracing::debug!(
                    operation = "media_prewarm",
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "Video engine prewarmed"
                ),
                Err(error) => tracing::warn!(
                    operation = "media_prewarm",
                    kind = error_kind(&error),
                    "Video engine prewarm failed"
                ),
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(
            operation = "media_prewarm",
            reason = %error,
            "Video prewarm thread could not start"
        );
    }
}
