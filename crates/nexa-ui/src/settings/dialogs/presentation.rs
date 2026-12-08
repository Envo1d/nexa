use gpui::{Context, Div, FontWeight, Window, div, img, prelude::*, px};
use nexa_appearance::{Role, clear, paint, tint};

use super::super::super::{ACCENT, Gallery, LINE, MUTED, TEXT, motion, shell::icon};
use super::super::presentation::{action, small};

impl Gallery {
    pub(crate) fn settings_update_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let workflow = &self.settings.workflow;
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .py(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(40.))
                            .border_1()
                            .border_color(paint(Role::AccentLine))
                            .rounded(px(10.))
                            .bg(tint(Role::Accent, 0x14))
                            // `--text-accent`.
                            .child(
                                icon("reset")
                                    .size(px(22.))
                                    .text_color(paint(Role::TextAccent)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(nexa_util::i18n::text("Установить обновление?")),
                    ),
            )
            .child(
                action("update-confirm-close", "", None)
                    .size(px(28.))
                    .p_0()
                    .border_0()
                    .bg(clear())
                    .text_color(paint(MUTED))
                    .hover_colors(
                        Some(tint(Role::Accent, 0x1a).into()),
                        Some(paint(TEXT).into()),
                        None,
                    )
                    .child(icon("close").size(px(18.)))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.settings_close_modal(window, cx)),
                    ),
            );
        let release = div()
            .flex()
            .items_center()
            .gap(px(14.))
            .mt(px(12.))
            .mb(px(18.))
            .p(px(16.))
            .border_1()
            .border_color(paint(LINE))
            .rounded(px(9.))
            .bg(tint(Role::Accent, 0x08))
            .child(img(crate::APP_ICON).size(px(38.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(small(nexa_util::i18n::text("Новая версия")))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!(
                                "Nexa {}",
                                workflow.update_confirmation.as_deref().unwrap_or_default()
                            )),
                    ),
            );
        let warning = div()
            .flex()
            .items_start()
            .gap(px(9.))
            .mt(px(16.))
            .p(px(12.))
            .rounded(px(7.))
            .bg(tint(Role::Accent, 0x0f))
            .text_size(px(nexa_appearance::text::CAPTION))
            .line_height(px(17.6))
            .child(icon("info").size(px(18.)).flex_shrink_0())
            .child(nexa_util::i18n::text(
                "Сохраните незавершённые изменения перед продолжением.",
            ));
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .pt(px(23.))
            .child(
                action("update-confirm-cancel", "cancel", None)
                    .with_focus(&workflow.cancel)
                    .px(px(18.))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.settings_close_modal(window, cx)),
                    ),
            )
            .child(
                action("update-confirm-install", "", Some("check"))
                    .with_focus(&workflow.install)
                    .px(px(18.))
                    // `.primary-button`: accent-strong → accent-end gradient.
                    .border_color(clear())
                    .bg(motion::Surface::gradient(
                        120.,
                        paint(Role::AccentFill),
                        paint(Role::AccentEnd),
                    ))
                    .hover_colors(Some(paint(Role::AccentHover).into()), None, None)
                    .text_color(paint(Role::OnAccent))
                    .child(nexa_util::i18n::text("Установить обновление"))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.settings_install_update(window, cx)),
                    ),
            );
        let panel = div()
            .id("settings-update-confirm")
            .occlude()
            .track_focus(&workflow.focus)
            .w(px((f32::from(window.viewport_size().width) - 40.).min(460.)))
            .max_h(window.viewport_size().height * 0.85)
            .overflow_y_scroll()
            .border_1()
            .border_color(paint(LINE))
            .rounded(px(13.))
            .shadow(vec![gpui::BoxShadow {
                // `--shadow-deep`: paint(0 0 0 / 65%).
                color: tint(Role::Shadow, 0xa6).into(),
                offset: gpui::point(px(0.), px(20.)),
                blur_radius: px(100.),
                spread_radius: px(0.),
            }])
            .pt(px(6.))
            .px(px(20.))
            .pb(px(20.))
            .bg(gpui::linear_gradient(
                130.,
                gpui::linear_color_stop(paint(Role::SurfaceRaised), 0.),
                gpui::linear_color_stop(paint(Role::SurfaceAlt), 1.),
            ))
            .child(heading)
            .child(release)
            .child(
                small(nexa_util::i18n::text("Nexa загрузит и проверит обновление, затем закроется для установки. После завершения обновления приложение откроется автоматически."))
                .line_height(px(20.4)),
            )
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

        div()
            .absolute()
            .inset_0()
            .size_full()
            .id("settings-update-backdrop")
            .occlude()
            .bg(tint(Role::Backdrop, 0xb8))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.settings_close_modal(window, cx)),
            )
            .child(panel.on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()))
    }

    pub(crate) fn settings_restore_preview(&self, cx: &mut Context<Self>) -> Div {
        let Some(preview) = &self.settings.workflow.preview else {
            return div();
        };
        let count = preview.media_count;
        let stamp = chrono::DateTime::from_timestamp_millis(preview.created_at as i64)
            .map(|stamp| {
                stamp
                    .with_timezone(&chrono::Local)
                    .format("%d.%m.%Y %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_else(|| "—".into());
        let mut panel = div()
            .p(px(20.))
            .border_t_1()
            .border_color(paint(LINE))
            .child(
                div().font_weight(FontWeight::SEMIBOLD).child(
                    nexa_util::i18n::text("В копии файлов: {count}")
                        .replace("{count}", &count.to_string()),
                ),
            )
            .child(div().my(px(12.)).child(stamp))
            .child(div().my(px(12.)).child(preview.path.display().to_string()));

        if !preview.roots.is_empty() {
            panel = panel.child(div().my(px(12.)).pl(px(40.)).flex().flex_col().children(
                preview.roots.iter().map(|root| {
                    div()
                        .flex()
                        .gap(px(8.))
                        .child("•")
                        .child(div().flex_1().min_w_0().child(root.clone()))
                }),
            ));
        }

        let confirmation = motion::button("catalog-confirm")
            .keyboard_focus(true)
            .flex()
            .items_start()
            .gap(px(10.))
            .cursor_pointer()
            .text_color(paint(TEXT))
            .child(
                div()
                    .size(px(13.))
                    .mt(px(4.))
                    .flex_shrink_0()
                    .border_1()
                    .border_color(paint(MUTED))
                    .rounded(px(2.))
                    .bg(paint(if self.settings.workflow.confirmed {
                        ACCENT
                    } else {
                        Role::LineStrong
                    }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(self.settings.workflow.confirmed, |d| {
                        d.child(
                            icon("check")
                                .size(px(11.))
                                .text_color(paint(Role::OnAccent)),
                        )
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
            .gap(px(12.))
            .mt(px(20.))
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
                action("catalog-restore-confirm", "catalogRestore", None)
                    .when(!self.settings.workflow.confirmed || self.dialog_open, |d| {
                        d.opacity(0.35).cursor_default()
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.settings_restore(cx))),
            );

        panel.child(div().my(px(12.)).child(nexa_util::i18n::text("Сначала отключите и сохраните синхронизацию с диском и автоматическое сканирование. Укажите и сохраните исходные активные папки библиотеки и Stage из списка выше. Версия базы должна быть совместима. Восстанавливается весь каталог: более новая разметка будет заменена.")))
            .child(confirmation)
            .child(footer)
    }
}
