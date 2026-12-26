use std::collections::BTreeMap;

use gpui::{BoxShadow, Context, KeyDownEvent, MouseButton, Window, div, point, prelude::*, px};
use nexa_appearance::{Role, paint, tint};

use super::{Gallery, MUTED, TEXT, motion};
use crate::reported_input::ReportedValue;
use nexa_library::taxonomy::{Catalog, Category, Record};
use nexa_util::naming;

#[derive(Default)]
pub(super) struct Suggestions {
    pub(super) open: bool,
    pub(super) active: Option<usize>,
    pub(super) catalog: Catalog,
    pub(super) applied: String,
    scroll: gpui::ScrollHandle,
}

/// The text a suggestion applies and shows: characters carry their copyright
/// (`alice (test2)`) so the filter selects exactly that character.
pub(super) fn label(record: &Record) -> String {
    if record.category == Category::Character && !record.copyright.is_empty() {
        format!("{} ({})", record.name, record.copyright)
    } else {
        record.name.clone()
    }
}

/// Character values of a file as `(shown name, search term)`. The search term carries
/// the copyright (`alice (test2)`) so a click selects exactly that character.
pub(super) fn character_links(entry: &nexa_catalog::catalog::Entry) -> Vec<(String, String)> {
    let pairs = &entry.details.character_copyrights;
    if pairs.is_empty() {
        return entry
            .characters
            .split(", ")
            .filter(|value| !value.is_empty())
            .map(|value| (value.to_owned(), value.to_owned()))
            .collect();
    }

    pairs
        .iter()
        .map(|(name, copyright)| {
            let term = if copyright.is_empty() {
                name.clone()
            } else {
                format!("{name} ({copyright})")
            };

            (name.clone(), term)
        })
        .collect()
}

pub(super) fn matches(query: &str, records: &[Record]) -> Vec<Record> {
    let mut parts: Vec<_> = query.split(';').map(str::trim).collect();
    let mut query = naming::name_key(parts.pop().unwrap_or_default());
    // While excluding, the names are searched without the leading hyphen.
    if excluding(&query, records) {
        query = query[1..].trim_start().to_owned();
    }
    if query.is_empty() {
        return Vec::new();
    }

    let existing: Vec<_> = parts.iter().map(|s| naming::name_key(s)).collect();
    let mut unique = BTreeMap::new();
    for record in records {
        let name = naming::name_key(&record.name);
        let applied =
            existing.contains(&name) || existing.contains(&naming::name_key(&label(record)));

        if name.contains(&query) && !applied {
            unique.insert(
                (record.category, name, record.copyright.clone()),
                record.clone(),
            );
        }
    }

    let mut values: Vec<_> = unique.into_values().collect();
    values.sort_by(|a, b| {
        let rank = |r: &Record| !naming::name_key(&r.name).starts_with(&query);
        rank(a)
            .cmp(&rank(b))
            .then_with(|| naming::compare_names(&a.name, &b.name))
            .then_with(|| naming::compare_names(&a.copyright, &b.copyright))
    });
    values.truncate(30);
    values
}

/// Whether a typed term starts an exclusion (`-name`) rather than a name that
/// is itself spelled with a hyphen.
fn excluding(term: &str, records: &[Record]) -> bool {
    let key = naming::name_key(term);

    key.starts_with('-')
        && !records
            .iter()
            .any(|record| naming::name_key(&record.name).contains(&key))
}

/// [`choose`] for the Library search, where a typed `-` stays on the
/// suggestion it excludes.
fn choose_term(query: &str, name: &str, records: &[Record]) -> String {
    let typed = query.rsplit(';').next().unwrap_or_default().trim();

    if excluding(typed, records) {
        choose(query, &format!("-{name}"))
    } else {
        choose(query, name)
    }
}

pub(super) fn choose(query: &str, name: &str) -> String {
    let mut parts: Vec<_> = query.split(';').collect();
    parts.pop();
    parts.push(name);
    parts
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}

/// Applied terms of a semicolon-separated query.
pub(super) fn terms(query: &str) -> impl Iterator<Item = &str> {
    query
        .split(';')
        .map(str::trim)
        .filter(|term| !term.is_empty())
}

/// Adds every typed term that is not applied yet.
pub(super) fn append(applied: &str, typed: &str) -> String {
    let mut result: Vec<&str> = terms(applied).collect();
    for term in terms(typed) {
        let key = naming::name_key(term);
        if !result.iter().any(|value| naming::name_key(value) == key) {
            result.push(term);
        }
    }

    result.join("; ")
}

impl Gallery {
    /// The applied filters followed by the typed text, as suggestions see it.
    fn search_text(&self, cx: &Context<Self>) -> String {
        format!(
            "{};{}",
            self.search_suggestions.applied,
            self.search.read(cx).value()
        )
    }

    pub(super) fn remove_search_term(&mut self, position: usize, cx: &mut Context<Self>) {
        let remaining: Vec<_> = terms(&self.search_suggestions.applied)
            .enumerate()
            .filter(|(index, _)| *index != position)
            .map(|(_, term)| term)
            .collect();
        self.search_suggestions.applied = remaining.join("; ");
        tracing::debug!(operation = "library_search", "Search filter removed");
        self.refilter(true, cx);
    }

    pub(super) fn commit_search_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stage {
            return;
        }
        let options = matches(
            &self.search_text(cx),
            &self.search_suggestions.catalog.records,
        );
        if self.search_suggestions.open
            && let Some(record) = self.search_suggestions.active.and_then(|i| options.get(i))
        {
            self.choose_search_suggestion(&label(record), window, cx);
        } else {
            self.search_suggestions.applied = append(
                &self.search_suggestions.applied,
                &self.search.read(cx).value(),
            );
            self.search
                .update(cx, |state, cx| state.set_value_reported("", window, cx));
            self.search_suggestions.open = false;
            self.search_suggestions.active = None;
            self.refilter(true, cx);
        }
    }

    fn choose_search_suggestion(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_suggestions.applied = choose_term(
            &self.search_text(cx),
            name,
            &self.search_suggestions.catalog.records,
        );
        self.search
            .update(cx, |s, cx| s.set_value_reported("", window, cx));
        // InputState emits Change asynchronously; close after that event has settled.
        let entity = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = entity.update(cx, |this, cx| {
                this.search_suggestions.open = false;
                this.search_suggestions.active = None;
                this.refilter(true, cx);
                tracing::debug!(
                    operation = "library_search_suggestion",
                    results = this.visible.len(),
                    "Search suggestion applied"
                );
            });
        });
    }

    pub(super) fn search_suggestion_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.stage {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "escape" && self.search_suggestions.open {
            self.search_suggestions.open = false;
            self.search_suggestions.active = None;
        } else if matches!(key, "up" | "down") {
            let count = matches(
                &self.search_text(cx),
                &self.search_suggestions.catalog.records,
            )
            .len();
            self.search_suggestions.open = true;
            self.search_suggestions.active =
                next_index(self.search_suggestions.active, count, key == "down");
            if let Some(index) = self.search_suggestions.active {
                self.search_suggestions.scroll.scroll_to_item(index);
            }
        } else if key == "enter" {
            self.commit_search_suggestion(window, cx);
        } else {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn search_suggestion_popup(&self, cx: &mut Context<Self>) -> Option<gpui::Deferred> {
        let options = matches(
            &self.search_text(cx),
            &self.search_suggestions.catalog.records,
        );
        if options.is_empty() {
            return None;
        }

        Some(
            gpui::deferred(
                div()
                    .id("library-search-suggestions")
                    .absolute()
                    .top(px(44.))
                    .left_0()
                    .w_full()
                    .occlude()
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .track_scroll(&self.search_suggestions.scroll)
                    .p(px(5.))
                    .border_1()
                    .border_color(paint(Role::AccentLine))
                    .rounded(px(8.))
                    .bg(paint(Role::SurfaceInput))
                    .shadow(vec![BoxShadow {
                        color: tint(Role::Shadow, 0x4d).into(),
                        offset: point(px(0.), px(8.)),
                        blur_radius: px(24.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .children(options.into_iter().enumerate().map(|(index, record)| {
                        let applied_label = label(&record);
                        let label = applied_label.clone();
                        motion::button(("library-search-option", index))
                            .keyboard_focus(false)
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .p(px(8.))
                            .rounded(px(5.))
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .line_height(px(13.75))
                            .text_color(paint(TEXT))
                            .when(self.search_suggestions.active == Some(index), |d| {
                                d.bg(paint(Role::AccentSoftStrong))
                            })
                            .hover_colors(Some(paint(Role::AccentSoftStrong).into()), None, None)
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .child(div().flex_1().min_w_0().child(label))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(nexa_appearance::text::CAPTION))
                                    .text_color(paint(MUTED))
                                    .child(record.category.singular()),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.choose_search_suggestion(&applied_label, window, cx)
                            }))
                    })),
            )
            .with_priority(20),
        )
    }
}

pub(super) fn next_index(active: Option<usize>, count: usize, down: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match active {
        None => {
            if down {
                0
            } else {
                count - 1
            }
        }
        Some(i) => {
            if down {
                (i + 1) % count
            } else {
                (i + count - 1) % count
            }
        }
    })
}

#[cfg(test)]
mod tests;
