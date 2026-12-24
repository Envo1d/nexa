//! 3D and VR viewing: the view mode menu, the badge and controls over the
//! video, and the pointer and key input of a VR picture.

use std::{sync::Arc, time::Duration};

use cadence_gpui::cadence::Camera;
use gpui::{
    AnyElement, Context, Div, FontWeight, Image, ImageFormat, MouseButton, Pixels, Point, Rgba,
    div, img, prelude::*, px,
};
use nexa_appearance::{Role, paint, tint};
use nexa_platform::config::{ViewChoice, ViewKind};

use super::{
    Gallery,
    menus::{TrackMenu, option_card, segment, segmented},
    presentation::icon_button,
    view_mode::{self, VrDrag},
};
use crate::{ACCENT, MUTED, TEXT, controls, shell::icon};

/// How long the camera must rest before its place is written to disk.
const CAMERA_SAVE_DELAY: Duration = Duration::from_millis(500);
/// Height the control bar takes from the bottom of the video.
const CONTROLS_ZONE: f32 = 130.0;
/// Height of the zoom control with the button below it.
const ZOOM_HEIGHT: f32 = 300.0;
const ZOOM_TRACK: f32 = 120.0;

const FILM_KINDS: [ViewKind; 3] = [ViewKind::Sbs, ViewKind::FullSbs, ViewKind::TopBottom];
const HALF_SPHERE_KINDS: [ViewKind; 2] = [ViewKind::Vr180, ViewKind::Fisheye];
const SPHERE_KINDS: [ViewKind; 3] = [
    ViewKind::Vr360,
    ViewKind::Vr360TopBottom,
    ViewKind::Vr360Sbs,
];

impl Gallery {
    /// The view choice of the open video.
    pub(super) fn view_choice(&self, cx: &Context<Self>) -> ViewChoice {
        self.player
            .as_ref()
            .map(|player| player.read(cx).view_choice())
            .unwrap_or_default()
    }

    /// Whether the open video is looked into through a camera.
    pub(super) fn watching_vr(&self, cx: &Context<Self>) -> bool {
        view_mode::is_vr(self.view_choice(cx).kind)
    }

    /// Applies a view choice and remembers it for the file.
    fn choose_view(&mut self, choice: ViewChoice, cx: &mut Context<Self>) {
        let Some(player) = self.player.clone() else {
            return;
        };
        if player.read(cx).view_choice() == choice {
            return;
        }

        player.update(cx, |player, cx| player.set_view_choice(choice, cx));
        self.viewer_state.vr_drag = None;
        self.viewer_state.fov_drag = false;

        let key = player.read(cx).file_key();
        let mut memory = self.settings.store.track_memory().clone();
        memory.remember_view(key, choice);
        // The store logs a failed save.
        let _ = self.settings.store.save_track_memory(memory);
        tracing::info!(
            operation = "viewer_view_mode",
            mode = ?choice.kind,
            right_eye = choice.right_eye,
            "View mode changed"
        );
        self.show_video_controls(cx);
    }

    fn choose_view_kind(&mut self, kind: ViewKind, cx: &mut Context<Self>) {
        let choice = ViewChoice {
            kind,
            ..self.view_choice(cx)
        };
        self.choose_view(choice, cx);
    }

    fn choose_eye(&mut self, right_eye: bool, cx: &mut Context<Self>) {
        let choice = ViewChoice {
            right_eye,
            ..self.view_choice(cx)
        };
        self.choose_view(choice, cx);
    }

    /// Remembers where the camera of the open file was left.
    pub(super) fn save_camera(&mut self, cx: &mut Context<Self>) {
        let Some(player) = &self.player else {
            return;
        };
        let player = player.read(cx);
        if !view_mode::is_vr(player.view_choice().kind) {
            return;
        }

        let key = player.file_key();
        let camera = view_mode::saved_camera(player.camera(cx));
        if self.settings.store.track_memory().camera(key) == camera {
            return;
        }

        let mut memory = self.settings.store.track_memory().clone();
        memory.remember_camera(key, camera);
        // The store logs a failed save.
        let _ = self.settings.store.save_track_memory(memory);
        tracing::debug!(operation = "viewer_view_mode", "View camera saved");
    }

    /// Saves the camera once it rests, not on every step of a drag.
    fn save_camera_later(&mut self, cx: &mut Context<Self>) {
        self.viewer_state.camera_moves += 1;
        let moves = self.viewer_state.camera_moves;

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CAMERA_SAVE_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                if this.viewer_state.camera_moves == moves {
                    this.save_camera(cx);
                }
            });
        })
        .detach();
    }

    /// Multiplies the field of view; a factor below 1 zooms in.
    pub(super) fn zoom_vr(&mut self, factor: f32, cx: &mut Context<Self>) {
        if let Some(player) = self.player.clone() {
            player.update(cx, |player, cx| player.zoom_camera(factor, cx));
        }
        self.save_camera_later(cx);
        self.finish_vr_hint(cx);
        self.show_video_controls(cx);
    }

    /// Widens (positive) or narrows the field of view by `degrees`.
    pub(super) fn step_fov(&mut self, degrees: f32, cx: &mut Context<Self>) {
        if let Some(player) = self.player.clone() {
            let fov = player.read(cx).camera(cx).fov + degrees;
            player.update(cx, |player, cx| player.set_fov(fov, cx));
        }
        self.save_camera_later(cx);
        self.finish_vr_hint(cx);
        self.show_video_controls(cx);
    }

    /// Sets the field of view from the pointer on the zoom track.
    pub(super) fn fov_pointer(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let bounds = self.viewer_state.fov_bounds;
        if bounds.size.height <= px(0.0) {
            return;
        }
        let from_top = f32::from(position.y - bounds.origin.y) / f32::from(bounds.size.height);
        let fov = view_mode::fov_at(1.0 - from_top);
        if let Some(player) = self.player.clone() {
            player.update(cx, |player, cx| player.set_fov(fov, cx));
        }
        self.save_camera_later(cx);
        self.finish_vr_hint(cx);
        self.show_video_controls(cx);
    }

    /// Points the camera straight ahead at the default zoom.
    pub(super) fn look_straight(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = self.player.clone() {
            player.update(cx, |player, cx| player.look_straight(cx));
            tracing::debug!(operation = "viewer_view_mode", "Camera reset");
        }
        self.save_camera_later(cx);
        self.show_video_controls(cx);
    }

    /// Turns the camera while a press on the picture travels.
    pub(super) fn vr_pointer(
        &mut self,
        position: Point<Pixels>,
        pressed: bool,
        cx: &mut Context<Self>,
    ) {
        if !pressed {
            // The drag state stays until the next press: the click that
            // follows a release must still know the press travelled.
            if self.viewer_state.vr_pressed {
                self.viewer_state.vr_pressed = false;
                cx.notify();
            }
            return;
        }
        if !self.viewer_state.vr_pressed {
            return;
        }
        let delta = self
            .viewer_state
            .vr_drag
            .as_mut()
            .and_then(|drag| drag.advance(position));
        let Some(delta) = delta else {
            return;
        };

        if let Some(player) = self.player.clone() {
            player.update(cx, |player, cx| player.drag_camera(delta, cx));
        }
        self.save_camera_later(cx);
        self.finish_vr_hint(cx);
        cx.notify();
    }

    /// Starts a press on a VR picture.
    pub(super) fn vr_press(&mut self, position: Point<Pixels>) {
        self.viewer_state.vr_drag = Some(VrDrag::new(position));
        self.viewer_state.vr_pressed = true;
    }

    /// Whether the last press turned the camera, so its click is not one.
    pub(super) fn vr_dragged(&self) -> bool {
        self.viewer_state.vr_drag.is_some_and(VrDrag::moved)
    }

    /// The first use of the VR controls retires the hint for good.
    pub(super) fn finish_vr_hint(&mut self, cx: &mut Context<Self>) {
        let mut prefs = self.settings.store.player_prefs();
        if prefs.vr_hint_seen {
            return;
        }
        prefs.vr_hint_seen = true;
        // The store logs a failed save.
        let _ = self.settings.store.save_player_prefs(prefs);
        cx.notify();
    }

    /// What lies over the video in a 3D or VR mode. `width` and `height` are
    /// those of the video area.
    pub(super) fn view_overlays(
        &self,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(player) = &self.player else {
            return Vec::new();
        };
        let player = player.read(cx);
        let choice = player.view_choice();
        if choice.kind == ViewKind::Flat {
            return Vec::new();
        }

        let vr = view_mode::is_vr(choice.kind);
        let camera = player.camera(cx);
        let past_edge = vr
            && height > 0.0
            && view_mode::shows_past_edge(player.engine_view(cx), width / height);
        let dragging = self.viewer_state.vr_pressed && self.vr_dragged();
        let visible = self.video_controls_visible(cx);
        let fullscreen = self.viewer_state.fullscreen;
        let mut overlays = Vec::new();

        if visible && !self.viewer_state.diagnostics {
            overlays.push(self.view_badge(choice.kind, cx).into_any_element());
        }
        if !vr {
            return overlays;
        }

        if visible {
            overlays.push(
                self.zoom_control(camera.fov, height, fullscreen, cx)
                    .into_any_element(),
            );
        }
        if dragging {
            overlays.push(drag_pill(camera).into_any_element());
        } else if past_edge {
            overlays.push(edge_note().into_any_element());
        }
        if !self.settings.store.player_prefs().vr_hint_seen {
            overlays.push(hint_card().into_any_element());
        }

        overlays
    }

    /// Names the mode and returns to the ordinary video.
    fn view_badge(&self, kind: ViewKind, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .left(px(20.0))
            .top(px(16.0))
            .h(px(34.0))
            .pl(px(12.0))
            .pr(px(2.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded_full()
            .border_1()
            .border_color(paint(Role::LineStrong))
            .bg(tint(Role::Surface, 0xe0))
            .text_color(paint(TEXT))
            .text_size(px(nexa_appearance::text::SMALL))
            .font_weight(FontWeight::SEMIBOLD)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(icon("glasses").size(px(16.0)).text_color(paint(ACCENT)))
            .child(nexa_util::i18n::text(badge_name(kind)).to_owned())
            .child(div().w(px(1.0)).h(px(16.0)).bg(paint(Role::Line)))
            .child(
                controls::icon_button("video-view-reset", "close", "Обычное видео")
                    .size(px(28.0))
                    .rounded_full()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.choose_view_kind(ViewKind::Flat, cx);
                        this.viewer_state.focus.focus(window, cx);
                    })),
            )
    }

    /// The zoom buttons with their track, and "look straight" below.
    fn zoom_control(&self, fov: f32, height: f32, fullscreen: bool, cx: &mut Context<Self>) -> Div {
        let gallery = cx.weak_entity();
        let ratio = view_mode::fov_ratio(fov);
        // The next-file arrow keeps the outer edge outside full screen.
        let right = if fullscreen { 28.0 } else { 76.0 };
        let top = ((height - CONTROLS_ZONE - ZOOM_HEIGHT) / 2.0).max(16.0);

        let track = div()
            .id("video-fov-track")
            .relative()
            .w(px(14.0))
            .h(px(ZOOM_TRACK))
            .cursor_pointer()
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, (), _, cx| {
                        let _ = gallery.update(cx, |this, _| this.viewer_state.fov_bounds = bounds);
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(5.0))
                    .w(px(4.0))
                    .h_full()
                    .rounded_full()
                    .bg(tint(Role::OnMedia, 0x33)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(5.0))
                    .bottom(px(0.0))
                    .w(px(4.0))
                    .h(px(ratio * ZOOM_TRACK))
                    .rounded_full()
                    .bg(paint(ACCENT)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .bottom(px(ratio * ZOOM_TRACK - 7.0))
                    .size(px(14.0))
                    .rounded_full()
                    .border_2()
                    .border_color(paint(ACCENT))
                    .bg(paint(Role::OnMedia)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    this.viewer_state.fov_drag = true;
                    this.fov_pointer(event.position, cx);
                    cx.stop_propagation();
                }),
            );

        let pill = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.0))
            .px(px(6.0))
            .py(px(8.0))
            .rounded_full()
            .border_1()
            .border_color(paint(Role::LineStrong))
            .bg(tint(Role::Surface, 0xe0))
            .child(
                icon_button("video-fov-in", "plus", false).on_click(
                    cx.listener(|this, _, _, cx| this.step_fov(-view_mode::FOV_STEP, cx)),
                ),
            )
            .child(track)
            .child(
                icon_button("video-fov-out", "minus", false)
                    .on_click(cx.listener(|this, _, _, cx| this.step_fov(view_mode::FOV_STEP, cx))),
            )
            .child(
                div()
                    .pb(px(4.0))
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(MUTED))
                    .child(format!("{}°", fov.round() as u32)),
            );

        div()
            .absolute()
            .right(px(right))
            .top(px(top))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.0))
            .text_color(paint(TEXT))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(pill.occlude())
            .child(
                controls::button("video-look-straight", "")
                    .occlude()
                    .child(icon("locate-fixed").size(px(16.0)))
                    .child(nexa_util::i18n::text("Смотреть прямо").to_owned())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.look_straight(cx);
                        this.viewer_state.focus.focus(window, cx);
                    })),
            )
    }

    /// The view mode menu; it stays open so that modes can be compared.
    pub(super) fn view_menu_panel(
        &self,
        width: f32,
        max_height: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let choice = self.view_choice(cx);

        let mut content = div()
            .id("video-view-scroll")
            .flex()
            .flex_col()
            .max_h(px(max_height))
            .overflow_y_scroll()
            .child(
                div()
                    .px(px(4.0))
                    .pb(px(4.0))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(paint(TEXT))
                            .child(nexa_util::i18n::text("Режим просмотра").to_owned()),
                    )
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .text_color(paint(MUTED))
                            .child(nexa_util::i18n::text("Применяется сразу").to_owned()),
                    ),
            )
            .child(self.view_cards(&[ViewKind::Flat], choice.kind, cx))
            .child(view_group("3D-фильм"))
            .child(self.view_cards(&FILM_KINDS, choice.kind, cx))
            .child(view_group("VR 180°"))
            .child(self.view_cards(&HALF_SPHERE_KINDS, choice.kind, cx))
            .child(view_group("VR 360°"))
            .child(self.view_cards(&SPHERE_KINDS, choice.kind, cx));

        if view_mode::has_eye(choice.kind) {
            content = content.child(self.eye_row(choice.right_eye, cx));
        }

        self.track_popup(TrackMenu::View, width, 12.0, cx)
            .child(content)
    }

    /// A row of up to three mode cards.
    fn view_cards(&self, kinds: &[ViewKind], current: ViewKind, cx: &mut Context<Self>) -> Div {
        let cards = kinds.iter().map(|&kind| {
            let selected = kind == current;

            option_card(("video-view-option", kind as usize), selected)
                .relative()
                .w(gpui::relative(0.32))
                .items_center()
                .px(px(4.0))
                .py(px(8.0))
                .child(diagram(kind))
                .child(
                    div()
                        .text_center()
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .text_color(paint(TEXT))
                        .child(nexa_util::i18n::text(card_name(kind)).to_owned()),
                )
                .when(selected, |view| {
                    view.child(
                        div()
                            .absolute()
                            .right(px(6.0))
                            .top(px(6.0))
                            .text_color(paint(ACCENT))
                            .child(icon("check").size(px(14.0))),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| this.choose_view_kind(kind, cx)))
        });

        div().pt(px(6.0)).flex().gap(px(8.0)).children(cards)
    }

    fn eye_row(&self, right_eye: bool, cx: &mut Context<Self>) -> Div {
        let eyes = [(false, "Левый"), (true, "Правый")];

        div()
            .mt(px(12.0))
            .pt(px(12.0))
            .border_t_1()
            .border_color(paint(Role::Line))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(nexa_appearance::text::SMALL))
                            .text_color(paint(TEXT))
                            .child(nexa_util::i18n::text("Глаз").to_owned()),
                    )
                    .child(
                        segmented(
                            "video-view-eyes",
                            Some(usize::from(right_eye)),
                            eyes.into_iter().map(|(right, name)| {
                                segment(
                                    ("video-view-eye", right as usize),
                                    name,
                                    right_eye == right,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.choose_eye(right, cx);
                                    },
                                ))
                            }),
                        )
                        .w(px(200.0)),
                    ),
            )
            .child(
                div()
                    .pt(px(6.0))
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(MUTED))
                    .child(
                        nexa_util::i18n::text("В кадре две картинки, показывается одна.")
                            .to_owned(),
                    ),
            )
    }
}

fn view_group(title: &str) -> Div {
    div()
        .pt(px(10.0))
        .px(px(4.0))
        .text_size(px(nexa_appearance::text::CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(paint(MUTED))
        .child(nexa_util::i18n::text(title).to_owned())
}

/// The name on a menu card, under its group heading.
pub(super) fn card_name(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::Flat => "Обычное видео",
        ViewKind::Sbs => "Рядом (SBS)",
        ViewKind::FullSbs => "Рядом, во всю ширину",
        ViewKind::TopBottom => "Верх-низ",
        ViewKind::Vr180 => "180°",
        ViewKind::Fisheye => "180° · рыбий глаз",
        ViewKind::Vr360 => "360°",
        ViewKind::Vr360TopBottom => "360° · верх-низ",
        ViewKind::Vr360Sbs => "360° · рядом",
    }
}

/// The name on the badge over the video, which stands on its own.
fn badge_name(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::Flat => "Обычное видео",
        ViewKind::Sbs => "3D · SBS",
        ViewKind::FullSbs => "3D · Full SBS",
        ViewKind::TopBottom => "3D · верх-низ",
        ViewKind::Vr180 => "VR 180°",
        ViewKind::Fisheye => "VR 180° · fisheye",
        ViewKind::Vr360 => "VR 360°",
        ViewKind::Vr360TopBottom => "VR 360° · верх-низ",
        ViewKind::Vr360Sbs => "VR 360° · рядом",
    }
}

fn drag_pill(camera: Camera) -> Div {
    let yaw = camera.yaw.round() as i32;
    let template = match yaw.signum() {
        1 => "Поворот {yaw}° вправо · обзор {fov}°",
        -1 => "Поворот {yaw}° влево · обзор {fov}°",
        _ => "Прямо · обзор {fov}°",
    };
    let message = nexa_util::i18n::text(template)
        .replace("{yaw}", &yaw.unsigned_abs().to_string())
        .replace("{fov}", &(camera.fov.round() as u32).to_string());

    div()
        .absolute()
        .top(px(16.0))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .px(px(14.0))
                .py(px(6.0))
                .rounded_full()
                .border_1()
                .border_color(paint(Role::LineStrong))
                .bg(tint(Role::Surface, 0xe0))
                .text_color(paint(TEXT))
                .text_size(px(nexa_appearance::text::SMALL))
                .font_weight(FontWeight::SEMIBOLD)
                .child(message),
        )
}

fn edge_note() -> Div {
    div()
        .absolute()
        .top(px(16.0))
        .right(px(24.0))
        .w(px(300.0))
        .px(px(14.0))
        .py(px(12.0))
        .flex()
        .flex_col()
        .rounded(px(nexa_appearance::radius::LG))
        .border_1()
        .border_color(paint(Role::LineStrong))
        .bg(tint(Role::Surface, 0xe0))
        .text_color(paint(TEXT))
        .child(
            div()
                .text_size(px(nexa_appearance::text::SMALL))
                .font_weight(FontWeight::SEMIBOLD)
                .child(nexa_util::i18n::text("Это край кадра, не ошибка").to_owned()),
        )
        .child(
            div()
                .text_size(px(nexa_appearance::text::CAPTION))
                .text_color(paint(MUTED))
                .child(
                    nexa_util::i18n::text(
                        "В видео 180° за краем нет картинки. Вернитесь кнопкой «Смотреть прямо».",
                    )
                    .to_owned(),
                ),
        )
}

/// Shown until the VR controls are first used. It takes no input, so a click
/// or a drag on it reaches the picture.
fn hint_card() -> Div {
    let line = |text: &str| {
        div()
            .text_size(px(nexa_appearance::text::CAPTION))
            .text_color(paint(MUTED))
            .child(nexa_util::i18n::text(text).to_owned())
    };

    div()
        .absolute()
        .inset_0()
        .pb(px(CONTROLS_ZONE / 2.0))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .px(px(26.0))
                .py(px(18.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.0))
                .rounded(px(nexa_appearance::radius::LG))
                .border_1()
                .border_color(paint(Role::LineStrong))
                .bg(tint(Role::Surface, 0xe0))
                .text_color(paint(TEXT))
                .child(icon("move").size(px(28.0)).text_color(paint(ACCENT)))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(nexa_util::i18n::text("Потяните, чтобы осмотреться").to_owned()),
                )
                .child(line("Колесо мыши или +/− меняют угол обзора."))
                .child(line("Короткий клик ставит на паузу.")),
        )
}

/// The frame diagram of a mode, in the colors of the current theme.
fn diagram(kind: ViewKind) -> gpui::Img {
    let bytes = diagram_svg(
        kind,
        &hex(paint(Role::Text)),
        &hex(paint(Role::Success)),
        &hex(paint(Role::Accent)),
    )
    .into_bytes();

    img(Arc::new(Image::from_bytes(ImageFormat::Svg, bytes)))
        .w(px(66.0))
        .h(px(42.0))
}

fn hex(color: Rgba) -> String {
    let byte = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;

    format!(
        "#{:02x}{:02x}{:02x}",
        byte(color.r),
        byte(color.g),
        byte(color.b)
    )
}

/// `left` and `right` color the picture of each eye, `line` the outlines.
pub(super) fn diagram_svg(kind: ViewKind, line: &str, left: &str, right: &str) -> String {
    let frame = |x: u32, y: u32, width: u32, height: u32| {
        format!(
            r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" rx="2" fill="none" stroke="{line}" stroke-opacity="0.7" stroke-width="1.4"/>"#
        )
    };
    let eye = |x: u32, y: u32, width: u32, height: u32, color: &str| {
        format!(
            r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" rx="2" fill="{color}" fill-opacity="0.65"/>"#
        )
    };
    let ring = |cx: u32, cy: u32, rx: f32, ry: f32| {
        format!(
            r#"<ellipse cx="{cx}" cy="{cy}" rx="{rx}" ry="{ry}" fill="none" stroke="{line}" stroke-opacity="0.7" stroke-width="1"/>"#
        )
    };
    let shade =
        format!(r#"fill="{line}" fill-opacity="0.22" stroke="{line}" stroke-opacity="0.7""#);

    let shapes = match kind {
        ViewKind::Flat => format!(
            r#"<rect x="6" y="4" width="32" height="20" rx="2" {shade} stroke-width="1.4"/>"#
        ),
        ViewKind::Sbs => {
            eye(6, 4, 16, 20, left) + &eye(22, 4, 16, 20, right) + &frame(6, 4, 32, 20)
        }
        ViewKind::FullSbs => {
            eye(2, 8, 20, 12, left) + &eye(22, 8, 20, 12, right) + &frame(2, 8, 40, 12)
        }
        ViewKind::TopBottom => {
            eye(11, 1, 22, 13, left) + &eye(11, 14, 22, 13, right) + &frame(11, 1, 22, 26)
        }
        ViewKind::Vr180 => format!(
            concat!(
                r#"<path d="M6 22A16 16 0 0 1 38 22Z" {shade} stroke-width="1.4"/>"#,
                r#"<path d="M14 22A8 12 0 0 1 30 22" fill="none" stroke="{line}" stroke-opacity="0.7"/>"#,
            ),
            shade = shade,
            line = line,
        ),
        ViewKind::Fisheye => {
            format!(r#"<circle cx="22" cy="14" r="11" {shade} stroke-width="1.4"/>"#)
                + &ring(22, 14, 5.5, 5.5)
        }
        ViewKind::Vr360 => {
            ring(22, 14, 11.0, 11.0) + &ring(22, 14, 11.0, 3.85) + &ring(22, 14, 3.85, 11.0)
        }
        ViewKind::Vr360TopBottom => {
            eye(8, 2, 28, 12, left)
                + &eye(8, 14, 28, 12, right)
                + &frame(8, 2, 28, 24)
                + &ring(22, 8, 9.0, 3.0)
                + &ring(22, 20, 9.0, 3.0)
        }
        ViewKind::Vr360Sbs => {
            eye(2, 9, 20, 10, left)
                + &eye(22, 9, 20, 10, right)
                + &frame(2, 9, 40, 10)
                + &ring(12, 14, 7.0, 2.6)
                + &ring(32, 14, 7.0, 2.6)
        }
    };

    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="66" height="42" viewBox="0 0 44 28">{shapes}</svg>"#
    )
}
