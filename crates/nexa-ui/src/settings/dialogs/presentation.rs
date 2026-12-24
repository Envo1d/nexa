use gpui::{Context, Div, FontWeight, Window, div, img, prelude::*, px};
use nexa_appearance::{Role, paint, tint};

use super::super::super::{Gallery, LINE, TEXT, motion, shell::icon};
use super::super::presentation::{action, small};
use crate::controls;

impl Gallery {
    pub(crate) fn settings_update_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let workflow = &self.settings.workflow;
        let version = workflow.update_confirmation.as_deref().unwrap_or_default();
        let heading = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(img(crate::app_icon()).size(px(40.)).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(nexa_util::i18n::text("Обновить Nexa?")),
                    )
                    .child(small(format!("{} → {version}", self.app_version))),
            )
            .child(
                controls::icon_button("update-confirm-close", "close", "Закрыть").on_click(
                    cx.listener(|this, _, window, cx| this.settings_close_modal(window, cx)),
                ),
            );
        let warning = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(nexa_appearance::radius::MD))
            .bg(paint(Role::SurfaceAlt))
            .text_size(px(nexa_appearance::text::SMALL))
            .child(
                icon("triangle-alert")
                    .size(px(16.))
                    .flex_shrink_0()
                    .text_color(paint(Role::Warning)),
            )
            .child(nexa_util::i18n::text(
                "Сначала сохраните незавершённые изменения.",
            ));
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(
                action("update-confirm-cancel", "", None)
                    .with_focus(&workflow.cancel)
                    .child(nexa_util::i18n::text("Позже"))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.settings_close_modal(window, cx)),
                    ),
            )
            .child(
                controls::primary(action("update-confirm-install", "", Some("download")))
                    .with_focus(&workflow.install)
                    .child(if nexa_util::i18n::english() {
                        "Update"
                    } else {
                        "Обновить"
                    })
                    .on_click(
                        cx.listener(|this, _, window, cx| this.settings_install_update(window, cx)),
                    ),
            );
        let panel = controls::dialog()
            .id("settings-update-confirm")
            .track_focus(&workflow.focus)
            .w(px((f32::from(window.viewport_size().width) - 40.).min(460.)))
            .max_h(window.viewport_size().height * 0.85)
            .p(px(20.))
            .gap(px(16.))
            .child(heading)
            .child(small(nexa_util::i18n::text(
                "Nexa загрузит и проверит обновление, закроется для установки и откроется снова.",
            )))
            .child(warning)
            .child(footer)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    if this.settings.workflow.install.is_focused(window) {
                        this.settings_install_update(window, cx);
                    } else {
                        this.settings_close_modal(window, cx);
                    }
                }
            }));

        let layer = div()
            .absolute()
            .inset_0()
            .size_full()
            .id("settings-update-backdrop")
            .occlude()
            .bg(tint(Role::Backdrop, 0xad))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.settings_close_modal(window, cx)),
            )
            .child(motion::rise_in(
                panel.on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                "update-window",
                self.exit,
            ));

        motion::dim_in(layer, "update-dim", self.exit)
    }

    pub(crate) fn settings_restore_preview(&self, cx: &mut Context<Self>) -> Div {
        let Some((preview, exit)) = self.popovers.restore.shown() else {
            return div();
        };
        let count = preview.media_count;
        let stamp = chrono::DateTime::from_timestamp_millis(preview.created_at as i64)
            .map(|stamp| {
                stamp
                    .with_timezone(&chrono::Local)
                    .format("%d.%m.%Y %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|| "—".into());
        let confirmed = preview.confirmed;
        let mut panel = div()
            .p(px(16.))
            .border_t_1()
            .border_color(paint(LINE))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::BODY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(nexa_util::i18n::text("Восстановить каталог?")),
                    )
                    .child(small(format!(
                        "{} · {stamp}",
                        nexa_util::i18n::text("В копии файлов: {count}")
                            .replace("{count}", &count.to_string())
                    )))
                    .child(small(preview.path.display().to_string())),
            );

        if !preview.roots.is_empty() {
            panel = panel.child(div().flex().flex_col().gap(px(4.)).children(
                preview.roots.iter().map(|root| {
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(small("•"))
                        .child(small(root.clone()).flex_1().min_w_0())
                }),
            ));
        }

        let confirmation = motion::button("catalog-confirm")
            .keyboard_focus(true)
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .text_size(px(nexa_appearance::text::SMALL))
            .text_color(paint(TEXT))
            .child(
                div()
                    .size(px(16.))
                    .flex_shrink_0()
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|view| {
                        if confirmed {
                            view.bg(gpui::linear_gradient(
                                140.,
                                gpui::linear_color_stop(paint(Role::AccentFill), 0.),
                                gpui::linear_color_stop(paint(Role::AccentEnd), 1.),
                            ))
                            .child(
                                icon("check")
                                    .size(px(12.))
                                    .text_color(paint(Role::OnAccent)),
                            )
                        } else {
                            view.border_1().border_color(paint(Role::LineStrong))
                        }
                    }),
            )
            .child(nexa_util::i18n::text(
                "Я понимаю, что текущий каталог будет полностью заменён этой резервной копией.",
            ))
            .on_click(cx.listener(|this, _, _, cx| {
                if !this.dialog_open {
                    this.settings.workflow.confirmed = !this.settings.workflow.confirmed;
                    cx.notify();
                }
            }));
        let footer = div()
            .flex()
            .justify_end()
            .flex_wrap()
            .gap(px(8.))
            .child(
                action("catalog-cancel-restore", "cancel", None).on_click(cx.listener(
                    |this, _, _, cx| {
                        if !this.dialog_open {
                            this.settings.workflow.preview = None;
                            this.settings.workflow.confirmed = false;
                            cx.notify();
                        }
                    },
                )),
            )
            .child(
                action("catalog-restore-confirm", "catalogRestore", Some("reset"))
                    .border_color(paint(Role::Danger))
                    .text_color(paint(Role::Danger))
                    .when(!confirmed || self.dialog_open, |d| {
                        d.opacity(0.5).cursor_default()
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.settings_restore(cx))),
            );

        panel
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(
                        icon("triangle-alert")
                            .size(px(16.))
                            .flex_shrink_0()
                            .text_color(paint(Role::Warning)),
                    )
                    .child(small(nexa_util::i18n::text("Сначала отключите и сохраните синхронизацию с диском и автоматическое сканирование. Укажите и сохраните исходные активные папки библиотеки и Stage из списка выше. Версия базы должна быть совместима. Восстанавливается весь каталог: более новая разметка будет заменена.")).flex_1().min_w_0()),
            )
            .child(confirmation)
            .child(footer)
            // Cancelled or confirmed, it fades out in place.
            .when(exit > 0.0, |view| {
                view.relative()
                    .top(px(6. * exit))
                    .opacity(1. - exit)
                    .child(motion::blocker())
            })
    }
}
