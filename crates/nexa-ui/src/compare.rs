//! View-only side-by-side comparison of two files, from Library or Incoming.

use gpui::{Context, Div, FocusHandle, FontWeight, Window, div, img, prelude::*, px};
use nexa_appearance::{Role, paint, radius, text, tint};
use nexa_catalog::catalog::Entry;

use super::{ACCENT, Gallery, LINE, MUTED, SURFACE, TEXT, shell::icon};

/// One compared file and the workspace it was taken from.
#[derive(Clone)]
pub(super) struct Side {
    pub(super) entry: Entry,
    pub(super) stage: bool,
}

pub(super) struct Compare {
    sides: [Side; 2],
    focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    backdrop: Option<std::sync::Arc<gpui::RenderImage>>,
}

struct Row {
    label: &'static str,
    values: [String; 2],
}

impl Row {
    fn differs(&self) -> bool {
        self.values[0] != self.values[1]
    }
}

fn joined(values: &[String]) -> String {
    let mut sorted: Vec<&str> = values.iter().map(String::as_str).collect();
    sorted.sort_unstable();

    sorted.join(", ")
}

fn values(entry: &Entry) -> [String; 9] {
    let details = &entry.details;
    let characters: Vec<String> = entry
        .characters
        .split(", ")
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();

    [
        joined(&details.copyrights),
        details.artist.clone().unwrap_or_default(),
        joined(&characters),
        joined(&entry.tags),
        details
            .size
            .map(|size| {
                let unit = if nexa_util::i18n::english() {
                    "MB"
                } else {
                    "МБ"
                };
                format!("{:.2} {unit}", size as f64 / 1_048_576.0)
            })
            .unwrap_or_default(),
        details
            .resolution
            .map(|(width, height)| format!("{width} × {height}"))
            .unwrap_or_default(),
        entry.duration.clone().unwrap_or_default(),
        details.codec.clone().unwrap_or_default(),
        details
            .bitrate_mbps
            .map(|bitrate| {
                let unit = if nexa_util::i18n::english() {
                    "Mbit/s"
                } else {
                    "Мбит/с"
                };
                format!("{bitrate:.1} {unit}")
            })
            .unwrap_or_default(),
    ]
}

fn rows(left: &Entry, right: &Entry) -> Vec<Row> {
    const LABELS: [&str; 9] = [
        "Произведения",
        "Автор",
        "Персонажи",
        "Теги",
        "Размер",
        "Разрешение",
        "Длительность",
        "Кодек",
        "Битрейт",
    ];

    LABELS
        .into_iter()
        .zip(values(left).into_iter().zip(values(right)))
        .map(|(label, (left, right))| Row {
            label,
            values: [left, right],
        })
        .collect()
}

impl Side {
    /// Whether this remembered file is the one at `path`.
    pub(super) fn is_for(&self, path: &std::path::Path) -> bool {
        self.entry.path == path
    }
}

impl Gallery {
    fn compare_side(&self, index: usize) -> Option<Side> {
        self.entries.get(index).map(|entry| Side {
            entry: entry.clone(),
            stage: self.stage,
        })
    }

    /// Whether `index` would be compared with the file remembered earlier.
    pub(super) fn compare_pin_for(&self, index: usize) -> Option<&Side> {
        let path = &self.entries.get(index)?.path;

        self.compare_pin
            .as_ref()
            .filter(|pin| pin.entry.path != *path)
    }

    /// Two selected files are compared at once. A single file is remembered
    /// first and compared with the next one, which may be in the other tab.
    pub(super) fn compare_files(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare.is_some() {
            return;
        }
        let selected: Vec<usize> = if self.selection.contains(&index) {
            self.selection.iter().copied().collect()
        } else {
            vec![index]
        };

        let sides = match selected.as_slice() {
            [first, second] => self.compare_side(*first).zip(self.compare_side(*second)),
            [single] => match self.compare_pin_for(*single).cloned() {
                Some(pin) => self.compare_side(*single).map(|side| (pin, side)),
                None => {
                    self.compare_pin = self.compare_side(*single);
                    self.toast_notice(nexa_util::i18n::text(
                        "Файл запомнен. Выберите второй и нажмите «Сравнить».",
                    ));
                    cx.notify();
                    return;
                }
            },
            _ => {
                self.toast_notice(nexa_util::i18n::text("Для сравнения выберите два файла."));
                cx.notify();
                return;
            }
        };
        let Some((left, right)) = sides else {
            return;
        };

        for side in [&left, &right] {
            if !side.entry.demo {
                self.thumbnails.request(side.entry.path.clone());
            }
        }

        let focus = cx.focus_handle();
        let return_focus = window.focused(cx);
        focus.focus(window);
        tracing::info!(
            operation = "file_compare",
            across_workspaces = left.stage != right.stage,
            "Comparison opened"
        );
        self.compare_pin = None;
        self.compare = Some(Compare {
            sides: [left, right],
            focus,
            return_focus,
            backdrop: super::modal_backdrop::capture(window.scale_factor()),
        });
        cx.notify();
    }

    pub(super) fn close_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(compare) = self.compare.take() {
            compare
                .return_focus
                .as_ref()
                .unwrap_or(&self.focus)
                .focus(window);
            tracing::debug!(operation = "file_compare", "Comparison closed");
            cx.notify();
        }
    }

    fn compare_header(&self, side: &Side) -> Div {
        let preview = match self.thumbnails.image(&side.entry.path) {
            Some(image) => Some(gpui::ImageSource::Render(image)),
            None if side.entry.demo => Some(side.entry.path.clone().into()),
            None => None,
        };
        let workspace = nexa_util::i18n::text(if side.stage {
            "Входящие"
        } else {
            "Библиотека"
        });

        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .w_full()
                    .h(px(220.))
                    .rounded(px(radius::MD))
                    .overflow_hidden()
                    .bg(paint(Role::MediaBackdrop))
                    .when_some(preview, |view, source| {
                        view.child(img(source).size_full().object_fit(gpui::ObjectFit::Contain))
                    }),
            )
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(side.entry.details.filename.clone()),
            )
            .child(
                div()
                    .text_size(px(text::CAPTION))
                    .text_color(paint(ACCENT))
                    .child(workspace),
            )
    }

    pub(super) fn compare_dialog(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let compare = self.compare.as_ref().expect("comparison is open");
        let [left, right] = &compare.sides;
        let viewport = window.viewport_size();
        let width = (f32::from(viewport.width) - 32.).min(920.);
        let height = (f32::from(viewport.height) - 32.).min(660.);

        let table = rows(&left.entry, &right.entry).into_iter().map(|row| {
            let differs = row.differs();
            let value = |text: &str| {
                div().flex_1().min_w_0().child(if text.is_empty() {
                    "—".to_owned()
                } else {
                    text.to_owned()
                })
            };

            div()
                .flex()
                .gap(px(12.))
                .px(px(20.))
                .py(px(5.))
                .when(differs, |view| {
                    view.bg(paint(Role::AccentSoft))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .child(value(&row.values[0]).text_right())
                .child(
                    div()
                        .w(px(130.))
                        .flex_shrink_0()
                        .text_center()
                        .text_color(paint(MUTED))
                        .font_weight(FontWeight::NORMAL)
                        .child(nexa_util::i18n::text(row.label).to_owned()),
                )
                .child(value(&row.values[1]))
        });

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(20.))
            .py(px(14.))
            .border_b_1()
            .border_color(paint(LINE))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(nexa_util::i18n::text("Сравнение файлов")),
            )
            .child(
                super::button("compare-close", "")
                    .keyboard_focus(true)
                    .cursor_pointer()
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("close").size(px(14.)))
                    .on_click(cx.listener(|this, _, window, cx| this.close_compare(window, cx))),
            );

        let panel = div()
            .track_focus(&compare.focus)
            .occlude()
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(radius::LG))
            .border_1()
            .border_color(paint(LINE))
            .bg(paint(SURFACE))
            .text_color(paint(TEXT))
            .text_size(px(12.))
            .child(header)
            .child(
                div()
                    .id("compare-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .px(px(20.))
                            .py(px(14.))
                            .child(self.compare_header(left))
                            .child(self.compare_header(right)),
                    )
                    .children(table),
            );

        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .when_some(compare.backdrop.clone(), |view, backdrop| {
                view.child(img(backdrop).absolute().inset_0().size_full())
            })
            .child(div().absolute().inset_0().bg(tint(Role::Backdrop, 0xad)))
            .child(div().relative().child(panel))
    }
}

#[cfg(test)]
mod tests;
