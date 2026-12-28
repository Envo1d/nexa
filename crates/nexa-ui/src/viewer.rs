use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, AppContext, Context, Entity, FocusHandle, Point, Subscription, Window, point,
};
use gpui_component::input::{InputEvent, InputState};

use super::{Gallery, file_operations::Action};
use crate::reported_input::ReportedValue;
use cadence_gpui::VideoPlayerEvent;

pub(crate) use disk::retire as retire_players;
pub(crate) use player::{Player, open_compare, prewarm};
pub(crate) use video::time;

mod disk;
mod menus;
mod panels;
mod playback;
mod player;
mod presentation;
mod reload;
mod slideshow;
mod speed;
mod system_media;
mod tracks;
mod video;
mod view_mode;
mod vr;

pub(super) use menus::TrackMenu;
pub(crate) use slideshow::{DEFAULT_INTERVAL, Slideshow};

const UNSUPPORTED: &str = "Этот формат или кодек не поддерживается просмотрщиком Nexa. Откройте файл во внешней программе.";

/// Height of the viewer header.
const HEADER_HEIGHT: f32 = 56.0;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Tags,
    Info,
    Help,
}

#[derive(Clone, Copy)]
enum ViewerCommand {
    Delete,
    Distribute,
}

pub(super) struct Viewer {
    panel: Option<Panel>,
    zoom: f32,
    pan: Point<f32>,
    drag: Option<(Point<gpui::Pixels>, Point<f32>)>,
    natural: Option<(u32, u32)>,
    tag_input: Entity<InputState>,
    focus: FocusHandle,
    error: Option<String>,
    save_error: Option<String>,
    saving: bool,
    loading: bool,
    /// The file is taking long to open, which points at a stalled disk.
    slow_open: bool,
    generation: u64,
    /// The viewer's window, for reloads that reopen or close the viewer.
    window: Option<AnyWindowHandle>,
    /// The open file, kept in the collection after a reload dropped it.
    retained: Option<i64>,
    /// The collection must be loaded again when the viewer closes.
    page_stale: bool,
    repeat: bool,
    diagnostics: bool,
    fullscreen: bool,
    controls_until: Instant,
    seek_bounds: gpui::Bounds<gpui::Pixels>,
    volume_bounds: gpui::Bounds<gpui::Pixels>,
    tag_bounds: gpui::Bounds<gpui::Pixels>,
    seeking: bool,
    /// Playback was paused by a progress-bar drag and resumes once the frame
    /// at the released position is on screen.
    resume_after_seek: bool,
    /// When the latest seek was requested; cleared by its first frame.
    seek_started: Option<Instant>,
    volume_drag: bool,
    speed_open: bool,
    speed_bounds: gpui::Bounds<gpui::Pixels>,
    /// The audio or subtitle popup above the control bar, if one is open.
    track_menu: Option<menus::TrackMenu>,
    subtitle_bounds: gpui::Bounds<gpui::Pixels>,
    audio_bounds: gpui::Bounds<gpui::Pixels>,
    view_bounds: gpui::Bounds<gpui::Pixels>,
    /// The press on a VR picture; it stays until the next one, so the click
    /// after a release can tell that the camera was turned.
    vr_drag: Option<view_mode::VrDrag>,
    vr_pressed: bool,
    fov_drag: bool,
    fov_bounds: gpui::Bounds<gpui::Pixels>,
    /// Counts camera moves, so only the last of a series is saved.
    camera_moves: u64,
    /// Where the open video was last recorded to be.
    saved_position: Duration,
    system_media: system_media::SystemMedia,
    subscriptions: Vec<Subscription>,
    tag_focused: bool,
    tag_active: Option<usize>,
    _tag_subscription: Subscription,
}

impl Viewer {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Gallery>) -> Self {
        let tag_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(nexa_util::i18n::text("Добавить тег…"))
        });
        let tag_subscription = cx.subscribe_in(&tag_input, window, |this, _, event, window, cx| {
            match event {
                InputEvent::PressEnter { .. } => {
                    if let Some(tag) = this
                        .viewer_state
                        .tag_active
                        .and_then(|index| this.viewer_tag_matches(cx).get(index).cloned())
                    {
                        this.viewer_state
                            .tag_input
                            .update(cx, |input, cx| input.set_value_reported(tag, window, cx));
                    }
                    this.add_viewer_tag(window, cx);
                }
                InputEvent::Focus => this.viewer_state.tag_focused = true,
                InputEvent::Blur => this.viewer_state.tag_focused = false,
                InputEvent::Change => this.viewer_state.tag_active = None,
            }
            cx.notify();
        });

        Self {
            panel: None,
            zoom: 1.0,
            pan: point(0.0, 0.0),
            drag: None,
            natural: None,
            tag_input,
            focus: cx.focus_handle(),
            error: None,
            save_error: None,
            saving: false,
            loading: false,
            slow_open: false,
            generation: 0,
            window: None,
            retained: None,
            page_stale: false,
            repeat: false,
            diagnostics: false,
            fullscreen: false,
            controls_until: Instant::now(),
            seek_bounds: Default::default(),
            volume_bounds: Default::default(),
            tag_bounds: Default::default(),
            seeking: false,
            resume_after_seek: false,
            seek_started: None,
            volume_drag: false,
            speed_open: false,
            speed_bounds: Default::default(),
            track_menu: None,
            subtitle_bounds: Default::default(),
            audio_bounds: Default::default(),
            view_bounds: Default::default(),
            vr_drag: None,
            vr_pressed: false,
            fov_drag: false,
            fov_bounds: Default::default(),
            camera_moves: 0,
            saved_position: Duration::ZERO,
            system_media: Default::default(),
            subscriptions: Vec::new(),
            tag_focused: false,
            tag_active: None,
            _tag_subscription: tag_subscription,
        }
    }

    fn reset_image(&mut self) {
        self.zoom = 1.0;
        self.pan = point(0.0, 0.0);
        self.drag = None;
    }

    fn fitted(&self, width: f32, height: f32) -> (f32, f32) {
        fit(self.natural, width, height)
    }

    fn clamp_pan(&mut self, width: f32, height: f32) {
        let (fitted_width, fitted_height) = self.fitted(width, height);
        let x = ((fitted_width * self.zoom - width) / 2.0).max(0.0);
        let y = ((fitted_height * self.zoom - height) / 2.0).max(0.0);
        self.pan.x = self.pan.x.clamp(-x, x);
        self.pan.y = self.pan.y.clamp(-y, y);
    }

    fn set_zoom(&mut self, zoom: f32, window: &Window) {
        if !self.image_ready() {
            return;
        }
        self.zoom = zoom.clamp(0.25, 16.0);
        self.clamp_pan(
            window.viewport_size().width.into(),
            f32::from(window.viewport_size().height) - HEADER_HEIGHT,
        );
    }

    fn image_ready(&self) -> bool {
        self.natural.is_some() && self.error.is_none() && !self.loading
    }
}

fn fit(natural: Option<(u32, u32)>, width: f32, height: f32) -> (f32, f32) {
    let Some((w, h)) = natural.filter(|(w, h)| *w > 0 && *h > 0) else {
        return (width.max(0.0), height.max(0.0));
    };
    let scale = (width.max(0.0) / w as f32).min(height.max(0.0) / h as f32);
    (
        (w as f32 * scale).min(width.max(0.0)),
        (h as f32 * scale).min(height.max(0.0)),
    )
}

impl Gallery {
    pub(super) fn refresh_viewer_locale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_state.tag_input.update(cx, |state, cx| {
            state.set_placeholder(nexa_util::i18n::text("Добавить тег…"), window, cx);
        });
        self.viewer_state.error = None;
        self.viewer_state.save_error = None;
    }

    fn viewer_video_title(&self, cx: &Context<Self>) -> String {
        let entry = &self.entries[self.selected.unwrap_or(0)];
        if entry.demo {
            return entry.title.clone();
        }

        self.player
            .as_ref()
            .and_then(|player| player.read(cx).media_title(cx))
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| nexa_util::i18n::text("Видео").into())
    }

    /// Opens local files read-only; the disk is read off the UI thread.
    pub fn preview_local_files(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }

        cx.spawn_in(window, async move |this, cx| {
            let entries: Vec<_> = cx
                .background_executor()
                .spawn(async move {
                    paths
                        .into_iter()
                        .filter(|path| path.is_absolute() && path.is_file())
                        .filter_map(nexa_catalog::catalog::entry)
                        .collect()
                })
                .await;
            if entries.is_empty() {
                return;
            }

            let _ = this.update_in(cx, |this, window, cx| {
                this.show_preview_entries(entries, window, cx)
            });
        })
        .detach();
    }

    fn show_preview_entries(
        &mut self,
        entries: Vec<nexa_catalog::catalog::Entry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.entries = entries;
        self.visible = (0..self.entries.len()).collect();
        self.native_catalog = false;
        self.library_dictionary = None;
        self.library_has_more = false;
        self.library_loading = false;
        self.library_appending = false;
        self.library_error = None;
        self.library_total = self.entries.len();
        self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
        let videos = self.entries.iter().filter(|entry| entry.video).count();
        let gifs = self
            .entries
            .iter()
            .filter(|entry| nexa_catalog::catalog::is_gif(entry))
            .count();
        self.type_counts = [
            self.entries.len(),
            videos,
            self.entries.len() - videos - gifs,
            gifs,
        ];
        self.library_type_counts = self.type_counts;
        self.selected = Some(0);
        self.open_viewer(window, cx);
    }

    /// Silences the viewer's video player and hands it over for release.
    ///
    /// Dropping an engine player joins its decoder threads. That takes long
    /// enough for the old sound to be heard while the next file opens, so the
    /// player is silenced first; and with a stalled disk it never finishes,
    /// so the release waits (off the UI thread) until the file answers.
    pub(crate) fn release_player(&mut self, cx: &mut Context<Self>) {
        self.save_camera(cx);
        self.remember_playback(cx);
        let Some(player) = self.player.take() else {
            return;
        };

        retire_players(vec![player], cx);
        self.system_media_released(cx);
    }

    pub(super) fn open_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.selected else { return };
        self.release_player(cx);
        self.viewer_state.subscriptions.clear();
        self.viewer_state.generation += 1;
        self.viewer_state.window = Some(window.window_handle());
        self.viewer_state.reset_image();
        self.viewer_state.error = None;
        self.viewer_state.save_error = None;
        self.viewer_state.natural = None;
        self.viewer_state.loading = true;
        self.viewer_state.slow_open = false;
        self.viewer_state.repeat = self.settings.store.player_prefs().repeat;
        self.viewer_state.seeking = false;
        self.viewer_state.resume_after_seek = false;
        self.viewer_state.diagnostics = false;
        self.viewer_state.speed_open = false;
        self.viewer_state.track_menu = None;
        self.viewer_state.vr_drag = None;
        self.viewer_state.vr_pressed = false;
        self.viewer_state.fov_drag = false;
        self.viewer_state.controls_until = Instant::now() + Duration::from_secs(2);
        self.viewer_state
            .tag_input
            .update(cx, |input, cx| input.set_value_reported("", window, cx));
        self.viewer_state.focus.focus(window, cx);
        self.viewer = true;
        self.marquee = None;
        self.sort_open = false;
        let entry = &self.entries[index];
        let _span =
            tracing::info_span!("open_media_viewer", video = entry.video, demo = entry.demo)
                .entered();
        tracing::info!(
            operation = "media_viewer",
            media_kind = if entry.video { "video" } else { "image" },
            demo = entry.demo,
            "Opening isolated media viewer"
        );

        if entry.video {
            if entry.demo {
                self.viewer_state.loading = false;
                self.viewer_state.error = Some(
                    nexa_util::i18n::text("Воспроизведение видео доступно для реальных файлов в настольном приложении.")
                        .into(),
                );
                self.slide_past_error(cx);
            } else {
                let path = entry.path.clone();
                self.prepare_system_media(window, cx);
                player::open(self, path, cx);
            }
        } else {
            let path = entry.path.clone();
            let generation = self.viewer_state.generation;
            // GPUI caches decoded images by path. Disk synchronization renames
            // the remaining files of a numbered series into the path of a
            // deleted one, so a cached decode under this path may belong to a
            // file that no longer exists. Opening always reads the file again.
            crate::media_image::forget(&path, cx);
            cx.spawn_in(window, async move |this, cx| {
                let dimensions = cx
                    .background_executor()
                    .spawn(async move {
                        if nexa_media::avif::is_avif(&path) {
                            return nexa_media::avif::dimensions(&path).map_err(|_| ());
                        }

                        image::ImageReader::open(path)
                            .and_then(|reader| reader.with_guessed_format())
                            .map_err(|_| ())?
                            .into_dimensions()
                            .map_err(|_| ())
                    })
                    .await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if generation != this.viewer_state.generation || !this.viewer {
                        return;
                    }
                    this.viewer_state.loading = false;
                    match dimensions {
                        Ok(dimensions) => {
                            this.viewer_state.natural = Some(dimensions);
                            tracing::info!(
                                operation = "media_viewer",
                                "Image source ready for GPUI rendering"
                            );
                            this.schedule_slide(window, cx);
                        }
                        Err(()) => {
                            this.viewer_state.error =
                                Some(nexa_util::i18n::text(UNSUPPORTED).into());
                            tracing::error!(
                                operation = "media_viewer",
                                "Image header could not be read"
                            );
                            this.schedule_slide(window, cx);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Shows an opened engine player and follows its events.
    fn attach_video_player(&mut self, player: Entity<Player>, cx: &mut Context<Self>) {
        self.viewer_state.seek_started = None;
        self.viewer_state
            .subscriptions
            .push(cx.observe(&player, |this, _, cx| {
                this.track_playback(cx);
                this.sync_system_media(cx);
                cx.notify();
            }));
        let window = self.viewer_state.window;
        self.viewer_state.subscriptions.push(cx.subscribe(
            &player,
            move |this, entity, event: &VideoPlayerEvent, cx| {
                match event {
                    VideoPlayerEvent::Warning(_)
                    | VideoPlayerEvent::AudioLost(_)
                    | VideoPlayerEvent::DecoderChanged { .. } => tracing::warn!(
                        operation = "media_viewer",
                        "Video engine reported a recoverable playback problem"
                    ),
                    VideoPlayerEvent::ReadTimedOut => {
                        tracing::warn!(
                            operation = "media_viewer",
                            "The disk stopped answering; playback ended"
                        );
                        this.toast_error(nexa_util::i18n::text("Диск не отвечает."));
                    }
                    VideoPlayerEvent::SubtitleFileLoaded { .. } => {
                        tracing::info!(operation = "viewer_subtitles", "Subtitle file added")
                    }
                    VideoPlayerEvent::SubtitleFileFailed { .. } => {
                        tracing::warn!(
                            operation = "viewer_subtitles",
                            "Subtitle file could not be loaded"
                        );
                        this.toast_error(nexa_util::i18n::text(
                            "Не удалось загрузить файл субтитров.",
                        ));
                    }
                    VideoPlayerEvent::Ended if this.slideshow.is_some() => {
                        // Opening the next file needs the window, which this
                        // event does not carry.
                        let generation = this.viewer_state.generation;
                        let gallery = cx.weak_entity();
                        if let Some(window) = window {
                            cx.defer(move |cx| {
                                let _ = window.update(cx, |_, window, cx| {
                                    let _ = gallery.update(cx, |this, cx| {
                                        if this.viewer_state.generation == generation {
                                            this.advance_slide(window, cx);
                                        }
                                    });
                                });
                            });
                        }
                    }
                    VideoPlayerEvent::Ended if this.viewer_state.repeat => {
                        this.viewer_state.seek_started = Some(Instant::now());
                        entity.update(cx, |player, cx| player.restart(cx))
                    }
                    VideoPlayerEvent::FrameReady(_) => {
                        if let Some(started) = this.viewer_state.seek_started.take() {
                            tracing::debug!(
                                operation = "media_viewer",
                                elapsed_ms = started.elapsed().as_millis() as u64,
                                "First frame after seek ready"
                            );
                        }
                        if this.viewer_state.loading {
                            let backend = entity.read(cx).decoder_name(cx);
                            tracing::info!(
                                operation = "media_viewer",
                                backend,
                                "First video frame ready"
                            );
                        }
                        this.viewer_state.loading = false;
                        this.resume_after_seek(cx);
                    }
                    _ => {}
                }
                cx.notify();
            },
        ));
        self.player = Some(player);
        self.show_system_media(cx);
    }

    fn fail_video(&mut self, cx: &mut Context<Self>) {
        // Opening fails before any player exists.
        if self.player.is_none() {
            self.viewer_state.loading = false;
        }
        if self.viewer_state.error.is_none() {
            self.viewer_state.error = Some(nexa_util::i18n::text(UNSUPPORTED).into());
            tracing::error!(operation = "media_viewer", "Video playback failed");
        }
        self.slide_past_error(cx);
        self.settle_system_media(cx);
        cx.notify();
    }

    pub(crate) fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.viewer_state.saving {
            return;
        }
        self.release_player(cx);
        self.viewer_state.subscriptions.clear();
        self.viewer_state.generation += 1;
        self.slideshow = None;
        self.viewer_state.panel = None;
        self.viewer_state.speed_open = false;
        self.viewer_state.track_menu = None;
        if self.viewer_state.fullscreen && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        self.viewer_state.fullscreen = false;
        self.viewer = false;
        self.restore_duplicate_viewer();
        self.restore_health_preview();
        self.restore_replacement_preview(window, cx);
        if self.native_catalog {
            self.visible = (0..self.entries.len()).collect();
            self.type_counts = if self.stage {
                self.stage_browse.type_counts
            } else {
                self.library_type_counts
            };
        } else {
            (self.visible, self.type_counts) = nexa_catalog::catalog::browse_with_columns(
                &self.entries,
                &self.collection_query(),
                nexa_catalog::catalog::BrowseFilter {
                    path_search: self.stage,
                    videos_only: self.videos_only,
                    images_only: self.images_only,
                    gifs_only: self.gifs_only,
                    favorites_only: !self.stage && self.favorites_only,
                    sort: self.sort,
                    facets: self.facets,
                },
                &self.table_filters(),
            );
        }
        self.reload_stale_page(cx);
        if let Some(draft) = self.file_operation.as_ref() {
            draft.focus.focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
        tracing::info!(operation = "media_viewer", "Media viewer closed");
        cx.notify();
    }

    /// Leaves the viewer and runs a file command on the shown file, so its
    /// dialog opens over the collection that the command changes.
    fn run_from_viewer(
        &mut self,
        command: ViewerCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.selected else { return };
        // The command works with positions in this collection and reloads it
        // itself, so a postponed reload must not replace it underneath.
        if !self.viewer_state.saving {
            self.viewer_state.page_stale = false;
        }
        self.close_viewer(window, cx);
        if self.viewer {
            return;
        }

        let source = self.entries.get(index).map(|entry| entry.path.clone());
        self.select_card(index, gpui::Modifiers::default());
        // Dialogs blur the last presented frame, which must not be the viewer.
        cx.on_next_frame(window, move |_, window, cx| {
            window.refresh();
            cx.on_next_frame(window, move |this, window, cx| {
                let unchanged = this.entries.get(index).map(|entry| entry.path.clone()) == source;
                if !unchanged {
                    return;
                }

                match command {
                    ViewerCommand::Delete => {
                        this.run_file_action(index, Action::Delete, window, cx)
                    }
                    ViewerCommand::Distribute => this.open_distribution(window, cx),
                }
            });
        });
    }

    fn move_viewer(&mut self, direction: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.viewer_state.saving {
            return;
        }
        let Some(next) = neighbor(&self.visible, self.selected, direction) else {
            if direction > 0 {
                if self.stage {
                    self.load_more_stage(cx);
                } else if self.library_has_more {
                    self.load_more_library(cx);
                }
            }
            return;
        };
        self.selected = Some(next);
        self.open_viewer(window, cx);
    }

    fn add_viewer_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use unicode_normalization::UnicodeNormalization;

        let Some(index) = self.selected else { return };
        let tag: String = self
            .viewer_state
            .tag_input
            .read(cx)
            .value()
            .trim()
            .nfc()
            .collect();
        if tag.is_empty() {
            return;
        }
        if tag.chars().count() > 24
            || tag.chars().any(char::is_control)
            || self.entries[index].tags.len() >= 100
        {
            self.viewer_state.save_error = Some(
                nexa_util::i18n::text(
                    "Можно добавить до 100 тегов длиной до 24 символов, без управляющих символов.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let key = nexa_util::naming::name_key(&tag);
        if self.entries[index]
            .tags
            .iter()
            .any(|tag| nexa_util::naming::name_key(tag) == key)
        {
            self.viewer_state
                .tag_input
                .update(cx, |input, cx| input.set_value_reported("", window, cx));
            cx.notify();
            return;
        }
        let mut tags = self.entries[index].tags.clone();
        tags.push(tag);
        self.save_viewer_annotations(index, None, Some(tags), window, cx);
    }

    /// One save at a time, applied to
    /// the open file only after the catalog write succeeds.
    pub(super) fn save_viewer_annotations(
        &mut self,
        index: usize,
        favorite: Option<bool>,
        tags: Option<Vec<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.viewer_state.saving || self.viewer_state.loading {
            return;
        }
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        self.viewer_state.save_error = None;

        let Some(id) = entry.native_id.filter(|_| self.native_catalog) else {
            self.apply_viewer_annotations(index, favorite, tags, window, cx);
            return;
        };

        self.viewer_state.saving = true;
        let library = !self.stage;
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        let saved_tags = tags.clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            nexa_library::disk_sync::recover_catalog(&paths)?;
            nexa_library::library_metadata::save_annotations(
                &paths,
                &config,
                library,
                id,
                favorite,
                saved_tags.as_deref(),
                true,
            )
        });
        tracing::info!(
            operation = "viewer_annotations",
            library,
            "Viewer annotation save started"
        );
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.viewer_state.saving = false;
                match result {
                    Ok(()) => {
                        // A reload may have moved the file to another position.
                        let current = this
                            .entries
                            .iter()
                            .position(|entry| entry.native_id == Some(id));
                        if let Some(index) = current {
                            this.apply_viewer_annotations(index, favorite, tags, window, cx);
                        }
                        this.refresh_library_after_write(cx);
                        this.refresh_dictionary(cx);
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "viewer_annotations",
                            reason = %error,
                            "Viewer annotations could not be saved"
                        );
                        this.viewer_state.save_error = Some(format!(
                            "{} {error}",
                            nexa_util::i18n::text("Не удалось сохранить изменения.")
                        ));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_viewer_annotations(
        &mut self,
        index: usize,
        favorite: Option<bool>,
        tags: Option<Vec<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.entries.get_mut(index) else {
            return;
        };
        if let Some(favorite) = favorite {
            entry.favorite = favorite;
        }
        if let Some(tags) = tags {
            entry.tags = tags;
            self.viewer_state
                .tag_input
                .update(cx, |input, cx| input.set_value_reported("", window, cx));
            if !self.native_catalog {
                self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
            }
        }
        tracing::info!(
            operation = "viewer_annotations",
            "Viewer annotations applied"
        );
        cx.notify();
    }
}

fn neighbor(visible: &[usize], selected: Option<usize>, direction: isize) -> Option<usize> {
    let position = visible.iter().position(|index| Some(*index) == selected)?;
    position
        .checked_add_signed(direction)
        .and_then(|next| visible.get(next))
        .copied()
}
