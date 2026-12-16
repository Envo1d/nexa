//! Keeps the open viewer on its file while catalog pages are replaced.
//!
//! The viewer addresses its file by position in the loaded collection, and a
//! reload after disk synchronization or a catalog write rebuilds that
//! collection. The file is therefore followed by its catalog id. A file that
//! left the page but is still on disk stays in place until the viewer closes.

use std::path::PathBuf;

use gpui::Context;
use nexa_catalog::catalog::Entry;
use nexa_catalog::catalog_db::PAGE_SIZE;

use crate::Gallery;

/// The open file and the card selection, captured before a page replaces them.
pub(crate) struct Viewed {
    index: usize,
    id: i64,
    entry: Entry,
    selection: Vec<i64>,
    anchor: Option<i64>,
}

/// Where the open file is in the replacing page.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Followed {
    SamePath(usize),
    Moved(usize),
    Missing,
}

pub(super) fn follow(page: &[Entry], id: i64, path: &std::path::Path) -> Followed {
    let Some(index) = position(page, id) else {
        return Followed::Missing;
    };

    if page[index].path == path {
        Followed::SamePath(index)
    } else {
        Followed::Moved(index)
    }
}

fn position(entries: &[Entry], id: i64) -> Option<usize> {
    entries.iter().position(|entry| entry.native_id == Some(id))
}

impl Gallery {
    /// Duplicate, Health and replacement previews show their own short
    /// collection, which a page must not replace. The page is loaded again
    /// once the viewer closes.
    pub(crate) fn defer_page_for_preview(&mut self) -> bool {
        let preview = self.viewer
            && (self.previewing_replacement()
                || self.previewing_duplicate()
                || self.previewing_health_file());

        if preview {
            self.viewer_state.page_stale = true;
            tracing::debug!(
                operation = "viewer_reload",
                "Catalog page postponed until the preview closes"
            );
        }

        preview
    }

    pub(crate) fn capture_viewed(&self) -> Option<Viewed> {
        if !self.viewer {
            return None;
        }

        let index = self.selected?;
        let entry = self.entries.get(index)?.clone();
        let id_at = |index: &usize| self.entries.get(*index).and_then(|entry| entry.native_id);

        Some(Viewed {
            index,
            id: entry.native_id?,
            entry,
            selection: self.selection.iter().filter_map(id_at).collect(),
            anchor: self.selection_anchor.as_ref().and_then(id_at),
        })
    }

    /// Points the viewer and the selection at the same files in the new page.
    pub(crate) fn follow_viewed(&mut self, viewed: Option<Viewed>, cx: &mut Context<Self>) {
        self.viewer_state.retained = None;
        let Some(viewed) = viewed else {
            return;
        };

        let index = match follow(&self.entries, viewed.id, &viewed.entry.path) {
            Followed::SamePath(index) => index,
            Followed::Moved(index) => {
                tracing::info!(operation = "viewer_reload", "Open file moved; reopening it");
                self.reopen_viewer(viewed.id, cx);
                index
            }
            Followed::Missing => {
                let index = viewed.index.min(self.entries.len());
                let path = viewed.entry.path.clone();
                self.entries.insert(index, viewed.entry);
                self.visible = (0..self.entries.len()).collect();
                self.viewer_state.retained = Some(viewed.id);
                self.viewer_state.page_stale = true;
                self.close_viewer_if_gone(viewed.id, path, cx);
                index
            }
        };

        self.selected = Some(index);
        self.selection = viewed
            .selection
            .iter()
            .filter_map(|&id| position(&self.entries, id))
            .collect();
        self.selection_anchor = viewed.anchor.and_then(|id| position(&self.entries, id));
    }

    /// Number of loaded rows that came from the query, for the next offset.
    pub(crate) fn loaded_page_rows(&self) -> usize {
        let retained = self
            .viewer_state
            .retained
            .is_some_and(|id| position(&self.entries, id).is_some());

        self.entries.len() - usize::from(retained)
    }

    /// Loads the collection again if the closing viewer left it outdated.
    pub(super) fn reload_stale_page(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.viewer_state.page_stale) || !self.native_catalog {
            return;
        }

        let target = self.loaded_page_rows().max(PAGE_SIZE);
        self.viewer_state.retained = None;
        if self.stage {
            self.start_stage_browse(target, false, cx);
        } else {
            self.start_library_browse(target, false, cx);
        }
    }

    fn shows(&self, id: i64) -> bool {
        let shown = self.selected.and_then(|index| self.entries.get(index));

        self.viewer && shown.is_some_and(|entry| entry.native_id == Some(id))
    }

    fn reopen_viewer(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(window) = self.viewer_state.window else {
            return;
        };
        let gallery = cx.weak_entity();

        // The window cannot be borrowed while the gallery is being updated.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = gallery.update(cx, |this, cx| {
                    if this.shows(id) {
                        this.open_viewer(window, cx);
                    }
                });
            });
        });
    }

    fn close_viewer_if_gone(&mut self, id: i64, path: PathBuf, cx: &mut Context<Self>) {
        let Some(window) = self.viewer_state.window else {
            return;
        };

        cx.spawn(async move |this, cx| {
            // Off the UI thread: the disk may be slow to answer.
            let exists = cx
                .background_executor()
                .spawn(async move { path.is_file() })
                .await;
            if exists {
                tracing::debug!(
                    operation = "viewer_reload",
                    "Open file left the collection; kept until the viewer closes"
                );
                return;
            }

            let _ = window.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.shows(id) {
                        tracing::info!(
                            operation = "viewer_reload",
                            "Open file is gone; closing the viewer"
                        );
                        this.close_viewer(window, cx);
                    }
                });
            });
        })
        .detach();
    }
}
