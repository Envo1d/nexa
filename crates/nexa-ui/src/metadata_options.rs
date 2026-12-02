//! Known metadata names behind every suggestion list.
//!
//! Active-mode lists come from the complete catalog dictionary, never from the
//! loaded Library or Stage pages. The demo session has no dictionary and derives
//! the names from its entries.

use std::{borrow::Cow, collections::BTreeSet};

use gpui::Context;

use super::Gallery;
use nexa_catalog::catalog::Entry;
use nexa_catalog::catalog_db::{self, Dictionary};
use nexa_library::taxonomy::Catalog;
use nexa_util::naming::name_key;

/// Values whose name contains the query: prefix matches first, input order kept.
pub(super) fn ranked<T>(
    values: impl IntoIterator<Item = T>,
    query: &str,
    name: impl Fn(&T) -> &str,
) -> Vec<T> {
    let query = name_key(query);
    let mut matches: Vec<_> = values
        .into_iter()
        .filter_map(|value| {
            let key = name_key(name(&value));
            let infix = !key.starts_with(&query);

            key.contains(&query).then_some((infix, value))
        })
        .collect();
    matches.sort_by_key(|(infix, _)| *infix);

    matches.into_iter().map(|(_, value)| value).collect()
}

fn selected_keys(selected: &[String]) -> BTreeSet<String> {
    selected.iter().map(|value| name_key(value)).collect()
}

/// Matching names that are not selected yet.
pub(super) fn name_options(
    names: &[String],
    selected: &[String],
    query: &str,
    limit: usize,
) -> Vec<String> {
    let selected = selected_keys(selected);
    let unselected = names
        .iter()
        .filter(|name| !selected.contains(&name_key(name)));

    ranked(unselected, query, |name| name.as_str())
        .into_iter()
        .take(limit)
        .cloned()
        .collect()
}

/// Matching `Name (Copyright)` values of the chosen copyrights. The query matches
/// the character name only.
pub(super) fn character_options(
    characters: &[(String, String)],
    copyrights: &[String],
    selected: &[String],
    query: &str,
    limit: usize,
) -> Vec<String> {
    let copyrights = selected_keys(copyrights);
    let selected = selected_keys(selected);
    let candidates = characters
        .iter()
        .filter(|(_, copyright)| copyrights.contains(&name_key(copyright)))
        .map(|(name, copyright)| (name, format!("{name} ({copyright})")))
        .filter(|(_, label)| !selected.contains(&name_key(label)));

    ranked(candidates, query, |(name, _)| name.as_str())
        .into_iter()
        .take(limit)
        .map(|(_, label)| label)
        .collect()
}

/// Dictionary of a session without a catalog.
fn from_entries<'a>(entries: impl Iterator<Item = &'a Entry>) -> Dictionary {
    let mut copyrights = BTreeSet::new();
    let mut artists = BTreeSet::new();
    let mut characters = BTreeSet::new();
    let mut tags = BTreeSet::new();

    for entry in entries {
        copyrights.extend(entry.details.copyrights.iter().cloned());
        artists.extend(entry.details.artist.iter().cloned());
        characters.extend(entry.details.character_copyrights.iter().cloned());
        tags.extend(entry.tags.iter().cloned());
    }

    Dictionary {
        copyrights: copyrights.into_iter().collect(),
        artists: artists.into_iter().collect(),
        characters: characters.into_iter().collect(),
        tags: tags.into_iter().collect(),
    }
}

impl Gallery {
    pub(super) fn known_metadata(&self) -> Cow<'_, Dictionary> {
        match &self.library_dictionary {
            Some(dictionary) => Cow::Borrowed(dictionary),
            None => Cow::Owned(from_entries(
                self.entries
                    .iter()
                    .chain(self.inactive_workspace.entries.iter()),
            )),
        }
    }

    /// Names for the semicolon-separated metadata searches.
    pub(super) fn suggestion_catalog(&self) -> Catalog {
        let mut catalog = Catalog::default();
        match &self.library_dictionary {
            Some(dictionary) => catalog.seed(dictionary.suggestions()),
            None => catalog.refresh(
                self.entries
                    .iter()
                    .chain(self.inactive_workspace.entries.iter()),
            ),
        }
        if !self.native_catalog {
            catalog
                .records
                .extend(self.taxonomy.catalog.records.iter().cloned());
        }

        catalog
    }

    /// Re-reads the dictionary after a metadata write that does not reload the
    /// catalog, so names created by it are suggested immediately.
    pub(super) fn refresh_dictionary(&mut self, cx: &mut Context<Self>) {
        if !self.native_catalog {
            return;
        }

        let paths = self.settings.store.paths().clone();
        let task = cx
            .background_executor()
            .spawn(async move { catalog_db::load_dictionary(&paths) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(dictionary) if this.native_catalog => {
                    tracing::debug!(
                        operation = "refresh_dictionary",
                        tags = dictionary.tags.len(),
                        characters = dictionary.characters.len(),
                        "Suggestion dictionary refreshed"
                    );
                    if let Some(wizard) = &mut this.distribution {
                        wizard.set_dictionary(&dictionary);
                    }
                    this.library_dictionary = Some(dictionary);
                    this.refresh_search_catalog();
                    cx.notify();
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(
                        operation = "refresh_dictionary",
                        reason = %error,
                        "Suggestions keep the previous dictionary"
                    );
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
