use gpui::{Context, Div, FontWeight, ObjectFit, Window, div, img, prelude::*, px, relative};
use nexa_appearance::{Role, clear, paint, tint};

use super::{Action, Version};
use crate::{ACCENT, BACKGROUND, Gallery, LINE, MUTED, SURFACE, TEXT, button, motion, shell::icon};

const EXPLANATION: &str = "Поиск среди проиндексированных файлов Main и Stage. Точные совпадения проверяются по SHA-256, похожие изображения — по превью. Файлы и метаданные сохраняются независимо до выбранного вами действия.";

fn muted(text: impl Into<String>) -> Div {
    div()
        .text_color(paint(MUTED))
        .line_height(px(19.2))
        .child(text.into())
}

fn action(
    id: impl Into<gpui::ElementId>,
    label: &str,
    name: &'static str,
    enabled: bool,
    primary: bool,
) -> motion::MotionDiv {
    button(id, "")
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .min_h(px(32.0))
        .px(px(12.0))
        .py(px(8.0))
        .text_size(px(nexa_appearance::text::CAPTION))
        .line_height(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .rounded(px(6.0))
        .bg(paint(Role::SurfaceRaised))
        .text_color(paint(TEXT))
        .keyboard_focus(enabled)
        .hover_colors(
            Some(paint(Role::SurfaceHover).into()),
            None,
            Some(paint(Role::AccentLine).into()),
        )
        .when(primary, |view| {
            view.bg(motion::Surface::gradient(
                120.0,
                paint(Role::AccentFill),
                paint(Role::AccentEnd),
            ))
            .border_color(clear())
            .text_color(paint(Role::OnAccent))
            .hover_colors(Some(paint(Role::AccentHover).into()), None, None)
        })
        .when(!enabled, |view| {
            view.opacity(0.35)
                .cursor_default()
                .hover_colors(None, None, None)
        })
        .when(!name.is_empty(), |view| {
            view.child(icon(name).size(px(16.0)))
        })
        .child(label.to_owned())
}

impl Gallery {
    pub(super) fn duplicates_header(&self) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(14.0))
            .px(px(20.0))
            .py(px(16.0))
            .flex_shrink_0()
            .border_b_1()
            .border_color(paint(LINE))
            .bg(gpui::linear_gradient(
                110.0,
                gpui::linear_color_stop(paint(Role::AccentSoft), 0.0),
                gpui::linear_color_stop(paint(SURFACE), 0.65),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(48.0))
                    .rounded(px(14.0))
                    .bg(paint(Role::AccentSoft))
                    .border_1()
                    .border_color(paint(Role::AccentLine))
                    .text_color(paint(ACCENT))
                    .child(icon("files").size(px(24.0))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        muted(nexa_util::i18n::text("Проверка библиотеки"))
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        div()
                            .text_size(px(20.0))
                            .font_weight(FontWeight::BOLD)
                            .child(nexa_util::i18n::text("Поиск дублей по содержимому")),
                    ),
            )
    }

    pub(super) fn duplicates_controls(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.duplicates;
        let progress = state.progress();
        let status = state.status_text();
        let busy = state.busy();
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(px(10.0))
            .child(
                action(
                    "duplicate-scan",
                    if state.has_results() {
                        nexa_util::i18n::text("Обновить результаты")
                    } else {
                        nexa_util::i18n::text("Проверить Main и Stage")
                    },
                    "search",
                    !busy,
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| this.scan_duplicates(cx))),
            )
            .when(state.running, |view| {
                view.child(
                    action(
                        "duplicate-stop",
                        nexa_util::i18n::text("Остановить после текущего пакета"),
                        "pause",
                        !state.stopped,
                        false,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.duplicates.stopped {
                            this.duplicates.stopped = true;
                            tracing::info!(
                                operation = "duplicate_scan",
                                "Duplicate search stop requested"
                            );
                            cx.notify();
                        }
                    })),
                )
            });

        let complete = match &state.native {
            Some(native) => native.status == super::NativeStatus::Complete,
            None => state.saved_at.is_some() && !state.stopped,
        };
        let known_total = state
            .native
            .as_ref()
            .is_none_or(|native| native.total.is_some());
        let status_icon = if state.running {
            "loader"
        } else if complete {
            "circle-check"
        } else {
            "info"
        };
        let scan_card = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .px(px(14.0))
            .py(px(12.0))
            .rounded(px(10.0))
            .bg(paint(SURFACE))
            .border_1()
            .border_color(paint(if state.running {
                Role::AccentLine
            } else {
                LINE
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(icon(status_icon).size(px(16.0)))
                            .child(status),
                    )
                    .when(known_total, |view| {
                        view.child(
                            div()
                                .text_color(paint(Role::TextAccent))
                                .font_weight(FontWeight::BOLD)
                                .child(format!("{progress}%")),
                        )
                    }),
            )
            .child(
                div()
                    .h(px(6.0))
                    .mt(px(4.0))
                    .rounded(px(20.0))
                    .bg(paint(Role::SurfacePressed))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(progress as f32 / 100.0))
                            .rounded(px(20.0))
                            .bg(gpui::linear_gradient(
                                90.0,
                                gpui::linear_color_stop(paint(Role::AccentFill), 0.0),
                                gpui::linear_color_stop(paint(ACCENT), 1.0),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(MUTED))
                    .child(if known_total {
                        let (processed, total) = state.scanned();

                        nexa_util::i18n::text("Обработано {count} из {total} файлов")
                            .replace("{count}", &processed.to_string())
                            .replace("{total}", &total.to_string())
                    } else {
                        nexa_util::i18n::text(if state.running {
                            "Подготовка списка файлов…"
                        } else {
                            "Готово к поиску"
                        })
                        .to_owned()
                    })
                    .child(if nexa_util::i18n::english() {
                        format!("Reviewed: {}", state.reviewed())
                    } else {
                        format!("Проверено: {}", state.reviewed())
                    }),
            );

        let controls = div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .px(px(20.0))
            .py(px(16.0))
            .flex_shrink_0()
            .bg(paint(Role::SurfaceAlt))
            .border_b_1()
            .border_color(paint(LINE))
            .child(muted(nexa_util::i18n::text(EXPLANATION)).max_w(px(950.0)))
            .child(
                muted(state.storage_note())
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(ACCENT)),
            )
            .child(actions)
            .when_some(state.saved_at.clone().filter(|_| !state.running), |view, date| {
                view.child(muted(if nexa_util::i18n::english() { format!("Saved search: {date}. Refresh to check new or changed indexed files.") } else { format!("Сохранённый поиск: {date}. Обновите для проверки новых или изменённых проиндексированных файлов.") }))
            })
            .child(scan_card)
            .when(!state.rejected.is_empty() || state.has_last_rejected() || state.rejected_count() > 0, |view| {
                view.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(icon("check").size(px(15.0)))
                        .child(muted(if nexa_util::i18n::english() { format!("Content pairs excluded: {}", state.rejected_count()) } else { format!("Исключено пар по содержимому: {}", state.rejected_count()) }))
                        .child(div().flex_1())
                        .when(state.has_last_rejected(), |view| {
                            view.child(
                                motion::button("duplicate-undo")
                                    .text_size(px(nexa_appearance::text::CAPTION))
                                    .text_color(paint(Role::TextAccent))
                                    .when(state.busy(), |view| view.opacity(0.35).cursor_default())
                                    .when(!state.busy(), |view| view.cursor_pointer())
                                    .child(nexa_util::i18n::text("Отменить последнее исключение"))
                                    .on_click(cx.listener(|this, _, _, cx| this.review_duplicate(true, cx))),
                            )
                        }),
                )
            })
            .when_some(state.feedback(), |view, message| {
                view.child(muted(message).text_color(paint(ACCENT)))
            });

        controls.child(
            div()
                .flex()
                .gap(px(4.0))
                .p(px(4.0))
                .w_auto()
                .items_start()
                .rounded(px(10.0))
                .border_1()
                .border_color(paint(LINE))
                .bg(paint(BACKGROUND))
                .children([true, false].into_iter().map(|exact| {
                    action(
                        if exact {
                            "duplicate-exact"
                        } else {
                            "duplicate-similar"
                        },
                        if exact {
                            nexa_util::i18n::text("Точные совпадения")
                        } else {
                            nexa_util::i18n::text("Похожие изображения")
                        },
                        if exact { "copy" } else { "image" },
                        true,
                        false,
                    )
                    .rounded(px(7.0))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::NORMAL)
                    .bg(clear())
                    .border_color(clear())
                    .hover_colors(None, None, None)
                    .text_color(paint(if state.exact == exact {
                        Role::TextAccent
                    } else {
                        MUTED
                    }))
                    .when(state.exact == exact, |view| {
                        view.bg(paint(Role::AccentSoft))
                            .border_color(paint(Role::AccentLine))
                    })
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(tint(Role::Text, 0x0a))
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .child(state.count(exact).to_string()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.duplicates.select_mode(exact);
                        cx.notify();
                    }))
                })),
        )
    }

    pub(super) fn duplicates_body(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let state = &self.duplicates;
        let compact = f32::from(window.viewport_size().width) < 950.0;
        let count = state.count(state.exact);
        let mut mode_pairs = state
            .pairs
            .iter()
            .filter(|pair| pair.exact == state.exact && state.available(pair))
            .collect::<Vec<_>>();
        mode_pairs.sort_by_key(|pair| pair.distance);
        let results = div()
            .id("duplicate-results")
            .w(px(if compact { 190.0 } else { 280.0 }))
            .flex_shrink_0()
            .h_full()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&state.results_scroll)
            .p(px(12.0))
            .border_r_1()
            .border_color(paint(LINE))
            .bg(paint(Role::SurfaceAlt))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .px_1()
                    .pt(px(5.0))
                    .pb(px(14.0))
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(MUTED))
                    .child(nexa_util::i18n::text("Пары совпавших файлов"))
                    .child(count.to_string()),
            )
            .when(count == 0, |view| {
                view.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .py(px(30.0))
                        .px(px(14.0))
                        .text_color(paint(MUTED))
                        .child(
                            icon(if state.running {
                                "search"
                            } else {
                                "circle-check"
                            })
                            .size(px(30.0)),
                        )
                        .child(if state.running {
                            nexa_util::i18n::text("Поиск…")
                        } else {
                            nexa_util::i18n::text("В этой категории совпадений нет")
                        }),
                )
            })
            .children(mode_pairs.into_iter().map(|pair| {
                let id = pair.id;
                let active = state.selected == Some(id);
                button(("duplicate-pair", id), "")
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(6.0))
                    .p(px(12.0))
                    .mb(px(8.0))
                    .rounded(px(10.0))
                    .text_size(px(13.0))
                    .keyboard_focus(true)
                    .relative()
                    .overflow_hidden()
                    .text_color(paint(TEXT))
                    .hover_colors(
                        Some(paint(Role::SurfaceHover).into()),
                        None,
                        Some(paint(Role::LineStrong).into()),
                    )
                    .when(active, |view| {
                        view.bg(paint(Role::AccentSoft))
                            .border_color(paint(Role::AccentLine))
                            .hover_colors(None, None, None)
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left_0()
                                    .w(px(3.0))
                                    .bg(paint(ACCENT)),
                            )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .mb(px(2.0))
                            .text_color(paint(Role::TextAccent))
                            .child(icon(if pair.exact { "copy" } else { "image" }).size(px(14.0)))
                            .child(nexa_util::i18n::text(if pair.versions[0].main {
                                "Библиотека"
                            } else {
                                "Входящие"
                            }))
                            .child(icon("arrow").size(px(12.0)))
                            .child(nexa_util::i18n::text(if pair.versions[1].main {
                                "Библиотека"
                            } else {
                                "Входящие"
                            })),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child(pair.versions[0].entry.details.filename.clone()),
                    )
                    .child(
                        muted(pair.versions[1].entry.details.filename.clone()).text_size(px(12.0)),
                    )
                    .child(
                        div()
                            .w_full()
                            .border_t_1()
                            .border_color(paint(LINE))
                            .pt(px(8.0))
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .text_color(paint(MUTED))
                            .child(if pair.exact {
                                nexa_util::i18n::text("Точные совпадения").into()
                            } else {
                                if nexa_util::i18n::english() {
                                    format!("Similar images · Hash distance: {}/63", pair.distance)
                                } else {
                                    format!(
                                        "Похожие изображения · Расстояние хешей: {}/63",
                                        pair.distance
                                    )
                                }
                            }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.duplicates.selected = Some(id);
                        this.duplicates.confirmation = None;
                        this.duplicates
                            .comparison_scroll
                            .set_offset(gpui::point(px(0.0), px(0.0)));
                        cx.notify();
                    }))
            }));
        let comparison = div()
            .id("duplicate-comparison")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&state.comparison_scroll)
            .px(px(20.0))
            .py(px(16.0))
            .bg(paint(BACKGROUND));
        let comparison = if let Some(pair) = state.selected_pair() {
            comparison
                .child(div().flex().items_start().gap(px(10.0)).px(px(14.0)).py(px(12.0)).mb(px(16.0)).rounded(px(10.0)).border_1().border_color(paint(LINE)).bg(paint(SURFACE))
                    .child(icon(if pair.exact { "circle-check" } else { "info" }).size(px(18.0)).mt(px(1.0)).flex_shrink_0().text_color(paint(Role::TextAccent)))
                    .child(muted(if pair.exact {
                        nexa_util::i18n::text("Одинаковое содержимое по SHA-256. Каждая дополнительная копия сравнивается с первой в группе. Перед удалением проверьте метаданные.")
                    } else {
                        nexa_util::i18n::text("Приблизительное визуальное совпадение, включая возможные версии арта. Это не оценка достоверности. Кадрирование, повороты и значительные правки могут не распознаться; возможны ложные совпадения.")
                    }).text_size(px(12.0)).flex_1()))
                .child(div().flex().gap(px(20.0)).mb(px(20.0)).when(compact, |view| view.flex_col())
                    .children(pair.versions.iter().enumerate().map(|(side, version)| self.duplicate_version(version, side, compact, window, cx))))
                .child(div().flex().flex_wrap().justify_between().gap_3()
                    .when(!pair.exact, |view| view.child(action("duplicate-reject", nexa_util::i18n::text("Не похоже"), "close", !state.busy(), false).border_color(paint(Role::LineStrong))
                        .on_click(cx.listener(|this, _, _, cx| this.review_duplicate(false, cx)))))
                    .when(state.can_replace(), |view| view.child(action("duplicate-replace", nexa_util::i18n::text("Заменить Main этой версией из Stage…"), "", !state.busy(), true)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.duplicates.running {
                                this.duplicates.confirmation = Some(Action::Replace);
                                cx.notify();
                            }
                        })))))
                .when_some(state.confirmation, |view, action_kind| view.child(self.duplicate_confirmation(action_kind, cx)))
        } else {
            comparison.child(
                div()
                    .min_h_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .text_center()
                    .p(px(24.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(84.0))
                            .mb(px(20.0))
                            .rounded(px(24.0))
                            .border_1()
                            .border_color(paint(Role::AccentLine))
                            .bg(paint(Role::AccentSoft))
                            .text_color(paint(ACCENT))
                            .child(icon("image").size(px(38.0))),
                    )
                    .child(
                        div()
                            .mb(px(10.0))
                            .text_size(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .child(nexa_util::i18n::text("Сравните перед выбором")),
                    )
                    .child(
                        muted(nexa_util::i18n::text(
                            "Выберите пару для сравнения превью, разрешения, размера и метаданных.",
                        ))
                        .max_w(px(380.0))
                        .line_height(px(20.4))
                        .mb(px(24.0)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .text_color(paint(ACCENT))
                            .child(icon("circle-check").size(px(15.0)))
                            .child(nexa_util::i18n::text("Вы решаете, какую версию оставить")),
                    ),
            )
        };

        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(results)
            .child(comparison)
    }

    fn duplicate_version(
        &self,
        version: &Version,
        side: usize,
        compact: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let entry = &version.entry;
        let enabled = !self.duplicates.running;
        let (width, height) = entry.details.resolution.unwrap_or_default();
        let dimension = |value: u32| {
            if value == 0 {
                "—".to_owned()
            } else {
                value.to_string()
            }
        };
        let (width, height) = (dimension(width), dimension(height));
        let size = entry
            .details
            .size
            .map(crate::details::format_size)
            .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into());
        let extension = entry.extension.to_uppercase();
        let fields = [
            (
                nexa_util::i18n::text("Автор"),
                entry.details.artist.clone().unwrap_or_else(|| "—".into()),
            ),
            (
                nexa_util::i18n::text("Произведение"),
                entry.details.copyrights.join(", "),
            ),
            (nexa_util::i18n::text("Персонажи"), entry.characters.clone()),
            (nexa_util::i18n::text("Теги"), entry.tags.join(", ")),
            (
                nexa_util::i18n::text("Название видео"),
                if entry.video {
                    entry.title.clone()
                } else {
                    "—".into()
                },
            ),
            (
                nexa_util::i18n::text("Путь"),
                entry.path.display().to_string(),
            ),
        ];
        div()
            .flex()
            .flex_col()
            .when(!compact, |view| view.flex_1())
            .min_w_0()
            .p(px(16.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(paint(LINE))
            .bg(paint(SURFACE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if version.main {
                                nexa_util::i18n::text("Библиотека")
                            } else {
                                nexa_util::i18n::text("Входящие")
                            }),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(3.0))
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(paint(Role::LineStrong))
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .text_color(paint(MUTED))
                            .child(extension.clone()),
                    ),
            )
            .child(
                div()
                    .h(px(
                        (f32::from(window.viewport_size().height) * 0.23).clamp(170.0, 280.0)
                    ))
                    .my(px(12.0))
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .bg(paint(BACKGROUND))
                    .when(self.show_previews, |view| {
                        view.child(
                            img(entry.path.clone())
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .when(!self.show_previews, |view| {
                        view.flex()
                            .items_center()
                            .justify_center()
                            .child(icon("image").size(px(32.0)))
                    }),
            )
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .child(entry.details.filename.clone()),
            )
            .child(
                div()
                    .pb(px(12.0))
                    .mb(px(13.0))
                    .border_b_1()
                    .border_color(paint(LINE))
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .line_height(px(17.6))
                    .text_color(paint(Role::TextAccent))
                    .child(format!("{width} × {height} · {size} · {extension}")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .text_size(px(12.0))
                    .children(fields.into_iter().map(|(label, value)| {
                        div()
                            .flex()
                            .gap(px(12.0))
                            .min_w_0()
                            .child(muted(label).w(px(80.0)).flex_shrink_0())
                            .child(div().flex_1().min_w_0().child(if value.is_empty() {
                                "—".into()
                            } else {
                                value
                            }))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(10.0))
                    .mt(px(16.0))
                    .child(
                        action(
                            ("duplicate-open", side),
                            nexa_util::i18n::text("Открыть оригинал"),
                            "arrow",
                            enabled,
                            false,
                        )
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .flex_1()
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.open_duplicate_version(side, window, cx)
                            },
                        )),
                    )
                    .child(
                        action(
                            ("duplicate-delete", side),
                            nexa_util::i18n::text("Удалить этот файл…"),
                            "trash",
                            enabled,
                            false,
                        )
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .flex_1()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.duplicates.running {
                                this.duplicates.confirmation = Some(Action::Delete(side));
                                cx.notify();
                            }
                        })),
                    ),
            )
    }

    fn duplicate_confirmation(&self, action_kind: Action, cx: &mut Context<Self>) -> Div {
        let demo = self.duplicates.demo;
        let label = if demo {
            match action_kind {
                Action::Delete(side) => {
                    if nexa_util::i18n::english() {
                        format!(
                            "Remove demo version {} from the results?",
                            if side == 0 { "Main" } else { "Stage" }
                        )
                    } else {
                        format!(
                            "Удалить демонстрационную версию {} из результатов?",
                            if side == 0 { "Main" } else { "Stage" }
                        )
                    }
                }
                Action::Replace => {
                    nexa_util::i18n::text("Заменить демонстрационную версию Main версией Stage?")
                        .into()
                }
            }
        } else {
            match action_kind {
                Action::Delete(_) => {
                    nexa_util::i18n::text("Удалить файлы: {count}?").replace("{count}", "1")
                }
                Action::Replace => nexa_util::i18n::text(
                    "Заменить версию Main версией Stage? Файл Main будет заменён на диске.",
                )
                .into(),
            }
        };
        let detail: String = if demo {
            nexa_util::i18n::text(
                "Действие применяется только к демонстрационным результатам. Реальные файлы и каталог не изменяются.",
            )
            .into()
        } else if matches!(action_kind, Action::Delete(_)) {
            format!(
                "{} {}",
                nexa_util::i18n::text("Этот файл будет удалён с диска и из Nexa."),
                nexa_util::i18n::text(
                    "Если возможно, файлы будут перемещены в корзину. Windows запросит подтверждение перед безвозвратным удалением файлов, которые нельзя переместить в корзину.",
                )
            )
        } else {
            nexa_util::i18n::text(
                "Замена использует журналируемый процесс и резервную копию. Удаление из результатов не удаляет оригинал.",
            )
            .into()
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .mt_4()
            .rounded_lg()
            .border_1()
            .border_color(paint(Role::AccentLine))
            .bg(paint(SURFACE))
            .child(label)
            .child(muted(detail))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        action(
                            "duplicate-confirm",
                            nexa_util::i18n::text("Подтвердить"),
                            "check",
                            !self.duplicates.busy(),
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.confirm_duplicate(cx))),
                    )
                    .child(
                        action(
                            "duplicate-cancel",
                            nexa_util::i18n::text("Отмена"),
                            "close",
                            true,
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.duplicates.confirmation = None;
                            cx.notify();
                        })),
                    ),
            )
    }
}
