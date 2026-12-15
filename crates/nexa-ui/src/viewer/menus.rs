//! The audio track and subtitle menus of the video control bar, and the
//! subtitle look panel. Tracks and subtitles come from cadence; the choices
//! persist through [`nexa_platform::config::Store`].

use std::path::PathBuf;

use cadence_gpui::cadence::TrackId;
use gpui::{
    BoxShadow, Context, Div, MouseButton, PathPromptOptions, Window, deferred, div, point,
    prelude::*, px,
};
use nexa_appearance::{Role, paint, tint};
use nexa_platform::config::{SubtitleBackdrop, SubtitleLook, SubtitlePosition, SubtitleSize};

use super::{
    Gallery,
    player::error_kind,
    presentation::icon_button,
    tracks::{self, Entry},
};
use crate::{ACCENT, MUTED, TEXT, controls, motion, shell::icon};

const MENU_WIDTH: f32 = 272.0;

/// Which popup above the control bar is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TrackMenu {
    Subtitles,
    Audio,
    Style,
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

impl Gallery {
    /// The subtitle button, and the audio button when the file has a choice.
    pub(super) fn video_track_controls(&self, cx: &mut Context<Self>) -> Div {
        let Some(player) = &self.player else {
            return div();
        };
        let player = player.read(cx);
        let subtitles_on = player.subtitle_track(cx).is_some();
        let several_audio = player.audio_tracks(cx).len() > 1;
        let gallery = cx.weak_entity();
        let audio_gallery = gallery.clone();
        let open = self.viewer_state.track_menu;

        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .child(
                        icon_button(
                            "video-subtitles",
                            "captions",
                            subtitles_on
                                || open.is_some_and(|menu| menu.trigger() == TrackMenu::Subtitles),
                        )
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
                    )
                    .when(
                        matches!(open, Some(TrackMenu::Subtitles | TrackMenu::Style)),
                        |view| view.child(deferred(self.subtitle_menu_panel(cx))),
                    ),
            )
            .when(several_audio, |view| {
                view.child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .child(
                            icon_button(
                                "video-audio-track",
                                "audio-lines",
                                open == Some(TrackMenu::Audio),
                            )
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
                        )
                        .when(open == Some(TrackMenu::Audio), |view| {
                            view.child(deferred(self.audio_menu_panel(cx)))
                        }),
                )
            })
    }

    fn toggle_track_menu(&mut self, menu: TrackMenu, cx: &mut Context<Self>) {
        let same = self.viewer_state.track_menu.map(TrackMenu::trigger) == Some(menu.trigger());
        self.viewer_state.speed_open = false;
        self.viewer_state.track_menu = (!same).then_some(menu);
        self.show_video_controls(cx);
    }

    pub(super) fn close_track_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_state.track_menu = None;
        self.viewer_state.focus.focus(window);
        self.show_video_controls(cx);
    }

    /// The popup frame above the control bar. Clicks outside close it, except
    /// on the control that opened it, which toggles the popup itself.
    fn track_popup(&self, menu: TrackMenu, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .bottom(px(42.0))
            .right_0()
            .w(px(MENU_WIDTH))
            .p(px(6.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .rounded(px(9.0))
            .border_1()
            .border_color(paint(Role::AccentLine))
            .bg(paint(Role::SurfaceRaised))
            .shadow(vec![BoxShadow {
                color: tint(Role::Shadow, 0x80).into(),
                offset: point(px(0.0), px(10.0)),
                blur_radius: px(28.0),
                spread_radius: px(0.0),
            }])
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    let bounds = match menu.trigger() {
                        TrackMenu::Audio => this.viewer_state.audio_bounds,
                        _ => this.viewer_state.subtitle_bounds,
                    };
                    if !bounds.contains(&event.position) {
                        this.viewer_state.track_menu = None;
                        // The dismissing click must not also toggle playback.
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
    }

    fn audio_menu_panel(&self, cx: &mut Context<Self>) -> Div {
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

        self.track_popup(TrackMenu::Audio, cx)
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
            .child(menu_note(
                "Дорожка запоминается отдельно для каждого файла.",
            ))
    }

    fn subtitle_menu_panel(&self, cx: &mut Context<Self>) -> Div {
        if self.viewer_state.track_menu == Some(TrackMenu::Style) {
            return self.subtitle_style_panel(cx);
        }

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

        self.track_popup(TrackMenu::Subtitles, cx)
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
                action_row("video-subtitle-style", "palette", "Вид субтитров…").on_click(
                    cx.listener(|this, _, _, cx| {
                        this.viewer_state.track_menu = Some(TrackMenu::Style);
                        this.show_video_controls(cx);
                    }),
                ),
            )
    }

    fn subtitle_style_panel(&self, cx: &mut Context<Self>) -> Div {
        let look = self.settings.store.player_prefs().subtitles;
        let backdrops = [
            (SubtitleBackdrop::Plate, "Плашка"),
            (SubtitleBackdrop::Outline, "Контур"),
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

        self.track_popup(TrackMenu::Style, cx)
            .child(menu_heading("Вид субтитров"))
            .child(section_label("Оформление"))
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .children(backdrops.into_iter().map(|(backdrop, name)| {
                        let selected = look.backdrop == backdrop;

                        div().flex_1().child(
                            option_card(("video-subtitle-backdrop", backdrop as usize), selected)
                                .child(sample(backdrop))
                                .child(
                                    div()
                                        .text_size(px(nexa_appearance::text::CAPTION))
                                        .child(nexa_util::i18n::text(name)),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.change_subtitle_look(|look| look.backdrop = backdrop, cx);
                                })),
                        )
                    })),
            )
            .child(section_label("Размер"))
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .children(sizes.into_iter().map(|(size, name)| {
                        controls::chip(("video-subtitle-size", size as usize), look.size == size)
                            .child(nexa_util::i18n::text(name))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_subtitle_look(|look| look.size = size, cx);
                            }))
                    })),
            )
            .child(section_label("Положение"))
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .children(positions.into_iter().map(|(position, name)| {
                        controls::chip(
                            ("video-subtitle-position", position as usize),
                            look.position == position,
                        )
                        .child(nexa_util::i18n::text(name))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_subtitle_look(|look| look.position = position, cx);
                        }))
                    })),
            )
            .child(menu_note("Настройки действуют для всех видео."))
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
                    let result = player.update(cx, |player, cx| player.add_subtitle_file(path, cx));
                    match result {
                        Ok(_) => {
                            tracing::info!(operation = "viewer_subtitles", "Subtitle file added")
                        }
                        Err(error) => {
                            tracing::warn!(
                                operation = "viewer_subtitles",
                                kind = error_kind(&error),
                                "Subtitle file could not be loaded"
                            );
                            this.toast_error(nexa_util::i18n::text(
                                "Не удалось загрузить файл субтитров.",
                            ));
                        }
                    }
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
        .px(px(8.0))
        .py(px(6.0))
        .text_size(px(nexa_appearance::text::SMALL))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(paint(TEXT))
        .child(nexa_util::i18n::text(text).to_owned())
}

fn section_label(text: &str) -> Div {
    div()
        .px(px(8.0))
        .pt(px(6.0))
        .text_size(px(nexa_appearance::text::CAPTION))
        .text_color(paint(MUTED))
        .child(nexa_util::i18n::text(text).to_owned())
}

fn menu_note(text: &str) -> Div {
    div()
        .px(px(8.0))
        .py(px(6.0))
        .text_size(px(nexa_appearance::text::CAPTION))
        .line_height(px(16.0))
        .text_color(paint(MUTED))
        .child(nexa_util::i18n::text(text).to_owned())
}

fn menu_rule() -> Div {
    div().my(px(4.0)).h(px(1.0)).bg(paint(Role::Line))
}

/// A track row: the name, the technical line and a check for the current one.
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
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(5.0))
        .text_color(paint(if selected { ACCENT } else { TEXT }))
        .when(selected, |view| view.bg(paint(Role::AccentSoft)))
        .when(!enabled, |view| view.opacity(0.4).cursor_default())
        .when(enabled, |view| {
            view.cursor_pointer()
                .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(nexa_appearance::text::SMALL))
                        .line_height(px(18.0))
                        .truncate()
                        .child(entry.title.clone()),
                )
                .when(!entry.detail.is_empty(), |view| {
                    view.child(
                        div()
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .line_height(px(16.0))
                            .text_color(paint(MUTED))
                            .child(entry.detail.clone()),
                    )
                }),
        )
        .when(selected, |view| view.child(icon("check").size(px(14.0))))
}

fn action_row(id: &'static str, glyph: &'static str, label: &str) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(8.0))
        .rounded(px(5.0))
        .text_size(px(nexa_appearance::text::SMALL))
        .text_color(paint(TEXT))
        .cursor_pointer()
        .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
        .child(icon(glyph).size(px(16.0)).text_color(paint(MUTED)))
        .child(nexa_util::i18n::text(label).to_owned())
}

fn option_card(id: impl Into<gpui::ElementId>, selected: bool) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .p(px(8.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(paint(if selected {
            Role::AccentLine
        } else {
            Role::Line
        }))
        .text_color(paint(if selected { ACCENT } else { TEXT }))
        .when(selected, |view| view.bg(paint(Role::AccentSoft)))
        .cursor_pointer()
}

/// A word drawn the way the backdrop choice will draw subtitles.
fn sample(backdrop: SubtitleBackdrop) -> Div {
    let frame = div()
        .w_full()
        .h(px(40.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.0))
        .bg(paint(Role::MediaHover))
        .text_size(px(nexa_appearance::text::SMALL))
        .text_color(paint(Role::OnMedia));
    let word = nexa_util::i18n::text("Пример").to_owned();

    match backdrop {
        SubtitleBackdrop::Plate => frame.child(
            div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .bg(tint(Role::MediaScrim, 0xb3))
                .child(word),
        ),
        SubtitleBackdrop::Outline => frame.font_weight(gpui::FontWeight::BOLD).child(word),
    }
}
