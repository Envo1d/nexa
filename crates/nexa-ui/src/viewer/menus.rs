//! The audio track and subtitle menus of the video control bar, and the
//! subtitle look panel. Tracks and subtitles come from cadence; the choices
//! persist through [`nexa_platform::config::Store`].

use std::path::PathBuf;

use cadence_gpui::cadence::TrackId;
use gpui::{
    BoxShadow, Context, Deferred, Div, MouseButton, PathPromptOptions, Window, deferred, div,
    linear_color_stop, linear_gradient, point, prelude::*, px,
};
use nexa_appearance::{Role, paint, tint};
use nexa_platform::config::{
    SubtitleBackdrop, SubtitleLook, SubtitlePosition, SubtitleSize, ViewKind,
};

use super::{
    Gallery,
    player::error_kind,
    presentation::icon_button,
    tracks::{self, Entry},
};
use crate::{ACCENT, MUTED, TEXT, controls, motion, shell::icon};

const POPUP_WIDTH: f32 = 360.0;
/// The view mode menu holds three cards in a row.
const VIEW_POPUP_WIDTH: f32 = 440.0;

/// Which popup above the control bar is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrackMenu {
    Subtitles,
    Audio,
    Style,
    View,
}

impl TrackMenu {
    /// The control that opened the popup, which dismissal clicks must not count.
    fn trigger(self) -> Self {
        match self {
            Self::Style => Self::Subtitles,
            other => other,
        }
    }
}

impl super::Viewer {
    pub(crate) fn track_menu(&self) -> Option<TrackMenu> {
        self.track_menu
    }
}

impl Gallery {
    /// The subtitle button, and the audio button when the file has a choice.
    pub(super) fn video_track_controls(&self, cx: &mut Context<Self>) -> Div {
        let Some(player) = &self.player else {
            return div();
        };
        let player = player.read(cx);
        let subtitles_on = player.subtitle_track(cx).is_some();
        let several_audio = player.audio_tracks(cx).len() > 1;
        let special_view = player.view_choice().kind != ViewKind::Flat;
        let gallery = cx.weak_entity();
        let audio_gallery = gallery.clone();
        let view_gallery = gallery.clone();
        let open = self.viewer_state.track_menu;
        let subtitles_menu_open = open.is_some_and(|menu| menu.trigger() == TrackMenu::Subtitles);

        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .child(
                        icon_button("video-subtitles", "captions", subtitles_on)
                            .when(subtitles_menu_open, accent_fill)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_track_menu(TrackMenu::Subtitles, cx);
                            })),
                    )
                    .child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, (), _, cx| {
                                let _ = gallery.update(cx, |this, _| {
                                    this.viewer_state.subtitle_bounds = bounds;
                                });
                            },
                        )
                        .absolute()
                        .inset_0(),
                    ),
            )
            .when(several_audio, |view| {
                view.child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .child(
                            icon_button("video-audio-track", "audio-lines", false)
                                .when(open == Some(TrackMenu::Audio), accent_fill)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_track_menu(TrackMenu::Audio, cx);
                                })),
                        )
                        .child(
                            gpui::canvas(
                                |_, _, _| (),
                                move |bounds, (), _, cx| {
                                    let _ = audio_gallery.update(cx, |this, _| {
                                        this.viewer_state.audio_bounds = bounds;
                                    });
                                },
                            )
                            .absolute()
                            .inset_0(),
                        ),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .child(
                        icon_button("video-view-mode", "glasses", special_view)
                            .when(open == Some(TrackMenu::View), accent_fill)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_track_menu(TrackMenu::View, cx);
                            })),
                    )
                    .child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, (), _, cx| {
                                let _ = view_gallery.update(cx, |this, _| {
                                    this.viewer_state.view_bounds = bounds;
                                });
                            },
                        )
                        .absolute()
                        .inset_0(),
                    ),
            )
    }

    pub(super) fn toggle_track_menu(&mut self, menu: TrackMenu, cx: &mut Context<Self>) {
        let same = self.viewer_state.track_menu.map(TrackMenu::trigger) == Some(menu.trigger());
        self.viewer_state.speed_open = false;
        self.viewer_state.track_menu = (!same).then_some(menu);
        self.show_video_controls(cx);
    }

    pub(super) fn close_track_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_state.track_menu = None;
        self.viewer_state.focus.focus(window, cx);
        self.show_video_controls(cx);
    }

    /// The audio, subtitle, view mode or subtitle look popup, placed over the
    /// video: the menus end at the right edge of the control bar, the look
    /// panel sits at the top right. `height` is that of the video area.
    pub(super) fn video_track_popup(
        &self,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Option<Deferred> {
        let (menu, exit) = self.popovers.tracks.shown()?;
        let fullscreen = self.viewer_state.fullscreen;
        let panel = match menu {
            TrackMenu::Style => self
                .subtitle_style_panel(width, cx)
                .right(px(20.0))
                .top(px(if fullscreen { 20.0 } else { 68.0 })),
            TrackMenu::Subtitles | TrackMenu::Audio | TrackMenu::View => {
                let toolbar_width = if fullscreen {
                    width
                } else {
                    820.0_f32.min(width - 144.0)
                };
                let padding = if width <= 1000.0 { 10.0 } else { 16.0 };
                // Padding, seek row, gap, control row and the border.
                let toolbar_height = padding * 2.0 + 12.0 + 12.0 + 36.0 + 2.0;
                let inset = if fullscreen {
                    0.0
                } else {
                    (width - toolbar_width) / 2.0
                };
                let lift = if fullscreen { 0.0 } else { 24.0 } + toolbar_height + 10.0;
                let panel = match menu {
                    TrackMenu::Audio => self.audio_menu_panel(width, cx),
                    TrackMenu::View => {
                        // The rest of the video area, without the frame.
                        let room = (height - lift - 36.0).max(120.0);
                        self.view_menu_panel(width, room, cx)
                    }
                    _ => self.subtitle_menu_panel(width, cx),
                };

                panel.right(px(inset)).bottom(px(lift))
            }
        };

        let panel = panel.when(exit > 0.0, |panel| panel.child(motion::blocker()));

        Some(deferred(motion::menu_in(panel, "video-track-menu", exit)))
    }

    /// The popup frame. Clicks outside close it, except on the control that
    /// opened it, which toggles the popup itself.
    pub(super) fn track_popup(
        &self,
        menu: TrackMenu,
        width: f32,
        padding: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let popup_width = if menu == TrackMenu::View {
            VIEW_POPUP_WIDTH
        } else {
            POPUP_WIDTH
        };

        div()
            .absolute()
            .w(px(popup_width.min(width - 40.0)))
            .p(px(padding))
            .flex()
            .flex_col()
            .rounded(px(nexa_appearance::radius::LG))
            .border_1()
            .border_color(paint(Role::LineStrong))
            .bg(paint(Role::Surface))
            .shadow(vec![BoxShadow {
                color: tint(Role::Shadow, 0x8c).into(),
                offset: point(px(0.0), px(20.0)),
                blur_radius: px(56.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    let bounds = match menu.trigger() {
                        TrackMenu::Audio => this.viewer_state.audio_bounds,
                        TrackMenu::View => this.viewer_state.view_bounds,
                        _ => this.viewer_state.subtitle_bounds,
                    };
                    // A popup that is fading out has nothing left to close.
                    let open = this.viewer_state.track_menu.is_some();
                    if open && !bounds.contains(&event.position) {
                        this.viewer_state.track_menu = None;
                        // The dismissing click must not also toggle playback.
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
    }

    fn audio_menu_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let (entries, current) = match &self.player {
            Some(player) => {
                let player = player.read(cx);
                let current = player.audio_track(cx);
                let entries: Vec<(usize, Entry, bool)> = player
                    .audio_tracks(cx)
                    .iter()
                    .enumerate()
                    .map(|(index, track)| {
                        (
                            track.id,
                            tracks::audio_entry(track, index + 1),
                            track.supported,
                        )
                    })
                    .collect();

                (entries, current)
            }
            None => (Vec::new(), None),
        };

        self.track_popup(TrackMenu::Audio, width, 8.0, cx)
            .child(menu_heading("Звуковая дорожка"))
            .children(entries.into_iter().map(|(id, entry, supported)| {
                track_row(
                    ("video-audio-option", id),
                    &entry,
                    current == Some(id),
                    supported,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if supported {
                        this.choose_audio_track(id, cx);
                        this.close_track_menu(window, cx);
                    }
                }))
            }))
            .child(menu_rule())
            .child(menu_note(
                "Дорожка запоминается отдельно для каждого файла.",
            ))
    }

    fn subtitle_menu_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let (entries, current) = match &self.player {
            Some(player) => {
                let player = player.read(cx);
                let current = player.subtitle_track(cx);
                let entries: Vec<(TrackId, Entry)> = player
                    .subtitle_tracks(cx)
                    .iter()
                    .enumerate()
                    .map(|(index, track)| (track.id, tracks::subtitle_entry(track, index + 1)))
                    .collect();

                (entries, current)
            }
            None => (Vec::new(), None),
        };
        let off = Entry {
            title: nexa_util::i18n::text("Выключены").to_owned(),
            detail: String::new(),
        };

        self.track_popup(TrackMenu::Subtitles, width, 8.0, cx)
            .child(menu_heading("Субтитры"))
            .child(
                track_row(
                    ("video-subtitle-option", usize::MAX),
                    &off,
                    current.is_none(),
                    true,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.choose_subtitle_track(None, cx);
                    this.close_track_menu(window, cx);
                })),
            )
            .children(entries.into_iter().map(|(id, entry)| {
                track_row(
                    ("video-subtitle-option", id.0),
                    &entry,
                    current == Some(id),
                    true,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_subtitle_track(Some(id), cx);
                    this.close_track_menu(window, cx);
                }))
            }))
            .child(menu_rule())
            .child(
                action_row("video-subtitle-add", "plus", "Добавить файл субтитров…").on_click(
                    cx.listener(|this, _, window, cx| this.add_subtitle_file(window, cx)),
                ),
            )
            .child(
                action_row("video-subtitle-style", "chevron-right", "Вид субтитров…").on_click(
                    cx.listener(|this, _, _, cx| {
                        this.viewer_state.track_menu = Some(TrackMenu::Style);
                        this.show_video_controls(cx);
                    }),
                ),
            )
    }

    fn subtitle_style_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let look = self.settings.store.player_prefs().subtitles;
        let delay = self
            .player
            .as_ref()
            .map_or(0, |player| player.read(cx).subtitle_delay_ms(cx));
        let backdrops = [
            (SubtitleBackdrop::Plate, "Плашка"),
            (SubtitleBackdrop::Outline, "Контур"),
            (SubtitleBackdrop::Shadow, "Тень"),
        ];
        let sizes = [
            (SubtitleSize::Small, "Мелкий"),
            (SubtitleSize::Medium, "Средний"),
            (SubtitleSize::Large, "Крупный"),
        ];
        let positions = [
            (SubtitlePosition::AbovePanel, "Над панелью"),
            (SubtitlePosition::BottomOfPicture, "Внизу кадра"),
        ];

        self.track_popup(TrackMenu::Style, width, 18.0, cx)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(paint(TEXT))
                            .child(nexa_util::i18n::text("Вид субтитров").to_owned()),
                    )
                    .child(
                        icon_button("video-subtitle-style-close", "close", false).on_click(
                            cx.listener(|this, _, window, cx| this.close_track_menu(window, cx)),
                        ),
                    ),
            )
            .child(
                style_section("Оформление").child(div().flex().gap(px(8.0)).children(
                    backdrops.into_iter().map(|(backdrop, name)| {
                        let selected = look.backdrop == backdrop;

                        div().flex_1().child(
                            option_card(("video-subtitle-backdrop", backdrop as usize), selected)
                                .child(sample(backdrop))
                                .child(
                                    div()
                                        .text_size(px(nexa_appearance::text::CAPTION))
                                        .text_color(paint(TEXT))
                                        .child(nexa_util::i18n::text(name)),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.change_subtitle_look(|look| look.backdrop = backdrop, cx);
                                })),
                        )
                    }),
                )),
            )
            .child(
                style_section("Размер").child(segmented(
                    "video-subtitle-sizes",
                    sizes.iter().position(|(size, _)| *size == look.size),
                    sizes.into_iter().map(|(size, name)| {
                        segment(("video-subtitle-size", size as usize), name, look.size == size)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_subtitle_look(|look| look.size = size, cx);
                            }))
                    }),
                )),
            )
            .child(
                style_section("Положение").child(segmented(
                    "video-subtitle-positions",
                    positions
                        .iter()
                        .position(|(position, _)| *position == look.position),
                    positions.into_iter().map(|(position, name)| {
                        segment(
                            ("video-subtitle-position", position as usize),
                            name,
                            look.position == position,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_subtitle_look(|look| look.position = position, cx);
                        }))
                    }),
                )),
            )
            .child(
                style_section("Задержка").child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(nexa_appearance::text::SMALL))
                                .text_color(paint(TEXT))
                                .child(tracks::delay_label(delay)),
                        )
                        .child(
                            delay_button("video-subtitle-delay-down", "minus", "Раньше").on_click(
                                cx.listener(|this, _, _, cx| this.step_subtitle_delay(-1, cx)),
                            ),
                        )
                        .child(
                            delay_button("video-subtitle-delay-up", "plus", "Позже").on_click(
                                cx.listener(|this, _, _, cx| this.step_subtitle_delay(1, cx)),
                            ),
                        ),
                ),
            )
            .child(
                div()
                    .pt(px(14.0))
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .line_height(px(19.0))
                    .text_color(paint(MUTED))
                    .child(
                        nexa_util::i18n::text(
                            "Настройки действуют для всех видео. Задержка только для текущего файла.",
                        )
                        .to_owned(),
                    ),
            )
    }

    /// Moves the subtitles of this file one step later or earlier.
    fn step_subtitle_delay(&mut self, direction: i64, cx: &mut Context<Self>) {
        let Some(player) = self.player.clone() else {
            return;
        };
        let delay = tracks::step_delay(player.read(cx).subtitle_delay_ms(cx), direction);

        player.update(cx, |player, cx| player.set_subtitle_delay_ms(delay, cx));
        tracing::debug!(
            operation = "viewer_subtitles",
            delay_ms = delay,
            "Subtitle delay changed"
        );
        self.show_video_controls(cx);
    }

    fn choose_audio_track(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some(player) = self.player.clone() else {
            return;
        };

        let result = player.update(cx, |player, cx| player.select_audio_track(id, cx));
        if let Err(error) = result {
            tracing::warn!(
                operation = "viewer_audio_track",
                kind = error_kind(&error),
                "Audio track could not be switched"
            );
            self.toast_error(nexa_util::i18n::text(
                "Не удалось включить звуковую дорожку.",
            ));

            return;
        }

        let key = player.read(cx).file_key();
        let mut memory = self.settings.store.track_memory().clone();
        memory.remember_audio_track(key, id);
        // The store logs a failed save.
        let _ = self.settings.store.save_track_memory(memory);
        tracing::info!(operation = "viewer_audio_track", "Audio track switched");
    }

    fn choose_subtitle_track(&mut self, track: Option<TrackId>, cx: &mut Context<Self>) {
        let Some(player) = self.player.clone() else {
            return;
        };

        let known = player.update(cx, |player, cx| player.select_subtitle_track(track, cx));
        tracing::info!(
            operation = "viewer_subtitles",
            shown = track.is_some() && known,
            "Subtitle track changed"
        );
    }

    /// Shows the next subtitle track, then none, then the first again.
    pub(super) fn cycle_video_subtitles(&mut self, cx: &mut Context<Self>) {
        let Some(player) = self.player.clone() else {
            return;
        };

        let tracks = player.read(cx).subtitle_tracks(cx);
        let current = player.read(cx).subtitle_track(cx);
        let next = next_subtitle(
            &tracks.iter().map(|track| track.id).collect::<Vec<_>>(),
            current,
        );
        self.choose_subtitle_track(next, cx);
    }

    fn add_subtitle_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog_open || self.player.is_none() {
            return;
        }

        self.viewer_state.track_menu = None;
        let prompt = crate::dialogs::open(
            window,
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(nexa_util::i18n::text("Добавить файл субтитров…").into()),
            },
            "viewer_subtitle_file",
        );
        self.dialog_open = true;

        cx.spawn(async move |this, cx| {
            let selected: Option<PathBuf> = match prompt.await {
                Ok(Some(paths)) => paths.into_iter().next(),
                Ok(None) => None,
                Err(_) => None,
            };

            let _ = this.update(cx, |this, cx| {
                this.dialog_open = false;
                if let (Some(path), Some(player)) = (selected, this.player.clone()) {
                    // The engine reads the file on its own thread; the outcome
                    // arrives as a player event (see `attach_video_player`).
                    player.update(cx, |player, cx| player.load_subtitle_file(path, cx));
                }
                this.show_video_controls(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn change_subtitle_look(
        &mut self,
        change: impl FnOnce(&mut SubtitleLook),
        cx: &mut Context<Self>,
    ) {
        let mut prefs = self.settings.store.player_prefs();
        change(&mut prefs.subtitles);
        let look = prefs.subtitles;
        // The store logs a failed save.
        let _ = self.settings.store.save_player_prefs(prefs);

        if let Some(player) = &self.player {
            player.update(cx, |player, cx| player.set_subtitle_look(look, cx));
        }
        tracing::debug!(operation = "viewer_subtitles", "Subtitle look changed");
        self.show_video_controls(cx);
    }
}

/// The track after `current` in menu order: each track, then none, then the first.
pub(super) fn next_subtitle(tracks: &[TrackId], current: Option<TrackId>) -> Option<TrackId> {
    match current {
        None => tracks.first().copied(),
        Some(current) => tracks
            .iter()
            .position(|track| *track == current)
            .and_then(|index| tracks.get(index + 1))
            .copied(),
    }
}

fn menu_heading(text: &str) -> Div {
    div()
        .px(px(12.0))
        .pt(px(8.0))
        .pb(px(6.0))
        .text_size(px(nexa_appearance::text::CAPTION))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(paint(MUTED))
        .child(nexa_util::i18n::text(text).to_owned())
}

/// A labelled block of the look panel; the control is added as a child.
fn style_section(label: &str) -> Div {
    div().pt(px(14.0)).child(
        div()
            .pb(px(6.0))
            .text_size(px(nexa_appearance::text::CAPTION))
            .text_color(paint(MUTED))
            .child(nexa_util::i18n::text(label).to_owned()),
    )
}

fn menu_note(text: &str) -> Div {
    div()
        .px(px(12.0))
        .pt(px(6.0))
        .pb(px(8.0))
        .text_size(px(nexa_appearance::text::CAPTION))
        .text_color(paint(MUTED))
        .child(nexa_util::i18n::text(text).to_owned())
}

fn menu_rule() -> Div {
    div().my(px(6.0)).h(px(1.0)).bg(paint(Role::Line))
}

/// A track row: a check for the current one, the name and the technical line.
fn track_row(
    id: impl Into<gpui::ElementId>,
    entry: &Entry,
    selected: bool,
    enabled: bool,
) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(9.0))
        .rounded(px(nexa_appearance::radius::MD))
        .text_color(paint(TEXT))
        .when(selected, |view| view.bg(paint(Role::AccentSoft)))
        .when(!enabled, |view| view.opacity(0.4).cursor_default())
        .when(enabled, |view| {
            view.cursor_pointer()
                .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
        })
        .child(
            div()
                .w(px(18.0))
                .flex()
                .flex_shrink_0()
                .text_color(paint(ACCENT))
                .when(selected, |view| view.child(icon("check").size(px(16.0)))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(nexa_appearance::text::SMALL))
                .child(entry.title.clone()),
        )
        .when(!entry.detail.is_empty(), |view| {
            view.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(MUTED))
                    .child(entry.detail.clone()),
            )
        })
}

/// An action row: an empty check slot, the label and a trailing glyph.
fn action_row(id: &'static str, glyph: &'static str, label: &str) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(9.0))
        .rounded(px(nexa_appearance::radius::MD))
        .text_color(paint(TEXT))
        .cursor_pointer()
        .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
        .child(div().w(px(18.0)).flex_shrink_0())
        .child(
            div()
                .flex_1()
                .text_size(px(nexa_appearance::text::SMALL))
                .child(nexa_util::i18n::text(label).to_owned()),
        )
        .child(icon(glyph).size(px(16.0)).text_color(paint(MUTED)))
}

pub(super) fn option_card(id: impl Into<gpui::ElementId>, selected: bool) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(10.0))
        .rounded(px(nexa_appearance::radius::MD))
        .border_1()
        .border_color(paint(if selected { ACCENT } else { Role::Line }))
        .bg(paint(if selected {
            Role::AccentSoft
        } else {
            Role::SurfaceRaised
        }))
        .cursor_pointer()
}

/// A word drawn the way the backdrop choice will draw subtitles, on the
/// gradient the mockup uses for pictures.
fn sample(backdrop: SubtitleBackdrop) -> Div {
    let frame = div()
        .w_full()
        .h(px(56.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .bg(linear_gradient(
            160.0,
            linear_color_stop(paint(Role::Placeholder2From), 0.0),
            linear_color_stop(paint(Role::Placeholder2To), 1.0),
        ))
        .text_size(px(15.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(paint(Role::OnMedia));
    let word = nexa_util::i18n::text("Пример").to_owned();

    match backdrop {
        SubtitleBackdrop::Plate => frame.child(
            div()
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(tint(Role::MediaScrim, 0x9e))
                .child(word),
        ),
        SubtitleBackdrop::Outline => frame.child(layered_word(
            &word,
            &[(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)],
        )),
        SubtitleBackdrop::Shadow => frame.child(layered_word(&word, &[(0.0, 2.0)])),
    }
}

/// `word` over dark copies of itself moved by `offsets`, as text shadows.
fn layered_word(word: &str, offsets: &[(f32, f32)]) -> Div {
    div()
        .relative()
        .children(offsets.iter().map(|(x, y)| {
            div()
                .absolute()
                .left(px(*x))
                .top(px(*y))
                .text_color(paint(Role::MediaBackdrop))
                .child(word.to_owned())
        }))
        .child(word.to_owned())
}

/// The track of a segmented choice.
pub(super) fn segmented(
    id: &'static str,
    selected: Option<usize>,
    options: impl IntoIterator<Item = motion::MotionDiv>,
) -> motion::Segmented {
    let track = div()
        .rounded(px(nexa_appearance::radius::MD))
        .bg(paint(Role::SurfaceRaised));

    motion::segmented(id, track, selected, options)
}

pub(super) fn segment(
    id: impl Into<gpui::ElementId>,
    label: &str,
    selected: bool,
) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .flex_1()
        .flex()
        .justify_center()
        .py(px(6.0))
        .rounded(px(6.0))
        .text_size(px(nexa_appearance::text::CAPTION))
        .cursor_pointer()
        .when(selected, |view| {
            view.text_color(paint(Role::TextAccent))
                .font_weight(gpui::FontWeight::SEMIBOLD)
        })
        .when(!selected, |view| {
            view.text_color(paint(MUTED)).hover_colors(
                Some(paint(Role::SurfaceHover).into()),
                None,
                None,
            )
        })
        .child(nexa_util::i18n::text(label).to_owned())
}

/// The accent gradient of an open popup's button, like the play button.
fn accent_fill(button: motion::MotionDiv) -> motion::MotionDiv {
    button
        .bg(motion::Surface::gradient(
            140.0,
            paint(Role::AccentFill),
            paint(Role::AccentEnd),
        ))
        .text_color(paint(Role::OnAccent))
}

/// A bordered square button of the delay row.
fn delay_button(id: &'static str, glyph: &'static str, label: &str) -> motion::MotionDiv {
    controls::icon_button(id, glyph, label)
        .size(px(36.0))
        .border_color(paint(Role::Line))
        .text_color(paint(TEXT))
}
