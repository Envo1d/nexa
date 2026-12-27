use gpui::{Context, Div, Focusable, FontWeight, MouseButton, Window, div, prelude::*, px};
use gpui_component::input::Input;
use nexa_appearance::{Role, paint};

use super::{Gallery, Panel, presentation::sized_icon_button};
use crate::reported_input::ReportedValue;
use crate::{LINE, MUTED, TEXT, shell::icon};

impl Gallery {
    fn viewer_tags_panel(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let entry = &self.entries[index];
        let tags = div()
            .flex()
            .flex_wrap()
            .gap(px(8.0))
            .when(entry.tags.is_empty(), |view| {
                view.child(
                    div()
                        .text_color(paint(MUTED))
                        .child(nexa_util::i18n::text("Без тегов")),
                )
            })
            .children(entry.tags.iter().enumerate().map(|(tag_index, tag)| {
                crate::motion::button(("viewer-tag", tag_index))
                    .keyboard_focus(true)
                    .px(px(7.0))
                    .py(px(3.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(12.0))
                    .bg(paint(Role::AccentSoft))
                    .text_color(paint(Role::TextAccent))
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .line_height(px(14.0))
                    .cursor_pointer()
                    .child(tag.clone())
                    .child(icon("close").size(px(12.0)))
                    .when(self.viewer_state.saving, |view| {
                        view.opacity(0.35).cursor_default()
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let mut tags = this.entries[index].tags.clone();
                        if tag_index < tags.len() {
                            tags.remove(tag_index);
                            this.save_viewer_annotations(index, None, Some(tags), window, cx);
                        }
                    }))
            }));
        let has_options = self
            .known_metadata()
            .tags
            .iter()
            .any(|tag| !entry.tags.contains(tag));
        let input = Input::new(&self.viewer_state.tag_input)
            .appearance(false)
            .h(px(38.0))
            .px(px(12.0))
            .py_0()
            .text_size(px(12.0))
            .when(has_options, |input| {
                input.prefix(icon("search").size(px(15.0)).text_color(paint(MUTED)))
            });
        let field = div()
            .id("viewer-tag-field")
            .relative()
            .track_focus(&self.viewer_state.tag_input.focus_handle(cx))
            .flex_1()
            .min_w_0()
            .rounded(px(8.0))
            .border_1()
            .border_color(paint(LINE))
            .bg(paint(Role::SurfaceAlt))
            .focus(|style| style.border_color(paint(crate::ACCENT)))
            .child(input)
            .child({
                let gallery = cx.weak_entity();
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, (), _, cx| {
                        let _ = gallery.update(cx, |this, _| this.viewer_state.tag_bounds = bounds);
                    },
                )
                .absolute()
                .size_full()
            });
        let can_add = !self
            .viewer_state
            .tag_input
            .read(cx)
            .value()
            .trim()
            .is_empty();
        let add_button = sized_icon_button("viewer-tag-add", "plus", false, 18.0)
            .w(px(38.0))
            .h(px(40.0))
            .border_1()
            .border_color(paint(LINE))
            .bg(paint(Role::SurfaceRaised))
            .when(!can_add || self.viewer_state.saving, |view| {
                view.opacity(0.4).cursor_default().keyboard_focus(false)
            })
            .on_click(cx.listener(|this, _, window, cx| this.add_viewer_tag(window, cx)));
        let form = div()
            .mt(px(18.0))
            .flex()
            .gap(px(8.0))
            .child(field)
            .child(add_button);

        div()
            .flex()
            .flex_col()
            .child(tags)
            .child(form)
            .when(self.viewer_state.saving, |view| {
                view.child(div().mt(px(12.0)).child(nexa_util::i18n::text("Сохранение…")))
            })
            .when_some(self.viewer_state.save_error.clone(), |view, error| {
                view.child(
                    div()
                        .mt(px(7.0))
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .text_color(paint(Role::Danger))
                        .child(error),
                )
            })
            .child(note(nexa_util::i18n::text(if self.native_catalog {
                "Теги и избранное сохраняются сразу."
            } else {
                "В демо изменения сохраняются только на время сеанса. Фото отображаются из демонстрационных превью."
            })))
    }

    pub(super) fn viewer_tag_matches(&self, cx: &Context<Self>) -> Vec<String> {
        let query = self.viewer_state.tag_input.read(cx).value();
        let Some(index) = self.selected.filter(|_| !query.trim().is_empty()) else {
            return Vec::new();
        };

        crate::metadata_options::name_options(
            &self.known_metadata().tags,
            &self.entries[index].tags,
            query.trim(),
            30,
        )
    }

    pub(super) fn viewer_tag_suggestions(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let bounds = self.viewer_state.tag_bounds;
        div()
            .id("viewer-tag-suggestions")
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.bottom() - px(super::HEADER_HEIGHT) + px(4.0))
            .w(bounds.size.width)
            .max_h(px(220.0))
            .overflow_y_scroll()
            .p(px(5.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(paint(LINE))
            .bg(paint(Role::SurfaceRaised))
            .occlude()
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(self.viewer_tag_matches(cx).is_empty(), |view| {
                view.child(
                    div()
                        .px(px(12.0))
                        .py(px(10.0))
                        .text_size(px(12.0))
                        .text_color(paint(MUTED))
                        .child(nexa_util::i18n::text("Подходящих значений нет.")),
                )
            })
            .children(
                self.viewer_tag_matches(cx)
                    .into_iter()
                    .enumerate()
                    .map(|(index, name)| {
                        let value = name.clone();
                        div()
                            .id(("viewer-suggestion", index))
                            .px(px(12.0))
                            .py(px(10.0))
                            .cursor_pointer()
                            .rounded(px(5.0))
                            .when(self.viewer_state.tag_active == Some(index), |view| {
                                view.bg(paint(Role::AccentSoft))
                            })
                            .hover(|view| view.bg(paint(Role::SurfaceHover)))
                            .child(name)
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.viewer_state.tag_input.update(cx, |input, cx| {
                                    input.set_value_reported(value.clone(), window, cx)
                                });
                                this.add_viewer_tag(window, cx);
                            }))
                    }),
            )
    }

    pub(super) fn viewer_panel(
        &self,
        panel: Panel,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let title = match panel {
            Panel::Tags => nexa_util::i18n::text("Теги"),
            Panel::Info => nexa_util::i18n::text("Информация о файле"),
            Panel::Help => nexa_util::i18n::text("Подсказки"),
        };
        let index = self.selected.unwrap_or(0);
        let entry = &self.entries[index];
        let mut content = div().flex().flex_col();

        match panel {
            Panel::Tags => content = self.viewer_tags_panel(index, cx),
            Panel::Info => {
                if entry.video {
                    content = content.child(info_row(
                        nexa_util::i18n::text("Название видео"),
                        vec![self.viewer_video_title(cx)],
                        false,
                        false,
                    ));
                }
                content = content
                    .child(info_row(
                        nexa_util::i18n::text("Произведение"),
                        entry.details.copyrights.clone(),
                        false,
                        false,
                    ))
                    .child(info_row(
                        nexa_util::i18n::text("Автор"),
                        entry.details.artist.iter().cloned().collect(),
                        false,
                        false,
                    ))
                    .child(info_row(
                        nexa_util::i18n::text("Персонажи"),
                        entry
                            .details
                            .character_copyrights
                            .iter()
                            .map(|(name, _)| name.clone())
                            .collect(),
                        true,
                        false,
                    ));
                let dimensions = self
                    .player
                    .as_ref()
                    .and_then(|player| player.read(cx).frame_size(cx))
                    .or(if entry.demo {
                        entry.details.resolution
                    } else {
                        self.viewer_state.natural
                    });
                content = content.child(info_row(
                    nexa_util::i18n::text("Разрешение"),
                    dimensions
                        .map(|(w, h)| format!("{w} × {h}"))
                        .into_iter()
                        .collect(),
                    false,
                    true,
                ));
                if entry.video {
                    content = content.child(info_row(
                        "FPS",
                        entry
                            .details
                            .fps
                            .map(crate::details::format_fps)
                            .into_iter()
                            .collect(),
                        false,
                        false,
                    ));
                }
            }
            Panel::Help => {
                let mut rows = vec![("← →", nexa_util::i18n::text("Предыдущий и следующий файл"))];
                if entry.video {
                    rows.extend([
                        ("Space K", nexa_util::i18n::text("Пуск и пауза")),
                        ("F", nexa_util::i18n::text("Во весь экран")),
                        ("M", nexa_util::i18n::text("Звук")),
                        ("R", nexa_util::i18n::text("Повтор видео")),
                        ("J", nexa_util::i18n::text("Субтитры по кругу")),
                        ("Home", nexa_util::i18n::text("Сначала")),
                        ("V", nexa_util::i18n::text("Режим просмотра")),
                    ]);
                    if self.watching_vr(cx) {
                        rows.extend([
                            ("+ −", nexa_util::i18n::text("Угол обзора")),
                            ("0", nexa_util::i18n::text("Смотреть прямо")),
                        ]);
                    }
                } else {
                    rows.extend([
                        ("+ −", nexa_util::i18n::text("Масштаб")),
                        ("0", nexa_util::i18n::text("Вписать")),
                        ("F", nexa_util::i18n::text("Во весь экран")),
                    ]);
                }
                if !self.stage {
                    rows.push(("S", nexa_util::i18n::text("Слайд-шоу")));
                }
                rows.extend([
                    ("I", nexa_util::i18n::text("Сведения")),
                    ("Del", nexa_util::i18n::text("Удалить")),
                    ("Esc", nexa_util::i18n::text("Закрыть панель или просмотр")),
                ]);

                content = content.children(
                    rows.into_iter()
                        .map(|(key, label)| shortcut_row(key, label)),
                );
            }
        }

        div()
            .id("viewer-popover")
            .absolute()
            .top(px(12.0))
            .right(px(16.0))
            .w(px(360.0))
            .max_h(px(f32::from(window.viewport_size().height) - 170.0))
            .overflow_y_scroll()
            .occlude()
            .p(px(18.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(paint(Role::LineStrong))
            .bg(paint(Role::Surface))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .pb(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        sized_icon_button("viewer-panel-close", "close", false, 16.0).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.viewer_state.panel = None;
                                this.viewer_state.focus.focus(window, cx);
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(content)
    }
}

fn shortcut_row(key: &str, label: &str) -> Div {
    div()
        .py(px(4.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .w(px(76.0))
                .flex_shrink_0()
                .flex()
                .child(crate::controls::key_hint(key)),
        )
        .child(div().flex_1().child(label.to_owned()))
}

fn note(message: &str) -> Div {
    div()
        .mt(px(14.0))
        .text_size(px(12.0))
        .line_height(px(19.0))
        .text_color(paint(MUTED))
        .child(message.to_owned())
}

fn info_row(label: &str, values: Vec<String>, characters: bool, technical: bool) -> Div {
    div()
        .py(px(5.0))
        .flex()
        .items_start()
        .gap(px(8.0))
        .when(technical, |view| {
            view.mt(px(8.0))
                .pt(px(12.0))
                .border_t_1()
                .border_color(paint(LINE))
        })
        .child(
            div()
                .w(px(112.0))
                .flex_shrink_0()
                .text_color(paint(MUTED))
                .child(label.to_owned()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .gap(px(6.0))
                .when(values.is_empty(), |view| {
                    view.child(
                        div()
                            .text_color(paint(MUTED))
                            .child(nexa_util::i18n::text("Недоступно")),
                    )
                })
                .children(
                    values
                        .into_iter()
                        .filter(|value| !value.is_empty())
                        .map(|value| {
                            div()
                                .text_color(paint(TEXT))
                                .when(characters, |view| {
                                    view.h(px(24.0))
                                        .px(px(8.0))
                                        .flex()
                                        .items_center()
                                        .rounded_full()
                                        .border_1()
                                        .border_color(paint(LINE))
                                        .text_size(px(nexa_appearance::text::CAPTION))
                                        .text_color(paint(MUTED))
                                })
                                .child(value)
                        }),
                ),
        )
}
