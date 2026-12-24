//! File-action adapters. Replacement, deletion and file order write the
//! active-mode catalog through the reference workflows; the demo catalog keeps
//! session-only changes.

use super::closing::Closing;
use std::{collections::BTreeSet, collections::HashMap, path::PathBuf};

use gpui::{AppContext, Context, Entity, FocusHandle, Window};
use gpui_component::input::InputState;

use super::Gallery;
use crate::reported_input::ReportedValue;
use nexa_catalog::catalog::Entry;

mod date_order;
mod native;
mod presentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Open,
    Reveal,
    Delete,
    Replace,
    Order,
    OrderByDate,
}

#[derive(Clone)]
pub(super) struct Choice {
    pub(super) entry: Entry,
    token: String,
}

impl Choice {
    fn demo(entry: Entry) -> Self {
        Self {
            entry,
            token: String::new(),
        }
    }

    fn native(candidate: nexa_library::replacement::Candidate) -> Self {
        Self {
            entry: candidate.entry,
            token: candidate.token,
        }
    }
}

/// Full managed naming group loaded from the catalog for the order editor.
pub(super) struct NativeOrder {
    key: String,
    ids: Vec<i64>,
    files: Vec<OrderFile>,
}

pub(super) struct OrderFile {
    filename: String,
    video: bool,
    entry: Option<usize>,
}

/// Where a file dialog gets the picture of the window behind it.
pub(super) enum Backdrop {
    /// Captured as the dialog opens.
    Capture,
    /// Taken over from the dialog this one replaces, so it appears at once.
    Inherited(Option<std::sync::Arc<gpui::RenderImage>>),
}

pub(crate) struct Draft {
    action: Action,
    pub(crate) indices: Vec<usize>,
    paths: Vec<PathBuf>,
    stage: bool,
    order: Vec<usize>,
    source: Option<Choice>,
    main: Option<Choice>,
    /// Main file already chosen by the caller (the comparison), so the dialog
    /// opens on the confirmation step without searching for it.
    preferred_main: Option<Entry>,
    /// Candidate highlighted in the search step, before confirmation.
    picked: Option<Choice>,
    candidates: Vec<Choice>,
    cursor: Option<String>,
    more: bool,
    sync_with_disk: bool,
    has_annotations: bool,
    loading: bool,
    saving: bool,
    error: Option<String>,
    needs_reload: bool,
    generation: u64,
    query: Entity<InputState>,
    applied_query: String,
    suggestions_open: bool,
    suggestion_active: Option<usize>,
    catalog: nexa_library::taxonomy::Catalog,
    backdrop: Option<std::sync::Arc<gpui::RenderImage>>,
    /// The backdrop came from the dialog this one replaced.
    inherited_backdrop: bool,
    preview_return: Option<(Vec<Entry>, Vec<usize>, Option<usize>)>,
    _subscription: gpui::Subscription,
    pub(super) focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    dragging: Option<usize>,
    candidate_limit: usize,
    native_order: Option<NativeOrder>,
    date_order: Option<date_order::DateOrderState>,
}

impl Draft {
    /// Positions in the collection of the files the dialog draws.
    fn shown_entries(&self) -> Vec<usize> {
        let mut shown = self.indices.clone();
        match &self.native_order {
            // `order` then counts the files of the group, not the collection.
            Some(native) => shown.extend(native.files.iter().filter_map(|file| file.entry)),
            None => shown.extend(&self.order),
        }
        if let Some(dates) = &self.date_order {
            shown.extend(dates.entries.values());
        }

        shown
    }

    /// Points the dialog at a snapshot holding the files of `shown_entries`.
    fn move_entries(&mut self, places: &HashMap<usize, usize>) {
        for index in &mut self.indices {
            *index = places[index];
        }
        match &mut self.native_order {
            Some(native) => {
                for file in &mut native.files {
                    file.entry = file.entry.map(|index| places[&index]);
                }
            }
            None => {
                for index in &mut self.order {
                    *index = places[index];
                }
            }
        }
        if let Some(dates) = &mut self.date_order {
            for index in dates.entries.values_mut() {
                *index = places[index];
            }
        }
    }

    /// Whether the edited order differs from the loaded one.
    fn order_changed(&self) -> bool {
        if self.native_order.is_some() {
            self.order
                .iter()
                .enumerate()
                .any(|(position, &index)| position != index)
        } else {
            self.indices != self.order
        }
    }
}

fn selection(index: usize, selected: &BTreeSet<usize>, count: usize) -> Vec<usize> {
    if index >= count {
        return Vec::new();
    }
    if selected.contains(&index) {
        selected.iter().copied().filter(|&i| i < count).collect()
    } else {
        vec![index]
    }
}

fn replace_content(main: &mut Entry, source: &Entry) {
    main.path = source.path.clone();
    main.video = source.video;
    main.demo = source.demo;
    main.extension = source.extension.clone();
    main.duration = source.duration.clone();
    main.modified = source.modified;
    main.date_label = source.date_label.clone();
    main.details.size = source.details.size;
    main.details.resolution = source.details.resolution;
    main.details.created_label = source.details.created_label.clone();
}

impl Gallery {
    pub(super) fn run_file_action(
        &mut self,
        index: usize,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_file_action_with(index, action, None, Backdrop::Capture, window, cx);
    }

    /// Like [`Self::run_file_action`]; `preferred_main` pre-selects the Main
    /// file of a replacement.
    pub(super) fn run_file_action_with(
        &mut self,
        index: usize,
        action: Action,
        preferred_main: Option<Entry>,
        backdrop: Backdrop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.file_action_busy || self.file_operation.is_some() || self.loading {
            return;
        }
        let indices = if matches!(action, Action::Delete | Action::OrderByDate) {
            selection(index, &self.selection, self.entries.len())
        } else {
            vec![index]
        };
        if indices.is_empty() || indices.len() > 500 {
            self.toast_notice(nexa_util::i18n::text("Выберите от 1 до 500 файлов."));
            cx.notify();
            return;
        }
        let date_order_unavailable = action == Action::OrderByDate
            && (indices.len() < 2
                || !self.native_catalog
                || self.stage
                || indices.iter().any(|&i| self.entries[i].native_id.is_none()));
        if date_order_unavailable {
            self.toast_notice(nexa_util::i18n::text(
                "Выберите не менее двух файлов библиотеки.",
            ));
            cx.notify();
            return;
        }
        // `useWorkspace.ts`: outside native data, or for a record without a
        // catalog row, Delete only announces the preview.
        let demo_delete = action == Action::Delete
            && (!self.native_catalog || self.entries[index].native_id.is_none());
        if demo_delete {
            tracing::info!(
                operation = "file_delete",
                demo = true,
                count = indices.len(),
                "Delete skipped for demo records"
            );
            let message = if nexa_util::i18n::english() {
                format!(
                    "Delete {} file(s) is a UI preview. No files were deleted.",
                    indices.len()
                )
            } else {
                format!(
                    "Удаление файлов ({}) работает в режиме предпросмотра. Файлы не удалены.",
                    indices.len()
                )
            };
            self.toast_notice(message);
            cx.notify();
            return;
        }
        if matches!(
            action,
            Action::Delete | Action::Replace | Action::Order | Action::OrderByDate
        ) {
            if action == Action::Replace && (!self.stage || indices.len() != 1) {
                return;
            }
            let native_order = action == Action::Order
                && self.native_catalog
                && !self.stage
                && self.entries[index].native_id.is_some();
            let indices = if action == Action::Order && !native_order {
                order_group(&self.entries, index)
            } else {
                indices
            };
            let query = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(nexa_util::i18n::text("Название, автор, персонаж, тег…"))
            });
            let subscription = cx.subscribe_in(
                &query,
                window,
                |this: &mut Self, query, event: &gpui_component::input::InputEvent, window, cx| {
                    if matches!(
                        event,
                        gpui_component::input::InputEvent::Change
                            | gpui_component::input::InputEvent::Focus
                    ) && let Some(draft) = this.file_operation.as_mut()
                    {
                        draft.suggestions_open = !query.read(cx).value().is_empty();
                        draft.suggestion_active = None;
                    }
                    let options = this
                        .file_operation
                        .as_ref()
                        .map(|d| {
                            super::search_suggestions::matches(
                                &query.read(cx).value(),
                                &d.catalog.records,
                            )
                        })
                        .unwrap_or_default();
                    if matches!(event, gpui_component::input::InputEvent::PressEnter { .. })
                        && let Some(draft) = this.file_operation.as_mut()
                    {
                        let typed = if draft.suggestions_open {
                            draft
                                .suggestion_active
                                .and_then(|i| options.get(i))
                                .map(|r| {
                                    super::search_suggestions::choose(
                                        &query.read(cx).value(),
                                        &super::search_suggestions::label(r),
                                    )
                                })
                        } else {
                            None
                        }
                        .unwrap_or_else(|| query.read(cx).value().to_string());
                        draft.applied_query =
                            super::search_suggestions::append(&draft.applied_query, &typed);
                        draft.suggestions_open = false;
                        draft.main = None;
                        draft.picked = None;
                        draft.candidate_limit = 100;
                        query.update(cx, |input, cx| input.set_value_reported("", window, cx));
                        this.load_replacement_candidates(false, cx);
                    }

                    cx.notify();
                },
            );
            let focus = cx.focus_handle();
            let catalog = self.suggestion_catalog();
            let (backdrop, inherited_backdrop) = match backdrop {
                Backdrop::Capture => (super::modal_backdrop::capture(window.scale_factor()), false),
                Backdrop::Inherited(image) => (image, true),
            };
            let source =
                (action == Action::Replace).then(|| Choice::demo(self.entries[indices[0]].clone()));
            self.file_operation = Some(Draft {
                action,
                paths: indices
                    .iter()
                    .map(|&i| self.entries[i].path.clone())
                    .collect(),
                order: if native_order || action == Action::OrderByDate {
                    Vec::new()
                } else {
                    indices.clone()
                },
                indices,
                stage: self.stage,
                source,
                main: preferred_main
                    .clone()
                    .filter(|entry| entry.native_id.is_none() || !self.native_catalog)
                    .map(Choice::demo),
                preferred_main: preferred_main.filter(|_| action == Action::Replace),
                picked: None,
                candidates: Vec::new(),
                cursor: None,
                more: false,
                sync_with_disk: false,
                has_annotations: false,
                loading: false,
                saving: false,
                error: None,
                needs_reload: false,
                generation: 0,
                query,
                applied_query: String::new(),
                suggestions_open: false,
                suggestion_active: None,
                catalog,
                backdrop,
                inherited_backdrop,
                preview_return: None,
                _subscription: subscription,
                focus: focus.clone(),
                return_focus: window.focused(cx),
                dragging: None,
                candidate_limit: 100,
                native_order: native_order.then(|| NativeOrder {
                    key: String::new(),
                    ids: Vec::new(),
                    files: Vec::new(),
                }),
                date_order: (action == Action::OrderByDate).then(date_order::DateOrderState::new),
            });
            focus.focus(window, cx);
            tracing::info!(
                ?action,
                storage =
                    if action == Action::Replace || action == Action::OrderByDate || native_order {
                        "catalog_and_filesystem"
                    } else {
                        "isolated_session"
                    },
                "File action draft opened"
            );
            if action == Action::Replace {
                self.load_replacement_source(cx);
            }
            if native_order {
                self.load_duplicate_order(cx);
            }
            if action == Action::OrderByDate {
                self.load_date_order(cx);
            }
            cx.notify();
            return;
        }
        let paths: Vec<_> = indices
            .iter()
            .map(|&i| self.entries[i].path.clone())
            .collect();
        self.run_system_action(action, paths, cx);
    }

    /// Opens or reveals files with the Windows Shell off the UI thread.
    pub(super) fn run_system_action(
        &mut self,
        action: Action,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.file_action_busy = true;
        tracing::info!(
            ?action,
            count = paths.len(),
            "Read-only system file action started"
        );
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut succeeded = 0;
                    let mut failures = Vec::new();
                    for path in paths {
                        if !path.is_absolute() || !path.is_file() {
                            failures.push(
                                nexa_util::i18n::text("Файл недоступен на диске.").to_owned(),
                            );
                            continue;
                        }
                        match native::open(&path, action == Action::Reveal) {
                            Ok(()) => succeeded += 1,
                            Err(error) => failures.push(error),
                        }
                    }
                    if failures.is_empty() {
                        Ok(())
                    } else {
                        Err(nexa_util::i18n::text(
                            "Выполнено: {completed}; ошибок: {failed}. {error}",
                        )
                        .replace("{completed}", &succeeded.to_string())
                        .replace("{failed}", &failures.len().to_string())
                        .replace("{error}", &failures[0]))
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.file_action_busy = false;
                match result {
                    Ok(()) => tracing::info!(?action, "System file action completed"),
                    Err(error) => {
                        tracing::warn!(?action, reason = %error, "System file action failed");
                        this.toast_notice(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load_replacement_source(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.file_operation.as_ref() else {
            return;
        };
        if draft.action != Action::Replace {
            return;
        }
        let Some(source) = draft.source.clone() else {
            return;
        };
        let Some(stage_id) = source.entry.native_id.filter(|_| self.native_catalog) else {
            self.demo_replacement_candidates();
            return;
        };
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        let draft = self.file_operation.as_mut().unwrap();
        let preferred_id = draft
            .preferred_main
            .as_ref()
            .and_then(|entry| entry.native_id);
        draft.generation = draft.generation.wrapping_add(1);
        let generation = draft.generation;
        draft.loading = true;
        draft.error = None;
        draft.needs_reload = false;
        draft.main = None;
        draft.picked = None;
        draft.candidates.clear();
        draft.cursor = None;
        draft.more = false;
        let task = cx.background_executor().spawn(async move {
            nexa_library::replacement::source(&paths, &config, stage_id, preferred_id)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let loaded = this
                .update(cx, |this, _| {
                    let Some(draft) = this.file_operation.as_mut() else {
                        return false;
                    };
                    if draft.action != Action::Replace || draft.generation != generation {
                        return false;
                    }

                    draft.loading = false;
                    match result {
                        Ok(source) => {
                            draft.source = Some(Choice::native(source.file));
                            draft.sync_with_disk = source.sync_with_disk;
                            draft.has_annotations = source.has_annotations;
                            draft.main = source.preferred.map(Choice::native);
                            draft.needs_reload = false;
                            true
                        }
                        Err(error) => {
                            draft.error = Some(error);
                            draft.needs_reload = true;
                            false
                        }
                    }
                })
                .unwrap_or(false);

            if loaded {
                let _ = this.update(cx, |this, cx| this.load_replacement_candidates(false, cx));
            }
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    fn load_replacement_candidates(&mut self, append: bool, cx: &mut Context<Self>) {
        let Some(draft) = self.file_operation.as_ref() else {
            return;
        };
        if draft.action != Action::Replace || (append && draft.loading) {
            return;
        }
        let Some(source) = draft.source.clone() else {
            return;
        };
        let Some(_stage_id) = source.entry.native_id.filter(|_| self.native_catalog) else {
            self.demo_replacement_candidates();
            return;
        };
        // A search committed before the source query finishes must not cancel
        // that query; the source callback loads the applied search afterwards.
        if source.token.is_empty() {
            return;
        }
        let kind = if source.entry.video { "video" } else { "image" }.to_owned();
        let search = draft.applied_query.clone();
        let cursor = append.then(|| draft.cursor.clone()).flatten();
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        let draft = self.file_operation.as_mut().unwrap();
        draft.generation = draft.generation.wrapping_add(1);
        let generation = draft.generation;
        draft.loading = true;
        draft.error = None;
        draft.needs_reload = false;
        if !append {
            draft.candidates.clear();
            draft.cursor = None;
            draft.more = false;
        }
        let task = cx.background_executor().spawn(async move {
            nexa_library::replacement::candidates(
                &paths,
                &config,
                &kind,
                &search,
                cursor.as_deref(),
            )
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let Some(draft) = this.file_operation.as_mut() else {
                    return;
                };
                if draft.action != Action::Replace || draft.generation != generation {
                    return;
                }

                draft.loading = false;
                match result {
                    Ok(page) => {
                        draft
                            .candidates
                            .extend(page.files.into_iter().map(Choice::native));
                        draft.cursor = page.next;
                        draft.more = draft.cursor.is_some();
                    }
                    Err(error) => {
                        draft.error = Some(error);
                        draft.needs_reload = true;
                    }
                }
                this.request_replacement_previews();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Queues thumbnails for every file the replacement dialog lists. Videos
    /// cannot be decoded as images, so the dialog draws these instead.
    fn request_replacement_previews(&mut self) {
        let Some(draft) = self.file_operation.as_ref() else {
            return;
        };
        let paths: Vec<_> = draft
            .source
            .iter()
            .chain(draft.main.iter())
            .chain(draft.candidates.iter())
            .filter(|choice| !choice.entry.demo)
            .map(|choice| choice.entry.path.clone())
            .collect();

        for path in paths {
            self.thumbnails.request(path);
        }
    }

    fn demo_replacement_candidates(&mut self) {
        let Some(draft) = self.file_operation.as_ref() else {
            return;
        };
        let Some(source) = draft.source.clone() else {
            return;
        };
        let query = draft.applied_query.clone();
        let limit = draft.candidate_limit;
        let source_video = source.entry.video;
        let matches =
            nexa_catalog::catalog::matching(&self.inactive_workspace.entries, &query, false)
                .into_iter()
                .filter(|&index| self.inactive_workspace.entries[index].video == source_video)
                .collect::<Vec<_>>();
        let candidates = matches
            .iter()
            .take(limit)
            .map(|&index| Choice::demo(self.inactive_workspace.entries[index].clone()))
            .collect::<Vec<_>>();
        let more = matches.len() > limit;
        let has_annotations = source.entry.favorite
            || !source.entry.tags.is_empty()
            || source.entry.details.artist.is_some()
            || !source.entry.details.copyrights.is_empty()
            || !source.entry.details.character_copyrights.is_empty();
        let draft = self.file_operation.as_mut().unwrap();
        draft.has_annotations = has_annotations;
        draft.sync_with_disk = false;
        draft.loading = false;
        draft.error = None;
        draft.needs_reload = false;
        draft.more = more;
        draft.candidates = candidates;
    }

    fn preview_replacement(&mut self, main: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.file_operation.as_ref() else {
            return;
        };
        if draft.saving {
            return;
        }
        let entry = if main {
            let Some(choice) = draft.main.as_ref() else {
                return;
            };
            choice.entry.clone()
        } else {
            let Some(choice) = draft.source.as_ref() else {
                return;
            };
            choice.entry.clone()
        };
        let saved = (
            std::mem::replace(&mut self.entries, vec![entry]),
            std::mem::replace(&mut self.visible, vec![0]),
            self.selected.replace(0),
        );
        self.file_operation.as_mut().unwrap().preview_return = Some(saved);
        self.open_viewer(window, cx);
    }

    pub(super) fn previewing_replacement(&self) -> bool {
        self.file_operation
            .as_ref()
            .is_some_and(|draft| draft.preview_return.is_some())
    }

    pub(super) fn restore_replacement_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = self.file_operation.as_mut() else {
            return;
        };
        let Some((entries, visible, selected)) = draft.preview_return.take() else {
            return;
        };
        self.entries = entries;
        self.visible = visible;
        self.selected = selected;
        self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
        draft.focus.focus(window, cx);
        cx.notify();
    }

    /// Closes the dialog, which fades out with the files it was showing.
    pub(super) fn close_file_operation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .file_operation
            .as_ref()
            .is_some_and(|draft| draft.saving)
        {
            return;
        }
        let Some(mut draft) = self.file_operation.take() else {
            return;
        };
        draft
            .return_focus
            .as_ref()
            .unwrap_or(&self.focus)
            .focus(window, cx);
        tracing::debug!(action = ?draft.action, "File action draft closed");
        cx.notify();

        // A list that has already changed cannot be shown any more.
        let current = draft
            .indices
            .iter()
            .zip(&draft.paths)
            .all(|(&index, path)| self.entries.get(index).is_some_and(|e| &e.path == path));
        if current && let Some((snapshot, places)) = self.snapshot(&draft.shown_entries(), false) {
            draft.move_entries(&places);
            draft.suggestions_open = false;
            self.leave(Closing::FileOperation(Box::new(draft), snapshot));
        }
    }

    fn save_file_operation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.file_operation.as_ref() else {
            return;
        };
        let unchanged = draft.stage == self.stage
            && draft
                .indices
                .iter()
                .zip(&draft.paths)
                .all(|(&i, path)| self.entries.get(i).is_some_and(|entry| &entry.path == path));
        if !unchanged {
            self.toast_notice(nexa_util::i18n::text(
                "Список файлов изменился. Откройте действие заново.",
            ));
            self.close_file_operation(window, cx);
            return;
        }
        match draft.action {
            Action::Delete => {
                let ids = draft
                    .indices
                    .iter()
                    .filter_map(|&i| self.entries[i].native_id)
                    .collect::<Vec<_>>();
                if !self.native_catalog || ids.len() != draft.indices.len() {
                    let count = draft.indices.len();
                    self.close_file_operation(window, cx);
                    self.toast_notice(
                        nexa_util::i18n::text(
                            "Удаление файлов ({count}) работает в режиме предпросмотра. Файлы не удалены.",
                        )
                        .replace("{count}", &count.to_string()),
                    );
                    cx.notify();
                    return;
                }
                let library = !draft.stage;
                let paths = self.settings.store.paths().clone();
                let config = self.settings.store.config().clone();
                self.close_file_operation(window, cx);
                self.file_action_busy = true;
                let task = cx.background_executor().spawn(async move {
                    let _guard = nexa_util::operations::lock()?;
                    nexa_library::media_files::delete(&paths, &config, library, &ids)
                });
                cx.spawn_in(window, async move |this, cx| {
                    let result = task.await;
                    let _ = this.update_in(cx, |this, _, cx| {
                        this.file_action_busy = false;
                        this.selected = None;
                        this.selection.clear();
                        this.selection_anchor = None;
                        this.details_open = false;
                        let message = match result {
                            Ok(report) => {
                                if !report.succeeded.is_empty() {
                                    this.reload_catalog(cx);
                                    if library {
                                        this.request_disk_sync(cx);
                                    }
                                }
                                if let Some(error) = report.failed.first() {
                                    nexa_util::i18n::text(
                                        "Выполнено: {completed}; ошибок: {failed}. {error}",
                                    )
                                    .replace("{completed}", &report.succeeded.len().to_string())
                                    .replace("{failed}", &report.failed.len().to_string())
                                    .replace("{error}", error)
                                } else {
                                    nexa_util::i18n::text("Удалено файлов: {count}.")
                                        .replace("{count}", &report.succeeded.len().to_string())
                                }
                            }
                            Err(error) => {
                                tracing::error!(reason = %error, "File deletion failed");
                                nexa_util::i18n::text(
                                    "Не удалось выполнить действие с файлом: {error}",
                                )
                                .replace("{error}", &error)
                            }
                        };
                        this.toast_notice(message);
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
                return;
            }
            Action::Replace => {
                let Some(main) = draft.main.clone() else {
                    return;
                };
                let Some(source) = draft.source.clone() else {
                    return;
                };
                let native = self.native_catalog
                    && main.entry.native_id.is_some()
                    && source.entry.native_id.is_some();
                if native {
                    let request = nexa_library::replacement::Request {
                        main_id: main.entry.native_id.unwrap(),
                        stage_id: source.entry.native_id.unwrap(),
                        main_token: main.token,
                        stage_token: source.token,
                        sync_with_disk: draft.sync_with_disk,
                    };
                    let paths = self.settings.store.paths().clone();
                    let config = self.settings.store.config().clone();
                    let window_handle = window.window_handle();
                    let draft = self.file_operation.as_mut().unwrap();
                    draft.generation = draft.generation.wrapping_add(1);
                    let generation = draft.generation;
                    draft.saving = true;
                    draft.error = None;
                    tracing::info!(
                        main_id = request.main_id,
                        stage_id = request.stage_id,
                        "Catalog replacement requested"
                    );
                    let task = cx.background_executor().spawn(async move {
                        let _guard = nexa_util::operations::lock()?;
                        nexa_library::replacement::replace(&paths, &config, request)
                    });
                    cx.spawn(async move |this, cx| {
                        let result = task.await;
                        match result {
                            Ok(report) => {
                                let _ = window_handle.update(cx, |_, window, cx| {
                                    let _ = this.update(cx, |this, cx| {
                                        let Some(draft) = this.file_operation.as_mut() else {
                                            return;
                                        };
                                        if draft.generation != generation {
                                            return;
                                        }
                                        draft.saving = false;
                                        tracing::info!(
                                            old_file_deleted = report.old_file_deleted,
                                            "Catalog replacement completed"
                                        );
                                        this.close_file_operation(window, cx);
                                        this.toasts.push(
                                            super::toasts::ToastKind::Success,
                                            nexa_util::i18n::text(
                                                "Файл заменён. Старая версия удалена.",
                                            ),
                                        );
                                        this.reload_catalog(cx);
                                        this.request_disk_sync(cx);
                                    });
                                });
                            }
                            Err(error) => {
                                let _ = this.update(cx, |this, cx| {
                                    let Some(draft) = this.file_operation.as_mut() else {
                                        return;
                                    };
                                    if draft.generation != generation {
                                        return;
                                    }
                                    draft.saving = false;
                                    draft.needs_reload = true;
                                    tracing::error!(
                                        reason = %error,
                                        "Catalog replacement failed"
                                    );
                                    draft.error = Some(error);
                                    this.request_disk_sync(cx);
                                    cx.notify();
                                });
                            }
                        }
                    })
                    .detach();
                    cx.notify();
                    return;
                }
                let index = draft.indices[0];
                let Some(target) = self
                    .inactive_workspace
                    .entries
                    .iter()
                    .position(|entry| entry.path == main.entry.path)
                else {
                    return;
                };
                let Some(main_entry) = self.inactive_workspace.entries.get_mut(target) else {
                    return;
                };
                replace_content(main_entry, &self.entries[index]);
                self.inactive_workspace.previews.remove(&target);
                if let Some(preview) = self.previews.get(&index) {
                    self.inactive_workspace
                        .previews
                        .insert(target, preview.clone());
                }
                self.entries.remove(index);
                self.previews = std::mem::take(&mut self.previews)
                    .into_iter()
                    .filter_map(|(i, image)| {
                        if i == index {
                            None
                        } else {
                            Some((if i > index { i - 1 } else { i }, image))
                        }
                    })
                    .collect();
                self.selected = None;
                self.selection.clear();
                self.selection_anchor = None;
                self.details_open = false;
                self.toasts.push(
                    super::toasts::ToastKind::Info,
                    nexa_util::i18n::text(
                        "Версия Main заменена в сессии. Оригиналы на диске сохранены.",
                    ),
                );
            }
            Action::OrderByDate => {
                self.save_date_order(window, cx);
                return;
            }
            Action::Order if draft.native_order.is_some() => {
                self.save_duplicate_order(window, cx);
                return;
            }
            Action::Order => {
                if draft.indices == draft.order {
                    return;
                }
                for (position, &index) in draft.order.iter().enumerate() {
                    self.entries[index].details.order_position = Some(position);
                }
                self.toasts.push(
                    super::toasts::ToastKind::Info,
                    nexa_util::i18n::text(
                        "Порядок сохранён в сессии. Файлы на диске не переименованы.",
                    ),
                );
            }
            _ => return,
        }
        tracing::info!(action = ?draft.action, storage = "isolated_session", "File action saved");
        self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
        self.close_file_operation(window, cx);
        self.refilter(false, cx);
    }
}

impl Gallery {
    /// Loads the full managed group for the order editor, like `get_duplicate_order`.
    pub(super) fn load_duplicate_order(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.file_operation.as_mut() else {
            return;
        };
        let Some(id) = draft
            .indices
            .first()
            .and_then(|&index| self.entries.get(index))
            .and_then(|entry| entry.native_id)
        else {
            return;
        };

        draft.loading = true;
        draft.error = None;
        draft.dragging = None;
        draft.generation = draft.generation.wrapping_add(1);
        let generation = draft.generation;
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            nexa_library::disk_sync::duplicate_order(&paths, &config, id)
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let entries = &this.entries;
                let Some(draft) = this.file_operation.as_mut() else {
                    return;
                };

                if draft.generation != generation || draft.native_order.is_none() {
                    return;
                }

                draft.loading = false;

                match result {
                    Ok(group) => {
                        let files = group
                            .files
                            .iter()
                            .map(|file| OrderFile {
                                filename: file.filename.clone(),
                                video: file.kind == "video",
                                entry: entries
                                    .iter()
                                    .position(|entry| entry.native_id == Some(file.id)),
                            })
                            .collect::<Vec<_>>();
                        draft.order = (0..files.len()).collect();
                        draft.native_order = Some(NativeOrder {
                            key: group.key,
                            ids: group.files.iter().map(|file| file.id).collect(),
                            files,
                        });
                    }
                    Err(error) => {
                        tracing::error!(reason = %error, "Duplicate order load failed");
                        draft.error = Some(error);
                    }
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Persists the edited order, like `save_duplicate_order`.
    fn save_duplicate_order(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.file_operation.as_mut() else {
            return;
        };
        let Some(native) = draft.native_order.as_ref() else {
            return;
        };

        if draft.loading || draft.saving || draft.error.is_some() || !draft.order_changed() {
            return;
        }

        let key = native.key.clone();
        let expected = native.ids.clone();
        let ids = draft
            .order
            .iter()
            .map(|&index| native.ids[index])
            .collect::<Vec<_>>();
        draft.saving = true;
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            nexa_library::disk_sync::save_duplicate_order(&paths, &config, &key, &expected, &ids)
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
                        tracing::error!(reason = %error, "Duplicate order save failed");
                        draft.error = Some(error);
                    }
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn order_group(entries: &[Entry], index: usize) -> Vec<usize> {
    let target = &entries[index];
    let key = group_key(target);
    let mut group: Vec<_> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| group_key(entry) == key)
        .map(|(i, _)| i)
        .collect();
    group.sort_by_key(|&i| (entries[i].details.order_position.unwrap_or(usize::MAX), i));

    group
}

fn group_key(entry: &Entry) -> (String, String, String, bool) {
    let base = if entry.video || entry.characters.is_empty() {
        entry.title.clone()
    } else {
        entry.characters.clone()
    };
    (
        nexa_util::naming::name_key(entry.details.artist.as_deref().unwrap_or_default()),
        nexa_util::naming::name_key(
            entry
                .details
                .copyrights
                .first()
                .map(String::as_str)
                .unwrap_or_default(),
        ),
        nexa_util::naming::name_key(&base),
        entry.video,
    )
}

fn move_order(order: &mut Vec<usize>, source: usize, destination: usize) {
    if source < order.len() && destination < order.len() && source != destination {
        let item = order.remove(source);
        order.insert(destination, item);
    }
}

impl Gallery {
    pub(super) fn file_operation_tab(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = &self.file_operation else {
            return;
        };
        if backwards {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        if !draft.focus.contains_focused(window, cx) {
            draft.focus.focus(window, cx);
        }
    }
}

#[cfg(test)]
mod tests;
