//! Layout of the single-screen metadata dialog.

use gpui::{Context, Div, Window, div, img, prelude::*, px};
use nexa_appearance::{Role, paint, tint};

use super::{
    ARTIST, CHARACTERS, COPYRIGHTS, Gallery, LINE, MUTED, SURFACE, TAGS, button, heading, input,
    input_surface, metadata, motion, note, row, shell, wizard_glow,
};

impl Gallery {
    pub(crate) fn distribution_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let w = self.distribution.as_ref().expect("open wizard");
        let height = (f32::from(window.viewport_size().height) - 24.).min(820.);
        let width = (f32::from(window.viewport_size().width) - 48.).min(1080.);
        let content = if w.done {
            div()
                .id("wizard-body-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(self.wizard_done())
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(self.wizard_file_panel(width, height, window, cx))
                .child(self.wizard_form(cx))
                .into_any_element()
        };

        let layer = div()
            .absolute()
            .inset_0()
            .bg(tint(Role::Backdrop, 0xad))
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .when_some(w.backdrop.clone(), |d, backdrop| {
                d.child(crate::modal_backdrop::layer(backdrop))
            })
            .child(motion::rise_in(
                div()
                    .w(px(width))
                    .h(px(height))
                    .track_focus(&w.focus)
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        let confirm = event.keystroke.key == "enter"
                            && event.keystroke.modifiers.secondary(cx);
                        if !confirm {
                            return;
                        }

                        cx.stop_propagation();
                        if this.distribution.as_ref().is_some_and(|w| w.done) {
                            this.wizard_next_file(window, cx);
                        } else {
                            this.wizard_submit(window, cx);
                        }
                    }))
                    .relative()
                    .flex()
                    .flex_col()
                    .bg(paint(SURFACE))
                    .child(wizard_glow(width, height))
                    .border_1()
                    .border_color(paint(LINE))
                    .rounded(px(nexa_appearance::radius::LG))
                    .shadow(vec![gpui::BoxShadow {
                        color: tint(Role::Shadow, 0x80).into(),
                        offset: gpui::point(px(0.), px(20.)),
                        blur_radius: px(56.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .overflow_hidden()
                    .child(self.wizard_header(window, cx))
                    .child(content)
                    .when_some(w.error.clone(), |d, error| {
                        d.child(
                            div()
                                .px(px(22.))
                                .py(px(6.))
                                .flex_shrink_0()
                                .text_size(px(12.))
                                .text_color(paint(Role::Danger))
                                .child(error),
                        )
                    })
                    .child(self.wizard_footer(cx)),
                "distribution-window",
                self.exit,
            ))
            .when(w.preset_state.editor.is_some(), |d| {
                d.child(self.preset_manager(window, cx))
            });

        motion::dim_in(layer, "distribution-dim", self.exit)
    }

    fn wizard_header(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let w = self.distribution.as_ref().unwrap();
        let entry = self.wizard_entry(w.health_target, w.queue[w.position]);
        let remaining = w.queue.len() - w.position;
        let title = if w.editing {
            nexa_util::i18n::text("Редактировать метаданные")
        } else {
            nexa_util::i18n::text("Распределить в библиотеку")
        };
        let subtitle = if w.done {
            nexa_util::i18n::text("Обработано файлов: {count} · Осталось: {remaining}")
                .replace("{count}", &w.completed.to_string())
                .replace("{remaining}", &(remaining - w.completed).to_string())
        } else if w.queue.len() == 1 {
            entry.details.filename.clone()
        } else if nexa_util::i18n::english() {
            format!(
                "File {} of {} · {}",
                w.position + 1,
                w.queue.len(),
                entry.details.filename
            )
        } else {
            format!(
                "Файл {} из {} · {}",
                w.position + 1,
                w.queue.len(),
                entry.details.filename
            )
        };

        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(20.))
            .h(px(68.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(paint(LINE))
            .child(
                div()
                    .size(px(36.))
                    .flex_shrink_0()
                    .rounded(px(nexa_appearance::radius::MD))
                    .bg(paint(Role::AccentSoft))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        gpui_component::Icon::default()
                            .path("icons/folder-input.svg")
                            .size(px(20.))
                            .text_color(paint(crate::ACCENT)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        heading(title)
                            .text_size(px(nexa_appearance::text::TITLE))
                            .line_height(px(20.))
                            .truncate(),
                    )
                    .child(note(&subtitle).line_clamp(1).text_ellipsis()),
            )
            .when(!w.done && !w.editing, |header| {
                header.child(self.preset_control(window, cx))
            })
            .child(
                crate::controls::icon_button("wizard-close", "close", "Закрыть")
                    .with_focus(&w.close_focus)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.request_close_distribution(window, cx);
                    })),
            )
    }

    /// The preview, the batch scope and either the file facts or the batch list.
    fn wizard_file_panel(
        &self,
        width: f32,
        height: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let w = self.distribution.as_ref().unwrap();
        let index = w.queue[w.position];
        let entry = self.wizard_entry(w.health_target, index);
        let remaining = w.queue.len() - w.position;
        // A batch also has to show its file list below the preview.
        let reserved = if w.all { 560. } else { 340. };
        let preview_height = (height - reserved).clamp(160., 300.);
        let preview = div()
            .relative()
            .w_full()
            .h(px(preview_height))
            .flex_shrink_0()
            .rounded(px(nexa_appearance::radius::MD))
            .overflow_hidden()
            .bg(paint(Role::SurfaceAlt))
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match self.wizard_preview(w.health_target, index) {
                Some(source) => {
                    d.child(img(source).size_full().object_fit(gpui::ObjectFit::Contain))
                }
                None if !self.show_previews => d.child(crate::collection::placeholder::fill(
                    &entry.path,
                    entry.video,
                    40.0,
                )),
                None => d.child(note(&entry.extension)),
            })
            .when_some(entry.duration.clone(), |d, duration| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(8.))
                        .right(px(8.))
                        .px(px(6.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .bg(tint(Role::MediaScrim, 0xc2))
                        .text_color(paint(Role::OnAccent))
                        .text_size(px(12.))
                        .child(duration),
                )
            });
        let open = button("wizard-open", "")
            .flex_shrink_0()
            .child(shell::icon("external-link").size(px(16.)))
            .child(nexa_util::i18n::text("Открыть файл"))
            .on_click(cx.listener(|this, _, window, cx| {
                let w = this.distribution.as_ref().unwrap();
                let index = w.queue[w.position];
                if w.health_target {
                    this.open_health_preview(window, cx);
                    return;
                }
                this.selected = Some(index);
                this.open_viewer(window, cx);
            }));

        let unavailable = || nexa_util::i18n::text("Недоступно").to_string();
        let mut facts = vec![
            entry.extension.clone(),
            entry
                .details
                .size
                .map(crate::details::format_size)
                .unwrap_or_else(unavailable),
            entry
                .details
                .resolution
                .map(|(x, y)| format!("{x} × {y}"))
                .unwrap_or_else(unavailable),
        ];
        if let Some(fps) = entry.details.fps.filter(|_| entry.video) {
            facts.push(format!("{fps} FPS"));
        }

        div()
            .id("wizard-file-panel")
            .w(px((width * 0.42).clamp(260., 440.)))
            .flex_shrink_0()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(16.))
            .border_r_1()
            .border_color(paint(LINE))
            .flex()
            .flex_col()
            .gap(px(12.))
            .when(remaining > 1, |d| d.child(self.wizard_scope(window, cx)))
            .child(preview)
            .child(div().flex().flex_shrink_0().child(open))
            .map(|d| {
                if w.all {
                    d.child(
                        note(nexa_util::i18n::text(
                            "Одинаковые метаданные и название видео будут применены ко всем перечисленным файлам.",
                        ))
                        .flex_shrink_0(),
                    )
                    .child(self.wizard_batch_files(cx))
                } else {
                    d.child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(nexa_appearance::text::SMALL))
                            .text_color(paint(MUTED))
                            .child(facts.join(" · ")),
                    )
                }
            })
    }

    /// Every metadata field of the current scope.
    fn wizard_form(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let w = self.distribution.as_ref().unwrap();
        let needs_title = self.wizard_needs_title();
        let artist_missing = w.attempted && w.artist.read(cx).value().trim().is_empty();
        let title_missing = w.attempted && w.title.read(cx).value().trim().is_empty();
        let required = |label: &str, missing: bool| {
            div()
                .flex()
                .justify_between()
                .child(note(&format!("{label} *")))
                .when(missing, |d| {
                    d.child(
                        note(nexa_util::i18n::text("Обязательное поле"))
                            .text_color(paint(Role::Danger)),
                    )
                })
        };
        let group = || div().flex().flex_col().gap(px(6.)).flex_shrink_0();
        let target = self.wizard_target_preview(cx);

        let mut form = div()
            .id("wizard-form")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                group()
                    .child(required(nexa_util::i18n::text("Автор"), artist_missing))
                    .child(self.wizard_input(ARTIST, cx)),
            );

        if needs_title {
            form = form.child(
                group()
                    .child(required(
                        nexa_util::i18n::text("Название видео"),
                        title_missing,
                    ))
                    .child(
                        input_surface("wizard-title-input", &w.title, cx)
                            .bg(paint(SURFACE))
                            .child(input(&w.title).flex_1()),
                    ),
            );
        }

        for (field, label) in [
            (COPYRIGHTS, "Произведения"),
            (CHARACTERS, "Персонажи"),
            (TAGS, "Теги"),
        ] {
            let mut chips = div().flex().flex_wrap().gap(px(8.));
            for (index, value) in w.values[field].iter().enumerate() {
                chips = chips.child(
                    crate::controls::chip(("wizard-chip", field * 1000 + index), true)
                        .child(value.clone())
                        .child(shell::icon("close").size(px(12.)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let w = this.distribution.as_mut().unwrap();
                            w.values[field].remove(index);
                            if field == COPYRIGHTS {
                                metadata::prune_characters(&mut w.values);
                                w.assignment = None;
                            }
                            cx.notify();
                        })),
                );
            }

            form = form.child(
                group()
                    .child(note(nexa_util::i18n::text(label)))
                    .when(!w.values[field].is_empty(), |d| d.child(chips))
                    .child(self.wizard_input(field, cx)),
            );
        }

        form.when_some(target, |form, target| {
            form.child(
                div()
                    .flex_shrink_0()
                    .px(px(12.))
                    .py(px(10.))
                    .rounded(px(nexa_appearance::radius::MD))
                    .bg(paint(Role::SurfaceAlt))
                    .child(note(nexa_util::i18n::text("Файл будет перемещён в")))
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .line_height(px(18.))
                            .whitespace_normal()
                            .child(target),
                    ),
            )
        })
    }

    /// Where the file would be stored when the library structure follows the
    /// entered values.
    fn wizard_target_preview(&self, cx: &Context<Self>) -> Option<String> {
        let w = self.distribution.as_ref()?;
        let config = self.settings.store.config();
        if !config.sync_structure || w.done || w.health_target || w.all {
            return None;
        }

        let entry = self.wizard_entry(w.health_target, w.queue[w.position]);
        let artist = w.artist.read(cx).value().trim().to_owned();
        if artist.is_empty() {
            return None;
        }
        let mut characters: Vec<String> = w.values[CHARACTERS]
            .iter()
            .map(|value| {
                metadata::character_parts(value, &w.values[COPYRIGHTS])
                    .map_or(value.as_str(), |(name, _)| name)
                    .to_owned()
            })
            .collect();
        characters.sort_by_cached_key(|name| nexa_util::naming::name_key(name));
        let copyright = w.values[COPYRIGHTS]
            .iter()
            .min_by_key(|name| nexa_util::naming::name_key(name))
            .map(String::as_str);
        let title = w.title.read(cx).value();
        let naming = nexa_library::disk_sync::Naming {
            video: entry.video,
            characters: &characters,
            copyright,
            artist: &artist,
            title: Some(title.as_ref()),
            fallback: std::path::Path::new(&entry.details.filename)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default(),
            extension: &entry.extension,
        };

        nexa_library::disk_sync::preview_target(config, &naming)
    }

    fn wizard_done(&self) -> Div {
        let w = self.distribution.as_ref().unwrap();
        let remaining = w.queue.len() - w.position;
        let persisted = self.native_catalog && !w.health_target;
        let mut rows = vec![
            row(
                nexa_util::i18n::text("Действие"),
                if w.editing {
                    nexa_util::i18n::text("Метаданные обновлены")
                } else {
                    nexa_util::i18n::text("Распределение завершено")
                }
                .into(),
            ),
            row(nexa_util::i18n::text("Файлы"), w.completed.to_string()),
            row(
                nexa_util::i18n::text("Очередь"),
                if nexa_util::i18n::english() {
                    format!("{} remaining", remaining - w.completed)
                } else {
                    format!("{} осталось", remaining - w.completed)
                },
            ),
        ];
        if remaining > w.completed {
            rows.push(row(
                nexa_util::i18n::text("Следующий файл"),
                self.entries[w.queue[w.position + w.completed]]
                    .details
                    .filename
                    .clone(),
            ));
            rows.push(row(
                nexa_util::i18n::text("Введённые сведения"),
                if w.editing {
                    nexa_util::i18n::text("Загрузить метаданные следующего файла")
                } else if w.retain {
                    nexa_util::i18n::text("Сохранить для следующего файла")
                } else {
                    nexa_util::i18n::text("Очистить для следующего файла")
                }
                .into(),
            ));
        }
        // The panel border closes the table; the last row needs no divider.
        if let Some(last) = rows.pop() {
            rows.push(last.border_b_0());
        }
        let summary = div()
            .w_full()
            .max_w(px(620.))
            .mt(px(24.))
            .px(px(14.))
            .py_2()
            .rounded_lg()
            .border_1()
            .border_color(paint(LINE))
            .bg(paint(SURFACE))
            .children(rows);

        div()
            .w_full()
            .p(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .relative()
                    .w(px(160.))
                    .h(px(120.))
                    .mb_3()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(paint(crate::ACCENT))
                    .child(shell::icon("folder").size(px(92.)))
                    .child(
                        div()
                            .absolute()
                            .top(px(48.))
                            .left(px(63.))
                            .size(px(38.))
                            .rounded_full()
                            .border_1()
                            .border_color(paint(Role::TextAccent))
                            .bg(paint(Role::AccentFill))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(paint(Role::OnAccent))
                            .child(shell::icon("check").size(px(28.))),
                    ),
            )
            .child(
                heading(nexa_util::i18n::text("Готово!"))
                    .text_size(px(22.))
                    .line_height(px(27.))
                    .mb_2(),
            )
            .child(note(&{
                let template = match (w.completed == 1, persisted, w.editing) {
                    (true, true, true) => "Файл обновлён в Nexa.",
                    (true, true, false) => "Файл распределён в библиотеку.",
                    (true, false, true) => "Файл обновлён на время демосеанса.",
                    (true, false, false) => "Файл распределён на время демосеанса.",
                    (false, true, true) => "Файлы ({count}) обновлены в Nexa.",
                    (false, true, false) => "Файлы ({count}) распределены в библиотеку.",
                    (false, false, true) => "Файлы ({count}) обновлены на время демосеанса.",
                    (false, false, false) => "Файлы ({count}) распределены на время демосеанса.",
                };
                nexa_util::i18n::text(template).replace("{count}", &w.completed.to_string())
            }))
            .child(summary)
    }

    fn wizard_footer(&self, cx: &mut Context<Self>) -> Div {
        let w = self.distribution.as_ref().unwrap();
        let remaining = w.queue.len() - w.position;
        let footer = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(20.))
            .h(px(64.))
            .flex_shrink_0()
            .border_t_1()
            .border_color(paint(LINE));

        if w.confirm_discard {
            return footer
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.))
                        .child(nexa_util::i18n::text(
                            "Закрыть без сохранения введённых сведений?",
                        )),
                )
                .child(
                    button(
                        "wizard-discard",
                        nexa_util::i18n::text("Закрыть без сохранения"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        tracing::info!(operation = "distribution", "Unsaved input discarded");
                        this.close_distribution(window, cx);
                        cx.notify();
                    })),
                )
                .child(
                    button(
                        "wizard-keep",
                        nexa_util::i18n::text("Продолжить редактирование"),
                    )
                    .with_focus(&w.next_focus)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.distribution.as_mut().unwrap().confirm_discard = false;
                        this.wizard_focus_field(ARTIST, window, cx);
                        cx.notify();
                    })),
                );
        }

        let show_retain = w.queue.len() > 1 && !w.done && !w.editing;
        let retain = motion::button("wizard-retain")
            .keyboard_focus(true)
            .quiet_focus()
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_3()
            .child(crate::filters::Switch { active: w.retain })
            .child(
                div()
                    .text_color(paint(MUTED))
                    .child(nexa_util::i18n::text("Сохранять сведения между файлами")),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let w = this.distribution.as_mut().unwrap();
                w.retain = !w.retain;
                cx.notify();
            }));
        let all_label = if nexa_util::i18n::english() {
            format!("Distribute all ({remaining})")
        } else {
            format!("Распределить все ({remaining})")
        };
        let primary_label = if w.saving {
            nexa_util::i18n::text("Сохранение…")
        } else if w.done {
            if remaining > w.completed {
                nexa_util::i18n::text("Следующий файл")
            } else {
                nexa_util::i18n::text("Готово")
            }
        } else if w.all {
            &all_label
        } else if w.editing {
            nexa_util::i18n::text("Сохранить изменения")
        } else {
            nexa_util::i18n::text("Распределить файл")
        };
        let no_artist = w.artist.read(cx).value().trim().is_empty();

        footer
            .when(show_retain, |d| d.child(retain))
            .child(div().flex_1())
            .when(!w.done, |d| {
                d.child(crate::controls::key_hint("Ctrl Enter"))
            })
            .when(!w.done && !w.editing, |d| {
                d.child(
                    button("wizard-save-preset", "")
                        .with_focus(&w.save_preset_focus.clone().tab_stop(!no_artist))
                        .child(shell::icon("plus").size(px(16.)))
                        .child(nexa_util::i18n::text("Сохранить как пресет…"))
                        .when(no_artist, |d| {
                            d.opacity(0.35)
                                .cursor_default()
                                .hover_colors(None, None, None)
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            let w = this.distribution.as_ref().unwrap();
                            if w.artist.read(cx).value().trim().is_empty() {
                                return;
                            }
                            this.open_preset_manager(true, window, cx);
                        })),
                )
            })
            .when(!w.done || remaining > w.completed, |d| {
                d.child(
                    button(
                        "wizard-cancel",
                        if w.done {
                            nexa_util::i18n::text("Закрыть")
                        } else {
                            nexa_util::i18n::text("Отмена")
                        },
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.request_close_distribution(window, cx);
                    })),
                )
            })
            .child(
                crate::controls::primary(button("wizard-next", primary_label))
                    .with_focus(&w.next_focus)
                    .when(w.saving, |d| {
                        d.opacity(0.6)
                            .cursor_default()
                            .hover_colors(None, None, None)
                    })
                    .when(!w.done || remaining > w.completed, |d| {
                        d.child(if w.done {
                            shell::icon("arrow").size(px(16.))
                        } else {
                            shell::icon("check").size(px(16.))
                        })
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        let w = this.distribution.as_ref().unwrap();
                        if w.saving {
                            return;
                        }
                        if w.done {
                            this.wizard_next_file(window, cx);
                        } else {
                            this.wizard_submit(window, cx);
                        }
                    })),
            )
    }
}
