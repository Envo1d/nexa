use gpui::{Context, Div, FontWeight, ObjectFit, Window, div, img, prelude::*, px, relative};
use nexa_appearance::{Role, clear, paint};

use super::{Action, Pair, Version};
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
        crate::controls::page_head(
            nexa_util::i18n::text("Дубликаты"),
            self.duplicates.storage_note(),
            div(),
        )
        .px(px(0.0))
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
            .rounded(px(nexa_appearance::radius::LG))
            .bg(nexa_appearance::pane(SURFACE))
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
            .pb(px(12.0))
            .flex_shrink_0()
            .child(muted(nexa_util::i18n::text(EXPLANATION)).max_w(px(950.0)))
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
                .items_center()
                .gap(px(8.0))
                .children([true, false].into_iter().map(|exact| {
                    crate::controls::chip(
                        if exact {
                            "duplicate-exact"
                        } else {
                            "duplicate-similar"
                        },
                        state.exact == exact,
                    )
                    .child(icon(if exact { "copy" } else { "image" }).size(px(14.0)))
                    .child(format!(
                        "{} {}",
                        if exact {
                            nexa_util::i18n::text("Точные совпадения")
                        } else {
                            nexa_util::i18n::text("Похожие изображения")
                        },
                        state.count(exact)
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.duplicates.select_mode(exact);
                        cx.notify();
                    }))
                }))
                .child(div().flex_1())
                .child({
                    let (viewed, total) = state.viewed_progress();

                    muted(
                        nexa_util::i18n::text("Проверено пар: {viewed} из {total}")
                            .replace("{viewed}", &viewed.to_string())
                            .replace("{total}", &total.to_string()),
                    )
                    .text_size(px(nexa_appearance::text::SMALL))
                }),
        )
    }

    /// A 48x36 preview of one version for the pair list.
    fn pair_thumbnail(&self, version: &Version) -> Div {
        div()
            .flex()
            .items_center()
            .justify_center()
            .w(px(48.0))
            .h(px(36.0))
            .flex_shrink_0()
            .rounded(px(nexa_appearance::radius::SM))
            .overflow_hidden()
            .relative()
            .bg(paint(Role::SurfaceRaised))
            .text_color(paint(MUTED))
            .when(self.show_previews, |view| {
                view.child(
                    img(crate::media_image::source(&version.entry.path))
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
            })
            .when(!self.show_previews, |view| {
                view.child(crate::collection::placeholder::fill(
                    &version.entry.path,
                    version.entry.video,
                    16.0,
                ))
            })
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
            .w(px(if compact { 190.0 } else { 296.0 }))
            .flex_shrink_0()
            .h_full()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&state.results_scroll)
            .p(px(8.0))
            .border_r_1()
            .border_color(paint(LINE))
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
                    .items_center()
                    .gap(px(10.0))
                    .h(px(60.0))
                    .px(px(12.0))
                    .rounded(px(nexa_appearance::radius::MD))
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
                    .child(self.pair_thumbnail(&pair.versions[0]))
                    .child(self.pair_thumbnail(&pair.versions[1]))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(nexa_appearance::text::SMALL))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(pair.versions[0].entry.details.filename.clone()),
                            )
                            .child(
                                muted(format!(
                                    "{} · {}",
                                    nexa_util::i18n::text(if pair.versions[0].main {
                                        "Библиотека"
                                    } else {
                                        "Входящие"
                                    }),
                                    nexa_util::i18n::text(if pair.versions[1].main {
                                        "Библиотека"
                                    } else {
                                        "Входящие"
                                    })
                                ))
                                .text_size(px(nexa_appearance::text::CAPTION))
                                .line_height(px(16.0))
                                .truncate(),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.duplicates.selected = Some(id);
                        this.duplicates.viewed.insert(id);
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
            .overflow_y_scroll()
            .track_scroll(&state.comparison_scroll)
            .p(px(16.0));
        let (comparison, footer) = if let Some(pair) = state.selected_pair() {
            let footer = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .when(!pair.exact, |view| {
                    view.child(
                        action(
                            "duplicate-reject",
                            nexa_util::i18n::text("Не дубликаты"),
                            "close",
                            !state.busy(),
                            false,
                        )
                        .border_color(paint(Role::LineStrong))
                        .on_click(cx.listener(|this, _, _, cx| this.review_duplicate(false, cx))),
                    )
                })
                .child(div().flex_1())
                .when(state.can_replace(), |view| {
                    view.child(
                        action(
                            "duplicate-replace",
                            nexa_util::i18n::text("Заменить Main этой версией из Stage…"),
                            "",
                            !state.busy(),
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.duplicates.running {
                                this.duplicates.confirmation = Some(Action::Replace);
                                cx.notify();
                            }
                        })),
                    )
                })
                .children(pair.versions.iter().enumerate().map(|(side, version)| {
                    action(
                        ("duplicate-delete", side),
                        nexa_util::i18n::text(if version.main {
                            "Удалить из библиотеки"
                        } else {
                            "Удалить входящий"
                        }),
                        "trash",
                        !state.busy(),
                        false,
                    )
                    .text_color(paint(Role::Danger))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.duplicates.running {
                            tracing::info!(
                                operation = "duplicate_delete",
                                side,
                                "Duplicate deletion confirmation requested"
                            );
                            this.duplicates.confirmation = Some(Action::Delete(side));
                            cx.notify();
                        }
                    }))
                }));
            let body = comparison
                .p(px(0.0))
                .child(self.duplicate_compare(pair, compact, cx));
            (body, Some(footer))
        } else {
            (comparison.child(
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
            ), None)
        };

        crate::controls::page_panel()
            .flex_row()
            .flex_1()
            .child(results)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(comparison)
                    .children(state.confirmation.map(|kind| {
                        div()
                            .flex_shrink_0()
                            .px(px(16.0))
                            .pb(px(12.0))
                            .child(self.duplicate_confirmation(kind, cx).mt_0())
                    }))
                    .children(footer.map(|footer| {
                        footer
                            .flex_shrink_0()
                            .h(px(64.0))
                            .px(px(16.0))
                            .border_t_1()
                            .border_color(paint(LINE))
                    })),
            )
    }

    /// Board comparison: banner, two previews with source chips, then one
    /// three-column row per field with differing values emphasized.
    fn duplicate_compare(&self, pair: &Pair, compact: bool, cx: &mut Context<Self>) -> Div {
        let [first, second] = &pair.versions;
        let dash = || "—".to_owned();
        let meta = |entry: &nexa_catalog::catalog::Entry| {
            vec![
                (
                    nexa_util::i18n::text("Автор"),
                    entry.details.artist.clone().unwrap_or_else(dash),
                ),
                (
                    nexa_util::i18n::text("Произведение"),
                    if entry.details.copyrights.is_empty() {
                        dash()
                    } else {
                        entry.details.copyrights.join(", ")
                    },
                ),
                (
                    nexa_util::i18n::text("Персонажи"),
                    if entry.characters.is_empty() {
                        dash()
                    } else {
                        entry.characters.clone()
                    },
                ),
                (
                    nexa_util::i18n::text("Теги"),
                    if entry.tags.is_empty() {
                        dash()
                    } else {
                        entry.tags.join(", ")
                    },
                ),
                (
                    nexa_util::i18n::text("Название видео"),
                    if entry.video {
                        entry.title.clone()
                    } else {
                        dash()
                    },
                ),
                (
                    nexa_util::i18n::text("Путь"),
                    entry.path.display().to_string(),
                ),
            ]
        };
        let technical = |entry: &nexa_catalog::catalog::Entry| {
            crate::details::technical_facts(entry)
                .into_iter()
                .map(|(label, value)| (nexa_util::i18n::text(label), value))
                .collect::<Vec<_>>()
        };
        let mut rows = meta(&first.entry)
            .into_iter()
            .zip(meta(&second.entry))
            .collect::<Vec<_>>();
        rows.extend(
            technical(&first.entry)
                .into_iter()
                .zip(technical(&second.entry)),
        );
        let banner = div()
            .flex()
            .items_center()
            .gap_2()
            .px(px(16.0))
            .py(px(10.0))
            .border_b_1()
            .border_color(paint(LINE))
            .text_size(px(nexa_appearance::text::SMALL))
            .child(
                icon(if pair.exact { "circle-check" } else { "info" })
                    .size(px(16.0))
                    .flex_shrink_0()
                    .text_color(paint(if pair.exact { Role::Success } else { Role::Info })),
            )
            .child(div().flex_1().min_w_0().child(if pair.exact {
                nexa_util::i18n::text(
                    "Содержимое совпадает полностью (SHA-256). Отличаются только имя и сведения.",
                )
            } else {
                nexa_util::i18n::text(
                    "Приблизительное визуальное совпадение. Кадрирование, повороты и значительные правки могут не распознаться; возможны ложные совпадения.",
                )
            }));
        let previews = div()
            .flex()
            .gap(px(12.0))
            .px(px(16.0))
            .pt(px(16.0))
            .pb(px(12.0))
            .children(pair.versions.iter().enumerate().map(|(side, version)| {
                let entry = &version.entry;
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        motion::button(("duplicate-open", side as u64))
                            .h(px(if compact { 120.0 } else { 176.0 }))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_duplicate_version(side, window, cx)
                            }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(nexa_appearance::radius::MD))
                            .overflow_hidden()
                            .relative()
                            .bg(paint(BACKGROUND))
                            .text_color(paint(MUTED))
                            .when(self.show_previews, |view| {
                                view.child(
                                    img(crate::media_image::source(&entry.path))
                                        .size_full()
                                        .object_fit(ObjectFit::Contain),
                                )
                            })
                            .when(!self.show_previews, |view| {
                                view.child(crate::collection::placeholder::fill(
                                    &entry.path,
                                    entry.video,
                                    32.0,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                crate::controls::chip(("duplicate-source", side as u64), true)
                                    .child(
                                        icon(if version.main { "folder" } else { "inbox" })
                                            .size(px(14.0)),
                                    )
                                    .child(nexa_util::i18n::text(if version.main {
                                        "Библиотека"
                                    } else {
                                        "Входящие"
                                    })),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(nexa_appearance::text::SMALL))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(entry.details.filename.clone()),
                            ),
                    )
            }));
        let table = rows.into_iter().map(|((label, left), (_, right))| {
            let differs = left != right;
            div()
                .flex()
                .gap(px(12.0))
                .px(px(16.0))
                .py(px(4.0))
                .text_size(px(nexa_appearance::text::SMALL))
                .when(differs, |view| {
                    view.bg(paint(Role::AccentSoft))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .child(div().flex_1().min_w_0().text_right().child(left))
                .child(
                    div()
                        .w(px(128.0))
                        .flex_shrink_0()
                        .text_center()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(paint(MUTED))
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(right))
        });

        div()
            .flex()
            .flex_col()
            .child(banner)
            .child(previews)
            .children(table)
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
                Action::Delete(_) => nexa_util::i18n::text("Удалить файл?").to_owned(),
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
