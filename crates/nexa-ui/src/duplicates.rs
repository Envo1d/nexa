use std::{collections::BTreeSet, time::Duration};

use gpui::{Context, Div, Window, prelude::*, px};
use nexa_appearance::paint;

use super::{Gallery, TEXT, motion};
use nexa_catalog::catalog::Entry;

mod native;
mod presentation;

#[cfg(test)]
mod tests;

#[derive(Clone)]
struct Version {
    entry: Entry,
    main: bool,
}

#[derive(Clone)]
struct Pair {
    id: usize,
    versions: [Version; 2],
    exact: bool,
    distance: u8,
    hashes: Option<(String, String)>,
}

#[derive(Clone, Copy)]
enum Action {
    Delete(usize),
    Replace,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NativeStatus {
    Ready,
    Preparing,
    Searching,
    Complete,
    Stopped,
    Limited,
    Failed,
    SavedComplete,
    SavedPartial,
}

struct Native {
    total: Option<usize>,
    report: nexa_library::duplicates::Report,
    status: NativeStatus,
    rejections: BTreeSet<String>,
    matcher: nexa_library::duplicates::Matcher,
    inventory: Option<nexa_library::duplicates::Inventory>,
    stale: usize,
    error: Option<String>,
    loading: bool,
    review_busy: bool,
    busy: bool,
    generation: u64,
    review_generation: u64,
    last_rejected: Option<Pair>,
    next_id: usize,
}

impl Native {
    fn new() -> Self {
        Self {
            total: None,
            report: nexa_library::duplicates::Report::default(),
            status: NativeStatus::Ready,
            rejections: BTreeSet::new(),
            matcher: nexa_library::duplicates::Matcher::new(
                nexa_library::duplicates::PAIR_LIMIT,
                Default::default(),
            ),
            inventory: None,
            stale: 0,
            error: None,
            loading: false,
            review_busy: false,
            busy: false,
            generation: 0,
            review_generation: 0,
            last_rejected: None,
            next_id: 0,
        }
    }

    fn reset_scan(&mut self) {
        let generation = self.generation.wrapping_add(1);
        let review_generation = self.review_generation;
        *self = Self::new();
        self.generation = generation;
        self.review_generation = review_generation;
    }
}

struct ViewerReturn {
    pair: usize,
    entries: Vec<Entry>,
    visible: Vec<usize>,
    selected: Option<usize>,
    tag_counts: Vec<(String, usize)>,
}

pub(super) struct Duplicates {
    demo: bool,
    pairs: Vec<Pair>,
    selected: Option<usize>,
    exact: bool,
    rejected: BTreeSet<usize>,
    last_rejected: Option<usize>,
    removed: BTreeSet<usize>,
    /// Pairs opened for comparison during this session.
    viewed: BTreeSet<usize>,
    processed: usize,
    running: bool,
    stopped: bool,
    saved_at: Option<String>,
    confirmation: Option<Action>,
    message: Option<String>,
    results_scroll: gpui::ScrollHandle,
    comparison_scroll: gpui::ScrollHandle,
    viewer_return: Option<ViewerReturn>,
    native: Option<Native>,
}

impl Duplicates {
    pub(super) fn new(demo: bool) -> Self {
        Self {
            demo,
            pairs: if demo { demo_pairs() } else { Vec::new() },
            selected: None,
            exact: true,
            rejected: BTreeSet::new(),
            last_rejected: None,
            removed: BTreeSet::new(),
            viewed: BTreeSet::new(),
            processed: 0,
            running: false,
            stopped: false,
            saved_at: None,
            confirmation: None,
            message: None,
            results_scroll: gpui::ScrollHandle::new(),
            comparison_scroll: gpui::ScrollHandle::new(),
            viewer_return: None,
            native: (!demo).then(Native::new),
        }
    }

    fn available(&self, pair: &Pair) -> bool {
        if self.demo {
            pair.id < self.processed
                && !self.rejected.contains(&pair.id)
                && !self.removed.contains(&pair.id)
        } else {
            !self.removed.contains(&pair.id)
        }
    }

    fn count(&self, exact: bool) -> usize {
        self.pairs
            .iter()
            .filter(|pair| pair.exact == exact && self.available(pair))
            .count()
    }

    /// Pairs opened for comparison and the total of available pairs.
    fn viewed_progress(&self) -> (usize, usize) {
        let available = self.pairs.iter().filter(|pair| self.available(pair));
        let (viewed, total) = available.fold((0, 0), |(viewed, total), pair| {
            (
                viewed + usize::from(self.viewed.contains(&pair.id)),
                total + 1,
            )
        });

        (viewed, total)
    }

    fn selected_pair(&self) -> Option<&Pair> {
        self.pairs
            .iter()
            .find(|pair| Some(pair.id) == self.selected && self.available(pair))
    }

    /// Replacement needs one Main and one Stage version of the same media kind.
    fn can_replace(&self) -> bool {
        self.selected_pair().is_some_and(|pair| {
            let main = pair.versions.iter().filter(|version| version.main).count();

            main == 1 && pair.versions[0].entry.video == pair.versions[1].entry.video
        })
    }

    fn progress(&self) -> usize {
        let Some(native) = &self.native else {
            return if self.pairs.is_empty() {
                0
            } else {
                self.processed * 100 / self.pairs.len()
            };
        };

        match native.total {
            Some(total) if total > 0 => {
                (native.report.processed.saturating_mul(100) / total).min(100)
            }
            Some(0)
                if matches!(
                    native.status,
                    NativeStatus::Complete | NativeStatus::SavedComplete
                ) =>
            {
                100
            }
            _ => 0,
        }
    }

    fn status_text(&self) -> &'static str {
        let Some(native) = &self.native else {
            return if self.running {
                nexa_util::i18n::text("Поиск…")
            } else if self.stopped {
                nexa_util::i18n::text("Остановлено · неполные результаты")
            } else if self.saved_at.is_some() {
                nexa_util::i18n::text("Поиск завершён")
            } else {
                nexa_util::i18n::text("Готово к поиску")
            };
        };

        match native.status {
            NativeStatus::Preparing => nexa_util::i18n::text("Подготовка…"),
            NativeStatus::Searching => nexa_util::i18n::text("Поиск…"),
            NativeStatus::Complete => nexa_util::i18n::text("Поиск завершён"),
            NativeStatus::Stopped => nexa_util::i18n::text("Остановлено · неполные результаты"),
            NativeStatus::Limited => nexa_util::i18n::text("Достигнут предел · результаты неполны"),
            NativeStatus::Failed => nexa_util::i18n::text("Поиск не выполнен"),
            NativeStatus::SavedComplete => nexa_util::i18n::text("Сохранённый поиск завершён"),
            NativeStatus::SavedPartial => nexa_util::i18n::text("Сохранённый поиск неполон"),
            NativeStatus::Ready => nexa_util::i18n::text("Готово к поиску"),
        }
    }

    fn scanned(&self) -> (usize, usize) {
        match &self.native {
            Some(native) => (
                native.report.processed,
                native.total.unwrap_or(native.report.total),
            ),
            None => (self.processed * 2, self.pairs.len() * 2),
        }
    }

    fn reviewed(&self) -> usize {
        self.native
            .as_ref()
            .map_or(self.processed * 2, |native| native.report.checked)
    }

    fn rejected_count(&self) -> usize {
        self.native
            .as_ref()
            .map_or(self.rejected.len(), |native| native.rejections.len())
    }

    fn has_results(&self) -> bool {
        self.saved_at.is_some()
            || self
                .native
                .as_ref()
                .is_some_and(|native| native.status != NativeStatus::Ready)
    }

    fn has_last_rejected(&self) -> bool {
        if self.demo {
            self.last_rejected.is_some()
        } else {
            self.native
                .as_ref()
                .is_some_and(|native| native.last_rejected.is_some())
        }
    }

    fn busy(&self) -> bool {
        self.running
            || self
                .native
                .as_ref()
                .is_some_and(|native| native.loading || native.busy || native.review_busy)
    }

    fn storage_note(&self) -> &'static str {
        if self.demo {
            nexa_util::i18n::text(
                "Демонстрационные данные · поиск, отметки и действия действуют только в этом сеансе.",
            )
        } else {
            nexa_util::i18n::text(
                "Каталог Main и Stage · найденные пары и отметки сохраняются между запусками.",
            )
        }
    }

    fn feedback(&self) -> Option<String> {
        self.native
            .as_ref()
            .and_then(|native| native.error.clone())
            .or_else(|| self.message.clone())
            .or_else(|| {
                self.native.as_ref().and_then(|native| {
                    (native.stale > 0).then(|| {
                        if nexa_util::i18n::english() {
                            format!(
                                "{} saved pair(s) were hidden because files changed or were removed.",
                                native.stale
                            )
                        } else {
                            format!(
                                "Скрыто сохранённых пар: {} — файлы изменились или были удалены.",
                                native.stale
                            )
                        }
                    })
                })
            })
    }

    fn select_mode(&mut self, exact: bool) {
        self.exact = exact;
        self.selected = None;
        self.confirmation = None;
        self.results_scroll
            .set_offset(gpui::point(px(0.0), px(0.0)));
    }

    fn reject(&mut self) -> bool {
        if self.running {
            return false;
        }

        let Some(pair) = self.selected_pair().filter(|pair| !pair.exact) else {
            return false;
        };
        let id = pair.id;

        self.rejected.insert(id);
        self.last_rejected = Some(id);
        self.selected = None;
        self.confirmation = None;

        true
    }

    fn undo(&mut self) -> bool {
        if self.running {
            return false;
        }

        let Some(id) = self.last_rejected.take() else {
            return false;
        };

        self.rejected.remove(&id);
        self.select_mode(false);
        self.selected = Some(id);

        true
    }

    fn confirm(&mut self) -> bool {
        if self.running || self.selected_pair().is_none() {
            return false;
        }

        let Some(action) = self.confirmation.take() else {
            return false;
        };
        let id = self.selected.expect("selected pair validated");

        self.removed.insert(id);
        self.selected = None;
        self.message = Some(match action {
            Action::Delete(_) => nexa_util::i18n::text("Демонстрационный файл удалён из результатов. Реальные файлы не изменены."),
            Action::Replace => nexa_util::i18n::text("Демонстрационная версия Main заменена. Реальные файлы и метаданные не изменены."),
        }.into());

        true
    }

    fn pair_view(pair: &nexa_library::duplicates::MatchPair, id: usize) -> Pair {
        let hashes = Some((pair.left.sha256.clone(), pair.right.sha256.clone()));

        Pair {
            id,
            versions: [
                Version {
                    entry: pair.left.entry.clone(),
                    main: pair.left.main,
                },
                Version {
                    entry: pair.right.entry.clone(),
                    main: pair.right.main,
                },
            ],
            exact: pair.exact,
            distance: u8::try_from(pair.distance).unwrap_or(u8::MAX),
            hashes,
        }
    }

    fn checkpoint(&self, status: &str) -> Option<nexa_library::duplicates::Checkpoint> {
        let native = self.native.as_ref()?;
        let inventory = native.inventory.as_ref()?;

        Some(nexa_library::duplicates::Checkpoint {
            scope: inventory.scope.clone(),
            generation: inventory.generation,
            status: status.to_owned(),
            report: native.report.clone(),
            pairs: self
                .pairs
                .iter()
                .filter(|pair| self.available(pair))
                .filter_map(|pair| {
                    let (left_hash, right_hash) = pair.hashes.clone()?;

                    Some(nexa_library::duplicates::Pair {
                        left_id: pair.versions[0].entry.native_id?.to_string(),
                        right_id: pair.versions[1].entry.native_id?.to_string(),
                        left_hash,
                        right_hash,
                        exact: pair.exact,
                        distance: u32::from(pair.distance),
                    })
                })
                .collect(),
        })
    }
}

fn demo_pairs() -> Vec<Pair> {
    let entries = nexa_catalog::catalog::demo_entries();
    [
        (0, 0, true, 0),
        (2, 5, false, 6),
        (3, 3, true, 0),
        (6, 8, false, 10),
    ]
    .into_iter()
    .enumerate()
    .map(|(id, (left, right, exact, distance))| {
        let versions = [left, right]
            .into_iter()
            .enumerate()
            .map(|(side, index)| {
                let mut entry = entries[index].clone();
                entry.extension = "WEBP".into();
                entry.details.filename = format!("demo-{}-{}.webp", id + 1, side + 1);
                // The duplicate demo keeps showing its own bundled preview path.
                entry.details.demo_path = None;
                entry.details.relative_path = format!(
                    "Demo/{}/{}",
                    if side == 0 { "Main" } else { "Stage" },
                    entry.details.filename
                );
                Version {
                    entry,
                    main: side == 0,
                }
            })
            .collect::<Vec<_>>();
        Pair {
            id,
            versions: versions.try_into().ok().expect("two versions"),
            exact,
            distance,
            hashes: None,
        }
    })
    .collect()
}

impl Gallery {
    pub(super) fn refresh_duplicates_locale(&mut self) {
        self.duplicates.message = None;

        if let Some(native) = self.duplicates.native.as_mut() {
            native.error = None;
        }
    }

    pub(super) fn cancel_duplicate_confirmation(&mut self) {
        self.duplicates.confirmation = None;
    }

    pub(super) fn open_duplicates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.dialog_open {
            return;
        }

        self.switch_workspace(false, window, cx);
        self.duplicates_open = true;
        self.release_player(cx);
        self.viewer = false;
        self.marquee = None;
        self.details_open = false;
        self.drawer_transition = motion::Transition::new(0.0, 220);
        self.sort_open = false;
        self.focus.focus(window, cx);
        tracing::info!(
            operation = "open_duplicates",
            storage = if self.native_catalog {
                "catalog"
            } else {
                "demo_session"
            },
            "Duplicate search workspace opened"
        );
        if self.native_catalog {
            self.load_saved_duplicates(cx);
        }
        cx.notify();
    }

    fn scan_duplicates(&mut self, cx: &mut Context<Self>) {
        if self.duplicates.running {
            return;
        }

        if !self.duplicates.demo {
            self.scan_native_duplicates(cx);

            return;
        }

        let state = &mut self.duplicates;
        state.running = true;
        state.stopped = false;
        state.processed = 0;
        state.selected = None;
        state.confirmation = None;
        state.saved_at = None;
        state.message = None;
        state.last_rejected = None;
        tracing::info!(
            operation = "duplicate_scan",
            storage = "demo_session",
            "Demo duplicate search started"
        );
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                let keep_running = this.update(cx, |this, cx| {
                    let state = &mut this.duplicates;
                    state.processed += 1;
                    let done = state.stopped || state.processed == state.pairs.len();
                    if done {
                        state.running = false;
                        state.saved_at =
                            Some(chrono::Local::now().format("%d.%m.%Y %H:%M").to_string());
                        tracing::info!(
                            operation = "duplicate_scan",
                            stopped = state.stopped,
                            processed = state.processed,
                            "Demo duplicate search completed"
                        );
                    }
                    cx.notify();
                    !done
                });
                if !matches!(keep_running, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn review_duplicate(&mut self, undo: bool, cx: &mut Context<Self>) {
        if !self.duplicates.demo {
            self.review_native_duplicate(undo, cx);

            return;
        }

        let changed = if undo {
            self.duplicates.undo()
        } else {
            self.duplicates.reject()
        };
        if changed {
            tracing::info!(
                operation = "duplicate_review",
                storage = "demo_session",
                undo,
                "Demo pair review updated"
            );
            cx.notify();
        }
    }

    pub(super) fn open_duplicate_version(
        &mut self,
        side: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.duplicates.running {
            return;
        }
        let Some(pair) = self.duplicates.selected_pair() else {
            return;
        };
        let pair_id = pair.id;
        let entries = pair
            .versions
            .iter()
            .map(|version| version.entry.clone())
            .collect();
        self.duplicates.viewer_return = Some(ViewerReturn {
            pair: pair_id,
            entries: std::mem::replace(&mut self.entries, entries),
            visible: std::mem::replace(&mut self.visible, vec![0, 1]),
            selected: self.selected.replace(side),
            tag_counts: std::mem::take(&mut self.tag_counts),
        });
        self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
        self.open_viewer(window, cx);
    }

    pub(super) fn previewing_duplicate(&self) -> bool {
        self.duplicates.viewer_return.is_some()
    }

    pub(super) fn restore_duplicate_viewer(&mut self) {
        let Some(saved) = self.duplicates.viewer_return.take() else {
            return;
        };

        if let Some(pair) = self
            .duplicates
            .pairs
            .iter_mut()
            .find(|pair| pair.id == saved.pair)
        {
            for (version, entry) in pair.versions.iter_mut().zip(&self.entries) {
                version.entry = entry.clone();
            }
        }

        self.entries = saved.entries;
        self.visible = saved.visible;
        self.selected = saved.selected;
        self.tag_counts = saved.tag_counts;
    }

    pub(super) fn duplicates_workspace(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        crate::controls::page()
            .text_color(paint(TEXT))
            .child(self.duplicates_header())
            .child(self.duplicates_controls(cx))
            .child(self.duplicates_body(window, cx))
    }
}
