use gpui::{Context, Div, Window, div, prelude::*, px, relative};
use gpui_component::input::Input;
use nexa_appearance::{Role, paint, tint};

use super::{Action, Gallery};
use crate::{ACCENT, LINE, MUTED, SURFACE, TEXT, motion, shell::icon};

fn operation_button(id: impl Into<gpui::ElementId>, label: &str) -> motion::MotionDiv {
    super::super::button(id, label)
        .keyboard_focus(true)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .py(px(0.))
        .gap(px(8.))
        .line_height(px(13.75))
        .h(px(34.))
        .px(px(18.))
        .rounded(px(6.))
        .text_size(px(nexa_appearance::text::CAPTION))
        .font_weight(gpui::FontWeight::MEDIUM)
}

impl Gallery {
    pub(crate) fn file_operation_dialog(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let draft = self.file_operation.as_ref().unwrap();
        let delete = draft.action == Action::Delete;
        let replace = draft.action == Action::Replace;
        let native = self.native_catalog
            && draft
                .source
                .as_ref()
                .is_some_and(|source| source.entry.native_id.is_some());
        let title = match draft.action {
            Action::Delete if draft.indices.len() == 1 => {
                nexa_util::i18n::text("Удалить файл?").into()
            }
            Action::Delete => nexa_util::i18n::text("Удалить файлы: {count}?")
                .replace("{count}", &draft.indices.len().to_string()),
            Action::Replace => nexa_util::i18n::text("Заменить в библиотеке").into(),
            _ => nexa_util::i18n::text("Изменить порядок файлов").into(),
        };
        let width = (f32::from(window.viewport_size().width) - 48.).min(if delete {
            500.
        } else if replace {
            780.
        } else {
            720.
        });
        let mut body = div()
            .id("file-operation-body")
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(if delete { 0. } else { 14. }))
            .when(!delete, |body| body.px(px(18.)))
            .when(replace, |body| body.pb(px(16.)));
        if delete {
            body = body.child(
                div()
                    .text_color(paint(MUTED))
                    .text_size(px(12.))
                    .line_height(px(19.2))
                    .mt(px(8.))
                    .mb(px(16.))
                    .child(nexa_util::i18n::text(if draft.indices.len() == 1 {
                        "Этот файл будет удалён с диска и из Nexa."
                    } else {
                        "Эти файлы будут удалены с диска и из Nexa."
                    })),
            );
            let mut files = div()
                .id("delete-files")
                .max_h(px(260.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(8.));
            for &index in draft.indices.iter().take(5) {
                files = files.child(self.operation_file_row(index));
            }
            body = body.child(files);
            if draft.indices.len() > 5 {
                body = body.child(
                    div()
                        .text_color(paint(MUTED))
                        .text_size(px(12.))
                        .line_height(px(19.2))
                        .mt(px(8.))
                        .mb(px(16.))
                        .child(
                            nexa_util::i18n::text("И ещё файлов: {count}.")
                                .replace("{count}", &(draft.indices.len() - 5).to_string()),
                        ),
                );
            }
            body = body.child(
                div()
                    .mt(px(16.))
                    .p_3()
                    .text_size(px(12.))
                    .line_height(px(20.4))
                    .bg(tint(Role::DangerBg, 0x33))
                    .border_1()
                    .border_color(paint(Role::DangerLine))
                    .rounded(px(8.))
                    .text_color(paint(Role::Danger))
                    .child(nexa_util::i18n::text(
                        "Если возможно, файлы будут перемещены в корзину. Windows запросит подтверждение перед безвозвратным удалением файлов, которые нельзя переместить в корзину.",
                    )),
            );
        } else if replace {
            if let Some(source) = draft.source.as_ref() {
                body = body.child(version_panel(
                    nexa_util::i18n::text("Новая версия · Входящие"),
                    &source.entry,
                    self.replacement_preview(&source.entry),
                    false,
                    cx,
                ));
            }
            if let Some(main) = draft.main.as_ref() {
                let main_entry = &main.entry;
                body = body
                    .child(version_panel(nexa_util::i18n::text("Текущая версия · Библиотека"), main_entry, self.replacement_preview(main_entry), true, cx))
                    .child(operation_button("replacement-another", nexa_util::i18n::text("Выбрать другой файл")).w_full().on_click(cx.listener(|this, _, _, cx| {
                        if this
                            .file_operation
                            .as_ref()
                            .is_some_and(|d| d.saving || d.loading)
                        {
                            return;
                        }
                        let d = this.file_operation.as_mut().unwrap();
                        d.main = None;
                        d.acknowledged = false;
                        cx.notify();
                    })))
                    .child(nexa_util::i18n::text("Библиотека сохраняет автора, произведения, персонажей, теги, избранное, название видео и порядок файлов. Новое содержимое, формат и технические сведения заменяют текущую версию."));

                if draft.has_annotations {
                    body = body.child(div().text_color(paint(Role::Warning)).child(nexa_util::i18n::text("Существующие аннотации файла из входящих будут отброшены. Аннотации библиотеки имеют приоритет.")));
                }

                let sync_note = if draft.sync_with_disk {
                    nexa_util::i18n::text(
                        "Новая версия переместится в управляемую структуру библиотеки через синхронизацию с диском.",
                    )
                } else {
                    nexa_util::i18n::text(
                        "Синхронизация с диском выключена. Новая версия остаётся на своём месте и становится файлом библиотеки.",
                    )
                };
                let warning = if native {
                    nexa_util::i18n::text(
                        "После успешного сохранения замены старый файл удаляется безвозвратно. Временные резервные копии удаляются после завершения очистки.",
                    )
                } else {
                    nexa_util::i18n::text(
                        "После подтверждения старая версия заменяется в текущей сессии. В изолированном прототипе оригиналы на диске сохраняются; безвозвратное удаление и очистка резервных копий не подключены.",
                    )
                };
                body = body
                    .child(div().text_color(paint(MUTED)).child(sync_note))
                    .child(div().text_color(paint(Role::Warning)).child(warning));
                if draft.saving {
                    body = body.child(
                        div()
                            .text_color(paint(ACCENT))
                            .child(nexa_util::i18n::text("Замена…")),
                    );
                }
                body = body.child(
                    motion::button("replacement-ack")
                        .keyboard_focus(true)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .line_height(px(19.2))
                        .py(px(4.))
                        .child(
                            div()
                                .size(px(13.))
                                .flex_shrink_0()
                                .border_1()
                                .border_color(paint(MUTED))
                                .rounded(px(2.))
                                .bg(paint(if draft.acknowledged {
                                    ACCENT
                                } else {
                                    Role::LineStrong
                                }))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(draft.acknowledged, |d| {
                                    d.child(
                                        icon("check")
                                            .size(px(11.))
                                            .text_color(paint(Role::OnAccent)),
                                    )
                                }),
                        )
                        .child(nexa_util::i18n::text(
                            "Заменить этот файл библиотеки выбранной версией из входящих.",
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.file_operation.as_ref().is_some_and(|d| d.saving) {
                                return;
                            }
                            let d = this.file_operation.as_mut().unwrap();
                            d.acknowledged = !d.acknowledged;
                            cx.notify();
                        })),
                );
            } else {
                body = body.child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(
                    nexa_util::i18n::text("Выберите файл для замены в библиотеке"),
                ));
                let mut search = div().relative().child(Input::new(&draft.query).h(px(38.)));
                if draft.suggestions_open {
                    let options = super::super::search_suggestions::matches(
                        &draft.query.read(cx).value(),
                        &draft.catalog.records,
                    );
                    let mut suggestions = div()
                        .id("replacement-suggestions")
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .p(px(6.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(paint(LINE))
                        .bg(paint(Role::SurfaceInput));
                    for (i, record) in options.iter().enumerate() {
                        let name = record.name.clone();
                        let label = if record.copyright.is_empty() {
                            name.clone()
                        } else {
                            format!("{} ({})", name, record.copyright)
                        };
                        suggestions = suggestions.child(
                            operation_button(("replacement-option", i), "")
                                .justify_between()
                                .px(px(8.))
                                .h(px(30.))
                                .border_0()
                                .child(div().flex_1().child(label))
                                .child(
                                    div()
                                        .text_size(px(nexa_appearance::text::CAPTION))
                                        .text_color(paint(MUTED))
                                        .child(record.category.singular()),
                                )
                                .w_full()
                                .when(draft.suggestion_active == Some(i), |d| {
                                    d.bg(paint(Role::AccentSoftStrong))
                                })
                                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                                    window.prevent_default()
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let d = this.file_operation.as_mut().unwrap();
                                    let value = super::super::search_suggestions::choose(
                                        &d.query.read(cx).value(),
                                        &name,
                                    );
                                    d.query.update(cx, |input, cx| {
                                        input.set_value(value.clone(), window, cx)
                                    });
                                    d.applied_query = value;
                                    d.suggestions_open = false;
                                    d.candidate_limit = 100;
                                    d.main = None;
                                    d.acknowledged = false;
                                    this.load_replacement_candidates(false, cx);
                                    cx.notify();
                                })),
                        );
                    }
                    if !options.is_empty() {
                        search = search.child(
                            gpui::deferred(
                                div()
                                    .absolute()
                                    .top(px(42.))
                                    .left_0()
                                    .right_0()
                                    .occlude()
                                    .child(suggestions),
                            )
                            .with_priority(30),
                        );
                    }
                }
                body = body.child(search).child(div().text_color(paint(MUTED)).child(nexa_util::i18n::text("Введите имена авторов, персонажей, названия произведений или теги через точку с запятой. Должны совпасть все значения. Нажмите Enter или выберите подсказку для поиска по всей библиотеке.")));
                let mut candidate_list = div().flex().flex_col().gap(px(6.));
                for (position, choice) in draft.candidates.iter().enumerate() {
                    let entry = &choice.entry;
                    let selected = choice.clone();
                    candidate_list = candidate_list.child(
                        operation_button(("replacement-candidate", position), "")
                            .justify_start()
                            .hover_colors(
                                Some(paint(Role::AccentSoft).into()),
                                Some(paint(ACCENT).into()),
                                None,
                            )
                            .w_full()
                            .h_auto()
                            .p(px(10.))
                            .rounded(px(8.))
                            .child(
                                replacement_file(entry, self.replacement_preview(entry)).w_full(),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this
                                    .file_operation
                                    .as_ref()
                                    .is_some_and(|d| d.saving || d.loading)
                                {
                                    return;
                                }
                                let d = this.file_operation.as_mut().unwrap();
                                d.main = Some(selected.clone());
                                d.acknowledged = false;
                                cx.notify();
                            })),
                    );
                }
                body = body.child(candidate_list);
                if draft.loading {
                    body = body.child(
                        div()
                            .text_color(paint(MUTED))
                            .child(nexa_util::i18n::text("Загрузка…")),
                    );
                } else if draft.candidates.is_empty() && draft.error.is_none() {
                    body = body.child(
                        div()
                            .text_color(paint(MUTED))
                            .child(nexa_util::i18n::text("В библиотеке нет подходящих файлов.")),
                    );
                }
                if let Some(error) = draft.error.as_ref() {
                    body = body.child(div().text_color(paint(Role::Danger)).child(error.clone()));
                    body = body.child(
                        operation_button(
                            "replacement-reload",
                            nexa_util::i18n::text("Перезагрузить файлы"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_replacement_source(cx);
                        })),
                    );
                }
                if draft.more {
                    body = body.child(
                        operation_button(
                            "replacement-more",
                            nexa_util::i18n::text("Загрузить ещё файлы"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let native = this.native_catalog
                                && this.file_operation.as_ref().is_some_and(|d| {
                                    d.source
                                        .as_ref()
                                        .is_some_and(|source| source.entry.native_id.is_some())
                                });
                            if native {
                                this.load_replacement_candidates(true, cx);
                            } else {
                                this.file_operation.as_mut().unwrap().candidate_limit += 100;
                                this.demo_replacement_candidates();
                                cx.notify();
                            }
                        })),
                    );
                }
            }
        } else {
            let native_order = draft.native_order.as_ref();
            let order_busy = draft.loading || draft.saving || draft.error.is_some();
            body = body.child(div().text_color(paint(MUTED)).line_height(relative(1.6)).child(
                if native_order.is_some() {
                    nexa_util::i18n::text("Перетаскивайте файлы или используйте стрелки, чтобы изменить индексы в их именах. Переименование выполняется при включённой синхронизации с диском.")
                } else {
                    nexa_util::i18n::text("Переместите файлы стрелками, чтобы изменить их индексы. Изменения применяются только после сохранения; файлы на диске не переименовываются.")
                },
            ));
            if draft.loading {
                body = body.child(nexa_util::i18n::text("Загрузка всей группы…"));
            }
            if let Some(error) = draft.error.as_ref().filter(|_| native_order.is_some()) {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(10.))
                        .child(div().text_color(paint(Role::Danger)).child(error.clone()))
                        .child(
                            operation_button(
                                "order-reload",
                                nexa_util::i18n::text("Перезагрузить группу"),
                            )
                            .opacity(if draft.saving { 0.35 } else { 1. })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.file_operation.as_ref().is_some_and(|d| !d.saving) {
                                    this.load_duplicate_order(cx);
                                }
                            })),
                        ),
                );
            }
            if !draft.loading && draft.error.is_none() && draft.order.len() < 2 {
                body = body.child(div().text_color(paint(MUTED)).child(
                    if native_order.is_some() {
                        nexa_util::i18n::text(
                            "Для этого файла нет других файлов в группе для изменения порядка.",
                        )
                    } else {
                        nexa_util::i18n::text(
                            "У файла нет совпадающих файлов для изменения порядка.",
                        )
                    },
                ));
            }
            let mut list = div()
                .id("file-order-list")
                .min_h_0()
                .overflow_y_scroll()
                .p(px(4.))
                .border_1()
                .border_color(paint(LINE))
                .rounded(px(8.))
                .flex()
                .flex_col()
                .gap(px(4.));
            for (position, &index) in draft.order.iter().enumerate() {
                let total = draft.order.len();
                let (filename, preview) = match native_order {
                    Some(native) => {
                        let file = &native.files[index];
                        let preview = match file.entry {
                            Some(entry) => div()
                                .size_full()
                                .relative()
                                .child(self.picture_fitted(entry, true))
                                .child(file_type_badge(&self.entries[entry])),
                            None => div()
                                .size_full()
                                .relative()
                                .bg(paint(Role::SurfaceAlt))
                                .child(extension_badge(
                                    std::path::Path::new(&file.filename)
                                        .extension()
                                        .and_then(|value| value.to_str())
                                        .unwrap_or(if file.video { "video" } else { "" }),
                                )),
                        };
                        (file.filename.clone(), preview)
                    }
                    None => (
                        self.entries[index].details.filename.clone(),
                        div()
                            .size_full()
                            .relative()
                            .child(self.picture_fitted(index, true))
                            .child(file_type_badge(&self.entries[index])),
                    ),
                };
                let dragging = draft.dragging == Some(position);
                list = list.child(
                    div()
                        .id(("order-row", position))
                        .p(px(10.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .cursor_pointer()
                        .when(dragging, |row| row.opacity(0.45))
                        .when(draft.dragging.is_some() && !dragging, |row| {
                            row.hover(|row| {
                                row.border_color(paint(ACCENT)).bg(tint(Role::Accent, 0x14))
                            })
                        })
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, _, _, _| {
                                let d = this.file_operation.as_mut().unwrap();
                                if !(d.loading || d.saving || d.error.is_some()) {
                                    d.dragging = Some(position);
                                }
                            }),
                        )
                        .on_mouse_up(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                let d = this.file_operation.as_mut().unwrap();
                                if let Some(source) = d.dragging.take() {
                                    super::move_order(&mut d.order, source, position);
                                }
                                cx.notify();
                            }),
                        )
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .w(px(26.))
                                .text_color(paint(ACCENT))
                                .child((position + 1).to_string()),
                        )
                        .child(
                            div()
                                .w(px(112.))
                                .h(px(64.))
                                .rounded(px(6.))
                                .overflow_hidden()
                                .flex_shrink_0()
                                .child(preview),
                        )
                        .child(div().flex_1().min_w_0().child(filename))
                        .child(order_arrow(position, total, false, order_busy, cx))
                        .child(order_arrow(position, total, true, order_busy, cx)),
                );
            }
            if !draft.order.is_empty() {
                body = body.child(list);
            }
        }

        let enabled = if delete {
            true
        } else if replace {
            draft.main.is_some()
                && draft.acknowledged
                && !draft.saving
                && !draft.loading
                && draft.error.is_none()
                && !draft.needs_reload
        } else {
            draft.order_changed() && !draft.loading && !draft.saving && draft.error.is_none()
        };
        let save_label = if delete {
            if draft.indices.len() == 1 {
                nexa_util::i18n::text("Удалить файл").to_owned()
            } else {
                nexa_util::i18n::text("Удалить файлы: {count}")
                    .replace("{count}", &draft.indices.len().to_string())
            }
        } else if replace {
            if draft.saving {
                nexa_util::i18n::text("Замена…").to_owned()
            } else {
                nexa_util::i18n::text("Заменить файл").to_owned()
            }
        } else if draft.saving {
            nexa_util::i18n::text("Сохранение…").to_owned()
        } else {
            nexa_util::i18n::text("Сохранить порядок").to_owned()
        };
        let panel = div()
            .id("file-operation-panel")
            .track_focus(&draft.focus)
            .occlude()
            .w(px(width))
            .max_h(px(f32::from(window.viewport_size().height) - 48.))
            .flex()
            .flex_col()
            .when(delete, |panel| panel.px(px(20.)).pt(px(6.)).pb(px(20.)))
            .rounded(px(12.))
            .border_1()
            .border_color(paint(LINE))
            .bg(paint(SURFACE))
            .when(delete, |panel| {
                panel.bg(gpui::linear_gradient(
                    130.,
                    gpui::linear_color_stop(paint(Role::SurfaceRaised), 0.),
                    gpui::linear_color_stop(paint(SURFACE), 1.),
                ))
            })
            .shadow(vec![gpui::BoxShadow {
                color: tint(Role::Shadow, 0x66).into(),
                offset: gpui::point(px(0.), px(24.)),
                blur_radius: px(80.),
                spread_radius: px(0.),
            }])
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "up" | "down") {
                    let d = this.file_operation.as_ref().unwrap();
                    if d.suggestions_open {
                        let count = super::super::search_suggestions::matches(
                            &d.query.read(cx).value(),
                            &d.catalog.records,
                        )
                        .len();
                        let active = super::super::search_suggestions::next_index(
                            d.suggestion_active,
                            count,
                            event.keystroke.key == "down",
                        );
                        this.file_operation.as_mut().unwrap().suggestion_active = active;
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                }
                if event.keystroke.key == "escape" {
                    if this
                        .file_operation
                        .as_ref()
                        .is_some_and(|d| d.suggestions_open)
                    {
                        this.file_operation.as_mut().unwrap().suggestions_open = false;
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    this.close_file_operation(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .flex_shrink_0()
                    .p(px(if delete { 10. } else { 16. }))
                    .when(!delete, |h| h.py(px(9.)))
                    .when(delete, |header| {
                        header.px(px(0.)).child(
                            div()
                                .size(px(40.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .border_1()
                                .border_color(paint(Role::DangerLine))
                                .rounded(px(10.))
                                .bg(tint(Role::DangerBg, 0x54))
                                .text_color(paint(Role::Danger))
                                .child(icon("trash").size(px(22.))),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(title),
                    )
                    .child(
                        operation_button("operation-close", "")
                            .w(px(30.))
                            .px(px(0.))
                            .child(icon("close").size(px(18.)))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_file_operation(window, cx)
                            })),
                    ),
            )
            .child(body)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(10.))
                    .flex_shrink_0()
                    .when(delete, |footer| footer.pt(px(23.)))
                    .when(!delete, |footer| footer.py(px(16.)).px(px(18.)))
                    .when(replace, |footer| {
                        footer.border_t_1().border_color(paint(LINE))
                    })
                    .when(!delete && !replace, |footer| {
                        footer.child(div().flex_1().text_color(paint(MUTED)).child(
                            if nexa_util::i18n::english() {
                                format!(
                                    "{} files{}",
                                    draft.order.len(),
                                    if draft.order_changed() {
                                        nexa_util::i18n::text(" · Порядок изменён")
                                    } else {
                                        ""
                                    },
                                )
                            } else {
                                format!(
                                    "{} файлов{}",
                                    draft.order.len(),
                                    if draft.order_changed() {
                                        nexa_util::i18n::text(" · Порядок изменён")
                                    } else {
                                        ""
                                    },
                                )
                            },
                        ))
                    })
                    .child(
                        operation_button("operation-cancel", nexa_util::i18n::text("Отмена"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_file_operation(window, cx)
                            })),
                    )
                    .child(
                        operation_button("operation-save", "")
                            .gap(px(8.))
                            .when(delete, |view| view.child(icon("trash").size(px(15.))))
                            .child(save_label)
                            .min_w(px(128.))
                            .bg(motion::Surface::gradient(
                                120.,
                                paint(if delete {
                                    Role::DangerFill
                                } else {
                                    Role::AccentFill
                                }),
                                paint(if delete {
                                    Role::DangerEnd
                                } else {
                                    Role::AccentEnd
                                }),
                            ))
                            .text_color(paint(Role::OnAccent))
                            .opacity(if enabled { 1. } else { 0.35 })
                            .when(enabled, |view| {
                                view.hover_colors(
                                    Some(
                                        paint(if delete {
                                            Role::DangerHover
                                        } else {
                                            Role::AccentHover
                                        })
                                        .into(),
                                    ),
                                    None,
                                    None,
                                )
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if enabled {
                                    this.save_file_operation(window, cx);
                                }
                            })),
                    ),
            );

        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(tint(Role::Backdrop, 0xab))
            .text_color(paint(TEXT))
            .text_size(px(12.))
            .line_height(px(19.2))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_file_operation(window, cx)),
            )
            .when_some(draft.backdrop.clone(), |d, image| {
                d.child(super::super::modal_backdrop::layer(image))
            })
            .child(panel)
    }

    /// The card thumbnail of a listed file. Demo records are plain images.
    fn replacement_preview(
        &self,
        entry: &nexa_catalog::catalog::Entry,
    ) -> Option<gpui::ImageSource> {
        if !self.show_previews {
            return None;
        }
        if entry.demo {
            return Some(entry.path.clone().into());
        }

        self.thumbnails
            .image(&entry.path)
            .map(gpui::ImageSource::Render)
    }

    fn operation_file_row(&self, index: usize) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .p(px(9.))
            .border_1()
            .border_color(paint(LINE))
            .rounded(px(8.))
            .bg(paint(Role::SurfaceAlt))
            .child(
                div()
                    .w(px(96.))
                    .h(px(64.))
                    .flex_shrink_0()
                    .relative()
                    .child(self.picture_fitted(index, true))
                    .child(file_type_badge(&self.entries[index])),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.entries[index].details.filename.clone()),
            )
    }
}

fn order_arrow(
    position: usize,
    total: usize,
    down: bool,
    busy: bool,
    cx: &mut Context<Gallery>,
) -> impl IntoElement {
    let enabled = !busy
        && if down {
            position + 1 < total
        } else {
            position > 0
        };
    operation_button(
        (if down { "order-down" } else { "order-up" }, position),
        if down { "↓" } else { "↑" },
    )
    .opacity(if enabled { 1. } else { 0.35 })
    .on_click(cx.listener(move |this, _, _, cx| {
        if enabled {
            let d = this.file_operation.as_mut().unwrap();
            super::move_order(
                &mut d.order,
                position,
                if down { position + 1 } else { position - 1 },
            );
            cx.notify();
        }
    }))
}

fn version_panel(
    title: &str,
    entry: &nexa_catalog::catalog::Entry,
    preview: Option<gpui::ImageSource>,
    main: bool,
    cx: &mut Context<Gallery>,
) -> Div {
    div()
        .p(px(14.))
        .border_1()
        .border_color(paint(LINE))
        .rounded(px(8.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .text_color(paint(ACCENT))
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::BOLD)
                .child(title.to_owned()),
        )
        .child(
            replacement_file(entry, preview).child(
                operation_button(
                    if main {
                        "preview-main-version"
                    } else {
                        "preview-new-version"
                    },
                    "",
                )
                .child(icon("arrow").size(px(14.)))
                .child(nexa_util::i18n::text("Открыть файл"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.preview_replacement(main, window, cx)
                })),
            ),
        )
}

fn replacement_file(
    entry: &nexa_catalog::catalog::Entry,
    preview: Option<gpui::ImageSource>,
) -> Div {
    let resolution = entry
        .details
        .resolution
        .map(|(w, h)| format!("{w} × {h}"))
        .unwrap_or_else(|| nexa_util::i18n::text("Разрешение недоступно").into());
    let size = entry
        .details
        .size
        .map(|bytes| format!("{:.2} MB", bytes as f64 / 1024. / 1024.))
        .unwrap_or_else(|| nexa_util::i18n::text("Размер недоступен").into());
    let mut description = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .font_weight(gpui::FontWeight::BOLD)
                .text_size(px(13.))
                .child(entry.details.filename.clone()),
        );
    if let Some(artist) = &entry.details.artist {
        description = description.child(div().text_color(paint(MUTED)).child(artist.clone()));
    }
    let technical = format!(
        "{resolution} · {size} · {}{}",
        entry.extension,
        if entry.video {
            format!(
                " · {}",
                entry
                    .duration
                    .as_deref()
                    .unwrap_or(nexa_util::i18n::text("Длительность недоступна"))
            )
        } else {
            String::new()
        }
    );
    description = description.child(div().text_color(paint(MUTED)).child(technical));

    div()
        .flex()
        .items_center()
        .min_w_0()
        .gap(px(12.))
        .child(
            div()
                .w(px(112.))
                .h(px(72.))
                .flex_shrink_0()
                .rounded(px(6.))
                .overflow_hidden()
                .relative()
                .bg(paint(Role::SurfaceAlt))
                .when_some(preview, |d, preview| {
                    d.child(
                        gpui::img(preview)
                            .size_full()
                            .object_fit(gpui::ObjectFit::Contain),
                    )
                })
                .child(file_type_badge(entry)),
        )
        .child(description)
}

fn file_type_badge(entry: &nexa_catalog::catalog::Entry) -> Div {
    extension_badge(&entry.extension)
}

fn extension_badge(extension: &str) -> Div {
    div()
        .absolute()
        .top(px(5.))
        .left(px(5.))
        .px(px(4.))
        .py(px(2.))
        .rounded(px(4.))
        .bg(tint(Role::Backdrop, 0xcc))
        .text_color(paint(Role::OnAccent))
        .text_size(px(nexa_appearance::text::CAPTION))
        .line_height(px(14.))
        .child(extension.to_uppercase())
}
