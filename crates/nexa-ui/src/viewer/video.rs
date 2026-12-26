use std::time::{Duration, Instant};

use gpui::{App, Context, Div, MouseButton, Point, Window, div, prelude::*, px};
use nexa_appearance::{Role, paint, tint};

use super::{Gallery, menus::TrackMenu, presentation::icon_button, view_mode::FOV_STEP};
use crate::{ACCENT, MUTED, TEXT, motion, shell::icon};
use nexa_platform::config::PlayerPrefs;

const RESUME_LIMIT: Duration = Duration::from_secs(1);
/// Levels up to this one show the single-wave speaker.
const LOW_VOLUME_LIMIT: f32 = 0.5;

/// Speaker icon for the audible level: muted, low or high.
pub(super) fn volume_icon(level: f32) -> &'static str {
    if level <= 0.0 {
        "volume-x"
    } else if level <= LOW_VOLUME_LIMIT {
        "volume-1"
    } else {
        "volume-2"
    }
}

impl Gallery {
    /// Seeks the open video and records when, so the first frame after the
    /// seek can log its decode latency.
    pub(super) fn seek_video_to(&mut self, to: Duration, cx: &mut Context<Self>) {
        let Some(player) = self.player.clone() else {
            return;
        };

        self.viewer_state.seek_started = Some(Instant::now());
        player.update(cx, |player, cx| player.seek_to(to, cx));
    }

    /// Pauses for the length of a progress-bar drag, so sound does not run
    /// ahead of the picture while each position is still being decoded.
    fn begin_seek_drag(&mut self, position: Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let playing = self
            .player
            .clone()
            .filter(|player| player.read(cx).playing(cx));
        if let Some(player) = playing {
            player.update(cx, |player, cx| player.toggle_playback(cx));
            self.viewer_state.resume_after_seek = true;
        }

        self.viewer_state.seeking = true;
        self.seek_video_pointer(position, cx);
    }

    pub(super) fn end_seek_drag(&mut self, cx: &mut Context<Self>) {
        if !self.viewer_state.seeking {
            return;
        }
        self.viewer_state.seeking = false;

        let Some(requested) = self.viewer_state.seek_started else {
            self.resume_after_seek(cx);
            return;
        };

        // A seek may produce no frame (at the very end), so do not wait forever.
        let generation = self.viewer_state.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESUME_LIMIT).await;
            let _ = this.update(cx, |this, cx| {
                let still_waiting = this.viewer_state.generation == generation
                    && this.viewer_state.seek_started == Some(requested);
                if still_waiting {
                    tracing::warn!(
                        operation = "media_viewer",
                        "No frame after seek, resuming playback"
                    );
                    this.resume_after_seek(cx);
                }
            });
        })
        .detach();
    }

    /// Continues playback a drag paused, unless another drag is in progress.
    pub(super) fn resume_after_seek(&mut self, cx: &mut Context<Self>) {
        if self.viewer_state.seeking || !self.viewer_state.resume_after_seek {
            return;
        }
        self.viewer_state.resume_after_seek = false;

        if let Some(player) = &self.player {
            player.update(cx, |player, cx| player.play(cx));
        }
    }

    pub(super) fn toggle_video(&mut self, cx: &mut Context<Self>) {
        // The user's own choice replaces a pending resume.
        self.viewer_state.resume_after_seek = false;
        if let Some(player) = &self.player {
            player.update(cx, |player, cx| player.toggle_playback(cx));
        }
        self.show_video_controls(cx);
    }

    pub(super) fn toggle_video_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_state.fullscreen = !self.viewer_state.fullscreen;
        if self.viewer_state.fullscreen != window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        self.viewer_state.panel = None;
        self.viewer_state.speed_open = false;
        self.viewer_state.track_menu = None;
        self.show_video_controls(cx);
        tracing::info!(
            operation = "viewer_fullscreen",
            fullscreen = self.viewer_state.fullscreen,
            "Video fullscreen changed"
        );
    }

    pub(super) fn show_video_controls(&mut self, cx: &mut Context<Self>) {
        self.viewer_state.controls_until = Instant::now() + Duration::from_secs(2);
        cx.notify();
    }

    pub(super) fn video_keyboard(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match key {
            "space" | "k" => self.toggle_video(cx),
            "f" => self.toggle_video_fullscreen(window, cx),
            "home" => self.seek_video_to(Duration::ZERO, cx),
            "m" => self.mute_video(cx),
            "r" => self.toggle_video_repeat(cx),
            "j" | "о" => self.cycle_video_subtitles(cx),
            "v" | "м" if self.player.is_some() => self.toggle_track_menu(TrackMenu::View, cx),
            "+" | "=" if self.watching_vr(cx) => self.step_fov(-FOV_STEP, cx),
            "-" if self.watching_vr(cx) => self.step_fov(FOV_STEP, cx),
            "0" if self.watching_vr(cx) => self.look_straight(cx),
            "t" => {
                self.viewer_state.diagnostics = !self.viewer_state.diagnostics;
            }
            "left" | "right" if self.viewer_state.fullscreen => {
                if let Some(player) = &self.player {
                    let current = player.read(cx).elapsed(cx).as_secs_f64();
                    let next = (current + if key == "left" { -5.0 } else { 5.0 }).max(0.0);
                    self.seek_video_to(Duration::from_secs_f64(next), cx);
                }
            }
            "up" | "down" if self.viewer_state.fullscreen => {
                if let Some(player) = &self.player {
                    let volume = (player.read(cx).level() + if key == "up" { 0.05 } else { -0.05 })
                        .clamp(0.0, 1.0);
                    player.update(cx, |player, cx| {
                        player.change_muted(false, cx);
                        player.change_volume(volume, cx);
                    });
                    self.persist_player_prefs(cx);
                }
            }
            _ => return false,
        }
        self.show_video_controls(cx);
        true
    }

    pub(super) fn toggle_video_repeat(&mut self, cx: &mut Context<Self>) {
        self.viewer_state.repeat = !self.viewer_state.repeat;
        self.persist_player_prefs(cx);
        cx.notify();
    }

    /// Ends a volume drag and remembers the chosen level.
    pub(super) fn end_volume_drag(&mut self, cx: &mut Context<Self>) {
        if self.viewer_state.volume_drag {
            self.viewer_state.volume_drag = false;
            self.persist_player_prefs(cx);
        }
    }

    /// Remembers volume, repeat and speed for later sessions.
    pub(super) fn persist_player_prefs(&mut self, cx: &App) {
        let Some(player) = &self.player else {
            return;
        };
        let player = player.read(cx);
        let prefs = PlayerPrefs {
            volume: player.level(),
            repeat: self.viewer_state.repeat,
            speed: player.rate(cx),
            // Changed only by the subtitle look panel.
            ..self.settings.store.player_prefs()
        };

        // The store logs a failed save.
        let _ = self.settings.store.save_player_prefs(prefs);
    }

    fn mute_video(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = &self.player {
            player.update(cx, |player, cx| {
                let muted = player.muted();
                player.change_muted(!muted, cx);
            });
        }
    }

    pub(super) fn seek_video_pointer(
        &mut self,
        position: Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        let bounds = self.viewer_state.seek_bounds;
        if bounds.size.width <= px(0.0) {
            return;
        }
        let ratio = (f32::from(position.x - bounds.origin.x) / f32::from(bounds.size.width))
            .clamp(0.0, 1.0);
        if let Some(player) = &self.player {
            let duration = player.read(cx).total_duration(cx).unwrap_or_default();
            self.seek_video_to(duration.mul_f32(ratio), cx);
        }
        self.show_video_controls(cx);
    }

    pub(super) fn volume_video_pointer(
        &mut self,
        position: Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        let bounds = self.viewer_state.volume_bounds;
        if bounds.size.width <= px(0.0) {
            return;
        }
        let volume = (f32::from(position.x - bounds.origin.x) / f32::from(bounds.size.width))
            .clamp(0.0, 1.0);
        if let Some(player) = &self.player {
            player.update(cx, |player, cx| {
                player.change_volume(volume, cx);
                player.change_muted(false, cx);
            });
        }
        self.show_video_controls(cx);
    }

    /// Whether something keeps the controls up: a pause or an open popup.
    fn video_controls_held(&self, cx: &App) -> bool {
        let playing = self
            .player
            .as_ref()
            .is_some_and(|player| player.read(cx).playing(cx));

        !playing || self.viewer_state.speed_open || self.viewer_state.track_menu.is_some()
    }

    /// Controls hide only in full screen, after the pointer rests.
    pub(super) fn video_controls_visible(&self, cx: &App) -> bool {
        !self.viewer_state.fullscreen
            || self.video_controls_held(cx)
            || Instant::now() < self.viewer_state.controls_until
    }

    pub(super) fn video_toolbar(
        &self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(player) = &self.player else {
            return div();
        };
        let video = player.read(cx);
        let playing = video.playing(cx);
        let fullscreen = self.viewer_state.fullscreen;
        let speed = video.rate(cx);
        let held = self.video_controls_held(cx);
        let visible = self.video_controls_visible(cx);
        if fullscreen && !held && visible {
            window.request_animation_frame();
        }
        if !visible {
            return div();
        }
        let duration = video.total_duration(cx).unwrap_or_default().as_secs_f64();
        let position = video.elapsed(cx).as_secs_f64();
        let progress = if duration > 0.0 {
            (position / duration) as f32
        } else {
            0.0
        };
        let volume = if video.muted() { 0.0 } else { video.level() };
        let toolbar_width = if fullscreen {
            width
        } else {
            820.0_f32.min(width - 144.0)
        };
        let compact = width <= 1000.0;
        let padding = if compact { 10.0 } else { 16.0 };
        let volume_width = if compact { 54.0 } else { 104.0 };
        let gallery = cx.weak_entity();
        let volume_gallery = gallery.clone();
        let seek_width = toolbar_width - padding * 2.0 - 2.0;

        div()
            .absolute()
            .bottom(px(if fullscreen { 0.0 } else { 24.0 }))
            .left(px((width - toolbar_width) / 2.0))
            .w(px(toolbar_width))
            .px(px(padding))
            .py(px(padding))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .bg(tint(Role::Surface, 0xf5))
            .border_1()
            .border_color(tint(Role::OnMedia, 0x1a))
            .rounded(px(if fullscreen {
                0.0
            } else {
                nexa_appearance::radius::LG
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("video-seek")
                    .relative()
                    .h(px(12.0))
                    .cursor_pointer()
                    .child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, _, _, cx| {
                                let _ = gallery
                                    .update(cx, |this, _| this.viewer_state.seek_bounds = bounds);
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(track(seek_width, progress))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                            this.begin_seek_drag(event.position, cx);
                            cx.stop_propagation();
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(if compact { 6.0 } else { 10.0 }))
                    .child(
                        play_button(playing)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_video(cx))),
                    )
                    .child(
                        icon_button("video-repeat", "repeat", self.viewer_state.repeat)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_video_repeat(cx))),
                    )
                    .child(
                        div()
                            .whitespace_nowrap()
                            .font_family("Consolas")
                            .text_size(px(nexa_appearance::text::SMALL))
                            .text_color(paint(TEXT))
                            .child(format!("{} / {}", time(position), time(duration))),
                    )
                    .child(
                        icon_button("video-mute", volume_icon(volume), false)
                            .on_click(cx.listener(|this, _, _, cx| this.mute_video(cx))),
                    )
                    .child(
                        div()
                            .id("video-volume")
                            .relative()
                            .w(px(volume_width))
                            .h(px(12.0))
                            .cursor_pointer()
                            .child(
                                gpui::canvas(
                                    |_, _, _| (),
                                    move |bounds, _, _, cx| {
                                        let _ = volume_gallery.update(cx, |this, _| {
                                            this.viewer_state.volume_bounds = bounds
                                        });
                                    },
                                )
                                .absolute()
                                .size_full(),
                            )
                            .child(track(volume_width, volume))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                                    this.viewer_state.volume_drag = true;
                                    this.volume_video_pointer(event.position, cx);
                                    cx.stop_propagation();
                                }),
                            ),
                    )
                    .child(div().flex_1())
                    .child(self.video_track_controls(cx))
                    .child(self.video_speed_control(speed, cx))
                    .child(
                        icon_button(
                            "video-fullscreen",
                            if self.viewer_state.fullscreen {
                                "player-fullscreen-exit"
                            } else {
                                "player-fullscreen"
                            },
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_video_fullscreen(window, cx)
                        })),
                    ),
            )
    }

    pub(super) fn video_diagnostics(&self, cx: &Context<Self>) -> Div {
        let stats = self
            .player
            .as_ref()
            .map(|player| player.read(cx).frame_stats(cx));
        let rows = vec![
            (nexa_util::i18n::text("FPS файла"), "—".to_owned()),
            (nexa_util::i18n::text("Кадров композитору / с"), "—".into()),
            (nexa_util::i18n::text("Вызовов кадров / с"), "—".into()),
            (
                nexa_util::i18n::text("Пропущено / всего кадров"),
                stats
                    .map(|stats| format!("{} / {}", stats.dropped, stats.total))
                    .unwrap_or_else(|| "— / —".into()),
            ),
            (nexa_util::i18n::text("Буфер впереди"), "— s".into()),
            (nexa_util::i18n::text("Декодирование кадра"), "— ms".into()),
        ];
        let measurements = rows.into_iter().map(|(label, value)| {
            div()
                .my(px(4.0))
                .flex()
                .gap(px(12.0))
                .child(div().flex_1().text_color(paint(MUTED)).child(label))
                .child(value)
        });
        let note = div()
            .mt(px(10.0))
            .line_height(px(18.0))
            .text_color(paint(MUTED))
            .child(nexa_util::i18n::text("Данные движка cadence. Недоступные измерения отмечены знаком —. Частота физического отображения монитором не измеряется."));

        div()
            .absolute()
            .top(px(12.0))
            .left(px(12.0))
            .w(px(330.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(tint(Role::OnMedia, 0x30))
            .bg(tint(Role::MediaScrim, 0xc2))
            .text_color(paint(Role::OnMedia))
            .text_size(px(12.0))
            .children(measurements)
            .child(note)
    }
}

fn play_button(playing: bool) -> motion::MotionDiv {
    let (name, label) = if playing {
        ("pause", "Пауза")
    } else {
        ("play", "Воспроизвести")
    };
    let label = nexa_util::i18n::text(label);

    motion::button("video-play")
        .keyboard_focus(true)
        .size(px(36.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(motion::Surface::gradient(
            140.0,
            paint(Role::AccentFill),
            paint(Role::AccentEnd),
        ))
        .text_color(paint(Role::OnAccent))
        .cursor_pointer()
        .hover_colors(Some(paint(Role::AccentHover).into()), None, None)
        .child(icon(name).size(px(18.0)))
        .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(label).build(window, cx))
}

fn track(width: f32, value: f32) -> Div {
    let progress = value.clamp(0.0, 1.0) * width;

    div()
        .absolute()
        .top(px(3.0))
        .h(px(6.0))
        .w_full()
        .rounded_full()
        .bg(tint(Role::OnMedia, 0x33))
        .child(
            div()
                .h_full()
                .w(px(progress))
                .rounded_full()
                .bg(paint(ACCENT)),
        )
}

pub(crate) fn time(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    if seconds >= 3600 {
        format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}
