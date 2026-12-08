use std::{collections::BTreeSet, path::PathBuf};

use gpui::{
    BoxShadow, Context, FocusHandle, IntoElement, MouseButton, Pixels, Point, Size, Window,
    anchored, deferred, div, point, prelude::*, px,
};
use nexa_appearance::{Role, paint, tint};

use super::{Gallery, TEXT, file_operations::Action, shell::icon};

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

pub(super) struct Menu {
    index: usize,
    source: PathBuf,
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
    Details,
}

struct Item {
    label: String,
    icon: &'static str,
    command: Command,
}

impl Item {
    /// The collection shortcut that runs the same command.
    fn shortcut(&self) -> Option<&'static str> {
        match self.command {
            Command::Compare => Some("C"),
            Command::Details => Some("I"),
            _ => None,
        }
    }
}

/// Maps a collection or menu key, including the same physical key of the
/// Russian layout, to its command.
fn key_command(key: &str) -> Option<Command> {
    match key {
        "c" | "с" => Some(Command::Compare),
        "i" | "ш" => Some(Command::Details),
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
    video: bool,
    native: bool,
    count: usize,
    compare: CompareChoice,
) -> Vec<Item> {
    let mut items = vec![
        Item {
            label: nexa_util::i18n::text(if stage {
                "Открыть"
            } else {
                "Открыть файл"
            })
            .into(),
            icon: "arrow",
            command: Command::File(Action::Open),
        },
        Item {
            label: nexa_util::i18n::text("Показать в Проводнике").into(),
            icon: "folder",
            command: Command::File(Action::Reveal),
        },
        Item {
            label: if stage && count > 1 {
                if nexa_util::i18n::english() {
                    format!("Distribute {count} files")
                } else {
                    format!("Распределить файлы: {count}")
                }
            } else {
                nexa_util::i18n::text(if stage {
                    "Распределить"
                } else {
                    "Изменить метаданные"
                })
                .into()
            },
            icon: if stage { "share" } else { "tag" },
            command: if stage {
                Command::Distribute
            } else {
                Command::Metadata
            },
        },
    ];

    if count == 1 {
        items.push(Item {
            label: nexa_util::i18n::text("Информация о файле").into(),
            icon: "info",
            command: Command::Details,
        });
    }
    if !stage && video {
        items.push(Item {
            label: nexa_util::i18n::text("Копировать имя файла").into(),
            icon: "copy",
            command: Command::File(Action::CopyName),
        });
    }
    if native && (!stage || count == 1) {
        items.push(Item {
            label: nexa_util::i18n::text(if stage {
                "Заменить в библиотеке…"
            } else {
                "Изменить порядок файлов"
            })
            .into(),
            icon: "arrow-up-down",
            command: Command::File(if stage {
                Action::Replace
            } else {
                Action::Order
            }),
        });
    }

    let compare_label = match compare {
        CompareChoice::Hidden => None,
        CompareChoice::Selected => Some("Сравнить"),
        CompareChoice::WithPinned => Some("Сравнить с запомненным"),
        CompareChoice::Pin => Some("Выбрать для сравнения"),
    };
    if let Some(label) = compare_label {
        items.push(Item {
            label: nexa_util::i18n::text(label).into(),
            icon: "copy",
            command: Command::Compare,
        });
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
            entry.video,
            entry.native_id.is_some(),
            targets.len(),
            compare,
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

    /// Opens or closes the file details window.
    fn toggle_details(&mut self, cx: &mut Context<Self>) -> bool {
        let busy = self.loading
            || self.file_operation.is_some()
            || self.distribution.is_some()
            || self.context_menu.is_some()
            || self.compare.is_some()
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
            || self.viewer;
        if busy || index >= self.entries.len() {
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
            self.dismiss_card_context_menu(window, cx);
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
        focus.focus(window);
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

    fn dismiss_card_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.context_menu.take()
            && menu.focus.is_focused(window)
            && let Some(focus) = menu.return_focus
        {
            focus.focus(window);
        }
        cx.notify();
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
            Command::Details => {
                if !self.selection.contains(&index) {
                    self.select_card(index, gpui::Modifiers::default());
                }
                self.selected = Some(index);
                self.details_open = true;
                cx.notify();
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
            || self.tag_editor.is_some()
            || self.compare.is_some()
            || self.settings.workflow.modal
            || self.viewer;
        let valid = !modal_open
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
        let active = menu.active;
        let position = menu.position;
        let focus = menu.focus.clone();

        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(8.))
                .child(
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
                        .gap(px(3.))
                        .w(px(252.))
                        .p(px(6.))
                        .border_1()
                        .border_color(paint(Role::LineStrong))
                        .rounded(px(10.))
                        .bg(paint(Role::SurfaceHover))
                        .text_color(paint(TEXT))
                        .shadow(vec![BoxShadow {
                            color: tint(Role::Shadow, 0x80).into(),
                            offset: point(px(0.), px(12.)),
                            blur_radius: px(36.),
                            spread_radius: px(0.),
                        }])
                        .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                            this.dismiss_card_context_menu(window, cx)
                        }))
                        .on_scroll_wheel(cx.listener(|this, _, window, cx| {
                            this.dismiss_card_context_menu(window, cx)
                        }))
                        .children(options.into_iter().enumerate().map(|(index, item)| {
                            let destructive = matches!(item.command, Command::File(Action::Delete));
                            div()
                                .id(("context-action", index))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .w_full()
                                .p(px(10.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .line_height(px(15.))
                                .text_color(paint(if destructive { Role::Danger } else { TEXT }))
                                .when(destructive, |row| {
                                    row.mt(px(3.))
                                        .border_t_1()
                                        .border_color(paint(Role::LineStrong))
                                })
                                .when(active == index, |row| row.bg(paint(Role::AccentSoft)))
                                .on_hover(cx.listener(move |this, hovered, _, cx| {
                                    if *hovered && let Some(menu) = this.context_menu.as_mut() {
                                        menu.active = index;
                                        cx.notify();
                                    }
                                }))
                                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                                .child(icon(item.icon).size(px(16.)).flex_shrink_0().text_color(
                                    paint(if destructive {
                                        Role::Danger
                                    } else {
                                        Role::TextAccent
                                    }),
                                ))
                                .child(div().flex_1().min_w_0().child(item.label.clone()))
                                .when_some(item.shortcut(), |row, shortcut| {
                                    row.child(
                                        div()
                                            .text_size(px(nexa_appearance::text::CAPTION))
                                            .text_color(paint(super::MUTED))
                                            .child(shortcut),
                                    )
                                })
                                // Act on the left release over the item, like a native
                                // menu, so one click runs it even when the press was
                                // spent on hover/focus bookkeeping.
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.choose_context_command(item.command, window, cx);
                                    }),
                                )
                        })),
                ),
        )
        .with_priority(50)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests;
