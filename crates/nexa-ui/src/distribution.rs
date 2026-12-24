use super::closing::Closing;
use gpui::{Context, Div, Entity, Focusable, Window, div, prelude::*, px};
use gpui_component::input::{Input, InputEvent, InputState};
use nexa_appearance::{Role, paint, tint};

use super::{Gallery, LINE, MUTED, SURFACE, TEXT, metadata_options, motion, shell};
use crate::reported_input::ReportedValue;
use nexa_catalog::catalog_db::Dictionary;

mod batch;
mod fields;
mod input;
mod metadata;
mod presets;

pub(crate) use presets::Editor as PresetEditor;
mod screen;
mod workflow;

const SUGGESTION_LIMIT: usize = 30;
/// Five 36.25px rows plus 5px padding and a 1px border on each side.
const SUGGESTIONS_MAX_HEIGHT: f32 = 5. * 36.25 + 12.;

/// Field indices. The first three also index `Wizard::values`.
const COPYRIGHTS: usize = 0;
const TAGS: usize = 1;
const CHARACTERS: usize = 2;
const ARTIST: usize = 3;
const TITLE: usize = 4;

/// Rows of a shared batch that get a thumbnail; the card cache holds 256.
const BATCH_THUMBNAILS: usize = 200;

pub(crate) struct Wizard {
    editing: bool,
    pub(crate) health_target: bool,
    pub(crate) queue: Vec<usize>,
    position: usize,
    done: bool,
    completed: usize,
    dirty: bool,
    /// Distributed files of this run that can still return to Stage.
    undo: nexa_library::library_metadata::Undo,
    saving: bool,
    all: bool,
    retain: bool,
    batch_expanded: bool,
    batch_scroll: presets::scrolling::ScrollState,
    scope_focus: [gpui::FocusHandle; 2],
    values: [Vec<String>; 3],
    queries: [Entity<InputState>; 3],
    artist: Entity<InputState>,
    title: Entity<InputState>,
    suggestion_scroll: gpui::ScrollHandle,
    backdrop: Option<std::sync::Arc<gpui::RenderImage>>,
    presets: bool,
    preset_state: presets::State,
    save_preset_focus: gpui::FocusHandle,
    focus: gpui::FocusHandle,
    close_focus: gpui::FocusHandle,
    next_focus: gpui::FocusHandle,
    assignment: Option<String>,
    /// The field whose suggestions are open.
    focused: Option<usize>,
    active: Option<usize>,
    /// The artist just taken from the suggestions, which must not reopen them.
    accepted_artist: Option<String>,
    /// A confirmation was rejected, so missing required fields are marked.
    attempted: bool,
    confirm_discard: bool,
    /// The form as loaded for the current file, before the user typed.
    baseline: workflow::Snapshot,
    error: Option<String>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl Wizard {
    /// Values offered by the preset editor.
    pub(super) fn set_dictionary(&mut self, dictionary: &Dictionary) {
        self.preset_state.catalog = [
            dictionary.copyrights.clone(),
            dictionary.tags.clone(),
            dictionary
                .characters
                .iter()
                .map(|(name, copyright)| format!("{name} ({copyright})"))
                .collect(),
            dictionary.artists.clone(),
        ];
    }
}

impl Gallery {
    pub(super) fn open_distribution(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let queue: Vec<_> = self.selection.iter().copied().collect();
        if queue.is_empty() {
            return;
        }
        self.start_metadata_wizard(queue, false, false, window, cx);
    }

    pub(super) fn edit_file_metadata(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let queue = if self.selection.contains(&index) && !self.selection.is_empty() {
            self.selection.iter().copied().collect()
        } else {
            vec![index]
        };
        self.start_metadata_wizard(queue, true, false, window, cx);
    }

    pub(super) fn edit_health_metadata(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_metadata_wizard(vec![0], true, true, window, cx);
    }

    /// Where the preset manager of the open wizard lives.
    pub(super) fn preset_editor_slot(&mut self) -> Option<&mut Option<PresetEditor>> {
        let wizard = self.distribution.as_mut()?;

        Some(&mut wizard.preset_state.editor)
    }

    fn wizard_entry(&self, health: bool, index: usize) -> &nexa_catalog::catalog::Entry {
        if health {
            &self.health.metadata_entry
        } else {
            &self.entries[index]
        }
    }

    /// The card thumbnail of a queue file. Source files are never decoded here;
    /// only the embedded demo previews are loaded by path.
    fn wizard_preview(&self, health: bool, index: usize) -> Option<gpui::ImageSource> {
        if !self.show_previews {
            return None;
        }

        let entry = self.wizard_entry(health, index);
        let loaded = (!health)
            .then(|| self.previews.get(&index).cloned())
            .flatten();
        let thumbnail = loaded.or_else(|| self.thumbnails.image(&entry.path));

        match thumbnail {
            Some(image) => Some(gpui::ImageSource::Render(image)),
            None if entry.demo => Some(entry.path.clone().into()),
            None => None,
        }
    }

    /// Asks for the thumbnail of a queue file whose card was never rendered.
    fn request_wizard_preview(&mut self, health: bool, index: usize) {
        let entry = self.wizard_entry(health, index);
        if entry.demo || !self.show_previews {
            return;
        }

        let path = entry.path.clone();
        self.thumbnails.request(path);
    }

    pub(super) fn start_metadata_wizard(
        &mut self,
        queue: Vec<usize>,
        editing: bool,
        health_target: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.distribution.is_some() || self.loading {
            return;
        }
        self.request_wizard_preview(health_target, queue[0]);
        let current = self.wizard_entry(health_target, queue[0]).clone();
        let queries: [Entity<InputState>; 3] = std::array::from_fn(|field| {
            let placeholder = match field {
                COPYRIGHTS | TAGS => "Добавить…",
                _ => "Добавить…",
            };

            cx.new(|cx| InputState::new(window, cx).placeholder(nexa_util::i18n::text(placeholder)))
        });
        let artist = cx.new(|cx| {
            InputState::new(window, cx).placeholder(nexa_util::i18n::text("Введите: автор…"))
        });
        let title = cx.new(|cx| {
            InputState::new(window, cx).placeholder(nexa_util::i18n::text("Введите название видео"))
        });
        let subscriptions = queries
            .iter()
            .chain([&artist, &title])
            .enumerate()
            .map(|(field, state)| {
                cx.subscribe_in(
                    state,
                    window,
                    move |this, _, event: &InputEvent, window, cx| {
                        this.wizard_input_event(field, event, window, cx);
                    },
                )
            })
            .collect();
        self.distribution = Some(Wizard {
            editing,
            health_target,
            queue,
            position: 0,
            done: false,
            completed: 0,
            dirty: false,
            undo: Default::default(),
            saving: false,
            all: false,
            retain: false,
            batch_expanded: true,
            batch_scroll: presets::scrolling::ScrollState::default(),
            scope_focus: std::array::from_fn(|_| cx.focus_handle()),
            values: Default::default(),
            queries,
            artist,
            title,
            suggestion_scroll: gpui::ScrollHandle::new(),
            backdrop: super::modal_backdrop::capture(window.scale_factor()),
            presets: false,
            preset_state: presets::State::new(window, cx),
            save_preset_focus: cx.focus_handle().tab_stop(true),
            focus: cx.focus_handle(),
            close_focus: cx.focus_handle().tab_stop(true),
            next_focus: cx.focus_handle().tab_stop(true),
            assignment: None,
            focused: None,
            active: None,
            accepted_artist: None,
            attempted: false,
            confirm_discard: false,
            baseline: Default::default(),
            error: None,
            _subscriptions: subscriptions,
        });
        if editing {
            let w = self.distribution.as_mut().unwrap();
            w.values = metadata::entry_values(&current);
            w.artist.update(cx, |s, cx| {
                s.set_value_reported(current.details.artist.unwrap_or_default(), window, cx)
            });
            w.title.update(cx, |s, cx| {
                s.set_value_reported(
                    if current.video {
                        current.title
                    } else {
                        String::new()
                    },
                    window,
                    cx,
                )
            });
        }
        if let Some(dictionary) = &self.library_dictionary
            && let Some(wizard) = &mut self.distribution
        {
            wizard.set_dictionary(dictionary);
        }
        self.load_presets(cx);
        self.wizard_reset_baseline(cx);
        self.wizard_focus_field(ARTIST, window, cx);
        tracing::info!(
            operation = "distribution",
            count = self.distribution.as_ref().unwrap().queue.len(),
            editing,
            health_target,
            "Metadata dialog opened"
        );
        cx.notify();
    }

    fn wizard_complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let needs_title = self.wizard_needs_title();
        let Some(w) = self.distribution.as_mut() else {
            return;
        };
        if w.saving {
            return;
        }
        let count = if w.all { w.queue.len() - w.position } else { 1 };
        w.error = None;
        let artist = w.artist.read(cx).value().trim().to_string();
        let title = w.title.read(cx).value().trim().to_string();
        if let Some(missing) = workflow::missing_required(&artist, &title, needs_title) {
            tracing::warn!(
                operation = "file_metadata",
                editing = w.editing,
                reason = "required_fields",
                "Metadata confirmation rejected"
            );
            w.attempted = true;
            let message = if needs_title {
                "Укажите автора и название видео."
            } else {
                "Укажите автора."
            };
            w.error = Some(nexa_util::i18n::text(message).into());
            let field = match missing {
                workflow::Required::Artist => ARTIST,
                workflow::Required::Title => TITLE,
            };
            self.wizard_focus_field(field, window, cx);
            cx.notify();
            return;
        }
        if self.native_catalog {
            let draft = match metadata::draft(&w.values, &artist, &title) {
                Ok(draft) => draft,
                Err(error) => {
                    w.error = Some(localized_error(&error));
                    cx.notify();
                    return;
                }
            };
            let ids = if w.health_target {
                self.health.metadata_entry.native_id.map(|id| vec![id])
            } else {
                w.queue[w.position..w.position + count]
                    .iter()
                    .map(|&index| self.entries[index].native_id)
                    .collect::<Option<Vec<i64>>>()
            };
            let Some(ids) = ids else {
                w.error = Some(
                    nexa_util::i18n::text(
                        "Этот файл доступен только в демосеансе и не сохраняется в каталог.",
                    )
                    .into(),
                );
                cx.notify();
                return;
            };
            let editing = w.editing;
            let health_target = w.health_target;
            let paths = self.settings.store.paths().clone();
            let config = self.settings.store.config().clone();
            w.saving = true;
            tracing::info!(
                operation = if editing {
                    "file_metadata"
                } else {
                    "distribution"
                },
                count,
                "Catalog metadata save requested"
            );
            let task = cx.background_executor().spawn(async move {
                let _guard = nexa_util::operations::lock()?;
                nexa_library::library_metadata::save(&paths, &config, !editing, &ids, &draft)
            });
            cx.spawn_in(window, async move |this, cx| {
                let result = task.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let Some(w) = this.distribution.as_mut() else {
                        return;
                    };
                    w.saving = false;
                    let saved = result.is_ok();
                    match result {
                        Ok(snapshot) => {
                            w.undo.extend(snapshot);
                            w.completed = count;
                            w.done = true;
                            w.dirty = true;
                            w.next_focus.focus(window, cx);
                            tracing::info!(
                                operation = if editing {
                                    "file_metadata"
                                } else {
                                    "distribution"
                                },
                                count,
                                health = health_target,
                                "Catalog metadata saved; completion displayed"
                            );
                        }
                        Err(error) => {
                            tracing::error!(
                                operation = if editing { "file_metadata" } else { "distribution" },
                                reason = %error,
                                "Catalog metadata could not be saved"
                            );
                            w.error = Some(localized_error(&error));
                        }
                    }
                    if saved {
                        this.refresh_dictionary(cx);
                    }
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
            return;
        }
        for &index in &w.queue[w.position..w.position + count] {
            let entry = if w.health_target {
                &mut self.health.metadata_entry
            } else {
                &mut self.entries[index]
            };
            metadata::apply_entry(entry, &w.values, &artist, &title);
            if !w.editing {
                self.selection.remove(&index);
            }
        }
        if w.health_target {
            self.health.metadata_saved();
        }
        w.completed = count;
        w.done = true;
        w.next_focus.focus(window, cx);
        tracing::info!(
            operation = "distribution",
            count,
            editing = w.editing,
            health = w.health_target,
            "Demo metadata applied; completion displayed"
        );
        cx.notify();
    }

    fn wizard_next_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.distribution.as_mut() else {
            return;
        };
        let completed: Vec<_> = w.queue[w.position..w.position + w.completed].to_vec();
        if !workflow::advance_position(&mut w.position, w.completed, w.queue.len()) {
            self.close_distribution(window, cx);
            return;
        }
        w.done = false;
        w.all = false;
        w.error = None;
        w.attempted = false;
        w.focused = None;
        w.assignment = None;
        for query in &w.queries {
            query.update(cx, |s, cx| s.set_value_reported("", window, cx));
        }
        if !w.retain {
            w.values = Default::default();
            w.artist
                .update(cx, |s, cx| s.set_value_reported("", window, cx));
            w.title
                .update(cx, |s, cx| s.set_value_reported("", window, cx));
        }
        let health = w.health_target;
        let next = w.queue[w.position];
        // Keep stable queue indices until the wizard closes.
        tracing::debug!(
            operation = "distribution",
            count = completed.len(),
            "Advancing wizard queue"
        );
        self.request_wizard_preview(health, next);
        self.wizard_reset_baseline(cx);
        self.wizard_focus_field(ARTIST, window, cx);
        cx.notify();
    }

    pub(super) fn close_distribution(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.distribution.as_ref().is_some_and(|w| w.saving) {
            return;
        }
        let Some(mut wizard) = self.distribution.take() else {
            return;
        };
        // The dialog's focus handles are gone; without a focused element
        // the collection shortcuts would not be dispatched.
        self.focus.focus(window, cx);
        // Taken before closing moves or reloads the files the wizard shows.
        let snapshot = self.snapshot(&wizard.queue, wizard.health_target);
        self.finish_distribution(&mut wizard, cx);

        if let Some((snapshot, places)) = snapshot {
            wizard.queue = wizard.queue.iter().map(|index| places[index]).collect();
            wizard.presets = false;
            wizard.preset_state.editor = None;
            self.leave(Closing::Distribution(Box::new(wizard), snapshot));
        }
    }

    fn finish_distribution(&mut self, w: &mut Wizard, cx: &mut Context<Self>) {
        {
            if self.native_catalog {
                if w.dirty {
                    self.reload_catalog(cx);
                    if w.undo.is_empty() {
                        self.request_disk_sync(cx);
                    } else {
                        // Files stay where they are while Undo is offered.
                        self.offer_distribution_undo(std::mem::take(&mut w.undo), cx);
                    }
                }
                if w.health_target {
                    self.load_health(cx);
                }
                tracing::info!(
                    operation = if w.editing {
                        "file_metadata"
                    } else {
                        "distribution"
                    },
                    saved = w.dirty,
                    completed = w.position + if w.done { w.completed } else { 0 },
                    "Catalog wizard closed"
                );
                return;
            }
            if w.editing {
                self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
                self.refilter(false, cx);
                tracing::info!(
                    operation = "file_metadata",
                    saved = w.done,
                    health = w.health_target,
                    "Session metadata editor closed"
                );
                return;
            }
            let end = w.position + if w.done { w.completed } else { 0 };
            let mut completed = workflow::distribution_moves(w.editing, &w.queue, end);
            completed.sort_unstable();
            for &index in completed.iter().rev() {
                self.inactive_workspace
                    .entries
                    .push(self.entries.remove(index));
            }
            // The previous version only empties the wizard queue on close: files still in
            // Incoming keep their selection, distributed ones leave it.
            if !completed.is_empty() {
                let shift = |index: usize| {
                    completed
                        .binary_search(&index)
                        .err()
                        .map(|removed| index - removed)
                };
                self.selection = self.selection.iter().filter_map(|&i| shift(i)).collect();
                self.selected = self.selected.and_then(shift);
                self.selection_anchor = self.selection_anchor.and_then(shift);
                if self.selected.is_none() {
                    self.details_open = false;
                }
                self.previews.clear();
            }
            self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
            self.refilter(false, cx);
            tracing::info!(
                operation = "distribution",
                completed = end,
                "Demo wizard closed"
            );
        }
    }
}

fn heading(text: &str) -> Div {
    div()
        .text_size(px(15.))
        .line_height(px(18.75))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(paint(TEXT))
        .child(text.to_owned())
}

fn localized_error(error: &str) -> String {
    if nexa_util::i18n::english() {
        format!("Could not save metadata: {error}")
    } else {
        format!("Не удалось сохранить метаданные: {error}")
    }
}

fn note(text: &str) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(15.6))
        .text_color(paint(MUTED))
        .child(text.to_owned())
}

fn row(label: &str, value: String) -> Div {
    div()
        .w_full()
        .py(px(9.))
        .border_b_1()
        .border_color(paint(LINE))
        .flex()
        .gap(px(16.))
        .child(div().w(px(140.)).child(note(label)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .line_height(px(18.))
                .child(value),
        )
}

fn button(id: impl Into<gpui::ElementId>, title: &str) -> motion::MotionDiv {
    crate::controls::button(id, title)
}

fn input(state: &Entity<InputState>) -> Input {
    Input::new(state)
        .appearance(false)
        .h(px(34.))
        .px(px(12.))
        .py_0()
        .text_size(px(14.))
        .line_height(px(16.))
}

fn input_surface(
    id: &'static str,
    state: &Entity<InputState>,
    cx: &Context<Gallery>,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .track_focus(&state.focus_handle(cx))
        .relative()
        .w_full()
        .h(px(36.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(paint(LINE))
        .bg(paint(Role::SurfaceAlt))
        .focus(|style| style.border_color(paint(super::ACCENT)))
}

/// Soft accent light at the top of the wizard. It is drawn as a blurred shadow
/// rather than a picture, whose atlas edges would tint the panel border.
fn wizard_glow(width: f32, height: f32) -> Div {
    let glow_width = width * 0.5;
    let glow_height = height * 0.4;

    div()
        .absolute()
        .top(px(-glow_height / 2.))
        .left(px((width - glow_width) / 2.))
        .w(px(glow_width))
        .h(px(glow_height))
        .rounded_full()
        .shadow(vec![gpui::BoxShadow {
            color: tint(Role::Accent, 0x21).into(),
            offset: gpui::point(px(0.), px(0.)),
            blur_radius: px(width * 0.14),
            spread_radius: px(0.),
            inset: false,
        }])
}
