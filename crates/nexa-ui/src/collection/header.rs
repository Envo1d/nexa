//! The header of the list view. In the Library table it is the only control for
//! sorting and filtering; Incoming keeps the toolbar and a passive header.

use gpui::{
    App, ClickEvent, Context, Div, ElementId, FocusHandle, FontWeight, Window, div, prelude::*, px,
};
use nexa_appearance::{Role, paint, radius, text};
use nexa_catalog::catalog::SortMode;

use super::list::{
    ACTIONS_WIDTH, ARTIST_WIDTH, CHECK_WIDTH, COPYRIGHT_WIDTH, MODIFIED_WIDTH, PREVIEW_WIDTH,
    RESOLUTION_WIDTH, SIZE_WIDTH, cell, columns, tags_cell, title_cell,
};
use crate::{Gallery, motion, shell::icon};

mod menu;

pub(crate) use menu::ColumnMenu;

/// Hover group of one heading, so its hidden marks appear together.
const HEADINGS: [&str; 7] = [
    "heading-name",
    "heading-artist",
    "heading-copyright",
    "heading-tags",
    "heading-resolution",
    "heading-size",
    "heading-modified",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListColumn {
    Name,
    Artist,
    Copyright,
    Tags,
    Resolution,
    Size,
    Modified,
}

impl ListColumn {
    fn title(self) -> &'static str {
        nexa_util::i18n::text(match self {
            Self::Name => "Название",
            Self::Artist => "Автор",
            Self::Copyright => "Произведение",
            Self::Tags => "Теги",
            Self::Resolution => "Разрешение",
            Self::Size => "Размер",
            Self::Modified => "Изменён",
        })
    }

    /// The ascending and descending orders; tags cannot be sorted.
    fn orders(self) -> Option<(SortMode, SortMode)> {
        match self {
            Self::Name => Some((SortMode::NameAscending, SortMode::NameDescending)),
            Self::Artist => Some((SortMode::ArtistAscending, SortMode::ArtistDescending)),
            Self::Copyright => Some((SortMode::CopyrightAscending, SortMode::CopyrightDescending)),
            Self::Tags => None,
            Self::Resolution => Some((SortMode::LowestResolution, SortMode::HighestResolution)),
            Self::Size => Some((SortMode::SmallestFirst, SortMode::LargestFirst)),
            Self::Modified => Some((SortMode::Oldest, SortMode::Newest)),
        }
    }

    fn filterable(self) -> bool {
        self != Self::Name
    }
}

/// Keyboard focus of each column heading and of its filter button.
pub(crate) struct HeadingFocus {
    label: [FocusHandle; 7],
    funnel: [FocusHandle; 7],
}

impl HeadingFocus {
    pub(crate) fn new(cx: &mut App) -> Self {
        let stops = |cx: &mut App| std::array::from_fn(|_| cx.focus_handle().tab_stop(true));

        Self {
            label: stops(cx),
            funnel: stops(cx),
        }
    }
}

/// The order a click on a heading applies: ascending, descending, then the
/// default again. The date column is the default, so it only alternates.
fn next_order(current: SortMode, orders: (SortMode, SortMode)) -> SortMode {
    let (ascending, descending) = orders;
    if current == ascending {
        return descending;
    }
    if current == descending && descending != SortMode::Newest {
        return SortMode::Newest;
    }

    ascending
}

impl Gallery {
    fn column_filtered(&self, column: ListColumn) -> bool {
        use nexa_catalog::columns::Column;

        match column {
            ListColumn::Name => false,
            ListColumn::Artist => !self.column_filters.selected(Column::Artist).is_empty(),
            ListColumn::Copyright => !self.column_filters.selected(Column::Copyright).is_empty(),
            ListColumn::Tags => !self.column_filters.selected(Column::Tag).is_empty(),
            ListColumn::Resolution => self.facets.resolution != Default::default(),
            ListColumn::Size => self.facets.size != Default::default(),
            ListColumn::Modified => self.facets.age != Default::default(),
        }
    }

    fn sort_by(&mut self, sort: SortMode, cx: &mut Context<Self>) {
        self.sort = sort;
        tracing::debug!(
            operation = "collection_sort",
            order = ?sort,
            "Table sort changed"
        );
        self.refilter(true, cx);
        cx.notify();
    }

    fn heading(&self, column: ListColumn, window: &Window, cx: &mut Context<Self>) -> Div {
        let interactive = !self.stage;
        let group = HEADINGS[column as usize];
        let orders = column.orders();
        let ascending = orders.is_some_and(|(mode, _)| self.sort == mode);
        let descending = orders.is_some_and(|(_, mode)| self.sort == mode);
        let sorted = ascending || descending;
        let menu_open = self.column_menu_open(column);
        let filtered = interactive && self.column_filtered(column);

        let mark = if sorted {
            let name = if ascending { "arrow-up" } else { "arrow-down" };
            Some(div().flex().child(icon(name).size(px(14.0))))
        } else if interactive && orders.is_some() {
            Some(
                div()
                    .flex()
                    .opacity(0.0)
                    .group_hover(group, |style| style.opacity(0.7))
                    .child(icon("arrow-up-down").size(px(14.0))),
            )
        } else {
            None
        };
        let funnel = (interactive && column.filterable()).then(|| {
            let focus = &self.heading_focus.funnel[column as usize];
            // A hidden button still has to show where the keyboard is.
            let lit = filtered || menu_open || focus.is_focused(window);

            motion::button(("column-filter", column as usize))
                .with_focus(focus)
                .border_1()
                .border_color(nexa_appearance::clear())
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .size(px(22.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(paint(if lit {
                    Role::AccentSoft
                } else {
                    Role::SurfaceHover
                }))
                .text_color(paint(if lit { Role::Accent } else { Role::Muted }))
                .when(!lit, |view| {
                    view.opacity(0.0)
                        .group_hover(group, |style| style.opacity(1.0))
                })
                .child(icon("funnel").size(px(13.0)))
                .capture_any_mouse_down(cx.listener(move |this, _, _, _| {
                    this.column_menu_closing = this.column_menu_open(column);
                }))
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    let keyboard = matches!(event, ClickEvent::Keyboard(_));
                    if std::mem::take(&mut this.column_menu_closing) && !keyboard {
                        this.dismiss_column_menu(window, cx);
                        return;
                    }
                    this.open_column_menu(column, keyboard, window, cx);
                }))
        });
        // Tags cannot be sorted, so only their filter button takes focus.
        let sortable = orders.filter(|_| interactive);
        let label_focus = &self.heading_focus.label[column as usize];

        let id: ElementId = ("column-heading", column as usize).into();
        let label = motion::button(id)
            .when(sortable.is_some(), |view| view.with_focus(label_focus))
            .border_1()
            .border_color(nexa_appearance::clear())
            .group(group)
            .flex()
            .items_center()
            .gap(px(4.0))
            .h(px(28.0))
            .ml(px(-6.0))
            .px(px(5.0))
            .rounded(px(radius::SM))
            .when(menu_open, |view| view.bg(paint(Role::SurfaceHover)))
            .when(sorted, |view| {
                view.text_color(paint(Role::Accent))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when_some(sortable, |view, orders| {
                view.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sort_by(next_order(this.sort, orders), cx);
                    }))
            })
            .when(interactive, |view| {
                view.hover(|style| style.bg(paint(Role::SurfaceHover)))
            })
            .child(div().flex_shrink_0().child(column.title()))
            .children(mark)
            .children(funnel);

        div()
            .relative()
            .flex()
            .child(label)
            .children(self.column_menu_layer(column, cx))
    }

    pub(crate) fn list_header(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let fixed = |width: f32| unclipped(cell(width));

        columns()
            .h(px(36.0))
            .flex_shrink_0()
            .border_b_1()
            .border_color(paint(Role::Line))
            .text_size(px(text::CAPTION))
            .text_color(paint(Role::Muted))
            .child(cell(CHECK_WIDTH))
            .child(cell(PREVIEW_WIDTH))
            .child(unclipped(title_cell()).child(self.heading(ListColumn::Name, window, cx)))
            .child(fixed(ARTIST_WIDTH).child(self.heading(ListColumn::Artist, window, cx)))
            .child(fixed(COPYRIGHT_WIDTH).child(self.heading(ListColumn::Copyright, window, cx)))
            .child(unclipped(tags_cell()).child(self.heading(ListColumn::Tags, window, cx)))
            .child(fixed(RESOLUTION_WIDTH).child(self.heading(ListColumn::Resolution, window, cx)))
            .child(fixed(SIZE_WIDTH).child(self.heading(ListColumn::Size, window, cx)))
            .child(fixed(MODIFIED_WIDTH).child(self.heading(ListColumn::Modified, window, cx)))
            .child(cell(ACTIONS_WIDTH))
    }
}

/// The row cells clip their text; a heading reaches into the column gap.
fn unclipped(mut view: Div) -> Div {
    view.style().overflow = Default::default();

    view
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn a_heading_cycles_ascending_descending_and_default() {
        let orders = (SortMode::SmallestFirst, SortMode::LargestFirst);

        let first = next_order(SortMode::Newest, orders);
        let second = next_order(first, orders);
        let third = next_order(second, orders);

        assert_eq!(
            (first, second, third),
            (
                SortMode::SmallestFirst,
                SortMode::LargestFirst,
                SortMode::Newest
            )
        );
    }

    #[test]
    fn the_date_heading_alternates_around_the_default_order() {
        let orders = (SortMode::Oldest, SortMode::Newest);

        assert_eq!(next_order(SortMode::Newest, orders), SortMode::Oldest);
        assert_eq!(next_order(SortMode::Oldest, orders), SortMode::Newest);
    }
}
