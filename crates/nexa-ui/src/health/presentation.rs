use gpui::{Context, Div, ElementId, FontWeight, div, prelude::*, px};
use nexa_appearance::{Role, clear, paint};

use super::{
    DEMO, Gallery, HINTS, ICONS, LABELS, LINE, MUTED, PATHS, REASONS, TEXT, icon, muted, panel,
};
use crate::motion;

pub(super) fn button(id: impl Into<ElementId>, title: &str) -> motion::MotionDiv {
    crate::button(id, title)
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .min_h(px(32.0))
        .px_3()
        .py_2()
        .rounded(px(6.0))
        .text_size(px(nexa_appearance::text::CAPTION))
        .line_height(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .bg(paint(Role::SurfaceRaised))
        .text_color(paint(TEXT))
        .flex_shrink_0()
}

pub(super) fn primary(id: &'static str, title: &str) -> motion::MotionDiv {
    button(id, title)
        .bg(motion::Surface::gradient(
            120.0,
            paint(Role::AccentFill),
            paint(Role::AccentEnd),
        ))
        .border_color(clear())
        .text_color(paint(Role::OnAccent))
}

impl Gallery {
    pub(super) fn health_repairs(&self, cx: &mut Context<Self>) -> Div {
        let actions = div().flex().flex_wrap().gap_2().mt_4();
        match self.health.category {
            0 => actions
                .child(
                    muted(nexa_util::i18n::text("Укажите переименованный или перемещённый файл. Его ID в каталоге, теги и избранное сохранятся."))
                    .w_full()
                    .my(px(5.0)),
                )
                .child(
                    primary("health-locate", "")
                        .child(icon("staging").size(px(16.0)))
                        .child(nexa_util::i18n::text("Указать файл…"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.health.proposal = true;
                            this.health.confirmed = false;
                            tracing::info!(
                                operation = "health_relink_proposal",
                                storage = "demo_session",
                                "Demo relink proposal prepared"
                            );
                            cx.notify();
                        })),
                ),
            1 => actions
                .child(
                    primary("health-recovery", nexa_util::i18n::text("Повторить восстановление"))
                        .on_click(cx.listener(|this, _, _, cx| this.repair_health(cx))),
                )
                .child(
                    button("health-indexing", nexa_util::i18n::text("Настройки индексирования")).on_click(
                        cx.listener(|this, _, window, cx| this.open_settings_at(crate::settings::INDEXING_SECTION, window, cx)),
                    ),
                ),
            2 => actions.child(
                primary("health-preview", nexa_util::i18n::text("Повторить создание превью"))
                    .on_click(cx.listener(|this, _, _, cx| this.repair_health(cx))),
            ),
            _ => actions
                .child(
                    primary("health-metadata", nexa_util::i18n::text("Перечитать технические метаданные"))
                        .on_click(cx.listener(|this, _, _, cx| this.repair_health(cx))),
                )
                .child(button("health-edit", nexa_util::i18n::text("Редактировать метаданные")).on_click(
                    cx.listener(|this, _, window, cx| this.edit_health_metadata(window, cx)),
                )),
        }
    }

    pub(super) fn health_layout(
        &self,
        detail: gpui::Stateful<Div>,
        filename: &str,
        present: bool,
        total: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let category = self.health.category;
        let description = nexa_util::i18n::text(
            "Проверяйте проблемы каталога и восстанавливайте связь с файлами, сохраняя их разметку.",
        );
        let feedback = self.health.message.clone().unwrap_or_else(|| if nexa_util::i18n::english() { format!("Issues found: {total}. Use Check files to verify paths on disk.") } else { format!("Найдено проблем: {total}. Нажмите «Проверить файлы», чтобы проверить пути на диске.") });
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .p_4()
            .border_b_1()
            .border_color(paint(LINE))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::BOLD)
                            .child(nexa_util::i18n::text(LABELS[category])),
                    )
                    .child(
                        muted(nexa_util::i18n::text(HINTS[category]))
                            .text_size(px(12.0))
                            .my(px(5.0)),
                    ),
            )
            .child(muted(if present { "1" } else { "0" }));
        let row = crate::button("health-issue", "")
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .rounded(px(8.0))
            .bg(paint(Role::AccentSoft))
            .border_color(paint(Role::AccentLine))
            .child(
                div()
                    .p_2()
                    .rounded(px(6.0))
                    .bg(paint(Role::SurfaceRaised))
                    .text_color(paint(Role::Accent))
                    .child(
                        icon(if category == 3 {
                            "video"
                        } else if category == 1 {
                            "git-branch"
                        } else {
                            "image"
                        })
                        .size(px(22.0)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child(filename.to_owned()),
                    )
                    .child(
                        muted(if category == 1 {
                            nexa_util::i18n::text(REASONS[category])
                        } else {
                            PATHS[category]
                        })
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .line_height(px(14.0))
                        .truncate(),
                    )
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .line_height(px(14.0))
                            .text_color(paint(Role::Warning))
                            .child(nexa_util::i18n::text(REASONS[category])),
                    ),
            )
            .child(icon("arrow").size(px(16.0)))
            .on_click(cx.listener(|_, _, _, cx| cx.notify()));
        let footer = div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(paint(LINE))
            .child(
                muted(if present {
                    nexa_util::i18n::text("1–1 из 1")
                } else {
                    nexa_util::i18n::text("0–0 из 0")
                })
                .flex_1()
                .text_size(px(nexa_appearance::text::CAPTION)),
            )
            .child(
                button("health-prev", nexa_util::i18n::text("Назад"))
                    .opacity(0.4)
                    .cursor_default(),
            )
            .child(
                button("health-next", nexa_util::i18n::text("Далее"))
                    .opacity(0.4)
                    .cursor_default(),
            );

        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .rounded(px(10.0))
            .border_1()
            .border_color(paint(LINE))
            .bg(gpui::linear_gradient(
                110.0,
                gpui::linear_color_stop(paint(Role::Surface), 0.0),
                gpui::linear_color_stop(paint(Role::SurfaceAlt), 1.0),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(300.0))
                            .child(
                                muted(nexa_util::i18n::text("Обслуживание библиотеки"))
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .mb_2()
                                    .text_size(px(20.0))
                                    .line_height(px(24.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(nexa_util::i18n::text("Состояние библиотеки")),
                            )
                            .child(muted(description).my(px(5.0))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                button("health-refresh", "")
                                    .child(icon("reset").size(px(16.0)))
                                    .child(nexa_util::i18n::text("Обновить"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.health.message = None;
                                        tracing::info!(
                                            operation = "health_refresh",
                                            storage = "demo_session",
                                            "Session diagnostics refreshed"
                                        );
                                        cx.notify();
                                    })),
                            )
                            .child(
                                primary("health-check", "")
                                    .child(icon("scan").size(px(16.0)))
                                    .child(nexa_util::i18n::text("Проверить файлы"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.health.message =
                                            Some(nexa_util::i18n::text(DEMO).into());
                                        tracing::info!(
                                            operation = "health_check",
                                            outcome = "demo_only",
                                            "Production file verification is not connected"
                                        );
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .my(px(5.0))
                    .px_3()
                    .py_2()
                    .rounded(px(8.0))
                    .bg(paint(Role::InfoBg))
                    .text_color(paint(Role::Info))
                    .child(nexa_util::i18n::text(DEMO)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children((0..4).map(|index| {
                        crate::button(("health-category", index), "")
                            .h(px(36.0))
                            .px_3()
                            .py_2()
                            .rounded(px(6.0))
                            .bg(paint(Role::SurfaceRaised))
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(category == index, |view| {
                                view.bg(paint(Role::AccentSoft))
                                    .border_color(paint(Role::AccentLine))
                            })
                            .child(icon(ICONS[index]).size(px(16.0)))
                            .child(nexa_util::i18n::text(LABELS[index]))
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(paint(Role::SurfaceHover))
                                    .text_size(px(nexa_appearance::text::CAPTION))
                                    .text_color(paint(MUTED))
                                    .child(if self.health.remaining[index] {
                                        "1"
                                    } else {
                                        "0"
                                    }),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.health.choose(index);
                                cx.notify();
                            }))
                    })),
            )
            .child(muted(feedback).min_h(px(24.0)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .child(
                        panel()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(heading)
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .p_2()
                                    .when(present, |view| view.child(row))
                                    .when(!present, |view| view.flex().child(super::empty())),
                            )
                            .child(footer),
                    )
                    .child(detail),
            )
    }
}
