//! The menu of one table column: its two orders and its filter, either one
//! choice of a range or a searchable list of names with their file counts.

use gpui::{
    AnyElement, App, BoxShadow, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent,
    ScrollHandle, Stateful, Subscription, Window, anchored, deferred, div, point, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use nexa_appearance::{Role, paint, radius, text, tint};
use nexa_catalog::{
    catalog::SortMode,
    catalog_db::{self, Scope},
    columns::{Column, NO_VALUE},
    facets::Facets,
};

use super::ListColumn;
use crate::{
    Gallery, controls,
    filters::{AGES, RESOLUTIONS, SIZES, age_label, resolution_label, size_label},
    shell::icon,
};

/// Height of the name list before it scrolls.
const LIST_HEIGHT: f32 = 256.0;

/// One range choice: its label, whether it is set, and how to set it.
type RangeChoice = (&'static str, bool, Box<dyn Fn(&mut Facets)>);

pub(crate) struct ColumnMenu {
    column: ListColumn,
    names: Option<NameList>,
    /// The item the arrow keys are on; none until the keyboard is used.
    active: Option<usize>,
    focus: FocusHandle,
    /// Where focus returns when the menu closes.
    restore: Option<FocusHandle>,
    scroll: ScrollHandle,
}

/// What one menu position does, in the order the arrow keys walk them.
enum Item {
    Order(SortMode),
    Range(Box<dyn Fn(&mut Facets)>),
    Name(Column, String),
    Reset(Column),
}

struct NameList {
    column: Column,
    values: Vec<(String, usize)>,
    loading: bool,
    search: Entity<InputState>,
    _changes: Subscription,
}

fn name_column(column: ListColumn) -> Option<Column> {
    match column {
        ListColumn::Artist => Some(Column::Artist),
        ListColumn::Copyright => Some(Column::Copyright),
        ListColumn::Tags => Some(Column::Tag),
        _ => None,
    }
}

fn search_hint(column: Column) -> &'static str {
    nexa_util::i18n::text(match column {
        Column::Artist => "Найти автора",
        Column::Copyright => "Найти произведение",
        Column::Tag => "Найти тег",
    })
}

fn missing_label(column: Column) -> &'static str {
    nexa_util::i18n::text(match column {
        Column::Artist => "Без автора",
        Column::Copyright => "Без произведения",
        Column::Tag => "Без тегов",
    })
}

fn row(id: impl Into<gpui::ElementId>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(10.0))
        .h(px(32.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(nexa_appearance::clear())
        .text_size(px(text::SMALL))
        .cursor_pointer()
        .when(active, |view| view.bg(paint(Role::AccentSoft)))
        .when(!active, |view| {
            view.hover(|style| style.bg(paint(Role::SurfaceHover)))
        })
}

fn divider() -> Div {
    div()
        .h(px(1.0))
        .flex_shrink_0()
        .my(px(6.0))
        .bg(paint(Role::Line))
}

impl Gallery {
    pub(crate) fn column_menu_open(&self, column: ListColumn) -> bool {
        self.column_menu
            .as_ref()
            .is_some_and(|menu| menu.column == column)
    }

    pub(crate) fn close_column_menu(&mut self) -> bool {
        self.column_menu.take().is_some()
    }

    /// Closes the menu and returns focus to the control it was opened from.
    pub(crate) fn dismiss_column_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(menu) = self.column_menu.take() else {
            return false;
        };
        if let Some(restore) = menu.restore {
            restore.focus(window, cx);
        }
        cx.notify();

        true
    }

    pub(super) fn open_column_menu(
        &mut self,
        column: ListColumn,
        keyboard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let restore = window.focused(cx);
        let focus = cx.focus_handle();
        let names = name_column(column).map(|names| {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder(search_hint(names)));
            let changes = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });

            NameList {
                column: names,
                values: Vec::new(),
                loading: true,
                search,
                _changes: changes,
            }
        });
        let pending = names.as_ref().map(|list| list.column);

        match &names {
            Some(list) => list
                .search
                .update(cx, |search, cx| search.focus(window, cx)),
            None => focus.focus(window, cx),
        }
        self.column_menu = Some(ColumnMenu {
            column,
            names,
            active: keyboard.then_some(0),
            focus,
            restore,
            scroll: ScrollHandle::new(),
        });
        if let Some(names) = pending {
            self.load_column_values(column, names, cx);
        }
        cx.notify();
    }

    fn load_column_values(&mut self, column: ListColumn, names: Column, cx: &mut Context<Self>) {
        if !self.native_catalog {
            let values = session_values(self, names);
            self.apply_column_values(column, values);
            return;
        }

        let config = self.settings.store.config().clone();
        let paths = self.settings.store.paths().clone();
        let scope = if self.favorites_only {
            Scope::Favorites
        } else {
            Scope::Gallery
        };
        let task = cx
            .background_executor()
            .spawn(async move { catalog_db::column_values(&paths, &config, scope, names) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(values) => this.apply_column_values(column, values),
                    Err(error) => {
                        tracing::error!(
                            operation = "column_values",
                            reason = %error,
                            "Column filter values could not be loaded"
                        );
                        this.close_column_menu();
                        this.toast_error(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_column_values(&mut self, column: ListColumn, values: Vec<(String, usize)>) {
        // The menu may have been closed or moved on while the names loaded.
        let list = self
            .column_menu
            .as_mut()
            .filter(|menu| menu.column == column)
            .and_then(|menu| menu.names.as_mut());
        if let Some(list) = list {
            list.values = values;
            list.loading = false;
        }
    }

    fn column_menu_items(&self, menu: &ColumnMenu, cx: &App) -> Vec<Item> {
        let mut items = Vec::new();
        if let Some((ascending, descending)) = menu.column.orders() {
            items.push(Item::Order(ascending));
            items.push(Item::Order(descending));
        }

        match &menu.names {
            Some(list) => {
                items.extend(
                    shown_names(list, cx)
                        .into_iter()
                        .map(|(name, _, _)| Item::Name(list.column, name.to_owned())),
                );
                items.push(Item::Reset(list.column));
            }
            None => items.extend(
                range_values(menu.column, self.facets)
                    .into_iter()
                    .map(|(_, _, apply)| Item::Range(apply)),
            ),
        }

        items
    }

    fn run_menu_item(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        match item {
            Item::Order(mode) => {
                self.dismiss_column_menu(window, cx);
                self.sort_by(mode, cx);
            }
            Item::Range(apply) => {
                self.dismiss_column_menu(window, cx);
                self.change_facets(&apply, cx);
            }
            Item::Name(column, name) => {
                self.column_filters.toggle(column, &name);
                self.change_facets(|_| {}, cx);
            }
            Item::Reset(column) => {
                self.column_filters.clear(column);
                self.change_facets(|_| {}, cx);
            }
        }
    }

    /// Arrows walk the items and Enter runs one. In a range menu Space runs it
    /// too; in a name menu Space belongs to the search field.
    fn column_menu_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.column_menu.as_ref() else {
            return;
        };
        if event.keystroke.modifiers.modified() {
            return;
        }

        let key = event.keystroke.key.as_str();
        let searching = menu.names.is_some();
        let mut items = self.column_menu_items(menu, cx);
        let count = items.len();
        let active = menu.active.filter(|index| *index < count);

        match key {
            "up" | "down" | "home" | "end" if count > 0 => {
                if searching && matches!(key, "home" | "end") {
                    return;
                }
                let next = match key {
                    "up" => active.map_or(count - 1, |index| (index + count - 1) % count),
                    "down" => active.map_or(0, |index| (index + 1) % count),
                    "home" => 0,
                    _ => count - 1,
                };
                let orders = if menu.column.orders().is_some() { 2 } else { 0 };
                if searching && next >= orders && next + 1 < count {
                    menu.scroll.scroll_to_item(next - orders);
                }
                if let Some(menu) = self.column_menu.as_mut() {
                    menu.active = Some(next);
                }
                cx.notify();
            }
            "enter" | "space" => {
                if searching && key == "space" {
                    return;
                }
                if let Some(index) = active {
                    let item = items.swap_remove(index);
                    self.run_menu_item(item, window, cx);
                }
            }
            "escape" => {
                self.dismiss_column_menu(window, cx);
            }
            _ => return,
        }

        window.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn column_menu_layer(
        &self,
        column: ListColumn,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let menu = self
            .column_menu
            .as_ref()
            .filter(|menu| menu.column == column)?;
        let width = if menu.names.is_some() { 260.0 } else { 220.0 };

        let mut panel = div()
            .id("column-menu")
            .flex()
            .flex_col()
            .w(px(width))
            .p(px(6.0))
            .occlude()
            .track_focus(&menu.focus)
            .capture_key_down(cx.listener(|this, event, window, cx| {
                this.column_menu_key(event, window, cx);
            }))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(paint(Role::LineStrong))
            .bg(paint(Role::SurfaceRaised))
            .text_color(paint(Role::Text))
            .font_weight(FontWeight::NORMAL)
            .shadow(vec![BoxShadow {
                color: tint(Role::Shadow, 0x8c).into(),
                offset: point(px(0.0), px(20.0)),
                blur_radius: px(56.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.dismiss_column_menu(window, cx);
            }));

        if let Some((ascending, descending)) = column.orders() {
            let orders = [
                ("column-ascending", "arrow-up", "По возрастанию", ascending),
                ("column-descending", "arrow-down", "По убыванию", descending),
            ];
            for (index, (id, name, label, mode)) in orders.into_iter().enumerate() {
                panel = panel.child(
                    ringed(row(id, self.sort == mode), menu.active == Some(index))
                        .child(icon(name).size(px(16.0)))
                        .child(nexa_util::i18n::text(label))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.run_menu_item(Item::Order(mode), window, cx);
                        })),
                );
            }
            panel = panel.child(divider());
        }

        let panel = match &menu.names {
            Some(list) => self.name_choices(panel, menu, list, cx),
            None => self.range_choices(panel, menu, cx),
        };

        Some(div().absolute().top(px(32.0)).left(px(-6.0)).child(
            deferred(anchored().snap_to_window_with_margin(px(8.0)).child(panel)).with_priority(40),
        ))
    }

    /// Resolution, size and date offer one range at a time.
    fn range_choices(
        &self,
        panel: Stateful<Div>,
        menu: &ColumnMenu,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let column = menu.column;
        let first = if column.orders().is_some() { 2 } else { 0 };
        let choices = range_values(column, self.facets);
        let active = menu.active;

        let heading = div()
            .px(px(8.0))
            .py(px(4.0))
            .text_size(px(text::CAPTION))
            .text_color(paint(Role::Muted))
            .child(nexa_util::i18n::text("Показывать файлы"));

        panel
            .child(heading)
            .children(
                choices
                    .into_iter()
                    .enumerate()
                    .map(|(index, (label, chosen, apply))| {
                        let mark = div()
                            .flex()
                            .w(px(16.0))
                            .text_color(paint(Role::Accent))
                            .when(chosen, |view| view.child(icon("check").size(px(16.0))));

                        ringed(
                            row(("column-choice", index), chosen),
                            active == Some(first + index),
                        )
                        .child(mark)
                        .child(label)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.dismiss_column_menu(window, cx);
                                this.change_facets(&apply, cx);
                            },
                        ))
                    }),
            )
    }

    /// Author, work and tags offer any number of names.
    fn name_choices(
        &self,
        panel: Stateful<Div>,
        menu: &ColumnMenu,
        list: &NameList,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let column = list.column;
        let selected = self.column_filters.selected(column);
        let shown = shown_names(list, cx);
        let first = if menu.column.orders().is_some() { 2 } else { 0 };
        let reset_position = first + shown.len();

        let search = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.0))
            .h(px(32.0))
            .mx(px(2.0))
            .mb(px(6.0))
            .px(px(10.0))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(paint(Role::Line))
            .child(icon("search").size(px(16.0)).text_color(paint(Role::Muted)))
            .child(
                Input::new(&list.search)
                    .appearance(false)
                    .flex_1()
                    .px(px(0.0)),
            );

        let items: Vec<AnyElement> = shown
            .into_iter()
            .enumerate()
            .map(|(index, (name, count, label))| {
                let chosen = selected.iter().any(|item| item == name);
                let name = name.to_owned();
                let check = div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .size(px(16.0))
                    .rounded(px(radius::SM))
                    .border_1()
                    .border_color(paint(if chosen {
                        Role::AccentFill
                    } else {
                        Role::LineStrong
                    }))
                    .when(chosen, |view| {
                        view.bg(paint(Role::AccentFill))
                            .text_color(paint(Role::OnAccent))
                            .child(icon("check").size(px(12.0)))
                    });

                ringed(
                    row(("column-name", index), false),
                    menu.active == Some(first + index),
                )
                .child(check)
                .child(div().flex_1().min_w_0().truncate().child(label.to_owned()))
                .child(
                    div()
                        .text_size(px(text::CAPTION))
                        .text_color(paint(Role::Muted))
                        .child(count.to_string()),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.run_menu_item(Item::Name(column, name.clone()), window, cx);
                }))
                .into_any_element()
            })
            .collect();

        let chosen = nexa_util::i18n::text("Выбрано: {count}")
            .replace("{count}", &selected.len().to_string());
        let footer = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .px(px(8.0))
                    .text_size(px(text::CAPTION))
                    .text_color(paint(Role::Muted))
                    .child(chosen),
            )
            .child(
                controls::button("column-reset", nexa_util::i18n::text("Сбросить"))
                    .h(px(28.0))
                    .px(px(10.0))
                    .bg(nexa_appearance::clear())
                    .border_color(if menu.active == Some(reset_position) {
                        paint(Role::Accent)
                    } else {
                        nexa_appearance::clear()
                    })
                    .text_color(paint(Role::Muted))
                    .text_size(px(text::CAPTION))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_menu_item(Item::Reset(column), window, cx);
                    })),
            );

        let loading = list.loading.then(|| {
            row("column-loading", false)
                .text_color(paint(Role::Muted))
                .child(nexa_util::i18n::text("Загрузка…"))
        });

        panel
            .child(search)
            .child(
                div()
                    .id("column-names")
                    .track_scroll(&menu.scroll)
                    .flex()
                    .flex_col()
                    .max_h(px(LIST_HEIGHT))
                    .overflow_y_scroll()
                    .children(loading)
                    .children(items),
            )
            .child(divider())
            .child(footer)
    }
}

/// Outlines the item the arrow keys are on.
fn ringed(row: Stateful<Div>, active: bool) -> Stateful<Div> {
    row.when(active, |view| view.border_color(paint(Role::Accent)))
}

/// The choices of a resolution, size or date column.
fn range_values(column: ListColumn, facets: Facets) -> Vec<RangeChoice> {
    match column {
        ListColumn::Resolution => RESOLUTIONS
            .into_iter()
            .map(|value| {
                let apply: Box<dyn Fn(&mut Facets)> =
                    Box::new(move |facets| facets.resolution = value);
                (resolution_label(value), facets.resolution == value, apply)
            })
            .collect(),
        ListColumn::Size => SIZES
            .into_iter()
            .map(|value| {
                let apply: Box<dyn Fn(&mut Facets)> = Box::new(move |facets| facets.size = value);
                (size_label(value), facets.size == value, apply)
            })
            .collect(),
        _ => AGES
            .into_iter()
            .map(|value| {
                let apply: Box<dyn Fn(&mut Facets)> = Box::new(move |facets| facets.age = value);
                (age_label(value), facets.age == value, apply)
            })
            .collect(),
    }
}

/// The names that match the search field, with their counts and labels.
fn shown_names<'a>(list: &'a NameList, cx: &App) -> Vec<(&'a str, usize, &'a str)> {
    let wanted = nexa_util::naming::name_key(&list.search.read(cx).value());

    list.values
        .iter()
        .map(|(name, count)| {
            let label = if name == NO_VALUE {
                missing_label(list.column)
            } else {
                name.as_str()
            };
            (name.as_str(), *count, label)
        })
        .filter(|(_, _, label)| nexa_util::naming::name_key(label).contains(&wanted))
        .collect()
}

/// The names of the session-only collection, counted like the catalog's.
fn session_values(gallery: &Gallery, column: Column) -> Vec<(String, usize)> {
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    let mut without = 0;

    for entry in &gallery.entries {
        if gallery.favorites_only && !entry.favorite {
            continue;
        }

        let names: Vec<&str> = match column {
            Column::Artist => entry.details.artist.iter().map(String::as_str).collect(),
            Column::Copyright => entry
                .details
                .copyrights
                .iter()
                .map(String::as_str)
                .collect(),
            Column::Tag => entry.tags.iter().map(String::as_str).collect(),
        };
        if names.is_empty() {
            without += 1;
        }
        for name in names {
            *counts.entry(name).or_default() += 1;
        }
    }

    let mut values: Vec<(String, usize)> = counts
        .into_iter()
        .map(|(name, count)| (name.to_owned(), count))
        .collect();
    values.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    if without > 0 {
        values.push((NO_VALUE.to_owned(), without));
    }

    values
}
