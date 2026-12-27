//! Startup order: the window opens while the catalog is being prepared, and
//! work that reads many files waits until the cards on screen have their
//! pictures.

use std::{
    ops::Range,
    path::PathBuf,
    time::{Duration, Instant},
};

use gpui::{
    Animation, AnimationExt, AnyElement, Context, FontWeight, ObjectFit, Transformation, Window,
    div, img, percentage, prelude::*, px,
};
use nexa_appearance::{Role, paint, text};
use nexa_catalog::catalog_db::Snapshot;

use super::{Gallery, MUTED, TEXT, shell::icon, stage};

/// Postponed work starts after this long even if some card is still loading.
const CARDS_DEADLINE: Duration = Duration::from_secs(15);
const CARDS_POLL: Duration = Duration::from_millis(250);

/// Where the gallery takes its records from.
pub enum CatalogSource {
    /// The built-in sample records of a `--demo` session.
    Demo,
    /// The catalog, sent once after it has been prepared and read.
    Opening(async_channel::Receiver<Snapshot>),
}

#[derive(Default)]
pub(crate) struct Startup {
    /// Until the catalog arrives, nothing may read or write it, so only the
    /// title bar and a progress message are drawn.
    pub(crate) opening: bool,
    pub(crate) catalog: Option<async_channel::Receiver<Snapshot>>,
    /// Positions of the cards drawn last, used to tell whether they are loaded.
    pub(crate) shown: Range<usize>,
    /// Postponed work is waiting for the cards on screen.
    pub(crate) waiting: bool,
    /// Disk synchronization is part of the postponed work.
    sync_postponed: bool,
}

impl Startup {
    /// Startup of a window whose catalog is still being opened.
    pub(crate) fn opening(catalog: async_channel::Receiver<Snapshot>) -> Self {
        Self {
            opening: true,
            catalog: Some(catalog),
            ..Default::default()
        }
    }
}

/// Why the postponed work may start now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Release {
    CardsLoaded,
    /// The open view has no cards to load.
    NoCards,
    Deadline,
}

/// `loaded` is `None` while no card has been drawn yet.
fn release(
    waited: Duration,
    page_loading: bool,
    has_cards: bool,
    loaded: Option<bool>,
) -> Option<Release> {
    if waited >= CARDS_DEADLINE {
        return Some(Release::Deadline);
    }

    if page_loading {
        return None;
    }

    if !has_cards {
        return Some(Release::NoCards);
    }

    (loaded == Some(true)).then_some(Release::CardsLoaded)
}

impl Gallery {
    /// Finishes startup: opens the files named on the command line and, for a
    /// native catalog, waits for it before anything else touches it.
    pub fn start(
        &mut self,
        preview_paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(catalog) = self.startup.catalog.take() else {
            self.preview_local_files(preview_paths, window, cx);
            return;
        };

        let started = Instant::now();
        cx.spawn_in(window, async move |this, cx| {
            let snapshot = catalog.recv().await.unwrap_or_else(|_| {
                Snapshot::empty(Some(
                    nexa_util::i18n::text("Не удалось открыть каталог").to_owned(),
                ))
            });

            let _ = this.update_in(cx, |this, window, cx| {
                tracing::info!(
                    operation = "startup",
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "Catalog ready"
                );
                this.install_catalog(snapshot, cx);
                this.preview_local_files(preview_paths, window, cx);
                this.refresh_health_count(cx);
                this.refresh_large_files(cx);
                this.recover_compression(cx);
                this.describe_ffmpeg(cx);
                this.start_cache_monitor(cx);
                this.check_updates_on_startup(cx);
                this.offer_ffmpeg_on_startup(cx);
                this.start_background_work(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows the first pages of the catalog that was opened behind the window.
    fn install_catalog(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.startup.opening = false;

        let incoming_total = snapshot.incoming_total;
        self.stage_browse.total = incoming_total;
        self.stage_browse.queue_total = snapshot.incoming_queue_total;
        self.stage_browse.type_counts = snapshot.incoming_type_counts;
        self.stage_browse.has_more = incoming_total > snapshot.incoming.len();
        self.inactive_workspace = stage::Workspace::incoming(snapshot.incoming);

        self.library_has_more = snapshot.library_total > snapshot.library.len();
        self.library_total = snapshot.library_total;
        self.library_totals = snapshot.library_totals;
        self.library_type_counts = snapshot.library_type_counts;
        self.type_counts = snapshot.library_type_counts;
        self.library_tags = snapshot.library_tags;
        self.tag_counts = self.library_tags.clone();
        self.library_dictionary = Some(snapshot.dictionary);
        self.entries = snapshot.library;
        self.visible = (0..self.entries.len()).collect();

        self.catalog_failed = snapshot.error.is_some();
        if self.catalog_failed {
            // The cause is already in the logs; the card says where to look.
            self.toast_catalog_failed();
        }

        self.refresh_search_catalog();
        cx.notify();

        tracing::info!(
            library = self.entries.len(),
            library_total = self.library_total,
            incoming = self.inactive_workspace.entries.len(),
            "Catalog initialized"
        );
    }

    /// Recovery of interrupted file work starts at once. Scans, disk
    /// synchronization and thumbnail preparation wait for the cards.
    fn start_background_work(&mut self, cx: &mut Context<Self>) {
        let config = self.settings.store.config().clone();
        let paths = self.settings.store.paths().clone();
        let task = cx
            .background_executor()
            .spawn(async move { nexa_library::disk_sync::recovery_pending(&paths) });
        let started = Instant::now();
        self.startup.sync_postponed = config.sync_structure;
        self.startup.waiting =
            config.sync_structure || config.auto_scan || config.thumbnail_pregeneration;

        cx.spawn(async move |this, cx| {
            // An unreadable journal is treated as pending: recovery reports it.
            let recovery = task.await.unwrap_or(true);
            let waiting = this.update(cx, |this, cx| {
                if recovery || !this.startup.sync_postponed {
                    this.startup.sync_postponed = false;
                    this.request_disk_sync(cx);
                }

                cx.notify();
                this.startup.waiting
            });

            if !matches!(waiting, Ok(true)) {
                return;
            }

            loop {
                cx.background_executor().timer(CARDS_POLL).await;

                let released = this.update(cx, |this, cx| {
                    let Some(reason) = this.cards_release(started.elapsed()) else {
                        return false;
                    };

                    tracing::info!(
                        operation = "startup",
                        reason = ?reason,
                        waited_ms = started.elapsed().as_millis() as u64,
                        "Postponed background work started"
                    );
                    this.run_postponed_work(cx);
                    true
                });

                if !matches!(released, Ok(false)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn cards_release(&self, waited: Duration) -> Option<Release> {
        let page_loading = self.library_loading || self.stage_browse.loading;
        let has_cards = self.show_previews && !self.visible.is_empty();
        let shown: Vec<_> = self
            .startup
            .shown
            .clone()
            .filter_map(|position| self.visible.get(position))
            .filter_map(|&index| self.entries.get(index))
            .filter(|entry| !entry.demo)
            .map(|entry| entry.path.as_path())
            .collect();
        let loaded = (!shown.is_empty()).then(|| self.thumbnails.settled(shown));

        release(waited, page_loading, has_cards, loaded)
    }

    fn run_postponed_work(&mut self, cx: &mut Context<Self>) {
        self.startup.waiting = false;
        self.auto_scan(cx);

        // While an Undo offer is open, closing it requests the synchronization.
        if std::mem::take(&mut self.startup.sync_postponed) && self.distribution_undo.is_none() {
            self.request_disk_sync(cx);
        }

        self.start_thumbnail_preparation(cx);
        cx.notify();
    }

    /// The window while the catalog is being opened.
    pub(crate) fn opening_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(nexa_appearance::window_fill())
            .text_color(paint(TEXT))
            .text_size(px(13.0))
            .font_family("Segoe UI")
            .when(
                nexa_appearance::material() == nexa_appearance::Material::Solid,
                |view| {
                    view.child(
                        div()
                            .absolute()
                            .top(gpui::relative(-0.01))
                            .left(gpui::relative(-0.01))
                            .w(gpui::relative(1.02))
                            .h(gpui::relative(1.02))
                            .child(
                                img(self.shell_background.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Fill),
                            ),
                    )
                },
            )
            .child(self.titlebar(window, cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(14.0))
                    .text_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(96.0))
                            .rounded(px(24.0))
                            .border_1()
                            .border_color(paint(Role::Line))
                            .bg(paint(Role::Surface))
                            .child(
                                icon("loader")
                                    .size(px(48.0))
                                    .text_color(paint(Role::Accent))
                                    .with_animation(
                                        "opening-spinner",
                                        Animation::new(Duration::from_millis(1200)).repeat(),
                                        |icon, delta| {
                                            icon.transform(Transformation::rotate(percentage(
                                                delta,
                                            )))
                                        },
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(20.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(nexa_util::i18n::text("Открытие каталога…")),
                    )
                    .child(
                        div()
                            .text_size(px(text::BODY))
                            .text_color(paint(MUTED))
                            .child(nexa_util::i18n::text(
                                "Проверка и чтение сохранённой информации о файлах…",
                            )),
                    ),
            )
            .child(self.toasts_layer(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_secs(1);

    #[test]
    fn postponed_work_waits_for_the_cards_on_screen() {
        assert_eq!(release(SOON, false, true, None), None);
        assert_eq!(release(SOON, false, true, Some(false)), None);
        assert_eq!(release(SOON, true, false, None), None);
        assert_eq!(
            release(SOON, false, true, Some(true)),
            Some(Release::CardsLoaded)
        );
    }

    #[test]
    fn postponed_work_cannot_be_starved() {
        assert_eq!(release(SOON, false, false, None), Some(Release::NoCards));
        assert_eq!(
            release(CARDS_DEADLINE, true, true, Some(false)),
            Some(Release::Deadline)
        );
    }
}
