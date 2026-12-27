use gpui::{
    Context, Div, Focusable, FontWeight, MouseButton, ObjectFit, StyledImage, Window, div, img,
    point, prelude::*, px,
};
use nexa_appearance::{Role, clear, paint, tint};

use super::{Gallery, HEADER_HEIGHT, Panel, UNSUPPORTED, ViewerCommand, view_mode::WHEEL_ZOOM};
use crate::{ACCENT, LINE, MUTED, TEXT, controls, motion, shell::icon};

pub(super) fn icon_button(
    id: impl Into<gpui::ElementId>,
    name: &'static str,
    active: bool,
) -> motion::MotionDiv {
    sized_icon_button(id, name, active, 18.0)
}

pub(super) fn sized_icon_button(
    id: impl Into<gpui::ElementId>,
    name: &'static str,
    active: bool,
    size: f32,
) -> motion::MotionDiv {
    let label = match name {
        "heart" => {
            if active {
                nexa_util::i18n::text("Убрать из избранного")
            } else {
                nexa_util::i18n::text("В избранное")
            }
        }
        "viewer-heart-filled" => nexa_util::i18n::text("Убрать из избранного"),
        "tag" => nexa_util::i18n::text("Теги"),
        "info" => nexa_util::i18n::text("Сведения · I"),
        "keyboard" => nexa_util::i18n::text("Клавиши"),
        "trash" => nexa_util::i18n::text("Удалить · Del"),
        "external-link" => nexa_util::i18n::text("Открыть снаружи"),
        "close" => nexa_util::i18n::text("Закрыть"),
        "play" => nexa_util::i18n::text("Воспроизвести"),
        "pause" => nexa_util::i18n::text("Пауза"),
        "repeat" => nexa_util::i18n::text("Повтор видео (R)"),
        "volume-1" | "volume-2" => nexa_util::i18n::text("Выключить звук"),
        "volume-x" => nexa_util::i18n::text("Включить звук"),
        "player-fullscreen" => nexa_util::i18n::text("Полный экран"),
        "player-fullscreen-exit" => nexa_util::i18n::text("Выйти из полного экрана"),
        "captions" => nexa_util::i18n::text("Субтитры (J)"),
        "audio-lines" => nexa_util::i18n::text("Звуковая дорожка"),
        "glasses" => nexa_util::i18n::text("Режим просмотра (V)"),
        "minus" => nexa_util::i18n::text("Уменьшить"),
        "plus" => nexa_util::i18n::text("Увеличить"),
        _ => "",
    };

    glyph_button(id, name, label, active, size)
}

/// A header button whose tooltip is not the usual one of its glyph.
pub(super) fn glyph_button(
    id: impl Into<gpui::ElementId>,
    name: &'static str,
    label: &'static str,
    active: bool,
    size: f32,
) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .size(px(36.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(nexa_appearance::radius::MD))
        .cursor_pointer()
        .text_color(paint(if active { ACCENT } else { TEXT }))
        .bg(if active {
            paint(Role::AccentSoft)
        } else {
            clear()
        })
        .when(!active, |view| {
            view.hover_colors(
                Some(tint(Role::Accent, 0x1a).into()),
                Some(paint(TEXT).into()),
                None,
            )
        })
        .child(icon(name).size(px(size)))
        .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(label).build(window, cx))
}

pub(super) fn label_button(id: &'static str, label: &str) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .min_h(px(32.0))
        .px(px(12.0))
        .py(px(8.0))
        .text_size(px(nexa_appearance::text::CAPTION))
        .line_height(px(13.75))
        .font_weight(FontWeight::MEDIUM)
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor_pointer()
        .text_color(paint(TEXT))
        .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
        .child(label.to_owned())
}

impl Gallery {
    fn viewer_image_canvas(
        &self,
        index: usize,
        geometry: (f32, f32, f32, f32),
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let (left, top, width, height) = geometry;
        let gallery = cx.weak_entity();
        let generation = self.viewer_state.generation;
        let image = img(crate::media_image::source(&self.entries[index].path))
            .id(("viewer-image", index))
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .object_fit(ObjectFit::Fill)
            .with_loading(|| status(nexa_util::i18n::text("Загрузка файла…")).into_any_element())
            .with_fallback(move || {
                let gallery = gallery.clone();
                gpui::canvas(
                    move |_, _, cx| {
                        let _ = gallery.update(cx, |this, cx| {
                            if this.viewer_state.generation == generation
                                && this.viewer_state.error.is_none()
                            {
                                this.viewer_state.error =
                                    Some(nexa_util::i18n::text(UNSUPPORTED).into());
                                this.viewer_state.loading = false;
                                tracing::error!(
                                    operation = "media_viewer",
                                    "GPUI image decoding failed"
                                );
                                cx.notify();
                            }
                        });
                    },
                    |_, (), _, _| (),
                )
                .size_full()
                .into_any_element()
            });

        div()
            .id("viewer-image-canvas")
            .absolute()
            .inset_0()
            .cursor_grab()
            .when(self.viewer_state.drag.is_some(), |view| {
                view.cursor(gpui::CursorStyle::ClosedHand)
            })
            .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, window, cx| {
                if this.viewer_state.natural.is_none() {
                    return;
                }
                let factor = if event.delta.pixel_delta(px(16.0)).y < px(0.0) {
                    1.0 / 1.15
                } else {
                    1.15
                };
                this.viewer_state
                    .set_zoom(this.viewer_state.zoom * factor, window);
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, _| {
                    if this.viewer_state.natural.is_some() {
                        this.viewer_state.drag = Some((event.position, this.viewer_state.pan));
                    }
                }),
            )
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.viewer_state.reset_image();
                    cx.notify();
                }
            }))
            .child(image)
    }

    pub(crate) fn viewer_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let index = self.selected.unwrap_or(0);
        let entry = &self.entries[index];
        let video = entry.video;
        let position = self
            .visible
            .iter()
            .position(|item| *item == index)
            .unwrap_or(0);
        let width = f32::from(window.viewport_size().width);
        let height = f32::from(window.viewport_size().height)
            - if self.viewer_state.fullscreen {
                0.0
            } else {
                HEADER_HEIGHT
            };
        self.viewer_state.clamp_pan(width, height);
        let (w, h) = self.viewer_state.fitted(width, height);
        let w = w * self.viewer_state.zoom;
        let h = h * self.viewer_state.zoom;
        let left = (width - w) / 2.0 + self.viewer_state.pan.x;
        let top = (height - h) / 2.0 + self.viewer_state.pan.y;
        let fullscreen = self.viewer_state.fullscreen;

        let mut body = div()
            .id("viewer-body")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(paint(Role::MediaBackdrop))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.viewer_state.panel = None;
                    this.viewer_state.focus.focus(window, cx);
                    cx.notify();
                }),
            );

        if let Some(player) = self.player.clone() {
            let vr = self.watching_vr(cx);
            let grabbing = self.viewer_state.vr_pressed;

            body = body.child(
                div()
                    .id("viewer-video-surface")
                    .absolute()
                    .inset_0()
                    .when(vr, |view| {
                        view.cursor(if grabbing {
                            gpui::CursorStyle::ClosedHand
                        } else {
                            gpui::CursorStyle::OpenHand
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &gpui::MouseDownEvent, _, _| {
                                this.vr_press(event.position);
                            }),
                        )
                        .on_scroll(cx.listener(
                            |this, event: &gpui::ScrollEvent, _, cx| {
                                let widen = event.delta.pixel_delta(px(16.0)).y < px(0.0);
                                let factor = if widen { WHEEL_ZOOM } else { 1.0 / WHEEL_ZOOM };
                                this.zoom_vr(factor, cx);
                                cx.stop_propagation();
                            },
                        ))
                    })
                    .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                        if this.watching_vr(cx) {
                            // A press that turned the camera is not a click.
                            if this.vr_dragged() {
                                return;
                            }
                            this.finish_vr_hint(cx);
                        }

                        if event.click_count() == 2 {
                            this.toggle_video_fullscreen(window, cx);
                        } else {
                            this.toggle_video(cx);
                        }
                    }))
                    .child(player),
            );
            body = body.children(self.view_overlays(width, height, cx));
        } else if !video && self.viewer_state.error.is_none() {
            body = body.child(self.viewer_image_canvas(index, (left, top, w, h), cx));
        }

        if self.viewer_state.loading && video {
            let message = if self.viewer_state.slow_open {
                nexa_util::i18n::text("Диск не отвечает. Ожидание файла…")
            } else {
                nexa_util::i18n::text("Загрузка файла…")
            };
            body = body.child(status(message));
        }
        // No "Buffering…" label: a pending seek only means its
        // target frame is still decoding (tens of milliseconds for local files).
        if let Some(error) = self.viewer_state.error.clone() {
            body = body.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .max_w(px(width * 0.7))
                            .p(px(20.0))
                            .rounded(px(12.0))
                            .bg(tint(Role::MediaScrim, 0xc2))
                            .text_color(paint(Role::OnMedia))
                            .border_1()
                            .border_color(tint(Role::OnMedia, 0x20))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(12.0))
                            .text_center()
                            .child(error)
                            .child(
                                label_button("viewer-retry", nexa_util::i18n::text("Повторить"))
                                    .bg(paint(Role::SurfaceRaised))
                                    .border_1()
                                    .border_color(paint(LINE))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if let Some(index) = this.selected {
                                            crate::media_image::forget(
                                                &this.entries[index].path,
                                                cx,
                                            );
                                        }
                                        this.open_viewer(window, cx)
                                    })),
                            ),
                    ),
            );
        }

        if !fullscreen {
            body = body
                .child(self.viewer_navigation(false, position > 0, cx))
                .child(self.viewer_navigation(true, position + 1 < self.visible.len(), cx));
            if !video {
                body = body.child(self.viewer_zoom(width, cx));
            }
        }
        if video && self.player.is_some() {
            body = body.child(self.video_toolbar(width, window, cx));
            body = body.children(self.video_track_popup(width, height, cx));
        }
        if self.viewer_state.diagnostics && self.player.is_some() {
            body = body.child(self.video_diagnostics(cx));
        }
        body = body.children(self.slideshow_bar(cx));
        body = body.children(self.viewer_notice(cx));

        if let Some(error) = self
            .viewer_state
            .save_error
            .clone()
            .filter(|_| self.viewer_state.panel != Some(Panel::Tags))
        {
            body = body.child(
                div()
                    .absolute()
                    .bottom(px(52.0))
                    .left(px(16.0))
                    .max_w(px(width * 0.35))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(tint(Role::MediaScrim, 0xc2))
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(Role::Danger))
                    .child(error),
            );
        }
        if let Some(panel) = self.viewer_state.panel {
            body = body.child(self.viewer_panel(panel, window, cx));
            let show_suggestions = panel == Panel::Tags
                && self.viewer_state.tag_focused
                && !self
                    .viewer_state
                    .tag_input
                    .read(cx)
                    .value()
                    .trim()
                    .is_empty()
                && self
                    .known_metadata()
                    .tags
                    .iter()
                    .any(|tag| !self.entries[index].tags.contains(tag));
            if show_suggestions {
                body = body.child(self.viewer_tag_suggestions(cx));
            }
        }

        div()
            .id("media-viewer")
            .key_context("NexaViewer")
            .track_focus(&self.viewer_state.focus)
            .capture_key_down(
                cx.listener(|this, event, window, cx| this.viewer_keyboard(event, window, cx)),
            )
            .on_mouse_move(
                cx.listener(move |this, event: &gpui::MouseMoveEvent, window, cx| {
                    if video {
                        this.show_video_controls(cx);
                    }
                    if let Some((origin, pan)) = this.viewer_state.drag {
                        if event.pressed_button == Some(MouseButton::Left) {
                            this.viewer_state.pan = point(
                                pan.x + f32::from(event.position.x - origin.x),
                                pan.y + f32::from(event.position.y - origin.y),
                            );
                            this.viewer_state.clamp_pan(width, height);
                            cx.notify();
                        } else {
                            this.viewer_state.drag = None;
                        }
                    }
                    if event.pressed_button.is_none() {
                        this.end_seek_drag(cx);
                        this.end_volume_drag(cx);
                    }
                    if this.viewer_state.seeking {
                        this.seek_video_pointer(event.position, cx);
                    }
                    if this.viewer_state.volume_drag {
                        this.volume_video_pointer(event.position, cx);
                    }
                    if event.pressed_button != Some(MouseButton::Left) {
                        this.viewer_state.fov_drag = false;
                    }
                    if this.viewer_state.fov_drag {
                        this.fov_pointer(event.position, cx);
                    }
                    let pressed = event.pressed_button == Some(MouseButton::Left);
                    this.vr_pointer(event.position, pressed, cx);
                    if !window.is_window_active() {
                        this.viewer_state.drag = None;
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.viewer_state.drag = None;
                    this.viewer_state.fov_drag = false;
                    if this.viewer_state.vr_pressed {
                        this.viewer_state.vr_pressed = false;
                        cx.notify();
                    }
                    this.end_seek_drag(cx);
                    this.end_volume_drag(cx);
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(paint(Role::Surface))
            .text_color(paint(TEXT))
            .font_family("Segoe UI")
            .text_size(px(13.0))
            .line_height(px(17.0))
            .when(!fullscreen, |view| {
                view.child(self.viewer_header(position, cx))
            })
            .child(body)
    }

    fn viewer_header(&self, position: usize, cx: &mut Context<Self>) -> Div {
        let entry = &self.entries[self.selected.unwrap_or(0)];
        let title = entry.details.filename.clone();
        let distribute = self.stage.then(|| {
            controls::primary(
                controls::button("viewer-distribute", "")
                    .child(icon("staging").size(px(16.0)))
                    .child(nexa_util::i18n::text("Распределить").to_owned()),
            )
            .mr(px(8.0))
            .on_click(cx.listener(|this, _, window, cx| {
                this.run_from_viewer(ViewerCommand::Distribute, window, cx)
            }))
        });
        let actions = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(4.0))
            .children(distribute)
            .child(
                icon_button(
                    "viewer-favorite",
                    if entry.favorite {
                        "viewer-heart-filled"
                    } else {
                        "heart"
                    },
                    entry.favorite,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    if let Some(index) = this.selected {
                        let favorite = !this.entries[index].favorite;
                        this.save_viewer_annotations(index, Some(favorite), None, window, cx);
                    }
                })),
            )
            .children(
                [
                    (Panel::Tags, "tag", "viewer-tags"),
                    (Panel::Info, "info", "viewer-info"),
                    (Panel::Help, "keyboard", "viewer-help"),
                ]
                .into_iter()
                .map(|(panel, name, id)| {
                    icon_button(id, name, self.viewer_state.panel == Some(panel)).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.viewer_state.panel = if this.viewer_state.panel == Some(panel) {
                                None
                            } else {
                                Some(panel)
                            };
                            this.viewer_state.focus.focus(window, cx);
                            cx.notify();
                        }),
                    )
                }),
            )
            .when(!self.stage, |view| {
                view.child(self.viewer_slideshow_button().on_click(cx.listener(
                    |this, _, window, cx| {
                        this.toggle_slideshow(window, cx);
                        this.viewer_state.focus.focus(window, cx);
                    },
                )))
            })
            .child(
                icon_button("viewer-external", "external-link", false)
                    .when(entry.demo, |view| {
                        view.opacity(0.4).cursor_default().keyboard_focus(false)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(entry) = this
                            .selected
                            .and_then(|index| this.entries.get(index))
                            .filter(|entry| !entry.demo)
                        {
                            tracing::info!(
                                operation = "viewer_external",
                                "Opening selected local media with the system application"
                            );
                            cx.open_with_system(&entry.path);
                        }
                    })),
            )
            .child(
                icon_button("viewer-delete", "trash", false).on_click(cx.listener(
                    |this, _, window, cx| this.run_from_viewer(ViewerCommand::Delete, window, cx),
                )),
            )
            .child(
                icon_button("viewer-close", "close", false)
                    .on_click(cx.listener(|this, _, window, cx| this.close_viewer(window, cx))),
            );

        let side = || div().flex_1().flex_basis(px(0.0)).min_w_0();

        div()
            .h(px(HEADER_HEIGHT))
            .flex_shrink_0()
            .pl(px(20.0))
            .pr(px(12.0))
            .flex()
            .items_center()
            .child(
                side()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(nexa_appearance::text::BODY))
                    .child(title),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(12.0))
                    .text_color(paint(MUTED))
                    .child(format!("{} / {}", position + 1, self.visible.len())),
            )
            .child(side().flex().justify_end().child(actions))
    }

    fn viewer_navigation(
        &self,
        next: bool,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> motion::MotionDiv {
        motion::button(if next {
            "viewer-next"
        } else {
            "viewer-previous"
        })
        .keyboard_focus(enabled)
        .absolute()
        .top(gpui::relative(0.5))
        .mt(px(-22.0))
        .when(next, |view| view.right(px(16.0)))
        .when(!next, |view| view.left(px(16.0)))
        .size(px(44.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(tint(Role::OnMedia, 0x20))
        .bg(tint(Role::MediaScrim, 0xc2))
        .text_color(paint(Role::OnMedia))
        .text_color(paint(Role::Text))
        .opacity(if enabled { 1.0 } else { 0.4 })
        .when(enabled, |view| {
            view.cursor_pointer()
                .hover(|style| style.bg(tint(Role::MediaHover, 0xe6)))
        })
        .child(icon(if next { "arrow-right" } else { "arrow-left" }).size(px(20.0)))
        .on_click(cx.listener(move |this, _, window, cx| {
            if enabled {
                this.move_viewer(if next { 1 } else { -1 }, window, cx);
            }
        }))
    }

    fn viewer_zoom(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let ready = self.viewer_state.image_ready();
        div()
            .absolute()
            .bottom(px(24.0))
            .left(px((width - 320.0) / 2.0))
            .w(px(320.0))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(8.0))
            .border_1()
            .border_color(paint(Role::LineStrong))
            .rounded(px(32.0))
            .bg(paint(Role::Surface))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                icon_button("zoom-out", "minus", false)
                    .when(!ready || self.viewer_state.zoom <= 0.25, |view| {
                        view.opacity(0.4).cursor_default().keyboard_focus(false)
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.viewer_state
                            .set_zoom(this.viewer_state.zoom / 1.25, window);
                        cx.notify();
                    })),
            )
            .child(div().min_w(px(46.0)).text_center().child(format!(
                "{}%",
                (self.viewer_state.zoom * 100.0).round() as u32
            )))
            .child(
                icon_button("zoom-in", "plus", false)
                    .when(!ready || self.viewer_state.zoom >= 16.0, |view| {
                        view.opacity(0.4).cursor_default().keyboard_focus(false)
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.viewer_state
                            .set_zoom(this.viewer_state.zoom * 1.25, window);
                        cx.notify();
                    })),
            )
            .child(
                label_button("zoom-fit", nexa_util::i18n::text("Вписать"))
                    .when(!ready, |view| {
                        view.opacity(0.4).cursor_default().keyboard_focus(false)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.viewer_state.image_ready() {
                            this.viewer_state.reset_image();
                        }
                        cx.notify();
                    })),
            )
            .child(
                label_button("zoom-original", "1:1")
                    .when(!ready, |view| {
                        view.opacity(0.4).cursor_default().keyboard_focus(false)
                    })
                    .on_click(
                        cx.listener(|this, _, window, cx| this.viewer_original_size(window, cx)),
                    ),
            )
    }

    fn viewer_original_size(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some((natural, _)) = self.viewer_state.natural {
            let (fitted, _) = self.viewer_state.fitted(
                window.viewport_size().width.into(),
                f32::from(window.viewport_size().height) - HEADER_HEIGHT,
            );
            if fitted > 0.0 {
                self.viewer_state.set_zoom(natural as f32 / fitted, window);
            }
        }
        cx.notify();
    }

    fn viewer_keyboard(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let input_focused = self
            .viewer_state
            .tag_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        if input_focused {
            let matches = self.viewer_tag_matches(cx);
            if key == "escape" && self.viewer_state.tag_focused && !matches.is_empty() {
                self.viewer_state.tag_focused = false;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if matches!(key, "up" | "down") && !matches.is_empty() {
                let last = matches.len() - 1;
                self.viewer_state.tag_active = Some(match (key, self.viewer_state.tag_active) {
                    ("up", Some(index)) => index.saturating_sub(1),
                    ("up", None) => last,
                    (_, Some(index)) => (index + 1).min(last),
                    _ => 0,
                });
                self.viewer_state.tag_focused = true;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if key != "escape" {
                return;
            }
        }
        if key == "escape" {
            if self.viewer_state.speed_open {
                self.close_video_speed_menu(window, cx);
            } else if self.viewer_state.track_menu.is_some() {
                self.close_track_menu(window, cx);
            } else if self.viewer_state.panel.take().is_some() {
                self.viewer_state.focus.focus(window, cx);
            } else if self.viewer_state.fullscreen {
                self.toggle_video_fullscreen(window, cx);
            } else {
                self.close_viewer(window, cx);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if matches!(key, "space" | "enter") && !self.viewer_state.focus.is_focused(window) {
            return;
        }
        if event.keystroke.modifiers.control
            || event.keystroke.modifiers.alt
            || event.keystroke.modifiers.platform
        {
            return;
        }
        let video = self.selected.is_some_and(|index| self.entries[index].video);
        if video && self.video_keyboard(key, window, cx) {
            cx.stop_propagation();
            return;
        }
        match key {
            "s" | "ы" => self.toggle_slideshow(window, cx),
            "space" if self.slideshow.is_some() => self.toggle_slideshow_pause(window, cx),
            "f" if !video => self.toggle_video_fullscreen(window, cx),
            "i" | "ш" => {
                self.viewer_state.panel =
                    (self.viewer_state.panel != Some(Panel::Info)).then_some(Panel::Info);
            }
            "delete" => self.run_from_viewer(ViewerCommand::Delete, window, cx),
            "left" => self.move_viewer(-1, window, cx),
            "right" => self.move_viewer(1, window, cx),
            "+" | "=" if !video => self
                .viewer_state
                .set_zoom(self.viewer_state.zoom * 1.25, window),
            "-" if !video => self
                .viewer_state
                .set_zoom(self.viewer_state.zoom / 1.25, window),
            "0" if !video && self.viewer_state.image_ready() => self.viewer_state.reset_image(),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

fn status(message: &str) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .p(px(20.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(tint(Role::OnMedia, 0x20))
                .bg(tint(Role::MediaScrim, 0xc2))
                .text_color(paint(Role::OnMedia))
                .child(message.to_owned()),
        )
}
