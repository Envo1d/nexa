//! The strip under the toolbar that names every technical and column filter
//! in use and removes them one by one.

use gpui::{Context, Div, div, prelude::*, px};
use nexa_appearance::{Role, paint, text};
use nexa_catalog::{
    columns::{Column, NO_VALUE},
    facets::{FORMATS, Facets},
};

use super::{age_label, length_label, orientation_label, resolution_label, size_label};
use crate::{Gallery, MUTED, controls, shell::icon};

/// What removing one chip clears.
#[derive(Clone, Copy)]
enum Removal {
    Orientation,
    Resolution,
    Length,
    Age,
    Size,
    Format(usize),
    Column(Column),
}

impl Gallery {
    /// The chips of the filters in use. The Library table names the column of
    /// each value; the toolbar popover shows the values alone.
    pub(crate) fn filter_strip(&self, cx: &mut Context<Self>) -> Option<Div> {
        let table = self.list_mode && !self.stage;
        let chips = self.filter_chips(table);
        if chips.is_empty() {
            return None;
        }

        let title = if table {
            nexa_util::i18n::text("Фильтры столбцов")
        } else {
            nexa_util::i18n::text("Фильтры")
        };

        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(text::CAPTION))
                        .text_color(paint(MUTED))
                        .child(title),
                )
                .children(
                    chips
                        .into_iter()
                        .enumerate()
                        .map(|(position, (label, removal))| {
                            controls::chip(("filter-chip", position), true)
                                .child(label)
                                .child(icon("close").size(px(12.0)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_filter(removal, cx);
                                }))
                        }),
                )
                .child(
                    controls::chip("filter-strip-reset", false)
                        .border_color(nexa_appearance::clear())
                        .text_color(paint(Role::Accent))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(nexa_util::i18n::text("Сбросить"))
                        .on_click(cx.listener(|this, _, _, cx| this.clear_filters(cx))),
                ),
        )
    }

    fn filter_chips(&self, table: bool) -> Vec<(String, Removal)> {
        let text = nexa_util::i18n::text;
        let facets = self.facets;
        let named = |column: &str, value: &str| {
            if table {
                format!("{}: {value}", text(column))
            } else {
                value.to_owned()
            }
        };
        let mut chips = Vec::new();

        if facets.orientation != Default::default() {
            chips.push((
                named("Ориентация", orientation_label(facets.orientation)),
                Removal::Orientation,
            ));
        }
        if facets.resolution != Default::default() {
            chips.push((
                named("Разрешение", resolution_label(facets.resolution)),
                Removal::Resolution,
            ));
        }
        if facets.length != Default::default() {
            chips.push((
                named("Длительность", length_label(facets.length)),
                Removal::Length,
            ));
        }
        if facets.age != Default::default() {
            chips.push((named("Изменён", age_label(facets.age)), Removal::Age));
        }
        if facets.size != Default::default() {
            // A size range alone does not say what it measures.
            let value = size_label(facets.size);
            chips.push((format!("{}: {value}", text("Размер")), Removal::Size));
        }

        let formats: Vec<usize> = (0..FORMATS.len())
            .filter(|&group| facets.has_format(group))
            .collect();
        if table && !formats.is_empty() {
            let names: Vec<&str> = formats.iter().map(|&group| FORMATS[group].0).collect();
            chips.push((
                named("Формат", &names.join(", ")),
                Removal::Format(usize::MAX),
            ));
        } else {
            chips.extend(
                formats
                    .into_iter()
                    .map(|group| (FORMATS[group].0.to_owned(), Removal::Format(group))),
            );
        }

        if self.stage {
            return chips;
        }

        let columns = [
            (Column::Artist, "Автор", "Без автора"),
            (Column::Copyright, "Произведение", "Без произведения"),
            (Column::Tag, "Теги", "Без тегов"),
        ];
        for (column, title, missing) in columns {
            let selected = self.column_filters.selected(column);
            if selected.is_empty() {
                continue;
            }

            let names: Vec<&str> = selected
                .iter()
                .map(|name| {
                    if name == NO_VALUE {
                        text(missing)
                    } else {
                        name.as_str()
                    }
                })
                .collect();
            chips.push((
                format!("{}: {}", text(title), names.join(", ")),
                Removal::Column(column),
            ));
        }

        chips
    }

    fn remove_filter(&mut self, removal: Removal, cx: &mut Context<Self>) {
        if let Removal::Column(column) = removal {
            self.column_filters.clear(column);
            self.change_facets(|_| {}, cx);
            return;
        }

        self.change_facets(
            |facets| match removal {
                Removal::Orientation => facets.orientation = Default::default(),
                Removal::Resolution => facets.resolution = Default::default(),
                Removal::Length => facets.length = Default::default(),
                Removal::Age => facets.age = Default::default(),
                Removal::Size => facets.size = Default::default(),
                Removal::Format(group) => clear_formats(facets, group),
                Removal::Column(_) => {}
            },
            cx,
        );
    }

    /// Forgets the technical and column filters; the search stays.
    pub(crate) fn clear_filters(&mut self, cx: &mut Context<Self>) {
        self.column_filters = Default::default();
        self.change_facets(|facets| *facets = Facets::default(), cx);
    }
}

/// Removes one format group, or every one for `usize::MAX`.
fn clear_formats(facets: &mut Facets, group: usize) {
    for index in 0..FORMATS.len() {
        if (group == usize::MAX || group == index) && facets.has_format(index) {
            facets.toggle_format(index);
        }
    }
}
