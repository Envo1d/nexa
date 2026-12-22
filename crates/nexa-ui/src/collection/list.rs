//! The table of the list view board.

use gpui::{Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};
use nexa_appearance::{Role, paint, radius, text};
use nexa_catalog::catalog::SortMode;

use crate::{Gallery, motion, shell::icon};

const CHECK_WIDTH: f32 = 16.0;
const PREVIEW_WIDTH: f32 = 64.0;
const ARTIST_WIDTH: f32 = 112.0;
const COPYRIGHT_WIDTH: f32 = 112.0;
const RESOLUTION_WIDTH: f32 = 104.0;
const SIZE_WIDTH: f32 = 88.0;
const MODIFIED_WIDTH: f32 = 96.0;
const ACTIONS_WIDTH: f32 = 72.0;

fn columns() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .px(px(16.0))
        .w_full()
}

fn cell(width: f32) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .overflow_hidden()
        .whitespace_nowrap()
}

fn title_cell() -> Div {
    div()
        .flex_grow(1.0)
        .flex_basis(px(140.0))
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
}

fn tags_cell() -> Div {
    div()
        .flex_grow(1.0)
        .flex_basis(px(100.0))
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
}

impl Gallery {
    pub(crate) fn list_header(&self) -> Div {
        let heading = |label: &str, arrow: Option<&str>| -> (SharedString, Role) {
            let label = nexa_util::i18n::text(label);
            match arrow {
                Some(arrow) => (format!("{label} {arrow}").into(), Role::Accent),
                None => (label.to_owned().into(), Role::Muted),
            }
        };
        let (name, name_color) = heading(
            "Название",
            match self.sort {
                SortMode::NameAscending => Some("↑"),
                SortMode::NameDescending => Some("↓"),
                _ => None,
            },
        );
        let (modified, modified_color) = heading(
            "Изменён",
            match self.sort {
                SortMode::Newest => Some("↓"),
                SortMode::Oldest => Some("↑"),
                _ => None,
            },
        );

        columns()
            .h(px(36.0))
            .flex_shrink_0()
            .border_b_1()
            .border_color(paint(Role::Line))
            .text_size(px(text::CAPTION))
            .text_color(paint(Role::Muted))
            .child(cell(CHECK_WIDTH))
            .child(cell(PREVIEW_WIDTH))
            .child(title_cell().text_color(paint(name_color)).child(name))
            .child(cell(ARTIST_WIDTH).child(nexa_util::i18n::text("Автор")))
            .child(cell(COPYRIGHT_WIDTH).child(nexa_util::i18n::text("Произведение")))
            .child(tags_cell().child(nexa_util::i18n::text("Теги")))
            .child(cell(RESOLUTION_WIDTH).child(nexa_util::i18n::text("Разрешение")))
            .child(cell(SIZE_WIDTH).child(nexa_util::i18n::text("Размер")))
            .child(
                cell(MODIFIED_WIDTH)
                    .text_color(paint(modified_color))
                    .child(modified),
            )
            .child(cell(ACTIONS_WIDTH))
    }

    pub(super) fn list_row(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let entry = &self.entries[index];
        let selected = self.selection.contains(&index);
        let favorite = entry.favorite;
        let resolution = entry
            .details
            .resolution
            .map(|(width, height)| format!("{width} × {height}"))
            .unwrap_or_else(|| "—".into());
        let size = entry
            .details
            .size
            .map(crate::details::format_size)
            .unwrap_or_else(|| "—".into());
        let artist = entry.details.artist.clone().unwrap_or_else(|| "—".into());
        let copyrights = if entry.details.copyrights.is_empty() {
            "—".into()
        } else {
            entry.details.copyrights.join(", ")
        };
        let modified = crate::layout::compact_date(entry.date_label.as_deref());

        let check = motion::button(("row-check", index))
            .size(px(CHECK_WIDTH))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::SM))
            .cursor_pointer()
            .border_1()
            .border_color(paint(if selected {
                Role::AccentFill
            } else {
                Role::LineStrong
            }))
            .when(selected, |view| {
                view.bg(paint(Role::AccentFill))
                    .text_color(paint(Role::OnAccent))
                    .child(icon("check").size(px(12.0)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                let toggle = gpui::Modifiers {
                    control: true,
                    ..Default::default()
                };
                this.select_card(index, toggle);
                cx.notify();
            }));

        let preview = div()
            .w(px(PREVIEW_WIDTH))
            .h(px(40.0))
            .flex_shrink_0()
            .rounded(px(radius::SM))
            .overflow_hidden()
            .when(self.show_previews, |view| {
                view.child(self.picture_with_corners(index, true, None))
            })
            .when(!self.show_previews, |view| {
                view.flex()
                    .items_center()
                    .justify_center()
                    .bg(super::placeholder::gradient(&entry.path))
                    .text_color(paint(Role::OnAccent))
                    .child(icon(if entry.video { "video" } else { "image" }).size(px(18.0)))
            });

        let heart = motion::button(("row-favorite", index))
            .size(px(36.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::MD))
            .cursor_pointer()
            .text_color(paint(if favorite { Role::Accent } else { Role::Muted }))
            .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
            .child(
                icon(if favorite {
                    "viewer-heart-filled"
                } else {
                    "heart"
                })
                .size(px(18.0)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_favorite(index, cx);
            }));

        let content = columns()
            .h_full()
            .child(check)
            .child(preview)
            .child(
                title_cell()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(entry.title.clone()),
            )
            .child(cell(ARTIST_WIDTH).truncate().child(artist))
            .child(cell(COPYRIGHT_WIDTH).truncate().child(copyrights))
            .child(
                tags_cell()
                    .truncate()
                    .text_color(paint(Role::Muted))
                    .child(entry.tags.join(", ")),
            )
            .child(cell(RESOLUTION_WIDTH).child(resolution))
            .child(cell(SIZE_WIDTH).child(size))
            .child(
                cell(MODIFIED_WIDTH)
                    .text_color(paint(Role::Muted))
                    .child(modified),
            )
            .child(
                div()
                    .w(px(ACTIONS_WIDTH))
                    .flex()
                    .flex_shrink_0()
                    .when(!self.stage, |view| view.child(heart))
                    .when(self.stage, |view| view.justify_end())
                    .child(self.file_actions(index, cx)),
            );

        self.collection_item(index, cx)
            .h_full()
            .w_full()
            .border_b_1()
            .border_color(paint(Role::Line))
            .text_size(px(text::SMALL))
            .when(selected, |view| view.bg(paint(Role::AccentSoft)))
            .when(!selected, |view| {
                view.hover(|style| style.bg(paint(Role::SurfaceHover)))
            })
            .child(content)
    }
}
