use gpui::{Context, Div, FontWeight, div, prelude::*, px};
use nexa_appearance::{Role, paint};

use super::presentation::{button, primary};
use super::{Gallery, HINTS, ICONS, LABELS, LINE, MUTED, REASONS, empty, icon, muted, panel};

fn reason_key(reason: &str) -> &str {
    match reason {
        "missing" => nexa_util::i18n::text(REASONS[0]),
        "move" => nexa_util::i18n::text(REASONS[1]),
        "replacement" => {
            nexa_util::i18n::text("Применение замены или очистка после неё не завершены.")
        }
        "technical" => nexa_util::i18n::text(REASONS[3]),
        "annotations" => {
            nexa_util::i18n::text("Обязательная разметка файла в библиотеке не заполнена.")
        }
        "source" => nexa_util::i18n::text(
            "При последней проверке источник был недоступен. Подключите его или проверьте настроенные папки, затем повторите проверку файлов.",
        ),
        _ => reason,
    }
}

fn filename(path: &str) -> &str {
    path.rsplit(['\\', '/'])
        .next()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| nexa_util::i18n::text("Восстановление файловой операции"))
}

impl Gallery {
    pub(super) fn native_health_workspace(&self, cx: &mut Context<Self>) -> Div {
        let native = &self.health.native;
        let category = self.health.category;
        let disabled = native.busy || native.loading;
        let total: usize = native.page.counts.iter().sum();
        let description = nexa_util::i18n::text(
            "Проверяйте проблемы каталога и восстанавливайте связь с файлами, сохраняя их разметку.",
        );
        let feedback = native
            .error
            .clone()
            .map(|error| (error, true))
            .or_else(|| native.message.clone().map(|message| (message, false)))
            .or_else(|| {
                native.loading.then(|| {
                    (
                        nexa_util::i18n::text("Загрузка…").to_owned(),
                        false,
                    )
                })
            })
            .unwrap_or_else(|| {
                (
                    if nexa_util::i18n::english() {
                        format!("Issues found: {total}. Use Check files to verify paths on disk.")
                    } else {
                        format!("Найдено проблем: {total}. Нажмите «Проверить файлы», чтобы проверить пути на диске.")
                    },
                    false,
                )
            });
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
            .child(muted(native.page.total.to_string()));
        let mut list = panel()
            .flex()
            .flex_col()
            .flex_1()
            .overflow_hidden()
            .child(heading);
        let mut rows = div().flex_1().min_h_0().p_2().flex().flex_col();

        if native.page.issues.is_empty() && !native.loading {
            rows = rows.child(empty());
        } else {
            for (index, issue) in native.page.issues.iter().enumerate() {
                let selected = issue.key == native.selected;
                rows = rows.child(self.native_health_row(index, selected, cx));
            }
        }
        list = list
            .child(rows)
            .child(self.native_health_footer(disabled, cx));

        let category_buttons = div()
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
                    .when(disabled, |view| view.opacity(0.35).cursor_default())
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
                            .child(native.page.counts[index].to_string()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.choose_health_category(index, cx);
                    }))
            }));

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
                            .min_w(px(240.0))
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
                                    .when(disabled, |view| view.opacity(0.35))
                                    .child(icon("reset").size(px(16.0)))
                                    .child(nexa_util::i18n::text("Обновить"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.health.native.busy && !this.health.native.loading {
                                            this.health.native.message = None;
                                            this.load_health(cx);
                                        }
                                    })),
                            )
                            .child(
                                primary("health-check", "")
                                    .when(disabled, |view| view.opacity(0.35))
                                    .child(
                                        icon(if native.busy { "loader" } else { "scan" })
                                            .size(px(16.0)),
                                    )
                                    .child(nexa_util::i18n::text("Проверить файлы"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.check_health_files(cx)),
                                    ),
                            ),
                    ),
            )
            .child(
                muted(feedback.0)
                    .min_h(px(24.0))
                    .when(feedback.1, |view| view.text_color(paint(Role::Danger))),
            )
            .child(category_buttons)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .child(list)
                    .child(self.native_health_detail(disabled, cx)),
            )
    }

    fn native_health_row(
        &self,
        index: usize,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        let issue = &self.health.native.page.issues[index];
        let title = if issue.path.is_empty() {
            nexa_util::i18n::text("Восстановление файловой операции").to_owned()
        } else {
            filename(&issue.path).to_owned()
        };
        let caption = if issue.path.is_empty() {
            reason_key(&issue.reason).to_owned()
        } else {
            issue.path.clone()
        };
        let icon_name = match issue.kind.as_str() {
            "video" => "video",
            "image" => "image",
            _ => "git-branch",
        };

        crate::button(("health-issue", index), "")
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .rounded(px(8.0))
            .bg(if selected {
                paint(Role::AccentSoft)
            } else {
                paint(Role::Surface)
            })
            .border_color(if selected {
                paint(Role::AccentLine)
            } else {
                paint(Role::Surface)
            })
            .child(
                div()
                    .p_2()
                    .rounded(px(6.0))
                    .bg(paint(Role::SurfaceRaised))
                    .text_color(paint(Role::Accent))
                    .child(icon(icon_name).size(px(22.0))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().font_weight(FontWeight::BOLD).child(title))
                    .child(
                        muted(caption)
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .line_height(px(14.0))
                            .whitespace_nowrap(),
                    )
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .line_height(px(14.0))
                            .text_color(paint(Role::Warning))
                            .child(reason_key(&issue.reason).to_owned()),
                    ),
            )
            .child(icon("arrow").size(px(16.0)))
            .when(
                self.health.native.busy || self.health.native.loading,
                |view| view.opacity(0.35).cursor_default(),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.health.native.busy || this.health.native.loading {
                    return;
                }
                let key = this.health.native.page.issues[index].key.clone();
                if this.health.native.selected != key {
                    this.health.native.selected = key;
                    this.load_health_details(cx);
                }
                cx.notify();
            }))
    }

    fn native_health_footer(&self, disabled: bool, cx: &mut Context<Self>) -> Div {
        let native = &self.health.native;
        let first = if native.page.total == 0 {
            0
        } else {
            native.offset + 1
        };
        let last = (native.offset + native.page.issues.len()).min(native.page.total);
        let label = if nexa_util::i18n::english() {
            format!("{first}–{last} of {}", native.page.total)
        } else {
            format!("{first}–{last} из {}", native.page.total)
        };

        div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(paint(LINE))
            .child(
                muted(label)
                    .flex_1()
                    .text_size(px(nexa_appearance::text::CAPTION)),
            )
            .child(
                button("health-prev", nexa_util::i18n::text("Назад"))
                    .when(disabled || native.offset == 0, |view| {
                        view.opacity(0.35).cursor_default()
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.change_health_page(-1, cx))),
            )
            .child(
                button("health-next", nexa_util::i18n::text("Далее"))
                    .when(
                        disabled || native.offset + native.page.issues.len() >= native.page.total,
                        |view| view.opacity(0.35).cursor_default(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.change_health_page(1, cx))),
            )
    }

    fn native_health_detail(
        &self,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        let native = &self.health.native;
        let category = self.health.category;
        let mut detail = panel()
            .id("health-detail")
            .flex()
            .flex_col()
            .w(gpui::relative(0.390244))
            .flex_shrink_0()
            .min_w(px(290.0))
            .p_4()
            .overflow_y_scroll();
        let Some(issue) = native
            .page
            .issues
            .iter()
            .find(|issue| issue.key == native.selected)
        else {
            return detail.child(
                div()
                    .flex_1()
                    .min_h(px(220.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p_4()
                    .text_center()
                    .child(icon("info").size(px(32.0)).text_color(paint(Role::Accent)))
                    .child(muted(nexa_util::i18n::text(
                        "Выберите проблему, чтобы посмотреть разметку и доступные исправления.",
                    ))),
            );
        };
        let title = if issue.path.is_empty() {
            nexa_util::i18n::text("Восстановление файловой операции").to_owned()
        } else {
            filename(&issue.path).to_owned()
        };
        detail = detail
            .child(
                muted(nexa_util::i18n::text("Подробности проблемы"))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM),
            )
            .child(
                div()
                    .mt_3()
                    .mb_2()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(muted(issue.path.clone()).my(px(5.0)).text_size(px(12.0)))
            .child(
                div()
                    .py_3()
                    .text_color(paint(Role::Warning))
                    .flex()
                    .gap_2()
                    .child(icon("warning").size(px(18.0)))
                    .child(reason_key(&issue.reason).to_owned()),
            );

        if native.detail_loading {
            return detail.child(muted(nexa_util::i18n::text("Загрузка…")));
        }

        if let Some(entry) = &native.details {
            let characters = entry
                .details
                .character_copyrights
                .iter()
                .map(|(name, copyright)| format!("{name} ({copyright})"))
                .collect::<Vec<_>>()
                .join("; ");
            let mut fields = vec![
                (
                    nexa_util::i18n::text("Автор"),
                    entry.details.artist.clone().unwrap_or_else(|| "—".into()),
                ),
                (
                    nexa_util::i18n::text("Копирайты"),
                    if entry.details.copyrights.is_empty() {
                        "—".into()
                    } else {
                        entry.details.copyrights.join("; ")
                    },
                ),
                (
                    nexa_util::i18n::text("Персонажи"),
                    if characters.is_empty() {
                        "—".into()
                    } else {
                        characters
                    },
                ),
                (
                    nexa_util::i18n::text("Теги"),
                    if entry.tags.is_empty() {
                        "—".into()
                    } else {
                        entry.tags.join("; ")
                    },
                ),
            ];

            if entry.video {
                fields.push((nexa_util::i18n::text("Название видео"), entry.title.clone()));
            }
            fields.push((
                nexa_util::i18n::text("Избранное"),
                nexa_util::i18n::text(if entry.favorite { "Да" } else { "Нет" }).to_owned(),
            ));
            detail = detail.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .py_4()
                    .border_y_1()
                    .border_color(paint(LINE))
                    .children(fields.into_iter().map(|(label, value)| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                muted(label)
                                    .line_height(px(16.5))
                                    .text_size(px(nexa_appearance::text::CAPTION)),
                            )
                            .child(value)
                    })),
            );
        }

        let mut repairs = div().flex().flex_wrap().gap_2().mt_4();

        match category {
            0 => {
                repairs = repairs
                    .child(
                        muted(nexa_util::i18n::text(
                            "Укажите переименованный или перемещённый файл. Его ID в каталоге, теги и избранное сохранятся.",
                        ))
                        .w_full()
                        .my(px(5.0)),
                    )
                    .child(
                        primary("health-locate", "")
                            .when(disabled, |view| view.opacity(0.35))
                            .child(icon("staging").size(px(16.0)))
                            .child(nexa_util::i18n::text("Указать файл…"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.locate_health_file(window, cx)
                            })),
                    );
            }
            1 => {
                if issue.reason != "source" {
                    repairs = repairs.child(
                        primary(
                            "health-recovery",
                            nexa_util::i18n::text("Повторить восстановление"),
                        )
                        .when(disabled, |view| view.opacity(0.35))
                        .on_click(cx.listener(|this, _, _, cx| this.retry_health(cx))),
                    );
                }
                repairs = repairs.child(
                    button(
                        "health-indexing",
                        nexa_util::i18n::text("Настройки индексирования"),
                    )
                    .when(native.busy, |view| view.opacity(0.35))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_settings_at(crate::settings::INDEXING_SECTION, window, cx)
                    })),
                );
            }
            2 => {
                repairs = repairs.child(
                    primary(
                        "health-preview",
                        nexa_util::i18n::text("Повторить создание превью"),
                    )
                    .when(disabled, |view| view.opacity(0.35))
                    .on_click(cx.listener(|this, _, _, cx| this.retry_health(cx))),
                );
            }
            _ => {
                if issue.technical {
                    repairs = repairs.child(
                        primary(
                            "health-metadata",
                            nexa_util::i18n::text("Перечитать технические метаданные"),
                        )
                        .when(disabled, |view| view.opacity(0.35))
                        .on_click(cx.listener(|this, _, _, cx| this.retry_health(cx))),
                    );
                }
                let label = if native.selected_collection == "stage" {
                    nexa_util::i18n::text("Заполнить разметку Stage…")
                } else {
                    nexa_util::i18n::text("Редактировать метаданные")
                };
                repairs = repairs.child(
                    button("health-edit", label)
                        .when(disabled || native.details.is_none(), |view| {
                            view.opacity(0.35)
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.edit_native_health_metadata(window, cx)
                        })),
                );
            }
        }
        detail = detail.child(repairs);

        if let Some(proposal) = &native.proposal {
            detail = detail.child(
                panel()
                    .mt_4()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .bg(paint(Role::SurfaceAlt))
                    .border_color(paint(Role::AccentLine))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::BOLD)
                            .child(nexa_util::i18n::text("Восстановление связи с файлом")),
                    )
                    .child(muted(proposal.path.clone()).text_size(px(12.0)))
                    .child(muted(nexa_util::i18n::text(
                        "Убедитесь, что выбран нужный файл. Nexa проверяет тип и текущую версию файла, но не совпадение содержимого с отсутствующим оригиналом. Привязка не перемещает и не удаляет файлы. Включённая синхронизация с диском впоследствии может упорядочить файл по вашим настройкам.",
                    )))
                    .when(proposal.consumes_discovery, |view| {
                        view.child(
                            div()
                                .px_3()
                                .py_2()
                                .rounded(px(8.0))
                                .bg(paint(Role::InfoBg))
                                .text_color(paint(Role::Info))
                                .child(nexa_util::i18n::text(
                                    "По этому пути уже есть найденная запись без разметки. После подтверждения она будет объединена с отсутствующей записью с сохранением её тегов и избранного.",
                                )),
                        )
                    })
                    .child(
                        crate::motion::button("health-confirm")
                            .flex()
                            .items_start()
                            .gap_2()
                            .line_height(px(19.5))
                            .when(!native.busy, |view| view.cursor_pointer())
                            .child(
                                div()
                                    .size(px(13.0))
                                    .mt(px(3.0))
                                    .flex_shrink_0()
                                    .border_1()
                                    .border_color(paint(MUTED))
                                    .rounded(px(2.0))
                                    .bg(paint(if native.confirmed { Role::Accent } else { Role::LineStrong }))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(native.confirmed, |view| {
                                        view.child(
                                            icon("check")
                                                .size(px(11.0))
                                                .text_color(paint(Role::OnAccent)),
                                        )
                                    }),
                            )
                            .child(nexa_util::i18n::text(
                                "Подтверждаю, что выбранный файл нужно связать с этой записью.",
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.health.native.busy {
                                    return;
                                }
                                this.health.native.confirmed = !this.health.native.confirmed;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                button("health-cancel", nexa_util::i18n::text("Отмена")).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.health.native.proposal = None;
                                        this.health.native.confirmed = false;
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(
                                primary(
                                    "health-relink",
                                    nexa_util::i18n::text("Восстановить связь"),
                                )
                                .when(disabled || !native.confirmed, |view| {
                                    view.opacity(0.35)
                                })
                                .on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.confirm_health_relink(cx)
                                    }),
                                ),
                            ),
                    ),
            );
        }

        detail
    }
}
