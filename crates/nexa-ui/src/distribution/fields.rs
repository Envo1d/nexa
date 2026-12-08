//! Suggestion fields of the metadata dialog.

use gpui::{Context, Div, div, prelude::*, px};
use nexa_appearance::{Role, paint};

use super::{
    ARTIST, CHARACTERS, COPYRIGHTS, Gallery, LINE, MUTED, SUGGESTION_LIMIT, SUGGESTIONS_MAX_HEIGHT,
    TAGS, TITLE, button, input, input_surface, metadata_options, note, shell,
};

impl Gallery {
    pub(super) fn wizard_matches(&self, field: usize, cx: &Context<Self>) -> Vec<String> {
        let Some(w) = &self.distribution else {
            return vec![];
        };
        let state = match field {
            ARTIST => &w.artist,
            TITLE => return vec![],
            _ => &w.queries[field],
        };
        let query = state.read(cx).value();
        let query = query.trim();
        if query.is_empty() {
            return vec![];
        }

        let known = self.known_metadata();
        match field {
            ARTIST => metadata_options::name_options(&known.artists, &[], query, SUGGESTION_LIMIT),
            COPYRIGHTS => metadata_options::name_options(
                &known.copyrights,
                &w.values[field],
                query,
                SUGGESTION_LIMIT,
            ),
            TAGS => metadata_options::name_options(
                &known.tags,
                &w.values[field],
                query,
                SUGGESTION_LIMIT,
            ),
            _ => metadata_options::character_options(
                &known.characters,
                &w.values[COPYRIGHTS],
                &w.values[CHARACTERS],
                query,
                SUGGESTION_LIMIT,
            ),
        }
    }

    /// The artist field or one of the chip fields, with its suggestion list.
    pub(super) fn wizard_input(&self, field: usize, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let w = self.distribution.as_ref().unwrap();
        let artist = field == ARTIST;
        let state = if artist { &w.artist } else { &w.queries[field] };
        let options = if w.focused == Some(field) {
            self.wizard_matches(field, cx)
        } else {
            vec![]
        };
        let disabled = field == CHARACTERS && w.values[COPYRIGHTS].is_empty();
        let id = [
            "wizard-copyright-input",
            "wizard-tag-input",
            "wizard-character-input",
            "wizard-artist-input",
        ][field];
        let mut surface = input_surface(id, state, true, cx)
            .child(input(state).pl(px(9.)).flex_1().disabled(disabled))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                let down = match event.keystroke.key.as_str() {
                    "down" => true,
                    "up" => false,
                    _ => return,
                };
                let options = this.wizard_matches(field, cx);
                let w = this.distribution.as_mut().unwrap();
                if options.is_empty() || w.focused != Some(field) {
                    return;
                }

                let current = w.active.unwrap_or(if down { options.len() - 1 } else { 0 });
                let next = if down {
                    (current + 1) % options.len()
                } else {
                    (current + options.len() - 1) % options.len()
                };
                w.active = Some(next);
                w.suggestion_scroll.scroll_to_item(next);
                cx.stop_propagation();
                cx.notify();
            }));
        if !artist {
            // `MetadataInput.vue`: `<kbd>Enter</kbd>` while a creatable value is typed.
            let empty = state.read(cx).value().trim().is_empty();
            surface = surface
                .when(!disabled && !empty, |surface| {
                    surface.child(
                        div()
                            .flex_shrink_0()
                            .mr(px(9.))
                            .text_size(px(12.))
                            .text_color(paint(MUTED))
                            .child("Enter"),
                    )
                })
                .child(
                    button(("wizard-add", field), "")
                        .child(shell::icon("plus").size(px(18.)))
                        .text_color(paint(crate::ACCENT))
                        .bg(paint(Role::SurfaceHover))
                        .hover_colors(Some(paint(Role::AccentSoftStrong).into()), None, None)
                        .when(disabled || empty, |d| {
                            d.opacity(0.35)
                                .cursor_default()
                                .hover_colors(None, None, None)
                        })
                        .w(px(40.))
                        .h_full()
                        .rounded_l(px(0.))
                        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                            window.prevent_default()
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let value = this.distribution.as_ref().unwrap().queries[field]
                                .read(cx)
                                .value()
                                .to_string();
                            this.wizard_add(field, value, window, cx);
                        })),
                );
        }

        // The last field opens upwards so its list stays inside the window.
        let popup = || {
            div()
                .absolute()
                .left_0()
                .right_0()
                .map(|d| {
                    if field == TAGS {
                        d.bottom(px(46.))
                    } else {
                        d.top(px(44.))
                    }
                })
                .bg(paint(Role::SurfaceRaised))
                .border_1()
                .border_color(paint(LINE))
                .rounded_lg()
                .shadow_lg()
                .occlude()
        };

        if let Some(name) = w.assignment.as_ref().filter(|_| field == CHARACTERS) {
            let mut choices = popup().p_3().flex().flex_col().gap(px(6.)).child(note(
                &(if nexa_util::i18n::english() {
                    format!("Which copyright does {name} belong to?")
                } else {
                    format!("К какому произведению относится {name}?")
                }),
            ));
            for (i, copyright) in w.values[COPYRIGHTS].iter().enumerate() {
                let value = format!("{name} ({copyright})");
                choices = choices.child(
                    button(("wizard-assignment", i), copyright)
                        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                            window.prevent_default()
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.distribution.as_mut().unwrap().assignment = None;
                            this.wizard_add(CHARACTERS, value.clone(), window, cx);
                        })),
                );
            }
            choices = choices.child(
                button("wizard-assignment-cancel", nexa_util::i18n::text("Отмена")).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.distribution.as_mut().unwrap().assignment = None;
                        cx.notify();
                    }),
                ),
            );
            surface = surface.child(gpui::deferred(choices).with_priority(2));
        } else if !options.is_empty() && !disabled {
            let mut list = popup()
                .p(px(5.))
                .flex()
                .flex_col()
                .max_h(px(SUGGESTIONS_MAX_HEIGHT))
                .id("wizard-suggestions")
                .overflow_y_scroll()
                .track_scroll(&w.suggestion_scroll);
            for (i, value) in options.into_iter().enumerate() {
                list = list.child(
                    button(("wizard-suggestion", i), &value)
                        .h(px(36.25))
                        .flex_shrink_0()
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::NORMAL)
                        .justify_start()
                        .border_0()
                        .bg(paint(if w.active == Some(i) {
                            Role::AccentSoft
                        } else {
                            Role::SurfaceRaised
                        }))
                        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                            window.prevent_default()
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if artist {
                                this.wizard_accept_artist(value.clone(), window, cx);
                            } else {
                                this.wizard_add(field, value.clone(), window, cx);
                            }
                            cx.notify();
                        })),
                );
            }
            surface = surface.child(gpui::deferred(list).with_priority(1));
        }

        surface
    }
}
