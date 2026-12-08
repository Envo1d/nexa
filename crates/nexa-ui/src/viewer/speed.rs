use gpui::{BoxShadow, Context, Div, MouseButton, Window, deferred, div, point, prelude::*, px};
use nexa_appearance::{Role, paint, tint};

use super::Gallery;
use crate::{ACCENT, LINE, MUTED, TEXT, motion, shell::icon};

pub(super) const SPEEDS: [f64; 7] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

pub(super) fn label(speed: f64) -> String {
    format!("{speed}×")
}

impl Gallery {
    pub(super) fn video_speed_control(&self, speed: f64, cx: &mut Context<Self>) -> Div {
        let open = self.viewer_state.speed_open;
        let gallery = cx.weak_entity();
        let tooltip = nexa_util::i18n::text("Скорость воспроизведения");

        let trigger = motion::button("video-speed")
            .keyboard_focus(true)
            .relative()
            .w(px(100.0))
            .h(px(36.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .rounded(px(7.0))
            .border_1()
            .border_color(paint(if open { ACCENT } else { LINE }))
            .bg(paint(Role::SurfaceInput))
            .text_color(paint(TEXT))
            .text_size(px(nexa_appearance::text::CAPTION))
            .line_height(px(13.75))
            .cursor_pointer()
            .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
            .child(
                icon("playback-speed")
                    .size(px(16.0))
                    .text_color(paint(if speed == 1.0 { MUTED } else { ACCENT })),
            )
            .child(label(speed))
            .child(icon("down").size(px(14.0)).text_color(paint(MUTED)))
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, (), _, cx| {
                        let _ =
                            gallery.update(cx, |this, _| this.viewer_state.speed_bounds = bounds);
                    },
                )
                .absolute()
                .inset_0(),
            )
            .when(!open, |view| {
                view.tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tooltip).build(window, cx)
                })
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.viewer_state.speed_open = !this.viewer_state.speed_open;
                this.show_video_controls(cx);
            }));

        div()
            .relative()
            .flex_shrink_0()
            .child(trigger)
            .when(open, |view| {
                // Deferred, or the toolbar border paints across the menu.
                view.child(deferred(self.video_speed_menu(speed, cx)))
            })
    }

    fn video_speed_menu(&self, current: f64, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .bottom(px(42.0))
            .right_0()
            .w(px(100.0))
            .p(px(5.0))
            .flex()
            .flex_col()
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
            .on_mouse_down_out(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                // The trigger toggles the menu itself.
                if !this.viewer_state.speed_bounds.contains(&event.position) {
                    this.viewer_state.speed_open = false;
                    // The dismissing click must not also toggle playback.
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .children(SPEEDS.into_iter().enumerate().map(|(index, speed)| {
                let selected = speed == current;

                motion::button(("video-speed-option", index))
                    .keyboard_focus(true)
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(7.0))
                    .py(px(6.0))
                    .rounded(px(5.0))
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .line_height(px(15.0))
                    .text_color(paint(if selected { ACCENT } else { TEXT }))
                    .when(selected, |view| view.bg(paint(Role::AccentSoft)))
                    .cursor_pointer()
                    .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
                    .child(label(speed))
                    .when(selected, |view| view.child(icon("check").size(px(14.0))))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_video_speed(speed, cx);
                        this.close_video_speed_menu(window, cx);
                    }))
            }))
    }

    pub(super) fn close_video_speed_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_state.speed_open = false;
        self.viewer_state.focus.focus(window);
        self.show_video_controls(cx);
    }

    fn set_video_speed(&mut self, speed: f64, cx: &mut Context<Self>) {
        let Some(player) = self.player.clone() else {
            return;
        };

        player.update(cx, |player, cx| player.change_rate(speed, cx));
        self.persist_player_prefs(cx);
        tracing::info!(
            operation = "viewer_speed",
            speed,
            "Video playback speed changed"
        );
    }
}
