//! The file details window: preview, facts and the actions for one file.

use gpui::{Context, Div, SharedString, Stateful, Window, div, prelude::*, px};
use nexa_appearance::{Role, clear, paint, text, tint};

use super::{Gallery, LINE, MUTED, TEXT, controls, shell::icon};

const WIDTH: f32 = 920.0;
const PREVIEW_WIDTH: f32 = 500.0;
const PREVIEW_HEIGHT: f32 = 312.0;

impl Gallery {
    pub(super) fn details(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let viewport = window.viewport_size();
        let width = (f32::from(viewport.width) - 48.0).clamp(0.0, WIDTH);
        let max_height = f32::from(viewport.height) - super::layout::TITLEBAR_HEIGHT - 48.0;
        let panel = controls::dialog()
            .w(px(width))
            .max_h(px(max_height.max(0.0)))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.collection_focus.focus(window, cx)),
            );

        let selected = if self.selection.len() == 1 {
            self.selected.filter(|&index| index < self.entries.len())
        } else {
            None
        };
        let Some(index) = selected else {
            let title = if self.selection.len() > 1 {
                if nexa_util::i18n::english() {
                    format!("{} files selected", self.selection.len())
                } else {
                    format!("Выбрано файлов: {}", self.selection.len())
                }
            } else {
                nexa_util::i18n::text("Файл не выбран").to_owned()
            };

            return panel
                .child(details_head(title, None).child(close_button(cx)))
                .child(
                    div()
                        .p(px(24.0))
                        .text_color(paint(MUTED))
                        .child(nexa_util::i18n::text(
                            "Выберите один файл, чтобы просмотреть информацию.",
                        )),
                );
        };

        self.request_thumbnail(index);

        panel
            .child(self.details_header(index, cx))
            .child(
                div()
                    .id("details-body")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(24.0))
                            .px(px(24.0))
                            .py(px(20.0))
                            .child(self.details_preview(index, cx))
                            .child(self.details_facts(index, cx)),
                    ),
            )
            .child(self.details_footer(index, cx))
    }

    /// Moves the details window to the neighbouring file of the collection.
    pub(super) fn step_details(&mut self, direction: isize, cx: &mut Context<Self>) {
        let position = self
            .visible
            .iter()
            .position(|&index| Some(index) == self.selected);
        let Some(position) = position else {
            return;
        };

        let next = position
            .checked_add_signed(direction)
            .and_then(|next| self.visible.get(next))
            .copied();
        let Some(next) = next else {
            if direction > 0 {
                if self.stage {
                    self.load_more_stage(cx);
                } else if self.library_has_more {
                    self.load_more_library(cx);
                }
            }
            return;
        };

        self.select_card(next, gpui::Modifiers::default());
        cx.notify();
    }

    fn details_header(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let entry = &self.entries[index];
        let shown = self.visible.len();
        let total = if self.stage {
            shown
        } else {
            self.library_total.max(shown)
        };
        let position = self
            .visible
            .iter()
            .position(|&item| item == index)
            .map(|position| {
                if nexa_util::i18n::english() {
                    format!("{} of {total}", position + 1)
                } else {
                    format!("{} из {total}", position + 1)
                }
            });

        details_head(entry.details.filename.clone(), position)
            .child(controls::key_hint("Esc"))
            .child(close_button(cx))
    }

    fn details_preview(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let entry = &self.entries[index];
        let arrow = |id: &'static str, name: &'static str, label: &str, direction: isize| {
            controls::icon_button(id, name, label)
                .rounded_full()
                .bg(tint(Role::MediaScrim, 0x9e))
                .text_color(paint(Role::OnAccent))
                .on_click(cx.listener(move |this, _, _, cx| this.step_details(direction, cx)))
        };
        let previous = arrow("details-previous", "chevron-left", "Предыдущий файл", -1);
        let next = arrow("details-next", "chevron-right", "Следующий файл", 1);
        let arrow_slot = || {
            div()
                .absolute()
                .top(px((PREVIEW_HEIGHT - controls::BUTTON_HEIGHT) / 2.0))
        };

        div()
            .relative()
            .w(px(PREVIEW_WIDTH))
            .max_w(gpui::relative(0.56))
            .h(px(PREVIEW_HEIGHT))
            .flex_shrink_0()
            .rounded(px(nexa_appearance::radius::MD))
            .overflow_hidden()
            .bg(paint(Role::SurfaceAlt))
            .when(self.show_previews, |view| {
                view.child(self.picture_fitted(index, true))
            })
            .when(!self.show_previews, |view| {
                view.child(crate::collection::placeholder::fill(
                    &entry.path,
                    entry.video,
                    40.0,
                ))
            })
            .child(arrow_slot().left(px(8.0)).child(previous))
            .child(arrow_slot().right(px(8.0)).child(next))
            .child(preview_badge(&entry.extension).top(px(8.0)).left(px(8.0)))
            .when_some(entry.duration.clone(), |view, duration| {
                view.child(preview_badge(&duration).right(px(8.0)).bottom(px(8.0)))
            })
    }

    fn details_facts(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let entry = &self.entries[index];
        let artist: Vec<String> = entry.details.artist.iter().cloned().collect();
        let characters = super::search_suggestions::character_links(entry);

        let technical = technical_facts(entry);

        let metadata = [
            (
                "copyrights",
                "Произведение",
                plain_links(entry.details.copyrights.clone()),
            ),
            ("artist", "Автор", plain_links(artist)),
            ("characters", "Персонажи", characters),
            ("tags", "Теги", plain_links(entry.tags.clone())),
        ];

        div()
            .flex_1()
            .min_w_0()
            .when(entry.details.needs_distribution, |view| {
                view.child(
                    div()
                        .mb(px(8.0))
                        .text_size(px(text::CAPTION))
                        .text_color(paint(Role::Warning))
                        .whitespace_normal()
                        .child(format!(
                            "{} {}{}",
                            nexa_util::i18n::text("Требуется перераспределение · Файл остаётся в"),
                            entry.path.display(),
                            nexa_util::i18n::text(
                                ". Распределение пока работает в режиме предпросмотра."
                            ),
                        )),
                )
            })
            .when(!self.stage, |view| {
                view.children(
                    metadata
                        .into_iter()
                        .map(|(id, label, values)| fact(label).child(links(id, values, cx))),
                )
                .child(div().my(px(8.0)).h(px(1.0)).bg(paint(LINE)))
            })
            .children(
                technical
                    .into_iter()
                    .map(|(label, value)| fact(label).child(div().min_w_0().child(value))),
            )
    }

    fn details_footer(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let favorite = self.entries[index].favorite;
        let action = |id: &'static str, label: &'static str, name: &'static str| {
            controls::button(id, "")
                .child(icon(name).size(px(16.0)))
                .child(nexa_util::i18n::text(label))
        };

        div()
            .flex()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .min_h(px(60.0))
            .px(px(24.0))
            .py(px(12.0))
            .border_t_1()
            .border_color(paint(LINE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(controls::key_hint("←"))
                    .child(controls::key_hint("→"))
                    .child(
                        div()
                            .text_color(paint(MUTED))
                            .child(nexa_util::i18n::text("листать")),
                    ),
            )
            .child(div().flex_1())
            .when(!self.stage, |view| {
                let label = if favorite {
                    "Убрать из избранного"
                } else {
                    "В избранное"
                };

                view.child(
                    action("detail-favorite", label, "heart").on_click(
                        cx.listener(move |this, _, _, cx| this.toggle_favorite(index, cx)),
                    ),
                )
                .child(
                    action("detail-edit", "Изменить", "tag").on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.details_open = false;
                            this.edit_file_metadata(index, window, cx);
                        },
                    )),
                )
            })
            .child(
                action("detail-compare", "Сравнить", "copy").on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.details_open = false;
                        this.compare_files(index, window, cx);
                    },
                )),
            )
            .when(self.stage, |view| {
                view.child(
                    action("detail-distribute", "Распределить", "staging").on_click(
                        cx.listener(|this, _, window, cx| this.open_distribution(window, cx)),
                    ),
                )
            })
            .child(
                controls::primary(action("open-detail", "Открыть", "play")).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.selected = Some(index);
                        this.open_selected(window, cx);
                    },
                )),
            )
    }
}

/// Technical rows shared by the details window and the replacement dialogs.
pub(super) fn technical_facts(entry: &nexa_catalog::catalog::Entry) -> Vec<(&'static str, String)> {
    let unavailable = || nexa_util::i18n::text("Недоступно").to_owned();
    let mut technical = vec![
        (
            "Размер",
            entry
                .details
                .size
                .map(format_size)
                .unwrap_or_else(unavailable),
        ),
        (
            "Разрешение",
            entry
                .details
                .resolution
                .map(|(width, height)| format!("{width} × {height}"))
                .unwrap_or_else(unavailable),
        ),
    ];
    if entry.video {
        technical.push((
            "Длительность",
            super::layout::full_duration(entry.duration.as_deref()),
        ));
        technical.push((
            "FPS",
            entry
                .details
                .fps
                .map(format_fps)
                .unwrap_or_else(unavailable),
        ));
        technical.push((
            "Кодек",
            entry.details.codec.clone().unwrap_or_else(unavailable),
        ));
        technical.push((
            "Битрейт",
            entry
                .details
                .bitrate_mbps
                .map(|value| {
                    if nexa_util::i18n::english() {
                        format!("{value:.2} Mbit/s")
                    } else {
                        format!("{value:.2} Мбит/с")
                    }
                })
                .unwrap_or_else(unavailable),
        ));
    }
    technical.push((
        "Изменён",
        entry.date_label.clone().unwrap_or_else(unavailable),
    ));

    technical
}

fn details_head(title: String, position: Option<String>) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(8.0))
        .h(px(52.0))
        .pl(px(24.0))
        .pr(px(12.0))
        .border_b_1()
        .border_color(paint(LINE))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(text::TITLE))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        )
        .when_some(position, |view, position| {
            view.child(
                div()
                    .flex_shrink_0()
                    .text_color(paint(MUTED))
                    .child(position),
            )
        })
        .child(div().flex_1())
}

fn close_button(cx: &mut Context<Gallery>) -> super::motion::MotionDiv {
    controls::icon_button("close-details", "close", "Закрыть").on_click(cx.listener(
        |this, _, _, cx| {
            this.details_open = false;
            cx.notify();
        },
    ))
}

/// One labelled row of the facts column.
fn fact(label: &str) -> Div {
    div()
        .flex()
        .gap(px(8.0))
        .py(px(4.0))
        .text_size(px(text::SMALL))
        .line_height(px(18.0))
        .child(
            div()
                .w(px(112.0))
                .flex_shrink_0()
                .text_color(paint(MUTED))
                .child(nexa_util::i18n::text(label).to_owned()),
        )
}

/// Metadata values that add themselves to the library search.
fn links(
    id: &'static str,
    values: Vec<(String, String)>,
    cx: &mut Context<Gallery>,
) -> Stateful<Div> {
    let empty = values.is_empty();
    let count = values.len();

    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .flex()
        .flex_wrap()
        .gap_x(px(4.0))
        .children(
            values
                .into_iter()
                .enumerate()
                .map(|(index, (value, search))| {
                    let label = if index + 1 < count {
                        format!("{value},")
                    } else {
                        value
                    };

                    super::motion::button(index)
                        .max_w_full()
                        .whitespace_normal()
                        .rounded(px(nexa_appearance::radius::SM))
                        .border_1()
                        .border_color(clear())
                        .text_color(paint(Role::Accent))
                        .cursor_pointer()
                        .hover_colors(
                            Some(paint(Role::AccentSoft).into()),
                            Some(paint(TEXT).into()),
                            None,
                        )
                        .child(SharedString::from(label))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.add_search(&search, window, cx);
                        }))
                }),
        )
        .when(empty, |view| {
            view.child(div().text_color(paint(MUTED)).child("—"))
        })
}

fn preview_badge(label: &str) -> Div {
    div()
        .absolute()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(nexa_appearance::radius::SM))
        .bg(tint(Role::MediaScrim, 0xc2))
        .text_color(paint(Role::OnAccent))
        .text_size(px(text::CAPTION))
        .line_height(px(16.0))
        .child(label.to_owned())
}

/// `toLocaleString(locale, { maximumFractionDigits: 3 })` for frame rates.
pub(super) fn format_fps(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if nexa_util::i18n::english() {
        text.to_owned()
    } else {
        text.replace('.', ",")
    }
}

pub(super) fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        if nexa_util::i18n::english() {
            format!("{:.2} GB", bytes as f64 / 1024.0_f64.powi(3))
        } else {
            format!("{:.2} ГБ", bytes as f64 / 1024.0_f64.powi(3))
        }
    } else {
        if nexa_util::i18n::english() {
            format!("{:.2} MB", bytes as f64 / 1024.0_f64.powi(2))
        } else {
            format!("{:.2} МБ", bytes as f64 / 1024.0_f64.powi(2))
        }
    }
}

#[cfg(test)]
mod tests;

/// Display text and search term are the same for metadata other than characters.
fn plain_links(values: Vec<String>) -> Vec<(String, String)> {
    values
        .into_iter()
        .map(|value| (value.clone(), value))
        .collect()
}
