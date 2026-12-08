//! Independent update window, matching `UpdaterWindow.vue`. It runs in the
//! helper process started by `nexa_updater` and polls the shared snapshot.

use std::{sync::Arc, time::Duration};

use gpui::{
    Animation, AnimationExt, AppContext, Application, Bounds, Context, FontWeight, Render, Window,
    WindowBounds, WindowOptions, div, img, prelude::*, px, relative, size,
};
use nexa_appearance::{Role, paint, tint};

use super::super::super::{LINE, MUTED, TEXT, motion, shell::icon};
use nexa_updater::{HelperState, Phase};

struct UpdateWindow {
    state: Arc<HelperState>,
}

/// Runs the update window until it closes. Errors when the window cannot open.
pub fn run(state: Arc<HelperState>, theme: nexa_platform::config::Theme) -> Result<(), String> {
    let (sender, receiver) = std::sync::mpsc::channel::<Result<(), String>>();

    Application::new()
        .with_assets(super::super::super::Assets)
        .run(move |cx| {
            gpui_component::init(cx);
            nexa_appearance::apply(theme.index(), cx);

            let window_state = state.clone();
            let result = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(420.), px(440.)),
                        cx,
                    ))),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some(nexa_util::i18n::text("Обновление Nexa").into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    is_resizable: false,
                    ..Default::default()
                },
                move |window, cx| {
                    let closing = window_state.clone();
                    window.on_window_should_close(cx, move |_, _| closing.finished());

                    cx.new(|cx: &mut Context<UpdateWindow>| {
                        cx.spawn(async |this, cx| {
                            loop {
                                cx.background_executor()
                                    .timer(Duration::from_millis(300))
                                    .await;

                                if this.update(cx, |_, cx| cx.notify()).is_err() {
                                    break;
                                }
                            }
                        })
                        .detach();

                        // `update_ui_ready`: the window is visible, start installing.
                        window_state.ready();

                        UpdateWindow {
                            state: window_state,
                        }
                    })
                },
            );

            match result {
                Ok(_) => {
                    tracing::info!("Independent update window created");
                    let _ = sender.send(Ok(()));
                    cx.on_window_closed(|cx| {
                        if cx.windows().is_empty() {
                            cx.quit();
                        }
                    })
                    .detach();
                    cx.activate(true);
                }
                Err(error) => {
                    let _ = sender.send(Err(error.to_string()));
                    cx.quit();
                }
            }
        });

    receiver
        .try_recv()
        .unwrap_or_else(|_| Err("The update window did not start".into()))
}

impl Render for UpdateWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.state.snapshot();
        let failed = snapshot.phase == Phase::Error;
        let title = match snapshot.phase {
            Phase::Preparing => "Подготовка",
            Phase::Verifying => "Проверка обновления",
            Phase::Installing => "Обновление Nexa",
            Phase::Restarting => "Всё готово",
            Phase::Error => "Обновлению требуется внимание",
        };
        let step = match snapshot.phase {
            Phase::Restarting => 2,
            Phase::Installing => 1,
            _ => 0,
        };
        let version = if snapshot.version.is_empty() {
            nexa_util::i18n::text("Обновление").to_owned()
        } else {
            nexa_util::i18n::text("Версия {version}").replace("{version}", &snapshot.version)
        };

        let mut steps = div()
            .flex()
            .justify_between()
            .text_size(px(nexa_appearance::text::CAPTION))
            .text_color(paint(Role::Subtle));
        for (index, label) in ["Проверка", "Установка", "Открыть Nexa"].iter().enumerate()
        {
            let lit = index <= step;
            steps = steps.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(lit, |item| item.text_color(paint(Role::TextAccent)))
                    .child(
                        div()
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(paint(if lit { Role::TextAccent } else { Role::Subtle }))
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .child(if index < step {
                                icon("check").size(px(12.)).into_any_element()
                            } else {
                                (index + 1).to_string().into_any_element()
                            }),
                    )
                    .child(nexa_util::i18n::text(label)),
            );
        }

        div()
            .id("updater-window")
            .size_full()
            .overflow_y_scroll()
            .px(px(32.))
            .pb(px(24.))
            .border_1()
            .border_color(paint(LINE))
            .bg(paint(Role::Shell))
            .text_color(paint(TEXT))
            .font_family("Segoe UI")
            .text_center()
            .child(
                div()
                    .h(px(44.))
                    .mx(px(-16.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(paint(MUTED))
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.start_window_move()
                    })
                    .child("Nexa")
                    .when(failed, |header| {
                        header.child(
                            motion::button("close-updater")
                                .keyboard_focus(true)
                                .size(px(28.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .bg(tint(Role::OnMedia, 0x0f))
                                .cursor_pointer()
                                .child(icon("close").size(px(16.)))
                                .on_click(cx.listener(close_window)),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .size(px(132.))
                    .mx_auto()
                    .mt(px(16.))
                    .mb(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(img(crate::APP_ICON).size(px(68.)))
                    .when(failed, |emblem| {
                        emblem.child(
                            div()
                                .absolute()
                                .right(px(24.))
                                .bottom(px(24.))
                                .size(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(paint(Role::Warning))
                                .text_color(paint(Role::WarningBg))
                                .child(icon("warning").size(px(16.))),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(paint(MUTED))
                    .mb(px(8.))
                    .child(version),
            )
            .child(
                div()
                    .text_size(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .mb(px(8.))
                    .child(nexa_util::i18n::text(title)),
            )
            .child(
                div()
                    .min_h(px(38.))
                    .text_size(px(12.))
                    .line_height(relative(1.6))
                    .text_color(paint(MUTED))
                    .child(snapshot.message),
            )
            .when(!failed, |view| {
                view.child(
                    div()
                        .h(px(4.))
                        .mt(px(24.))
                        .mb(px(16.))
                        .rounded(px(4.))
                        .overflow_hidden()
                        .bg(paint(Role::SurfacePressed))
                        .child(
                            div()
                                .h_full()
                                .w(relative(0.38))
                                .rounded(px(4.))
                                .bg(gpui::linear_gradient(
                                    90.,
                                    gpui::linear_color_stop(tint(Role::Accent, 0x00), 0.),
                                    gpui::linear_color_stop(paint(Role::Accent), 0.5),
                                ))
                                .with_animation(
                                    "update-sweep",
                                    Animation::new(Duration::from_secs(2)).repeat(),
                                    |bar, delta| bar.ml(relative(-0.38 + delta * 1.76)),
                                ),
                        ),
                )
                .child(steps)
                .child(
                    div()
                        .mt(px(20.))
                        .text_size(px(12.))
                        .text_color(paint(Role::Subtle))
                        .child(nexa_util::i18n::text("Nexa откроется автоматически.")),
                )
            })
            .when(failed, |view| {
                view.child(
                    div().flex().justify_center().child(
                        motion::button("close-updater-button")
                            .keyboard_focus(true)
                            .min_w(px(112.))
                            .min_h(px(36.))
                            .mt(px(24.))
                            .px(px(16.))
                            .py(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .border_1()
                            .border_color(paint(Role::LineStrong))
                            .rounded(px(8.))
                            .bg(paint(Role::SurfaceRaised))
                            .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
                            .text_size(px(12.))
                            .cursor_pointer()
                            .child(nexa_util::i18n::text("Закрыть"))
                            .on_click(cx.listener(close_window)),
                    ),
                )
            })
    }
}

/// `close_update_window`: closes only once the update has finished.
fn close_window(
    this: &mut UpdateWindow,
    _: &gpui::ClickEvent,
    window: &mut Window,
    cx: &mut Context<UpdateWindow>,
) {
    if this.state.finished() {
        window.remove_window();
        cx.quit();
    }
}
