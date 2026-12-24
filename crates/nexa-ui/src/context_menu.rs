use std::{collections::BTreeSet, path::PathBuf};

use super::closing::Closing;
use gpui::{
    BoxShadow, Context, FocusHandle, IntoElement, MouseButton, Pixels, Point, Size, Window,
    anchored, deferred, div, point, prelude::*, px,
};
use nexa_appearance::{Role, paint, tint};

use super::{Gallery, TEXT, file_operations::Action, motion, shell::icon};

gpui::actions!(
    card_context,
    [MenuUp, MenuDown, MenuHome, MenuEnd, MenuConfirm, MenuCancel]
);

pub(super) fn init(cx: &mut gpui::App) {
    cx.bind_keys([
        gpui::KeyBinding::new("up", MenuUp, Some("NexaCardContextMenu")),
        gpui::KeyBinding::new("down", MenuDown, Some("NexaCardContextMenu")),
        gpui::KeyBinding::new("home", MenuHome, Some("NexaCardContextMenu")),
        gpui::KeyBinding::new("end", MenuEnd, Some("NexaCardContextMenu")),
        gpui::KeyBinding::new("enter", MenuConfirm, Some("NexaCardContextMenu")),
        gpui::KeyBinding::new("space", MenuConfirm, Some("NexaCardContextMenu")),
        gpui::KeyBinding::new("escape", MenuCancel, Some("NexaCardContextMenu")),
        gpui::KeyBinding::new("tab", MenuCancel, Some("NexaCardContextMenu")),
        gpui::KeyBinding::new("shift-tab", MenuCancel, Some("NexaCardContextMenu")),
    ]);
}

pub(crate) struct Menu {
    pub(crate) index: usize,
    pub(crate) source: PathBuf,
    stage: bool,
    position: Point<Pixels>,
    viewport: Size<Pixels>,
    focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    active: usize,
}

#[derive(Clone, Copy)]
enum Command {
    File(Action),
    Metadata,
    Distribute,
    Compare,
    Compress,
    Details,
    Favorite,
}

struct Item {
    label: String,
    icon: &'static str,
    command: Command,
    /// Why the item cannot run now; it is drawn disabled.
    blocked: Option<&'static str>,
}

/// What the Compress item of the menu will do.
#[derive(Clone, Copy, PartialEq)]
enum CompressChoice {
    Hidden,
    Ready,
    Blocked(&'static str),
}

impl Item {
    /// The key shown beside the item.
    fn shortcut(&self) -> Option<&'static str> {
        match self.command {
            Command::File(Action::Open) => Some("Enter"),
            Command::File(Action::Delete) => Some("Del"),
            Command::Compare => Some("C"),
            Command::Details => Some("I"),
            Command::Metadata => Some("E"),
            Command::Favorite => Some("F"),
            _ => None,
        }
    }

    /// Items that start a new group are separated by a rule.
    fn starts_group(&self) -> bool {
        matches!(
            self.command,
            Command::Compare | Command::File(Action::Delete)
        )
    }
}

/// Maps a collection or menu key, including the same physical key of the
/// Russian layout, to its command.
fn key_command(key: &str) -> Option<Command> {
    match key {
        "c" | "с" => Some(Command::Compare),
        "i" | "ш" => Some(Command::Details),
        "e" | "у" => Some(Command::Metadata),
        "f" | "а" => Some(Command::Favorite),
        "delete" => Some(Command::File(Action::Delete)),
        _ => None,
    }
}

/// What the Compare item of the menu will do.
#[derive(Clone, Copy, PartialEq)]
enum CompareChoice {
    Hidden,
    Selected,
    WithPinned,
    Pin,
}

/// `CardContextMenu.vue`: Replace and file order need a catalog row
/// (`item.nativeId`), so demo records never show them.
fn items(
    stage: bool,
    native: bool,
    count: usize,
    compare: CompareChoice,
    favorite: bool,
    compress: CompressChoice,
) -> Vec<Item> {
    let item = |label: &str, icon: &'static str, command: Command| Item {
        label: nexa_util::i18n::text(label).into(),
        icon,
        command,
        blocked: None,
    };

    let mut items = vec![item(
        "Открыть",
        "external-link",
        Command::File(Action::Open),
    )];
    if count == 1 {
        items.push(item("Сведения", "info", Command::Details));
    }
    items.push(item(
        "Показать в проводнике",
        "folder",
        Command::File(Action::Reveal),
    ));

    let compare_label = match compare {
        CompareChoice::Hidden => None,
        CompareChoice::Selected => Some("Сравнить"),
        CompareChoice::WithPinned => Some("Сравнить с запомненным"),
        CompareChoice::Pin => Some("Выбрать для сравнения"),
    };
    if let Some(label) = compare_label {
        items.push(item(label, "copy", Command::Compare));
    }

    if stage {
        let label = if count > 1 {
            format!(
                "{} {}",
                nexa_util::i18n::text("Распределить"),
                nexa_util::i18n::files(count)
            )
        } else {
            nexa_util::i18n::text("Распределить").into()
        };
        items.push(Item {
            label,
            icon: "staging",
            command: Command::Distribute,
            blocked: None,
        });
        if native && count == 1 {
            items.push(item(
                "Заменить в библиотеке…",
                "replace",
                Command::File(Action::Replace),
            ));
        }
    } else {
        let mut edit = item("Изменить сведения", "tag", Command::Metadata);
        if count > 1 {
            edit.label = format!("{} ({count})", edit.label);
        }
        items.push(edit);
        if native {
            items.push(item(
                "Изменить порядок файлов",
                "arrow-up-down",
                Command::File(Action::Order),
            ));
            if count > 1 {
                items.push(item(
                    "Упорядочить по дате…",
                    "arrow-up-down",
                    Command::File(Action::OrderByDate),
                ));
            }
        }
        if compress != CompressChoice::Hidden {
            let mut entry = item("Сжать видео…", "video", Command::Compress);
            if let CompressChoice::Blocked(reason) = compress {
                entry.blocked = Some(reason);
            }
            items.push(entry);
        }
        let label = if favorite {
            "Убрать из избранного"
        } else {
            "В избранное"
        };
        items.push(item(label, "heart", Command::Favorite));
    }

    items.push(Item {
        label: if count > 1 {
            if nexa_util::i18n::english() {
                format!("Delete {count} files")
            } else {
                format!("Удалить файлы: {count}")
            }
        } else {
            nexa_util::i18n::text("Удалить файл").into()
        },
        icon: "trash",
        command: Command::File(Action::Delete),
        blocked: None,
    });

    items
}

impl Gallery {
    fn menu_items(&self, index: usize, stage: bool) -> Vec<Item> {
        let Some(entry) = self.entries.get(index) else {
            return Vec::new();
        };
        let targets = self.command_targets(index);
        let compare = match targets.len() {
            1 if self.compare_pin_for(index).is_some() => CompareChoice::WithPinned,
            1 => CompareChoice::Pin,
            2 => CompareChoice::Selected,
            _ => CompareChoice::Hidden,
        };

        items(
            stage,
            entry.native_id.is_some(),
            targets.len(),
            compare,
            targets
                .iter()
                .all(|&index| self.entries.get(index).is_some_and(|entry| entry.favorite)),
            match (
                self.video_targets(&targets).is_empty(),
                self.compression_hint(),
            ) {
                (true, _) => CompressChoice::Hidden,
                (false, None) => CompressChoice::Ready,
                (false, Some(reason)) => CompressChoice::Blocked(reason),
            },
        )
    }

    /// The selection when it contains `index`, otherwise that file alone.
    fn command_targets(&self, index: usize) -> Vec<usize> {
        if self.selection.contains(&index) {
            self.selection
                .iter()
                .copied()
                .filter(|&index| index < self.entries.len())
                .collect()
        } else {
            vec![index]
        }
    }

    /// Catalog ids of the videos among the targets.
    fn video_targets(&self, targets: &[usize]) -> Vec<i64> {
        targets
            .iter()
            .filter_map(|&index| self.entries.get(index))
            .filter(|entry| entry.video)
            .filter_map(|entry| entry.native_id)
            .collect()
    }

    /// Opens the details window for one file.
    pub(super) fn show_details(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.selection.contains(&index) {
            self.select_card(index, gpui::Modifiers::default());
        }
        self.selected = Some(index);
        self.details_open = true;
        cx.notify();
    }

    /// Opens or closes the file details window.
    fn toggle_details(&mut self, cx: &mut Context<Self>) -> bool {
        let busy = self.loading
            || self.file_operation.is_some()
            || self.distribution.is_some()
            || self.context_menu.is_some()
            || self.compare.is_some()
            || self.compression_dialog_open()
            || self.viewer;
        let nothing_selected = self.selected.is_none() && self.selection.is_empty();
        if busy || (!self.details_open && nothing_selected) {
            return false;
        }

        self.details_open = !self.details_open;
        cx.notify();

        true
    }

    /// Runs a card command from the keyboard while the collection has focus.
    pub(super) fn run_collection_shortcut(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(key, "i" | "ш") {
            return self.toggle_details(cx);
        }
        let Some(command) = key_command(key) else {
            return false;
        };
        let Some(index) = self.selected.or_else(|| self.selection.first().copied()) else {
            return false;
        };
        let busy = self.loading
            || self.file_operation.is_some()
            || self.distribution.is_some()
            || self.context_menu.is_some()
            || self.compare.is_some()
            || self.compression_dialog_open()
            || self.viewer;
        let foreign = self.stage && matches!(command, Command::Metadata | Command::Favorite);
        let covered = self.settings_open
            || self.health_open
            || self.taxonomy_open
            || self.duplicates_open
            || self.large_files_open
            || self.details_open;
        if busy || foreign || covered || index >= self.entries.len() {
            return false;
        }

        self.run_context_command(index, command, window, cx);

        true
    }

    fn context_menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.context_menu.as_ref() else {
            return;
        };
        let Some(entry) = self.entries.get(menu.index) else {
            self.dismiss_card_context_menu(window, cx);
            return;
        };
        if self.stage != menu.stage || entry.path != menu.source {
            self.dismiss_card_context_menu(window, cx);
            return;
        }
        let options = self.menu_items(menu.index, menu.stage);
        if key == "escape" {
            self.cancel_card_context_menu(window, cx);
        } else if key == "enter" {
            self.choose_context_command(options[menu.active].command, window, cx);
        } else if let Some(menu) = self.context_menu.as_mut() {
            menu.active = match key {
                "up" => (menu.active + options.len() - 1) % options.len(),
                "down" => (menu.active + 1) % options.len(),
                "home" => 0,
                "end" => options.len() - 1,
                _ => return,
            };
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn open_card_context_menu(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || self.file_operation.is_some() || self.distribution.is_some() {
            return;
        }
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        let source = entry.path.clone();
        if !self.selection.contains(&index) {
            super::selection::select_many(
                &mut self.selection,
                &mut self.selected,
                &mut self.selection_anchor,
                BTreeSet::from([index]),
                false,
            );
        }
        let return_focus = self
            .context_menu
            .take()
            .and_then(|menu| menu.return_focus)
            .or_else(|| window.focused(cx));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.marquee = None;
        self.search_suggestions.open = false;
        self.context_menu = Some(Menu {
            index,
            source,
            stage: self.stage,
            position,
            viewport: window.viewport_size(),
            focus,
            return_focus,
            active: 0,
        });
        tracing::debug!(
            operation = "card_context_menu",
            stage = self.stage,
            "File context menu opened"
        );
        cx.notify();
    }

    /// Closes a menu the user dismissed, which fades out.
    fn cancel_card_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.dismiss_card_context_menu(window, cx) {
            self.leave(Closing::CardMenu(Box::new(menu)));
        }
    }

    /// Closes the menu at once, so that it is not on screen for what follows.
    fn dismiss_card_context_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Menu> {
        let menu = self.context_menu.take()?;
        if menu.focus.is_focused(window)
            && let Some(focus) = &menu.return_focus
        {
            focus.focus(window, cx);
        }
        cx.notify();

        Some(menu)
    }

    fn choose_context_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.context_menu.as_ref() else {
            return;
        };
        let index = menu.index;
        let stage = menu.stage;
        let source = menu.source.clone();
        let valid = self.stage == menu.stage
            && self
                .entries
                .get(index)
                .is_some_and(|entry| entry.path == menu.source);
        self.dismiss_card_context_menu(window, cx);
        if !valid {
            return;
        }

        // Modals blur a capture of this window's last presented frame
        // (`modal_backdrop::capture`). Run the command only after a frame
        // without the menu has been presented, or the menu appears in the
        // backdrop of the dialog it opened.
        cx.on_next_frame(window, move |_, window, cx| {
            window.refresh();
            cx.on_next_frame(window, move |this, window, cx| {
                let still_valid = this.stage == stage
                    && this.context_menu.is_none()
                    && this
                        .entries
                        .get(index)
                        .is_some_and(|entry| entry.path == source);
                if still_valid {
                    this.run_context_command(index, command, window, cx);
                } else {
                    tracing::debug!(
                        operation = "card_context_menu",
                        "Context command dropped after the collection changed"
                    );
                }
            });
        });
    }

    fn run_context_command(
        &mut self,
        index: usize,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            Command::File(action) => self.run_file_action(index, action, window, cx),
            Command::Metadata => self.edit_file_metadata(index, window, cx),
            Command::Distribute => {
                if !self.selection.contains(&index) {
                    self.select_card(index, gpui::Modifiers::default());
                }
                self.open_distribution(window, cx);
            }
            Command::Compare => self.compare_files(index, window, cx),
            Command::Details => self.show_details(index, cx),
            Command::Compress => {
                let ids = self.video_targets(&self.command_targets(index));
                self.open_compression(ids, window, cx);
            }
            Command::Favorite => {
                let targets = self.command_targets(index);
                self.set_favorites(&targets, cx);
            }
        }
    }

    pub(super) fn card_context_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(menu) = self.context_menu.as_ref() else {
            return div().into_any_element();
        };
        // A card menu never outlives the dialog its item opened (Vue clears
        // `context` before handling any action).
        let modal_open = self.file_operation.is_some()
            || self.distribution.is_some()
            || self.compare.is_some()
            || self.settings.workflow.modal
            || self.viewer;
        // A menu that is fading out has already given up the focus.
        let leaving = self.exit > 0.0;
        let valid = leaving
            || !modal_open
                && menu.stage == self.stage
                && window.is_window_active()
                && menu.viewport == window.viewport_size()
                && menu.focus.is_focused(window)
                && self
                    .entries
                    .get(menu.index)
                    .is_some_and(|entry| entry.path == menu.source);
        if !valid {
            self.dismiss_card_context_menu(window, cx);
            return div().into_any_element();
        }
        let options = self.menu_items(menu.index, menu.stage);
        let count = self.command_targets(menu.index).len();
        let heading = (count > 1).then(|| {
            if nexa_util::i18n::english() {
                format!("Selected: {count}")
            } else {
                format!("Выбрано: {count}")
            }
        });
        let active = menu.active;
        let position = menu.position;
        let focus = menu.focus.clone();

        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(8.))
                .child(motion::menu_in(
                    div()
                        .id("card-context-menu")
                        .key_context("NexaCardContextMenu")
                        .on_action(cx.listener(|this, _: &MenuUp, window, cx| {
                            this.context_menu_key("up", window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &MenuDown, window, cx| {
                            this.context_menu_key("down", window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &MenuHome, window, cx| {
                            this.context_menu_key("home", window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &MenuEnd, window, cx| {
                            this.context_menu_key("end", window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &MenuConfirm, window, cx| {
                            this.context_menu_key("enter", window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &MenuCancel, window, cx| {
                            this.context_menu_key("escape", window, cx)
                        }))
                        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                            let key = event.keystroke.key.as_str();
                            if event.keystroke.modifiers.modified() {
                                return;
                            }
                            if let Some(command) = key_command(key) {
                                cx.stop_propagation();
                                this.choose_context_command(command, window, cx);
                            }
                        }))
                        .track_focus(&focus)
                        .occlude()
                        .flex()
                        .flex_col()
                        .w(px(280.))
                        .p(px(6.))
                        .border_1()
                        .border_color(paint(Role::LineStrong))
                        .rounded(px(nexa_appearance::radius::MD))
                        .bg(paint(Role::SurfaceRaised))
                        .text_color(paint(TEXT))
                        .shadow(vec![BoxShadow {
                            color: tint(Role::Shadow, 0x80).into(),
                            offset: point(px(0.), px(12.)),
                            blur_radius: px(36.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                        .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                            this.cancel_card_context_menu(window, cx)
                        }))
                        .on_scroll(cx.listener(|this, _, window, cx| {
                            this.cancel_card_context_menu(window, cx)
                        }))
                        .when_some(heading, |view, heading| {
                            view.child(
                                div()
                                    .px(px(8.))
                                    .py(px(4.))
                                    .text_size(px(nexa_appearance::text::CAPTION))
                                    .text_color(paint(super::MUTED))
                                    .child(heading),
                            )
                        })
                        .children(options.into_iter().enumerate().flat_map(|(index, item)| {
                            let destructive = matches!(item.command, Command::File(Action::Delete));
                            let rule = item.starts_group().then(|| {
                                div()
                                    .h(px(1.))
                                    .my(px(4.))
                                    .bg(paint(Role::Line))
                                    .into_any_element()
                            });
                            let row = div()
                                .id(("context-action", index))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .w_full()
                                .h(px(32.))
                                .px(px(8.))
                                .rounded(px(nexa_appearance::radius::SM))
                                .cursor_pointer()
                                .when_some(item.blocked, |row, reason| {
                                    row.opacity(0.35)
                                        .cursor_default()
                                        .tooltip(move |window, cx| {
                                            gpui_component::tooltip::Tooltip::new(reason)
                                                .build(window, cx)
                                        })
                                })
                                .text_size(px(nexa_appearance::text::SMALL))
                                .line_height(px(16.))
                                .text_color(paint(if destructive { Role::Danger } else { TEXT }))
                                .when(active == index, |row| row.bg(paint(Role::SurfaceHover)))
                                .on_hover(cx.listener(move |this, hovered, _, cx| {
                                    if *hovered && let Some(menu) = this.context_menu.as_mut() {
                                        menu.active = index;
                                        cx.notify();
                                    }
                                }))
                                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                                .child(icon(item.icon).size(px(16.)).flex_shrink_0().text_color(
                                    paint(if destructive { Role::Danger } else { TEXT }),
                                ))
                                .child(div().flex_1().min_w_0().child(item.label.clone()))
                                .when_some(item.shortcut(), |row, shortcut| {
                                    row.child(crate::controls::key_hint(shortcut))
                                })
                                // Act on the left release over the item, like a native
                                // menu, so one click runs it even when the press was
                                // spent on hover/focus bookkeeping.
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        if item.blocked.is_none() {
                                            this.choose_context_command(item.command, window, cx);
                                        }
                                    }),
                                );

                            rule.into_iter().chain([row.into_any_element()])
                        }))
                        .when(leaving, |view| view.child(motion::blocker())),
                    "card-context-menu-in",
                    self.exit,
                )),
        )
        .with_priority(50)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests;
