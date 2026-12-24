//! Delete, replacement and file-order dialogs.

use gpui::{Context, Div, Stateful, Window, div, prelude::*, px, relative};
use gpui_component::input::{Backspace, Input};
use nexa_appearance::{Role, paint, text, tint};

use super::{Action, Choice, Gallery};
use crate::reported_input::ReportedValue;
use crate::{
    ACCENT, LINE, MUTED, TEXT, controls,
    details::{format_size, technical_facts},
    motion,
    shell::icon,
};

fn operation_button(id: impl Into<gpui::ElementId>, label: &str) -> motion::MotionDiv {
    controls::button(id, label)
}

/// Button with a leading glyph.
fn icon_label(id: &'static str, name: &'static str, label: String) -> motion::MotionDiv {
    controls::button(id, "")
        .child(icon(name).size(px(16.0)))
        .child(label)
}

fn translated(label: &str) -> String {
    nexa_util::i18n::text(label).to_owned()
}

impl Gallery {
    pub(crate) fn file_operation_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let draft = self.file_operation.as_ref().unwrap();
        let (preferred, content) = match draft.action {
            Action::Delete => (460.0, self.delete_content(cx)),
            Action::Replace if draft.main.is_some() => (760.0, self.replacement_confirmation(cx)),
            Action::Replace => (920.0, self.replacement_search(cx)),
            Action::OrderByDate => (720.0, self.date_order_content(cx)),
            _ => (720.0, self.order_content(cx)),
        };
        let viewport = window.viewport_size();
        let width = (f32::from(viewport.width) - 48.0).min(preferred);

        let panel = controls::dialog()
            .id("file-operation-panel")
            .track_focus(&draft.focus)
            .w(px(width))
            .max_h(px(f32::from(viewport.height) - 48.0))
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
            .children(content);

        let layer = div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(tint(Role::Backdrop, 0xad))
            .text_color(paint(TEXT))
            .text_size(px(text::SMALL))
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
                    // The comparison dims its picture once more; keep that
                    // shade, so taking the picture over does not brighten it.
                    .when(draft.inherited_backdrop, |d| {
                        d.child(div().absolute().inset_0().bg(tint(Role::Backdrop, 0xad)))
                    })
            })
            .child(motion::rise_in(panel, "file-operation-window", self.exit));

        // Fading in would show the bare window for a moment between the two
        // dialogs; leaving still fades.
        if draft.inherited_backdrop && self.exit == 0.0 {
            return layer.into_any_element();
        }

        motion::dim_in(layer, "file-operation-dim", self.exit)
    }

    fn delete_content(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let draft = self.file_operation.as_ref().unwrap();
        let count = draft.indices.len();
        let (title, label) = if count == 1 {
            (translated("Удалить файл?"), translated("Удалить файл"))
        } else {
            (
                translated("Удалить файлы: {count}?").replace("{count}", &count.to_string()),
                translated("Удалить файлы: {count}").replace("{count}", &count.to_string()),
            )
        };

        let files = draft.indices.iter().take(5).map(|&index| {
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(56.0))
                        .h(px(36.0))
                        .flex_shrink_0()
                        .rounded(px(nexa_appearance::radius::SM))
                        .overflow_hidden()
                        .child(self.picture_fitted(index, true)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(self.entries[index].details.filename.clone()),
                )
        });

        let body = div()
            .id("file-operation-body")
            .min_h_0()
            .overflow_y_scroll()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(text::TITLE))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(close_button(cx)),
            )
            .child(div().flex().flex_col().gap(px(8.0)).children(files))
            .when(count > 5, |body| {
                body.child(
                    div().text_color(paint(MUTED)).child(
                        translated("И ещё файлов: {count}.")
                            .replace("{count}", &(count - 5).to_string()),
                    ),
                )
            })
            .child(div().text_color(paint(MUTED)).child(translated(
                "Если возможно, файлы будут перемещены в корзину. Windows запросит подтверждение перед безвозвратным удалением.",
            )))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(cancel_button(cx))
                    .child(
                        icon_label("operation-save", "trash-2", label)
                            .border_color(paint(Role::Danger))
                            .bg(nexa_appearance::clear())
                            .text_color(paint(Role::Danger))
                            .hover_colors(Some(tint(Role::DangerBg, 0x54).into()), None, None)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_file_operation(window, cx);
                            })),
                    ),
            );

        vec![body.into_any_element()]
    }

    fn replacement_search(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let draft = self.file_operation.as_ref().unwrap();
        let video = draft
            .source
            .as_ref()
            .is_some_and(|source| source.entry.video);

        let left = draft.source.as_ref().map(|source| {
            let entry = &source.entry;

            div()
                .id("replacement-source")
                .w(px(280.0))
                .max_w(relative(0.34))
                .flex_shrink_0()
                .overflow_y_scroll()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .border_r_1()
                .border_color(paint(LINE))
                .child(div().flex().child(side_chip("inbox", "Новый файл")))
                .child(self.version_picture("preview-new-version", entry, false, 158.0, cx))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(entry.details.filename.clone()),
                )
                .children(technical_facts(entry).into_iter().map(|(label, value)| {
                    div()
                        .flex()
                        .gap(px(8.0))
                        .text_size(px(text::CAPTION))
                        .line_height(px(16.0))
                        .child(
                            div()
                                .w(px(96.0))
                                .flex_shrink_0()
                                .text_color(paint(MUTED))
                                .child(translated(label)),
                        )
                        .child(div().min_w_0().child(value))
                }))
        });

        let found = format!(
            "{}{}",
            draft.candidates.len(),
            if draft.more { "+" } else { "" }
        );
        let found = translated(if video {
            "Найдено {count} · показаны только видео из библиотеки"
        } else {
            "Найдено {count} · показаны только изображения из библиотеки"
        })
        .replace("{count}", &found);

        let mut right = div()
            .id("file-operation-body")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.replacement_search_box(cx))
            .child(
                div()
                    .text_size(px(text::CAPTION))
                    .text_color(paint(MUTED))
                    .child(found),
            );

        for (position, choice) in draft.candidates.iter().enumerate() {
            right = right.child(self.replacement_candidate(position, choice, cx));
        }
        if draft.loading {
            right = right.child(
                div()
                    .text_color(paint(MUTED))
                    .child(translated("Загрузка…")),
            );
        } else if draft.candidates.is_empty() && draft.error.is_none() {
            right = right.child(
                div()
                    .text_color(paint(MUTED))
                    .child(translated("В библиотеке нет подходящих файлов.")),
            );
        }
        if let Some(error) = draft.error.as_ref() {
            right = right
                .child(div().text_color(paint(Role::Danger)).child(error.clone()))
                .child(reload_button(cx));
        }
        if draft.more {
            right = right.child(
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

        let ready = draft.picked.is_some() && !draft.loading;
        let next = controls::primary(
            controls::button("replacement-continue", "")
                .child(translated("Продолжить"))
                .child(icon("arrow-right").size(px(16.0))),
        )
        .opacity(if ready { 1.0 } else { 0.35 })
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(draft) = this.file_operation.as_mut().filter(|_| ready) {
                draft.main = draft.picked.clone();
                this.request_replacement_previews();
                cx.notify();
            }
        }));

        vec![
            dialog_head(
                "Что заменить в библиотеке?",
                "Выберите файл, вместо которого встанет новый",
                cx,
            )
            .into_any_element(),
            div()
                .flex()
                .min_h_0()
                .h(px(520.0))
                .children(left)
                .child(right)
                .into_any_element(),
            dialog_footer()
                .child(div().flex_1())
                .child(cancel_button(cx))
                .child(next)
                .into_any_element(),
        ]
    }

    /// Search field of the replacement dialog: applied terms stay as chips.
    fn replacement_search_box(&self, cx: &mut Context<Self>) -> Div {
        let draft = self.file_operation.as_ref().unwrap();
        let chips = super::super::search_suggestions::terms(&draft.applied_query)
            .map(str::to_owned)
            .enumerate()
            .map(|(position, term)| {
                controls::chip(("replacement-term", position), true)
                    .child(term)
                    .child(icon("close").size(px(12.0)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_replacement_term(position, cx);
                    }))
            })
            .collect::<Vec<_>>();
        let count = chips.len();

        let field = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .min_h(px(38.0))
            .px(px(10.0))
            .rounded(px(nexa_appearance::radius::MD))
            .border_1()
            .border_color(paint(Role::LineStrong))
            .bg(paint(Role::SurfaceAlt))
            .capture_action(cx.listener(move |this, _: &Backspace, _, cx| {
                let empty = this
                    .file_operation
                    .as_ref()
                    .is_some_and(|d| d.query.read(cx).value().is_empty());
                if empty && count > 0 {
                    this.remove_replacement_term(count - 1, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                icon("search")
                    .size(px(16.0))
                    .flex_shrink_0()
                    .text_color(paint(MUTED)),
            )
            .children(chips)
            .child(
                Input::new(&draft.query)
                    .appearance(false)
                    .h(px(34.0))
                    .flex_1()
                    .min_w(px(120.0))
                    .px(px(0.0))
                    .py(px(0.0))
                    .text_size(px(text::SMALL)),
            );
        let mut search = div().relative().child(field);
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
                let name = super::super::search_suggestions::label(record);
                let label = name.clone();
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
                            let typed = super::super::search_suggestions::choose(
                                &d.query.read(cx).value(),
                                &name,
                            );
                            d.query
                                .update(cx, |input, cx| input.set_value_reported("", window, cx));
                            d.applied_query =
                                super::super::search_suggestions::append(&d.applied_query, &typed);
                            d.suggestions_open = false;
                            d.candidate_limit = 100;
                            d.main = None;
                            d.picked = None;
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

        search
    }

    fn remove_replacement_term(&mut self, position: usize, cx: &mut Context<Self>) {
        let Some(draft) = self.file_operation.as_mut() else {
            return;
        };
        if draft.saving {
            return;
        }
        draft.applied_query = super::super::search_suggestions::terms(&draft.applied_query)
            .enumerate()
            .filter(|(index, _)| *index != position)
            .map(|(_, term)| term)
            .collect::<Vec<_>>()
            .join("; ");
        draft.picked = None;
        draft.candidate_limit = 100;
        self.load_replacement_candidates(false, cx);
        cx.notify();
    }

    fn replacement_candidate(
        &self,
        position: usize,
        choice: &Choice,
        cx: &mut Context<Self>,
    ) -> motion::MotionDiv {
        let draft = self.file_operation.as_ref().unwrap();
        let entry = &choice.entry;
        let selected = draft
            .picked
            .as_ref()
            .is_some_and(|picked| picked.entry.path == entry.path);
        let who = [
            entry.details.copyrights.join(", "),
            entry.details.artist.clone().unwrap_or_default(),
            entry.characters.clone(),
        ]
        .into_iter()
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let facts = [
            entry.details.size.map(format_size),
            entry
                .details
                .resolution
                .map(|(width, height)| format!("{width} × {height}")),
            entry.duration.clone(),
            entry.details.codec.clone(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let line = |value: String| {
            div()
                .truncate()
                .text_size(px(text::CAPTION))
                .font_weight(gpui::FontWeight::NORMAL)
                .text_color(paint(MUTED))
                .child(value)
        };
        let choice = choice.clone();

        operation_button(("replacement-candidate", position), "")
            .justify_start()
            .gap(px(12.0))
            .w_full()
            .h_auto()
            .p(px(8.0))
            .bg(if selected {
                paint(Role::AccentSoft)
            } else {
                nexa_appearance::clear()
            })
            .border_color(paint(if selected { ACCENT } else { LINE }))
            .child(
                self.version_frame(&choice.entry)
                    .w(px(96.0))
                    .h(px(60.0))
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().truncate().child(choice.entry.title.clone()))
                    .when(!who.is_empty(), |view| view.child(line(who)))
                    .child(line(facts)),
            )
            .when(selected, |view| {
                view.child(
                    icon("circle-check")
                        .size(px(20.0))
                        .text_color(paint(ACCENT)),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(draft) = this
                    .file_operation
                    .as_mut()
                    .filter(|d| !d.saving && !d.loading)
                {
                    draft.picked = Some(choice.clone());
                    cx.notify();
                }
            }))
    }

    /// Thumbnail box of a replacement file.
    fn version_frame(&self, entry: &nexa_catalog::catalog::Entry) -> Div {
        div()
            .relative()
            .rounded(px(nexa_appearance::radius::MD))
            .overflow_hidden()
            .bg(paint(Role::SurfaceAlt))
            .when(!self.show_previews, |view| {
                view.child(crate::collection::placeholder::fill(
                    &entry.path,
                    entry.video,
                    32.0,
                ))
            })
            .when_some(self.replacement_preview(entry), |view, preview| {
                view.child(
                    gpui::img(preview)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain),
                )
            })
            .child(file_type_badge(entry))
    }

    /// Large thumbnail that opens its file in the viewer.
    fn version_picture(
        &self,
        id: &'static str,
        entry: &nexa_catalog::catalog::Entry,
        main: bool,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.version_frame(entry)
            .id(id)
            .w_full()
            .h(px(height))
            .flex_shrink_0()
            .cursor_pointer()
            .tooltip(|window, cx| {
                gpui_component::tooltip::Tooltip::new(translated("Открыть файл")).build(window, cx)
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.preview_replacement(main, window, cx);
            }))
    }

    fn replacement_confirmation(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let draft = self.file_operation.as_ref().unwrap();
        let (Some(source), Some(main)) = (draft.source.as_ref(), draft.main.as_ref()) else {
            return Vec::new();
        };
        let (current, incoming) = (&main.entry, &source.entry);
        let native = self.native_catalog && incoming.native_id.is_some();

        let side = |picture: Stateful<Div>,
                    entry: &nexa_catalog::catalog::Entry,
                    chip: &'static str,
                    label: &str| {
            div()
                .flex_1()
                .flex_basis(px(0.0))
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(picture)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(side_chip(chip, label))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(entry.details.filename.clone()),
                        ),
                )
        };
        let current_picture =
            self.version_picture("preview-main-version", current, true, 150.0, cx);
        let incoming_picture =
            self.version_picture("preview-new-version", incoming, false, 150.0, cx);
        let sides = div()
            .flex()
            .gap(px(12.0))
            .px(px(24.0))
            .py(px(12.0))
            .child(side(current_picture, current, "folder", "Сейчас"))
            .child(side(incoming_picture, incoming, "inbox", "Станет"));

        let section = |title: &str, note: &str| {
            div()
                .flex()
                .gap(px(8.0))
                .px(px(24.0))
                .pt(px(10.0))
                .pb(px(4.0))
                .border_t_1()
                .border_color(paint(LINE))
                .text_size(px(text::CAPTION))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(paint(ACCENT))
                        .child(translated(title)),
                )
                .child(div().text_color(paint(MUTED)).child(translated(note)))
        };

        let after = technical_facts(incoming);
        let changes = technical_facts(current)
            .into_iter()
            .map(|(label, before)| {
                let value = after
                    .iter()
                    .find(|(name, _)| *name == label)
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default();
                let differs = before != value;
                let cell = || div().flex_1().flex_basis(px(0.0)).min_w_0();

                div()
                    .flex()
                    .gap(px(12.0))
                    .px(px(24.0))
                    .py(px(3.0))
                    .when(differs, |row| {
                        row.bg(paint(Role::AccentSoft))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .when(!differs, |row| row.text_color(paint(MUTED)))
                    .child(cell().flex().justify_end().child(before))
                    .child(
                        div()
                            .w(px(140.0))
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .font_weight(gpui::FontWeight::NORMAL)
                            .text_color(paint(MUTED))
                            .child(translated(label)),
                    )
                    .child(cell().child(value))
            })
            .collect::<Vec<_>>();

        let kept = [
            ("Название", current.title.clone()),
            ("Произведение", current.details.copyrights.join(", ")),
            ("Автор", current.details.artist.clone().unwrap_or_default()),
            ("Персонажи", current.characters.clone()),
            ("Теги", current.tags.join(", ")),
        ]
        .into_iter()
        .map(|(label, value)| {
            let value = if value.is_empty() {
                "—".to_owned()
            } else {
                value
            };

            div()
                .w(relative(0.49))
                .flex()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(104.0))
                        .flex_shrink_0()
                        .text_color(paint(MUTED))
                        .child(translated(label)),
                )
                .child(div().min_w_0().truncate().child(value))
        });

        let warning = if native {
            "Старый файл будет удалён безвозвратно."
        } else {
            "После подтверждения старая версия заменяется в текущей сессии. В изолированном прототипе оригиналы на диске сохраняются; безвозвратное удаление и очистка резервных копий не подключены."
        };
        let warning = div()
            .flex()
            .gap(px(8.0))
            .mx(px(24.0))
            .mb(px(12.0))
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(nexa_appearance::radius::MD))
            .bg(paint(Role::SurfaceAlt))
            .child(
                icon("triangle-alert")
                    .size(px(16.0))
                    .flex_shrink_0()
                    .text_color(paint(Role::Warning)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(translated(warning))
                    .when(draft.has_annotations, |view| {
                        view.child(translated("Существующие аннотации файла из входящих будут отброшены. Аннотации библиотеки имеют приоритет."))
                    }),
            );

        let enabled =
            !draft.saving && !draft.loading && draft.error.is_none() && !draft.needs_reload;
        let label = translated(if draft.saving {
            "Замена…"
        } else {
            "Заменить файл"
        });
        let error = draft.error.clone();

        let body = div()
            .id("file-operation-body")
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(sides)
            .child(section("Изменится", "различия подсвечены"))
            .child(div().pb(px(8.0)).children(changes))
            .child(section(
                "Останется из библиотеки",
                "а также избранное и порядок файлов",
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_y(px(4.0))
                    .px(px(24.0))
                    .pt(px(4.0))
                    .pb(px(12.0))
                    .children(kept),
            )
            .child(warning)
            .when_some(error, |body, error| {
                body.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(8.0))
                        .px(px(24.0))
                        .pb(px(12.0))
                        .child(div().text_color(paint(Role::Danger)).child(error))
                        .child(reload_button(cx)),
                )
            });

        vec![
            dialog_head(
                "Заменить в библиотеке?",
                "Слева текущий файл, справа новый из входящих",
                cx,
            )
            .into_any_element(),
            body.into_any_element(),
            dialog_footer()
                .child(
                    icon_label(
                        "replacement-another",
                        "search",
                        translated("Выбрать другой файл"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(draft) = this
                            .file_operation
                            .as_mut()
                            .filter(|d| !d.saving && !d.loading)
                        {
                            draft.main = None;
                            cx.notify();
                        }
                    })),
                )
                .child(div().flex_1())
                .child(cancel_button(cx))
                .child(
                    controls::primary(icon_label("operation-save", "replace", label))
                        .opacity(if enabled { 1.0 } else { 0.35 })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if enabled {
                                this.save_file_operation(window, cx);
                            }
                        })),
                )
                .into_any_element(),
        ]
    }

    fn order_content(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let draft = self.file_operation.as_ref().unwrap();
        let mut body = div()
            .id("file-operation-body")
            .min_h_0()
            .overflow_y_scroll()
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(14.0));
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
            body = body.child(
                div()
                    .text_color(paint(MUTED))
                    .child(if native_order.is_some() {
                        nexa_util::i18n::text(
                            "Для этого файла нет других файлов в группе для изменения порядка.",
                        )
                    } else {
                        nexa_util::i18n::text(
                            "У файла нет совпадающих файлов для изменения порядка.",
                        )
                    }),
            );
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

        let enabled =
            draft.order_changed() && !draft.loading && !draft.saving && draft.error.is_none();
        let label = translated(if draft.saving {
            "Сохранение…"
        } else {
            "Сохранить порядок"
        });
        let changed = if draft.order_changed() {
            nexa_util::i18n::text(" · Порядок изменён")
        } else {
            ""
        };
        let count = if nexa_util::i18n::english() {
            format!("{} files{changed}", draft.order.len())
        } else {
            format!("{} файлов{changed}", draft.order.len())
        };

        vec![
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .h(px(56.0))
                .pl(px(24.0))
                .pr(px(12.0))
                .gap(px(12.0))
                .border_b_1()
                .border_color(paint(LINE))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(text::TITLE))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(translated("Изменить порядок файлов")),
                )
                .child(controls::key_hint("Esc"))
                .child(close_button(cx))
                .into_any_element(),
            body.into_any_element(),
            dialog_footer()
                .child(div().flex_1().text_color(paint(MUTED)).child(count))
                .child(cancel_button(cx))
                .child(
                    controls::primary(operation_button("operation-save", ""))
                        .child(label)
                        .opacity(if enabled { 1.0 } else { 0.35 })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if enabled {
                                this.save_file_operation(window, cx);
                            }
                        })),
                )
                .into_any_element(),
        ]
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
}

fn dialog_head(title: &str, note: &str, cx: &mut Context<Gallery>) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(12.0))
        .h(px(56.0))
        .pl(px(24.0))
        .pr(px(12.0))
        .border_b_1()
        .border_color(paint(LINE))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(text::TITLE))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(translated(title)),
                )
                .child(
                    div()
                        .text_size(px(text::CAPTION))
                        .line_height(px(16.0))
                        .text_color(paint(MUTED))
                        .child(translated(note)),
                ),
        )
        .child(controls::key_hint("Esc"))
        .child(close_button(cx))
}

pub(super) fn dialog_footer() -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(8.0))
        .h(px(60.0))
        .px(px(24.0))
        .border_t_1()
        .border_color(paint(LINE))
}

pub(super) fn close_button(cx: &mut Context<Gallery>) -> motion::MotionDiv {
    controls::icon_button("operation-close", "close", "Закрыть")
        .on_click(cx.listener(|this, _, window, cx| this.close_file_operation(window, cx)))
}

pub(super) fn cancel_button(cx: &mut Context<Gallery>) -> motion::MotionDiv {
    operation_button("operation-cancel", nexa_util::i18n::text("Отмена"))
        .on_click(cx.listener(|this, _, window, cx| this.close_file_operation(window, cx)))
}

fn reload_button(cx: &mut Context<Gallery>) -> motion::MotionDiv {
    operation_button(
        "replacement-reload",
        nexa_util::i18n::text("Перезагрузить файлы"),
    )
    .on_click(cx.listener(|this, _, _, cx| this.load_replacement_source(cx)))
}

/// Marks which side of a replacement a file is on.
fn side_chip(name: &'static str, label: &str) -> motion::MotionDiv {
    controls::chip(name, true)
        .cursor_default()
        .child(icon(name).size(px(14.0)))
        .child(translated(label))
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

pub(super) fn file_type_badge(entry: &nexa_catalog::catalog::Entry) -> Div {
    extension_badge(&entry.extension)
}

pub(super) fn extension_badge(extension: &str) -> Div {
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
