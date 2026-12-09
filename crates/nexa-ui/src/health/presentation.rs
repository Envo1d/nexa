use gpui::{Context, Div, ElementId, FontWeight, div, prelude::*, px};
use nexa_appearance::{Role, paint};

use super::{DEMO, Gallery, ICONS, LABELS, LINE, PATHS, REASONS, icon, muted, panel};
use crate::motion;

pub(super) fn button(id: impl Into<ElementId>, title: &str) -> motion::MotionDiv {
    crate::controls::button(id, title)
}

pub(super) fn primary(id: &'static str, title: &str) -> motion::MotionDiv {
    crate::controls::primary(button(id, title))
}

/// Tabs show incomplete metadata first, as on the board.
/// Corner radius of content inside the 1 px bordered list frame (`radius::LG` minus the border).
pub(super) const LIST_INNER_RADIUS: f32 = nexa_appearance::radius::LG - 1.0;

pub(super) const TAB_ORDER: [usize; 4] = [3, 0, 1, 2];

/// A category tab: glyph, label and count.
pub(super) fn category_chip(
    index: usize,
    active: bool,
    count: usize,
    disabled: bool,
) -> motion::MotionDiv {
    crate::controls::chip(("health-category", index), active)
        .when(disabled, |view| view.opacity(0.35).cursor_default())
        .child(icon(ICONS[index]).size(px(14.0)))
        .child(format!("{} {count}", nexa_util::i18n::text(LABELS[index])))
}

/// The page around the issue list and the detail panel.
pub(super) fn health_frame(
    note: String,
    error: bool,
    actions: Div,
    tabs: Div,
    list: Div,
    detail: impl IntoElement,
) -> Div {
    crate::controls::page()
        .child(crate::controls::page_head(
            nexa_util::i18n::text("Проверка библиотеки"),
            &note,
            actions,
        ))
        .when(error, |view| view)
        .child(tabs.pb(px(12.0)))
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap(px(16.0))
                .child(list)
                .child(detail),
        )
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
        let row = crate::button("health-issue", "")
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .h(px(64.0))
            .px(px(16.0))
            .rounded(px(0.0))
            .rounded_tl(px(LIST_INNER_RADIUS))
            .rounded_tr(px(LIST_INNER_RADIUS))
            .bg(paint(Role::AccentSoft))
            .border_color(paint(LINE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(64.0))
                    .h(px(40.0))
                    .flex_shrink_0()
                    .rounded(px(nexa_appearance::radius::SM))
                    .bg(paint(Role::SurfaceRaised))
                    .text_color(paint(Role::Muted))
                    .child(
                        icon(if category == 3 {
                            "video"
                        } else if category == 1 {
                            "git-branch"
                        } else {
                            "image"
                        })
                        .size(px(20.0)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::BODY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(filename.to_owned()),
                    )
                    .child(
                        muted(if category == 1 {
                            nexa_util::i18n::text(REASONS[category])
                        } else {
                            PATHS[category]
                        })
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .line_height(px(16.0))
                        .truncate(),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(nexa_appearance::text::SMALL))
                    .text_color(paint(Role::Warning))
                    .child(nexa_util::i18n::text(REASONS[category])),
            )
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

        let actions = div()
            .flex()
            .gap(px(8.0))
            .child(
                button("health-refresh", "")
                    .child(icon("repeat").size(px(16.0)))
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
                button("health-check", "")
                    .child(icon("scan").size(px(16.0)))
                    .child(nexa_util::i18n::text("Проверить файлы"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.health.message = Some(nexa_util::i18n::text(DEMO).into());
                        tracing::info!(
                            operation = "health_check",
                            outcome = "demo_only",
                            "Production file verification is not connected"
                        );
                        cx.notify();
                    })),
            );
        let tabs = div()
            .flex()
            .flex_wrap()
            .gap(px(8.0))
            .children(TAB_ORDER.into_iter().map(|index| {
                category_chip(
                    index,
                    category == index,
                    usize::from(self.health.remaining[index]),
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.health.choose(index);
                    cx.notify();
                }))
            }));
        let list = panel()
            .flex()
            .flex_col()
            .flex_1()
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .when(present, |view| view.child(row))
                    .when(!present, |view| view.flex().child(super::empty())),
            )
            .child(footer);
        let _ = description;

        health_frame(feedback, false, actions, tabs, list, detail)
    }
}
