//! The viewer's video player, over `cadence-gpui` (ADR-174).
//!
//! cadence opens a file synchronously, so opening runs on its own thread
//! while the viewer keeps its loading state. It has no mute, so the player
//! keeps the chosen volume. The volume, repeat and speed
//! come from the saved preferences.

use std::{path::PathBuf, time::Duration, time::Instant};

use cadence_gpui::{
    VideoPlayer, VideoPlayerEvent,
    cadence::{
        AudioTrack, Camera, Player as Engine, PlayerError, SubtitleTrack, TagKey, TrackId, ViewMode,
    },
};
use gpui::{
    App, AppContext, Context, Entity, EventEmitter, IntoElement, Pixels, Point, Render, Styled,
    Subscription, Window,
};
use nexa_platform::config::{PlayerPrefs, SubtitleLook, TrackMemory, ViewCamera, ViewChoice};

use super::{disk, tracks, view_mode};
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
    /// Identifies the file in the saved per-file track choices.
    file_key: u64,
    /// How the frame is laid out; cadence draws it accordingly.
    view: ViewChoice,
    _subscriptions: [Subscription; 2],
}

pub(super) fn open(gallery: &mut Gallery, path: PathBuf, cx: &mut Context<Gallery>) {
    let generation = gallery.viewer_state.generation;
    let file_key = TrackMemory::file_key(&path);
    let started = Instant::now();
    let (sender, receiver) = async_channel::bounded(1);

    // Not a GPUI worker: the audio backend initializes COM on this thread.
    let spawned = std::thread::Builder::new()
        .name("nexa-video-open".into())
        .spawn(move || {
            let _ = sender.send_blocking(Engine::open_with(path, disk::config()));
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

    // A stalled disk keeps the open call waiting; say so instead of loading silently.
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(disk::SLOW_OPEN).await;
        let _ = this.update(cx, |this, cx| {
            let waiting = generation == this.viewer_state.generation
                && this.viewer
                && this.viewer_state.loading
                && this.player.is_none();
            if waiting {
                tracing::warn!(
                    operation = "media_viewer",
                    "Video is slow to open; the disk may not be answering"
                );
                this.viewer_state.slow_open = true;
                cx.notify();
            }
        });
    })
    .detach();

    cx.spawn(async move |this, cx| {
        let opened = receiver.recv().await;

        let _ = this.update(cx, |this, cx| {
            let superseded = generation != this.viewer_state.generation || !this.viewer;
            if superseded {
                tracing::debug!(
                    operation = "media_viewer",
                    "Discarding a video opened for a closed view"
                );
                // Releasing the engine waits for its threads; keep that off the UI thread.
                if let Ok(Ok(engine)) = opened {
                    disk::discard(engine);
                }
                return;
            }

            this.viewer_state.slow_open = false;
            match opened {
                // A skipped video stream would leave the viewer loading forever.
                Ok(Ok(engine)) if engine.video_stream().is_some() => {
                    tracing::info!(
                        operation = "media_viewer",
                        elapsed_ms = started.elapsed().as_millis() as u64,
                        "Video opened"
                    );
                    let prefs = this.settings.store.player_prefs();
                    let memory = this.settings.store.track_memory();
                    let remembered = Remembered {
                        file_key,
                        audio_track: memory.audio_track(file_key),
                        view: memory.view(file_key),
                        camera: memory.camera(file_key),
                    };
                    let player = cx.new(|cx| Player::new(engine, prefs, true, remembered, cx));
                    this.attach_video_player(player, cx);
                    this.resume_playback(cx);
                }
                Ok(Ok(engine)) => {
                    disk::discard(engine);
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
                    if matches!(error, PlayerError::TimedOut) {
                        this.viewer_state.error =
                            Some(nexa_util::i18n::text("Диск не отвечает.").into());
                    }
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
            let _ = sender.send_blocking(Engine::open_with(path, disk::config()));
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
                    let player =
                        cx.new(|cx| Player::new(engine, prefs, false, Remembered::default(), cx));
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
                Ok(Ok(engine)) => {
                    disk::discard(engine);
                    tracing::error!(operation = "file_compare", "No playable video stream");
                    None
                }
                _ => {
                    tracing::error!(operation = "file_compare", "Video open thread stopped");
                    None
                }
            };
            this.attach_compare_player(side, generation, player, cx);
        });
    })
    .detach();
}

pub(super) fn error_kind(error: &PlayerError) -> &'static str {
    match error {
        PlayerError::Pipeline(_) => "pipeline",
        PlayerError::Output(_) => "audio_output",
        PlayerError::Subtitle(_) => "subtitle",
        PlayerError::TimedOut => "disk_timeout",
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

/// What was chosen earlier for the file being opened.
#[derive(Default)]
struct Remembered {
    file_key: u64,
    audio_track: Option<usize>,
    view: ViewChoice,
    camera: Option<ViewCamera>,
}

impl Player {
    fn new(
        engine: Engine,
        prefs: PlayerPrefs,
        autoplay: bool,
        remembered: Remembered,
        cx: &mut Context<Self>,
    ) -> Self {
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
            file_key: remembered.file_key,
            view: remembered.view,
            _subscriptions: subscriptions,
        };
        // Saved choices apply before the first sound and frame.
        player.apply_volume(cx);
        player.change_saved_rate(prefs.speed, cx);
        player.set_subtitle_look(prefs.subtitles, cx);
        player.restore_audio_track(remembered.audio_track, cx);
        player.apply_view(view_mode::starting_camera(remembered.camera), cx);
        if autoplay {
            player.play(cx);
        }
        player
    }

    /// Switches to the track chosen for this file earlier, if it still plays.
    fn restore_audio_track(&self, remembered: Option<usize>, cx: &mut Context<Self>) {
        let tracks = self.inner.read(cx).audio_tracks().to_vec();
        let Some(id) = tracks::restorable_audio(&tracks, remembered) else {
            return;
        };

        let result = self
            .inner
            .update(cx, |inner, cx| inner.select_audio_track(id, cx));
        if let Err(error) = result {
            tracing::warn!(
                operation = "viewer_audio_track",
                kind = error_kind(&error),
                "Saved audio track could not be restored"
            );
        }
    }

    pub(super) fn file_key(&self) -> u64 {
        self.file_key
    }

    pub(super) fn view_choice(&self) -> ViewChoice {
        self.view
    }

    /// The mode cadence draws the frame with, camera included.
    pub(super) fn engine_view(&self, cx: &App) -> ViewMode {
        self.inner.read(cx).view_mode()
    }

    pub(super) fn camera(&self, cx: &App) -> Camera {
        self.inner.read(cx).camera()
    }

    /// Shows the frame another way. The camera keeps its direction only while
    /// the kind of picture stays the same, as when the other eye is chosen.
    pub(super) fn set_view_choice(&mut self, choice: ViewChoice, cx: &mut Context<Self>) {
        let camera = if choice.kind == self.view.kind {
            self.camera(cx)
        } else {
            Camera::default()
        };

        self.view = choice;
        self.apply_view(camera, cx);
    }

    /// Turns a VR camera as the pointer moved over the picture.
    pub(super) fn drag_camera(&mut self, delta: Point<Pixels>, cx: &mut Context<Self>) {
        self.inner
            .update(cx, |inner, cx| inner.drag_camera(delta, cx));
    }

    /// Multiplies the field of view of a VR camera.
    pub(super) fn zoom_camera(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.inner
            .update(cx, |inner, cx| inner.zoom_camera(factor, cx));
    }

    /// Sets the field of view of a VR camera; cadence keeps it in range.
    pub(super) fn set_fov(&mut self, fov: f32, cx: &mut Context<Self>) {
        let camera = Camera {
            fov,
            ..self.camera(cx)
        };

        self.inner
            .update(cx, |inner, cx| inner.set_camera(camera, cx));
    }

    pub(super) fn look_straight(&mut self, cx: &mut Context<Self>) {
        self.inner
            .update(cx, |inner, cx| inner.set_camera(Camera::default(), cx));
    }

    fn apply_view(&self, camera: Camera, cx: &mut Context<Self>) {
        let choice = self.view;

        self.inner.update(cx, |inner, cx| {
            let aspect = inner.player().and_then(|engine| engine.display_aspect());

            inner.set_view_mode(view_mode::engine_view(choice, aspect, camera), cx);
        });
        cx.notify();
    }

    pub(super) fn audio_tracks(&self, cx: &App) -> Vec<AudioTrack> {
        self.inner.read(cx).audio_tracks().to_vec()
    }

    pub(super) fn audio_track(&self, cx: &App) -> Option<usize> {
        self.inner.read(cx).audio_track()
    }

    /// Plays another audio track from the current position without a restart.
    pub(super) fn select_audio_track(
        &mut self,
        id: usize,
        cx: &mut Context<Self>,
    ) -> Result<(), PlayerError> {
        self.inner
            .update(cx, |inner, cx| inner.select_audio_track(id, cx))
    }

    pub(super) fn subtitle_tracks(&self, cx: &App) -> Vec<SubtitleTrack> {
        self.inner.read(cx).subtitle_tracks().to_vec()
    }

    pub(super) fn subtitle_track(&self, cx: &App) -> Option<TrackId> {
        self.inner.read(cx).subtitle_track()
    }

    /// Shows the subtitles of a track, or none; `false` for an unknown track.
    pub(super) fn select_subtitle_track(
        &mut self,
        track: Option<TrackId>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.inner
            .update(cx, |inner, cx| inner.select_subtitle_track(track, cx))
    }

    /// Loads a subtitle file as a new track on an engine thread and shows it.
    pub(super) fn load_subtitle_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.inner
            .update(cx, |inner, _| inner.load_subtitle_file(path));
    }

    /// Silences the player and takes the engine out, for release off the UI
    /// thread; the view stays empty afterwards.
    pub(crate) fn take_engine(&mut self, cx: &mut Context<Self>) -> Option<Engine> {
        self.silence(cx);
        self.inner.update(cx, |inner, _| inner.take_player())
    }

    /// The subtitle delay of this file in milliseconds.
    pub(super) fn subtitle_delay_ms(&self, cx: &App) -> i64 {
        self.inner.read(cx).subtitle_delay_ms()
    }

    /// Shows subtitles later (or, negative, earlier) than the picture; it
    /// applies to the current file only.
    pub(super) fn set_subtitle_delay_ms(&self, delay_ms: i64, cx: &mut Context<Self>) {
        self.inner
            .update(cx, |inner, cx| inner.set_subtitle_delay_ms(delay_ms, cx));
    }

    pub(super) fn set_subtitle_look(&self, look: SubtitleLook, cx: &mut Context<Self>) {
        let style = tracks::style_for(look);

        self.inner
            .update(cx, |inner, cx| inner.set_subtitle_style(style, cx));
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
            .player()?
            .tags()
            .get(&TagKey::Title)
            .map(str::to_owned)
    }

    /// The picture size as shown, after the container's rotation.
    pub(crate) fn frame_size(&self, cx: &App) -> Option<(u32, u32)> {
        let engine = self.inner.read(cx).player()?;
        engine
            .video_size()
            .map(|size| engine.video_rotation().apply(size))
    }

    pub(super) fn frame_stats(&self, cx: &App) -> FrameStats {
        let Some(engine) = self.inner.read(cx).player() else {
            return FrameStats {
                dropped: 0,
                total: 0,
            };
        };
        let stats = engine.stats();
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
