//! "Order by date": renumbers the selected Library files of each managed
//! naming group by a stored file date. The selected files only exchange the
//! index slots they already occupy; the other files of a group keep theirs.

use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, Local};
use gpui::{AnyElement, Context, Div, Window, div, prelude::*, px, relative};
use nexa_appearance::{Role, paint, text};
use nexa_library::disk_sync::{
    DateDirection, DateField, DateOrderFile, DateOrderGroup, OrderUpdate,
};

use super::{
    Gallery,
    presentation::{cancel_button, close_button, dialog_footer},
};
use crate::{ACCENT, LINE, MUTED, TEXT, controls, motion, shell::icon};

const THUMB_WIDTH: f32 = 80.0;
const THUMB_HEIGHT: f32 = 46.0;
const THUMB_RADIUS: f32 = 6.0;

/// Groups loaded for the dialog and the choices that decide their new order.
pub(super) struct DateOrderState {
    field: DateField,
    direction: DateDirection,
    groups: Vec<DateOrderGroup>,
    /// Position of each group file in the Library list, for its picture.
    pub(super) entries: HashMap<i64, usize>,
}

impl DateOrderState {
    pub(super) fn new() -> Self {
        Self {
            field: DateField::Modified,
            direction: DateDirection::OldestFirst,
            groups: Vec::new(),
            entries: HashMap::new(),
        }
    }

    fn plans(&self) -> Vec<Vec<i64>> {
        self.groups
            .iter()
            .map(|group| group.plan(self.field, self.direction))
            .collect()
    }

    /// Persistable orders of the groups whose numbers would change.
    fn updates(&self) -> Vec<OrderUpdate> {
        self.groups
            .iter()
            .zip(self.plans())
            .filter_map(|(group, ids)| {
                let expected_ids = group.expected_ids();

                (ids != expected_ids).then(|| OrderUpdate {
                    key: group.key.clone(),
                    expected_ids,
                    ids,
                })
            })
            .collect()
    }

    /// How many files get another number.
    fn changed_files(&self) -> usize {
        self.groups
            .iter()
            .zip(self.plans())
            .map(|(group, ids)| {
                group
                    .files
                    .iter()
                    .zip(&ids)
                    .filter(|(file, id)| file.id != **id)
                    .count()
            })
            .sum()
    }

    fn selected_files(&self) -> usize {
        self.groups.iter().map(DateOrderGroup::selected_count).sum()
    }
}

impl Gallery {
    /// Loads the naming groups of the selected files.
    pub(super) fn load_date_order(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.file_operation.as_mut() else {
            return;
        };
        let ids = draft
            .indices
            .iter()
            .filter_map(|&index| self.entries.get(index).and_then(|entry| entry.native_id))
            .collect::<Vec<_>>();

        draft.loading = true;
        draft.error = None;
        draft.generation = draft.generation.wrapping_add(1);
        let generation = draft.generation;
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            nexa_library::disk_sync::date_order_groups(&paths, &config, &ids)
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let entries = &this.entries;
                let Some(draft) = this.file_operation.as_mut() else {
                    return;
                };

                if draft.generation != generation {
                    return;
                }

                draft.loading = false;

                let Some(state) = draft.date_order.as_mut() else {
                    return;
                };

                match result {
                    Ok(groups) => {
                        state.entries = entries
                            .iter()
                            .enumerate()
                            .filter_map(|(index, entry)| Some((entry.native_id?, index)))
                            .collect();
                        state.groups = groups;
                    }
                    Err(error) => {
                        tracing::error!(reason = %error, "Date order load failed");
                        draft.error = Some(error);
                    }
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Persists the planned numbers of every changed group in one transaction.
    pub(super) fn save_date_order(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.file_operation.as_mut() else {
            return;
        };
        let Some(state) = draft.date_order.as_ref() else {
            return;
        };

        if draft.loading || draft.saving || draft.error.is_some() {
            return;
        }

        let updates = state.updates();

        if updates.is_empty() {
            return;
        }

        tracing::info!(
            field = ?state.field,
            direction = ?state.direction,
            groups = updates.len(),
            "Date order apply started"
        );

        draft.saving = true;
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            nexa_library::disk_sync::save_orders(&paths, &config, &updates)
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(draft) = this.file_operation.as_mut() else {
                    return;
                };

                draft.saving = false;

                match result {
                    Ok(changed) => {
                        this.close_file_operation(window, cx);
                        this.toast_notice(nexa_util::i18n::text("Порядок файлов сохранён."));
                        this.reload_catalog(cx);
                        if changed {
                            this.request_disk_sync(cx);
                        }
                    }
                    Err(error) => {
                        tracing::error!(reason = %error, "Date order apply failed");
                        draft.error = Some(error);
                    }
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The dialog of the "Order by date" action.
    pub(super) fn date_order_content(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let draft = self.file_operation.as_ref().unwrap();
        let state = draft.date_order.as_ref().unwrap();
        let busy = draft.loading || draft.saving || draft.error.is_some();
        let plans = state.plans();
        let changed = state.changed_files();
        let selected = state.selected_files();

        let head = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(12.0))
            .h(px(64.0))
            .pl(px(20.0))
            .pr(px(12.0))
            .border_b_1()
            .border_color(paint(LINE))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(text::TITLE))
                            .line_height(px(22.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(translated("Упорядочить по дате")),
                    )
                    .child(
                        div()
                            .text_size(px(text::CAPTION))
                            .line_height(px(16.0))
                            .text_color(paint(MUTED))
                            .child(selection_label(selected, state.groups.len())),
                    ),
            )
            .child(close_button(cx))
            .into_any_element();

        let options = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(16.0))
            .px(px(20.0))
            .py(px(12.0))
            .border_b_1()
            .border_color(paint(LINE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().text_color(paint(MUTED)).child(translated("Дата")))
                    .child(segmented(
                        "date-field",
                        usize::from(state.field == DateField::Created),
                        [
                            choice(
                                cx,
                                "date-field-modified",
                                "Изменения",
                                state.field == DateField::Modified,
                                busy,
                                |state| state.field = DateField::Modified,
                            ),
                            choice(
                                cx,
                                "date-field-created",
                                "Создания",
                                state.field == DateField::Created,
                                busy,
                                |state| state.field = DateField::Created,
                            ),
                        ],
                    )),
            )
            .child(div().flex_1())
            .child(segmented(
                "date-direction",
                usize::from(state.direction == DateDirection::NewestFirst),
                [
                    choice(
                        cx,
                        "date-direction-old",
                        "Сначала старые",
                        state.direction == DateDirection::OldestFirst,
                        busy,
                        |state| state.direction = DateDirection::OldestFirst,
                    ),
                    choice(
                        cx,
                        "date-direction-new",
                        "Сначала новые",
                        state.direction == DateDirection::NewestFirst,
                        busy,
                        |state| state.direction = DateDirection::NewestFirst,
                    ),
                ],
            ))
            .into_any_element();

        let mut list = div()
            .id("date-order-list")
            .flex_shrink(1.0)
            .min_h_0()
            .h(px(418.0))
            .overflow_y_scroll()
            .px(px(20.0))
            .pb(px(8.0))
            .flex()
            .flex_col();

        if draft.loading {
            list = list.child(
                div()
                    .pt(px(16.0))
                    .text_color(paint(MUTED))
                    .child(translated("Загрузка групп…")),
            );
        }

        if let Some(error) = draft.error.as_ref() {
            list = list.child(
                div()
                    .pt(px(16.0))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(10.0))
                    .child(div().text_color(paint(Role::Danger)).child(error.clone()))
                    .child(
                        controls::button(
                            "date-order-reload",
                            nexa_util::i18n::text("Перезагрузить группу"),
                        )
                        .opacity(if draft.saving { 0.35 } else { 1.0 })
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.file_operation.as_ref().is_some_and(|d| !d.saving) {
                                this.load_date_order(cx);
                            }
                        })),
                    ),
            );
        }

        if !draft.loading && draft.error.is_none() && state.groups.is_empty() {
            list = list.child(div().pt(px(16.0)).text_color(paint(MUTED)).child(translated(
                "Среди выбранных файлов нет двух из одной группы имён. Выберите несколько файлов с одним автором, произведением и персонажами.",
            )));
        }

        for (group, plan) in state.groups.iter().zip(&plans) {
            list = list
                .child(group_head(group))
                .children(self.date_order_rows(state, group, plan));
        }

        let note = div()
            .flex_shrink_0()
            .px(px(20.0))
            .py(px(10.0))
            .text_size(px(text::CAPTION))
            .line_height(relative(1.45))
            .text_color(paint(MUTED))
            .child(translated(
                "Меняются только номера выбранных файлов, остальные остаются на своих местах. Файлы переименуются, если включена синхронизация с диском.",
            ))
            .into_any_element();

        let enabled = changed > 0 && !busy;
        let label = translated(if draft.saving {
            "Сохранение…"
        } else {
            "Применить порядок"
        });
        let footer = dialog_footer()
            .h(px(64.0))
            .px(px(20.0))
            .child(div().flex_1().text_color(paint(MUTED)).child(changed_label(
                changed,
                state.groups.is_empty() || draft.loading,
            )))
            .child(cancel_button(cx))
            .child(
                controls::primary(controls::button("date-order-apply", ""))
                    .child(icon("check").size(px(16.0)))
                    .child(label)
                    .opacity(if enabled { 1.0 } else { 0.35 })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if enabled {
                            this.save_date_order(window, cx);
                        }
                    })),
            )
            .into_any_element();

        vec![head, options, list.into_any_element(), note, footer]
    }

    /// The selected files of one group, listed by their new number.
    fn date_order_rows(
        &self,
        state: &DateOrderState,
        group: &DateOrderGroup,
        plan: &[i64],
    ) -> Vec<Div> {
        let before: HashMap<i64, usize> = group
            .files
            .iter()
            .enumerate()
            .map(|(position, file)| (file.id, position))
            .collect();
        let files: HashMap<i64, &DateOrderFile> =
            group.files.iter().map(|file| (file.id, file)).collect();

        plan.iter()
            .enumerate()
            .filter_map(|(position, id)| {
                let file = files.get(id).filter(|file| file.selected)?;
                let was = before.get(id).copied().unwrap_or(position);
                let preview = self.date_order_thumbnail(state, file);
                let date = match state.field {
                    DateField::Modified => file.modified,
                    DateField::Created => file.created,
                };

                Some(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(12.0))
                        .h(px(58.0))
                        .child(
                            div()
                                .w(px(24.0))
                                .flex_shrink_0()
                                .text_size(px(text::BODY))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(paint(ACCENT))
                                .child((position + 1).to_string()),
                        )
                        .child(preview)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(div().truncate().child(file.filename.clone()))
                                .child(
                                    div()
                                        .text_size(px(text::CAPTION))
                                        .text_color(paint(MUTED))
                                        .child(format_date(date)),
                                ),
                        )
                        .child(if was == position {
                            div()
                                .text_size(px(text::CAPTION))
                                .text_color(paint(MUTED))
                                .child(translated("на месте"))
                        } else {
                            div()
                                .text_size(px(text::CAPTION))
                                .text_color(paint(ACCENT))
                                .child(was_label(was + 1))
                        }),
                )
            })
            .collect()
    }

    /// The preview tile of one row, or its gradient while previews are off.
    fn date_order_thumbnail(&self, state: &DateOrderState, file: &DateOrderFile) -> Div {
        let index = state
            .entries
            .get(&file.id)
            .copied()
            .filter(|&index| index < self.entries.len());

        let picture = if !self.show_previews {
            let (path, video) = match index {
                Some(index) => {
                    let entry = &self.entries[index];
                    (entry.path.as_path(), entry.video)
                }
                None => (Path::new(&file.filename), file.kind == "video"),
            };

            crate::collection::placeholder::fill(path, video, 16.0).rounded(px(THUMB_RADIUS))
        } else if let Some(index) = index {
            self.picture_sized(index, true, None, Some((THUMB_WIDTH, THUMB_HEIGHT)))
        } else {
            div().size_full().bg(paint(Role::SurfaceAlt))
        };

        div()
            .relative()
            .w(px(THUMB_WIDTH))
            .h(px(THUMB_HEIGHT))
            .flex_shrink_0()
            .overflow_hidden()
            .child(picture)
            .child(corner_mask())
    }
}

/// GPUI clips to rectangles and a cropped image loses its own rounded corners,
/// so a ring in the dialog color rounds the tile from above.
fn corner_mask() -> Div {
    div()
        .absolute()
        .top(px(-THUMB_RADIUS))
        .left(px(-THUMB_RADIUS))
        .w(px(THUMB_WIDTH + 2.0 * THUMB_RADIUS))
        .h(px(THUMB_HEIGHT + 2.0 * THUMB_RADIUS))
        .rounded(px(2.0 * THUMB_RADIUS))
        .border(px(THUMB_RADIUS))
        .border_color(paint(Role::Surface))
}

fn group_head(group: &DateOrderGroup) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(8.0))
        .pt(px(12.0))
        .pb(px(4.0))
        .child(
            div()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(paint(TEXT))
                .child(group.label.clone()),
        )
        .child(
            div()
                .text_size(px(text::CAPTION))
                .text_color(paint(MUTED))
                .child(group_note(group.selected_count(), group.files.len())),
        )
}

/// The track of a two-way choice.
fn segmented(
    id: &'static str,
    selected: usize,
    options: impl IntoIterator<Item = motion::MotionDiv>,
) -> motion::Segmented {
    let track = div()
        .flex_shrink_0()
        .gap(px(2.0))
        .rounded(px(nexa_appearance::radius::MD))
        .border_1()
        .border_color(paint(LINE))
        .bg(paint(Role::SurfaceRaised));

    motion::segmented(id, track, Some(selected), options)
}

/// One option of a segmented choice; `apply` records it in the dialog state.
fn choice(
    cx: &mut Context<Gallery>,
    id: &'static str,
    label: &str,
    selected: bool,
    busy: bool,
    apply: fn(&mut DateOrderState),
) -> motion::MotionDiv {
    segment(id, label, selected, busy).on_click(cx.listener(move |this, _, _, cx| {
        if busy {
            return;
        }

        if let Some(state) = this
            .file_operation
            .as_mut()
            .and_then(|draft| draft.date_order.as_mut())
        {
            apply(state);
            cx.notify();
        }
    }))
}

fn segment(id: &'static str, label: &str, selected: bool, busy: bool) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .flex()
        .items_center()
        .h(px(28.0))
        .px(px(12.0))
        .rounded(px(6.0))
        .text_size(px(text::SMALL))
        .whitespace_nowrap()
        .cursor_pointer()
        .opacity(if busy { 0.5 } else { 1.0 })
        .when(selected, |view| {
            view.text_color(paint(Role::TextAccent))
                .font_weight(gpui::FontWeight::SEMIBOLD)
        })
        .when(!selected, |view| {
            view.text_color(paint(MUTED)).hover_colors(
                Some(paint(Role::SurfaceHover).into()),
                None,
                None,
            )
        })
        .child(translated(label))
}

fn translated(label: &str) -> String {
    nexa_util::i18n::text(label).to_owned()
}

/// "dd.mm.yyyy, hh:mm" in local time, or a dash for a missing date.
fn format_date(milliseconds: Option<i64>) -> String {
    milliseconds
        .and_then(|value| u64::try_from(value).ok())
        .and_then(|value| {
            std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_millis(value))
        })
        .map(|time| {
            DateTime::<Local>::from(time)
                .format("%d.%m.%Y, %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "—".to_owned())
}

/// Russian noun after a number: 1 группа, 2 группы, 5 групп.
fn russian_plural(
    count: usize,
    one: &'static str,
    few: &'static str,
    many: &'static str,
) -> &'static str {
    let last_two = count % 100;
    let last = count % 10;

    if (11..=14).contains(&last_two) {
        many
    } else if last == 1 {
        one
    } else if (2..=4).contains(&last) {
        few
    } else {
        many
    }
}

fn selection_label(files: usize, groups: usize) -> String {
    if nexa_util::i18n::english() {
        return format!(
            "{files} {} selected · {groups} {}",
            if files == 1 { "file" } else { "files" },
            if groups == 1 { "group" } else { "groups" },
        );
    }

    format!(
        "Выбрано {files} {} · {groups} {}",
        russian_plural(files, "файл", "файла", "файлов"),
        russian_plural(groups, "группа", "группы", "групп"),
    )
}

fn group_note(selected: usize, total: usize) -> String {
    if nexa_util::i18n::english() {
        return format!(
            "{selected} of {total} {} in the group",
            if total == 1 { "file" } else { "files" }
        );
    }

    format!(
        "{selected} из {total} {} группы",
        russian_plural(total, "файла", "файлов", "файлов")
    )
}

fn was_label(number: usize) -> String {
    if nexa_util::i18n::english() {
        format!("was {number}")
    } else {
        format!("было {number}")
    }
}

fn changed_label(changed: usize, pending: bool) -> String {
    if pending {
        return String::new();
    }

    if changed == 0 {
        return translated("Номера уже идут по дате");
    }

    if nexa_util::i18n::english() {
        return format!(
            "{changed} file {} will change",
            if changed == 1 { "number" } else { "numbers" }
        );
    }

    format!(
        "Изменятся номера у {changed} {}",
        russian_plural(changed, "файла", "файлов", "файлов")
    )
}

#[cfg(test)]
mod tests;
