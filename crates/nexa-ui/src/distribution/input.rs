//! Field input, batch scope and the guarded close of the metadata dialog.

use gpui::{Context, Focusable, Window, px};
use gpui_component::input::InputEvent;

use super::{
    ARTIST, BATCH_THUMBNAILS, CHARACTERS, COPYRIGHTS, Gallery, TAGS, TITLE, metadata, workflow,
};
use crate::reported_input::ReportedValue;

impl Gallery {
    pub(super) fn wizard_input_event(
        &mut self,
        field: usize,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(w) = self.distribution.as_mut() else {
            return;
        };

        match event {
            // `set_value` reports a change too, so only typing opens the list.
            InputEvent::Change => {
                let state = match field {
                    ARTIST => &w.artist,
                    TITLE => &w.title,
                    _ => &w.queries[field],
                };
                let has_focus = state.focus_handle(cx).is_focused(window);
                let accepted = field == ARTIST
                    && w.accepted_artist.as_deref() == Some(state.read(cx).value().as_ref());

                if field == ARTIST && !accepted {
                    w.accepted_artist = None;
                }

                // The title has no suggestion list to open.
                let opens = field != TITLE && has_focus && !accepted;
                w.focused = opens.then_some(field);
                w.active = None;
                w.error = None;
                w.suggestion_scroll.set_offset(gpui::point(px(0.), px(0.)));
            }
            InputEvent::Blur if w.focused == Some(field) => w.focused = None,
            // Ctrl+Enter confirms the whole form and is handled by the dialog.
            InputEvent::PressEnter {
                secondary: false, ..
            } => {
                self.wizard_enter(field, window, cx);
            }
            _ => {}
        }

        cx.notify();
    }

    /// Enter takes the highlighted suggestion or the typed value; on an empty
    /// field it moves to the next one.
    fn wizard_enter(&mut self, field: usize, window: &mut Window, cx: &mut Context<Self>) {
        let choice = self
            .distribution
            .as_ref()
            .filter(|w| w.focused == Some(field))
            .and_then(|w| w.active)
            .and_then(|i| self.wizard_matches(field, cx).get(i).cloned());
        let needs_title = self.wizard_needs_title();
        let Some(w) = self.distribution.as_mut() else {
            return;
        };

        match field {
            ARTIST => {
                w.focused = None;
                if let Some(value) = choice {
                    self.wizard_accept_artist(value, window, cx);
                }
                let next = if needs_title { TITLE } else { COPYRIGHTS };
                self.wizard_focus_field(next, window, cx);
            }
            TITLE => self.wizard_focus_field(COPYRIGHTS, window, cx),
            _ => {
                let typed = w.queries[field].read(cx).value().trim().to_string();
                let has_copyright = !w.values[COPYRIGHTS].is_empty();

                if let Some(value) = choice {
                    self.wizard_add(field, value, window, cx);
                } else if !typed.is_empty() {
                    self.wizard_add(field, typed, window, cx);
                } else if field == COPYRIGHTS {
                    let next = if has_copyright { CHARACTERS } else { TAGS };
                    self.wizard_focus_field(next, window, cx);
                } else if field == CHARACTERS {
                    self.wizard_focus_field(TAGS, window, cx);
                }
            }
        }
    }

    /// Puts a suggested artist into the field and closes the list.
    pub(super) fn wizard_accept_artist(
        &mut self,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(w) = self.distribution.as_mut() else {
            return;
        };

        w.accepted_artist = Some(value.clone());
        w.focused = None;
        w.active = None;
        w.error = None;
        w.artist
            .update(cx, |s, cx| s.set_value_reported(value, window, cx));
        cx.notify();
    }

    pub(super) fn wizard_focus_field(
        &mut self,
        field: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(w) = &self.distribution else {
            return;
        };
        let state = match field {
            ARTIST => w.artist.clone(),
            TITLE => w.title.clone(),
            _ => w.queries[field].clone(),
        };

        state.update(cx, |state, cx| state.focus(window, cx));
    }

    /// Whether the confirmed scope contains a video.
    pub(super) fn wizard_needs_title(&self) -> bool {
        let Some(w) = &self.distribution else {
            return false;
        };
        let count = if w.all { w.queue.len() - w.position } else { 1 };

        w.queue[w.position..w.position + count]
            .iter()
            .any(|&index| self.wizard_entry(w.health_target, index).video)
    }

    fn wizard_snapshot(&self, cx: &Context<Self>) -> workflow::Snapshot {
        let Some(w) = &self.distribution else {
            return Default::default();
        };

        workflow::Snapshot {
            values: w.values.clone(),
            artist: w.artist.read(cx).value().to_string(),
            title: w.title.read(cx).value().to_string(),
        }
    }

    pub(super) fn wizard_reset_baseline(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.wizard_snapshot(cx);

        if let Some(w) = &mut self.distribution {
            w.baseline = snapshot;
        }
    }

    fn wizard_has_unsaved_input(&self, cx: &Context<Self>) -> bool {
        let Some(w) = &self.distribution else {
            return false;
        };
        let pending = w
            .queries
            .iter()
            .any(|query| !query.read(cx).value().trim().is_empty());

        !w.done && (pending || self.wizard_snapshot(cx) != w.baseline)
    }

    /// Closes the dialog, asking first when typed details would be lost.
    pub(super) fn request_close_distribution(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let unsaved = self.wizard_has_unsaved_input(cx);
        let Some(w) = self.distribution.as_mut() else {
            return;
        };
        if w.saving {
            return;
        }

        if unsaved && !w.confirm_discard {
            w.confirm_discard = true;
            w.focused = None;
            w.presets = false;
            w.next_focus.focus(window, cx);
            cx.notify();
            return;
        }

        self.close_distribution(window, cx);
        cx.notify();
    }

    pub(super) fn wizard_set_scope(&mut self, all: bool, cx: &mut Context<Self>) {
        let Some(w) = self.distribution.as_mut() else {
            return;
        };
        w.all = all;
        w.error = None;

        if all {
            let health = w.health_target;
            let batch: Vec<_> = w.queue[w.position..]
                .iter()
                .copied()
                .take(BATCH_THUMBNAILS)
                .collect();

            for index in batch {
                self.request_wizard_preview(health, index);
            }
        }

        cx.notify();
    }

    /// Drops one file of the remaining batch; it stays in its collection.
    pub(super) fn wizard_exclude(&mut self, offset: usize, cx: &mut Context<Self>) {
        let Some(w) = self.distribution.as_mut() else {
            return;
        };
        if w.saving || !workflow::exclude_from_queue(&mut w.queue, w.position, offset) {
            return;
        }

        let remaining = w.queue.len() - w.position;
        w.all = w.all && remaining > 1;
        w.error = None;
        let health = w.health_target;
        let current = w.queue[w.position];
        tracing::debug!(
            operation = "distribution",
            remaining,
            "File excluded from the batch"
        );
        self.request_wizard_preview(health, current);
        cx.notify();
    }

    pub(super) fn wizard_add(
        &mut self,
        field: usize,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(w) = self.distribution.as_mut() else {
            return;
        };
        let value = value.trim().to_string();
        if value.is_empty() || (field == CHARACTERS && w.values[COPYRIGHTS].is_empty()) {
            return;
        }

        let qualified = w.values[COPYRIGHTS]
            .iter()
            .any(|c| metadata::belongs_to(&value, c));
        let unqualified_character = field == CHARACTERS && !qualified;
        if unqualified_character && w.values[COPYRIGHTS].len() > 1 {
            w.assignment = Some(value);
            cx.notify();
            return;
        }

        let value = if unqualified_character {
            format!("{} ({})", value, w.values[COPYRIGHTS][0])
        } else {
            value
        };
        metadata::insert_value(&mut w.values[field], value);
        w.focused = None;
        w.active = None;
        w.error = None;
        w.queries[field].update(cx, |s, cx| s.set_value_reported("", window, cx));
        cx.notify();
    }

    /// Adds values still being typed, then saves. Returns early when a typed
    /// character needs its copyright chosen.
    pub(super) fn wizard_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = &self.distribution else {
            return;
        };
        let blocked = w.saving || w.done || w.confirm_discard || w.assignment.is_some();
        if blocked || w.preset_state.editor.is_some() {
            return;
        }

        for field in [COPYRIGHTS, TAGS, CHARACTERS] {
            let typed = self.distribution.as_ref().unwrap().queries[field]
                .read(cx)
                .value()
                .to_string();
            self.wizard_add(field, typed, window, cx);
        }

        if self.distribution.as_ref().unwrap().assignment.is_some() {
            return;
        }

        self.wizard_complete(window, cx);
    }
}
