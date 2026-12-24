//! Dialogs and menus that were cancelled and are fading out. A closed dialog is
//! put back for the time it takes to build its elements, so nothing else in the
//! application sees it as open.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use gpui::{AnyElement, Context, RenderImage, Window, div, prelude::*};
use nexa_catalog::catalog::Entry;

use super::{Gallery, compare, compression, context_menu, distribution, file_operations, motion};

pub(super) enum Closing {
    FileOperation(Box<file_operations::Draft>, Snapshot),
    Distribution(Box<distribution::Wizard>, Snapshot),
    Presets(Box<distribution::PresetEditor>),
    Compare(Box<compare::Compare>),
    /// The version the update dialog offered.
    Update(Option<String>),
    Compression(Box<compression::Dialog>),
    CompressionReview(Box<compression::Review>),
    CompressionClose,
    CardMenu(Box<context_menu::Menu>),
}

/// The files a closed dialog shows, copied so that whatever its action moves or
/// reloads does not change the picture that fades out.
pub(super) struct Snapshot {
    entries: Vec<Entry>,
    previews: HashMap<usize, Arc<RenderImage>>,
    health_entry: Entry,
}

/// What the restore confirmation of a catalog backup shows.
#[derive(Clone)]
pub(super) struct RestoreSummary {
    pub(super) media_count: usize,
    pub(super) created_at: u64,
    pub(super) path: PathBuf,
    pub(super) roots: Vec<String>,
    pub(super) confirmed: bool,
}

/// Popovers of the interface itself, followed frame by frame.
#[derive(Default)]
pub(super) struct Popovers {
    pub(super) filters: motion::Trail<()>,
    pub(super) tracks: motion::Trail<super::viewer::TrackMenu>,
    pub(super) speed: motion::Trail<()>,
    pub(super) compression: motion::Trail<compression::Select>,
    pub(super) restore: motion::Trail<RestoreSummary>,
}

impl Gallery {
    pub(super) fn leave(&mut self, closing: Closing) {
        let duration = match closing {
            Closing::CardMenu(_) => motion::MENU_OUT,
            _ => motion::DIALOG_OUT,
        };
        self.leaving.start(closing, duration);
    }

    pub(super) fn follow_popovers(&mut self, window: &mut Window) {
        let filters = self.filters_popover.then_some(());
        let tracks = self.viewer_state.track_menu();
        let speed = self.viewer_state.speed_open().then_some(());
        let compression = self.compression.open_select();

        self.popovers.filters.follow(filters, window);
        self.popovers.tracks.follow(tracks, window);
        self.popovers.speed.follow(speed, window);
        self.popovers.compression.follow(compression, window);
        let restore = self.settings.restore_summary();
        self.popovers.restore.follow(restore, window);
    }

    /// Copies the collection files at `indices`, returning where each went.
    /// `health` reads them from the file opened from the health screen.
    pub(super) fn snapshot(
        &self,
        indices: &[usize],
        health: bool,
    ) -> Option<(Snapshot, HashMap<usize, usize>)> {
        let mut places = HashMap::new();
        let mut entries = Vec::new();
        let mut previews = HashMap::new();
        for &index in indices {
            if places.contains_key(&index) {
                continue;
            }
            let entry = if health {
                &self.health.metadata_entry
            } else {
                self.entries.get(index)?
            };
            if !health && let Some(preview) = self.previews.get(&index) {
                previews.insert(entries.len(), preview.clone());
            }
            places.insert(index, entries.len());
            entries.push(entry.clone());
        }
        let snapshot = Snapshot {
            entries,
            previews,
            health_entry: self.health.metadata_entry.clone(),
        };

        Some((snapshot, places))
    }

    /// Exchanges the collection with a snapshot; a second call undoes it.
    fn swap_snapshot(&mut self, snapshot: &mut Snapshot) {
        std::mem::swap(&mut self.entries, &mut snapshot.entries);
        std::mem::swap(&mut self.previews, &mut snapshot.previews);
        std::mem::swap(&mut self.health.metadata_entry, &mut snapshot.health_entry);
    }

    /// The elements of the leaving dialog or menu, with the pointer blocked.
    pub(super) fn closing_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (mut closing, progress, ticket) = self.leaving.take(window)?;

        self.exit = progress;
        let element = match closing {
            Closing::FileOperation(draft, mut snapshot) => {
                // The viewer covers the collection and draws no file dialog.
                if self.file_operation.is_some() || self.viewer {
                    self.exit = 0.0;
                    return None;
                }
                self.file_operation = Some(*draft);
                self.swap_snapshot(&mut snapshot);
                let element = self.file_operation_dialog(window, cx);
                self.swap_snapshot(&mut snapshot);
                closing = Closing::FileOperation(Box::new(self.file_operation.take()?), snapshot);
                element
            }
            Closing::Distribution(wizard, mut snapshot) => {
                if self.distribution.is_some() {
                    self.exit = 0.0;
                    return None;
                }
                self.distribution = Some(*wizard);
                self.swap_snapshot(&mut snapshot);
                let element = self.distribution_dialog(window, cx).into_any_element();
                self.swap_snapshot(&mut snapshot);
                closing = Closing::Distribution(Box::new(self.distribution.take()?), snapshot);
                element
            }
            Closing::Presets(editor) => {
                let Some(slot) = self.preset_editor_slot().filter(|slot| slot.is_none()) else {
                    self.exit = 0.0;
                    return None;
                };
                *slot = Some(*editor);
                let element = self.preset_manager(window, cx);
                let editor = self.preset_editor_slot()?.take()?;
                closing = Closing::Presets(Box::new(editor));
                element
            }
            Closing::Compare(compare) => {
                if self.compare.is_some() {
                    self.exit = 0.0;
                    return None;
                }
                self.compare = Some(*compare);
                let element = self.compare_dialog(window, cx).into_any_element();
                closing = Closing::Compare(Box::new(self.compare.take()?));
                element
            }
            Closing::Update(version) => {
                if self.settings.workflow.modal {
                    self.exit = 0.0;
                    return None;
                }
                self.settings.workflow.update_confirmation = version;
                let element = self.settings_update_dialog(window, cx).into_any_element();
                closing = Closing::Update(self.settings.workflow.update_confirmation.take());
                element
            }
            Closing::Compression(dialog) => {
                if self.compression.dialog.is_some() {
                    self.exit = 0.0;
                    return None;
                }
                self.compression.dialog = Some(*dialog);
                let element = self.compression_dialog(window, cx);
                closing = Closing::Compression(Box::new(self.compression.dialog.take()?));
                element
            }
            Closing::CompressionReview(review) => {
                if self.compression.review.is_some() {
                    self.exit = 0.0;
                    return None;
                }
                self.compression.review = Some(*review);
                let element = self.compression_review(cx);
                closing = Closing::CompressionReview(Box::new(self.compression.review.take()?));
                element
            }
            Closing::CompressionClose => {
                closing = Closing::CompressionClose;
                self.compression_close_dialog(cx)
            }
            Closing::CardMenu(menu) => {
                let gone = self
                    .entries
                    .get(menu.index)
                    .is_none_or(|entry| entry.path != menu.source);
                if gone || self.context_menu.is_some() {
                    self.exit = 0.0;
                    return None;
                }
                self.context_menu = Some(*menu);
                let element = self.card_context_menu(window, cx);
                closing = Closing::CardMenu(Box::new(self.context_menu.take()?));
                element
            }
        };
        self.exit = 0.0;

        let dialog = !matches!(closing, Closing::CardMenu(_));
        self.leaving.put_back(closing, ticket);

        // The card menu carries its own blocker, the size of the menu.
        Some(
            div()
                .absolute()
                .inset_0()
                .child(element)
                .when(dialog, |view| view.child(motion::blocker()))
                .into_any_element(),
        )
    }
}
