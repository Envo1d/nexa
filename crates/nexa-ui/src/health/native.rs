use gpui::{Context, Div, FontWeight, div, prelude::*, px};
use nexa_appearance::{Role, paint};

use super::presentation::{button, primary};
use super::{Gallery, LINE, MUTED, REASONS, empty, icon, muted, panel};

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

/// A square tick box in the style of the collection rows.
fn check_box(id: impl Into<gpui::ElementId>, checked: bool) -> crate::motion::MotionDiv {
    crate::motion::button(id)
        .size(px(18.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(nexa_appearance::radius::SM))
        .cursor_pointer()
        .border_1()
        .border_color(paint(if checked {
            Role::AccentFill
        } else {
            Role::LineStrong
        }))
        .when(checked, |view| {
            view.bg(paint(Role::AccentFill))
                .text_color(paint(Role::OnAccent))
                .child(icon("check").size(px(12.0)))
        })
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
        let mut list = panel().flex().flex_col().flex_1().overflow_hidden();
        let has_batch_bar = category == 3 && native.rereadable_rows().next().is_some();
        if has_batch_bar {
            list = list.child(self.native_health_batch_bar(disabled, cx));
        }
        let mut rows = div()
            .id("health-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col();

        if native.page.issues.is_empty() && !native.loading {
            rows = rows.child(empty());
        } else {
            for (index, issue) in native.page.issues.iter().enumerate() {
                let selected = issue.key == native.selected;
                // The first row only follows the list frame's corners when nothing sits above it.
                let round_top = index == 0 && !has_batch_bar;
                rows = rows.child(self.native_health_row(index, selected, round_top, cx));
            }
        }
        list = list
            .child(rows)
            .child(self.native_health_footer(disabled, cx));

        let tabs = div().flex().flex_wrap().gap(px(8.0)).children(
            super::presentation::TAB_ORDER.into_iter().map(|index| {
                super::presentation::category_chip(
                    index,
                    category == index,
                    native.page.counts[index],
                    disabled,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.choose_health_category(index, cx);
                }))
            }),
        );
        let actions = div()
            .flex()
            .gap(px(8.0))
            .child(
                button("health-refresh", "")
                    .when(disabled, |view| view.opacity(0.35))
                    .child(icon("repeat").size(px(16.0)))
                    .child(nexa_util::i18n::text("Обновить"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.health.native.busy && !this.health.native.loading {
                            this.health.native.message = None;
                            this.load_health(cx);
                        }
                    })),
            )
            .child(
                button("health-check", "")
                    .when(disabled, |view| view.opacity(0.35))
                    .child(icon(if native.busy { "loader" } else { "scan" }).size(px(16.0)))
                    .child(nexa_util::i18n::text("Проверить файлы"))
                    .on_click(cx.listener(|this, _, _, cx| this.check_health_files(cx))),
            );
        let _ = description;

        super::presentation::health_frame(
            feedback.0,
            feedback.1,
            actions,
            tabs,
            list,
            self.native_health_detail(disabled, cx),
        )
    }

    /// Select-all toggle, the tick count and the batch re-read button.
    fn native_health_batch_bar(&self, disabled: bool, cx: &mut Context<Self>) -> Div {
        let native = &self.health.native;
        let eligible = native.rereadable_rows().count();
        let ticked = native.rereadable_checked().len();
        let all = eligible > 0 && ticked == eligible;
        let label = nexa_util::i18n::text("Выбрано: {count} из {total}")
            .replace("{count}", &ticked.to_string())
            .replace("{total}", &eligible.to_string());
        let action = format!(
            "{} ({ticked})",
            nexa_util::i18n::text("Перечитать метаданные")
        );
        let ready = ticked > 0 && !disabled;

        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(paint(LINE))
            .child(
                check_box("health-check-all", all).on_click(cx.listener(|this, _, _, cx| {
                    if !this.health.native.busy && !this.health.native.loading {
                        this.health.native.toggle_all_checked();
                        cx.notify();
                    }
                })),
            )
            .child(
                muted(if all {
                    nexa_util::i18n::text("Снять выбор")
                } else {
                    nexa_util::i18n::text("Выбрать все")
                })
                .text_size(px(nexa_appearance::text::SMALL)),
            )
            .child(
                muted(label)
                    .flex_1()
                    .text_size(px(nexa_appearance::text::SMALL)),
            )
            .child(
                primary("health-reread-checked", "")
                    .when(!ready, |view| view.opacity(0.35).cursor_default())
                    .child(icon("scan").size(px(16.0)))
                    .child(action)
                    .on_click(cx.listener(|this, _, _, cx| this.reread_health_checked(cx))),
            )
    }

    fn native_health_row(
        &self,
        index: usize,
        selected: bool,
        round_top: bool,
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

        let checkable = self.health.category == 3 && issue.technical && issue.media_id.is_some();
        let ticked = self.health.native.checked.contains(&issue.key);

        crate::button(("health-issue", index), "")
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .h(px(64.0))
            .px(px(16.0))
            .when(checkable, |view| {
                view.child(
                    check_box(("health-row-check", index), ticked).on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            if this.health.native.busy || this.health.native.loading {
                                return;
                            }
                            if let Some(issue) = this.health.native.page.issues.get(index) {
                                let key = issue.key.clone();
                                this.health.native.toggle_checked(&key);
                            }
                            cx.notify();
                        },
                    )),
                )
            })
            .rounded(px(0.0))
            // GPUI clips to a rectangle, so the first row follows the list frame's corners itself
            // unless the batch bar above it already occupies the top edge.
            .when(round_top, |view| {
                view.rounded_tl(px(super::presentation::LIST_INNER_RADIUS))
                    .rounded_tr(px(super::presentation::LIST_INNER_RADIUS))
            })
            .bg(if selected {
                paint(Role::AccentSoft)
            } else {
                paint(Role::Surface)
            })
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
                    .child(icon(icon_name).size(px(20.0))),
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
                            .child(title),
                    )
                    .child(
                        muted(caption)
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .line_height(px(16.0))
                            .whitespace_nowrap(),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(nexa_appearance::text::SMALL))
                    .text_color(paint(Role::Warning))
                    .child(reason_key(&issue.reason).to_owned()),
            )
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
            .flex_shrink_0()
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
        let has_preview = category != 0 && !issue.path.is_empty();
        detail = detail
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(184.0))
                    .rounded(px(nexa_appearance::radius::MD))
                    .overflow_hidden()
                    .relative()
                    .bg(paint(Role::SurfaceRaised))
                    .text_color(paint(MUTED))
                    .when(has_preview && self.show_previews, |view| {
                        view.child(
                            gpui::img(std::path::PathBuf::from(issue.path.clone()))
                                .size_full()
                                .object_fit(gpui::ObjectFit::Contain),
                        )
                    })
                    .when(has_preview && !self.show_previews, |view| {
                        view.child(crate::collection::placeholder::fill(
                            std::path::Path::new(&issue.path),
                            false,
                            32.0,
                        ))
                    })
                    .when(!has_preview, |view| {
                        view.child(icon("image").size(px(32.0)))
                    }),
            )
            .child(
                div()
                    .text_size(px(nexa_appearance::text::TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(muted(issue.path.clone()).my(px(5.0)).text_size(px(12.0)))
            .child(
                div()
                    .py_3()
                    .text_color(paint(Role::Warning))
                    .flex()
                    .gap_2()
                    .child(icon("triangle-alert").size(px(16.0)))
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
            detail = detail.child(div().flex().flex_col().gap(px(6.0)).children(
                fields.into_iter().map(|(label, value)| {
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(nexa_appearance::text::SMALL))
                        .child(
                            muted(label)
                                .w(px(112.0))
                                .flex_shrink_0()
                                .line_height(px(18.0))
                                .text_size(px(nexa_appearance::text::SMALL)),
                        )
                        .child(div().flex_1().min_w_0().child(value))
                }),
            ));
        }

        detail = detail.child(div().flex_1().min_h(px(12.0)));
        let mut repairs = div().flex().flex_col().gap_2().mt_4();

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
