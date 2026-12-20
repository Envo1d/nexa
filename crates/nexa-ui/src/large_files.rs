//! The Large files screen: Library photos and videos at or above a size
//! threshold, with a mark for files whose size is acceptable.
//!
//! The search and the marks live in the catalog
//! (`nexa_catalog::catalog_db::large_files`). Nothing here changes a media file
//! or its catalog record; compression lives in the `compression` module.

use std::{collections::BTreeSet, ops::Range, path::PathBuf};

use gpui::{
    Context, Div, FocusHandle, FontWeight, ObjectFit, Stateful, UniformListScrollHandle, Window,
    div, img, linear_color_stop, linear_gradient, prelude::*, px, uniform_list,
};
use nexa_appearance::{Role, clear, paint, radius, text, tint};
use nexa_catalog::catalog_db::{self, LARGE_FILE_LIMIT, LargeFile, LargeFiles};

use super::{Gallery, motion, shell::icon};

mod select;

#[cfg(test)]
mod tests;

const ROW_HEIGHT: f32 = 64.0;
const CHECK_WIDTH: f32 = 16.0;
const PREVIEW_WIDTH: f32 = 72.0;
const PREVIEW_HEIGHT: f32 = 44.0;
const SIZE_WIDTH: f32 = 120.0;
const FORMAT_WIDTH: f32 = 104.0;
const ACTIONS_WIDTH: f32 = 300.0;
/// Relative widths of the name and resolution columns (`1.6fr` and `1fr` on the board).
const NAME_GROW: f32 = 1.6;
const RESOLUTION_GROW: f32 = 1.0;

/// The type filter above the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    All,
    Video,
    Image,
    Gif,
}

impl Kind {
    const ALL: [Self; 4] = [Self::All, Self::Video, Self::Image, Self::Gif];

    fn label(self) -> &'static str {
        match self {
            Self::All => "Все",
            Self::Video => "Видео",
            Self::Image => "Изображения",
            Self::Gif => "GIF",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::All => "files",
            Self::Video => "video",
            Self::Image => "image",
            Self::Gif => "film",
        }
    }

    fn matches(self, file: &LargeFile) -> bool {
        match self {
            Self::All => true,
            Self::Video => file.entry.video,
            Self::Image => !file.entry.video && !is_gif(file),
            Self::Gif => is_gif(file),
        }
    }
}

fn is_gif(file: &LargeFile) -> bool {
    !file.entry.video && file.entry.extension.eq_ignore_ascii_case("gif")
}

/// The listed files, the filters and the ticked rows; no interface state.
#[derive(Default)]
struct Rows {
    /// Largest first; pending and accepted files together.
    files: Vec<LargeFile>,
    /// Positions in `files` that the current tab and filter show.
    visible: Vec<usize>,
    accepted_view: bool,
    kind: Kind,
    /// Media ids of the ticked rows; always rows of the shown list.
    checked: BTreeSet<i64>,
    /// The largest shown video and non-video size, for the size bars.
    max_video: u64,
    max_other: u64,
}

impl Rows {
    fn replace(&mut self, files: Vec<LargeFile>) {
        self.files = files;
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.visible = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| file.accepted == self.accepted_view && self.kind.matches(file))
            .map(|(position, _)| position)
            .collect();
        self.max_video = self.largest(true);
        self.max_other = self.largest(false);

        let shown: BTreeSet<i64> = self
            .visible
            .iter()
            .map(|&position| self.files[position].id)
            .collect();
        self.checked.retain(|id| shown.contains(id));
    }

    fn largest(&self, video: bool) -> u64 {
        self.visible
            .iter()
            .map(|&position| &self.files[position])
            .filter(|file| file.entry.video == video)
            .map(|file| file.size)
            .max()
            .unwrap_or_default()
    }

    fn file_at(&self, position: usize) -> Option<&LargeFile> {
        self.visible
            .get(position)
            .and_then(|&index| self.files.get(index))
    }

    fn show_accepted(&mut self, accepted: bool) {
        if self.accepted_view != accepted {
            self.accepted_view = accepted;
            self.checked.clear();
            self.rebuild();
        }
    }

    fn set_kind(&mut self, kind: Kind) {
        if self.kind != kind {
            self.kind = kind;
            self.rebuild();
        }
    }

    /// File counts per type filter on the current tab.
    fn counts(&self) -> [usize; 4] {
        let mut counts = [0; 4];

        for file in self
            .files
            .iter()
            .filter(|file| file.accepted == self.accepted_view)
        {
            counts[0] += 1;
            if file.entry.video {
                counts[1] += 1;
            } else if is_gif(file) {
                counts[3] += 1;
            } else {
                counts[2] += 1;
            }
        }

        counts
    }

    fn pending(&self) -> impl Iterator<Item = &LargeFile> {
        self.files.iter().filter(|file| !file.accepted)
    }

    fn pending_count(&self) -> usize {
        self.pending().count()
    }

    fn accepted_count(&self) -> usize {
        self.files.len() - self.pending_count()
    }

    fn pending_bytes(&self) -> u64 {
        self.pending().map(|file| file.size).sum()
    }

    fn toggle(&mut self, id: i64) {
        if !self.checked.remove(&id) {
            self.checked.insert(id);
        }
    }

    fn checked_files(&self) -> impl Iterator<Item = &LargeFile> {
        self.files
            .iter()
            .filter(|file| self.checked.contains(&file.id))
    }

    fn checked_bytes(&self) -> u64 {
        self.checked_files().map(|file| file.size).sum()
    }

    fn checked_videos(&self) -> usize {
        self.checked_video_ids().len()
    }

    fn checked_video_ids(&self) -> Vec<i64> {
        self.checked_files()
            .filter(|file| file.entry.video)
            .map(|file| file.id)
            .collect()
    }
}

/// State of the screen inside the main window.
pub(super) struct LargeFilesView {
    rows: Rows,
    /// More files qualify than the listing holds.
    truncated: bool,
    loaded: bool,
    loading: bool,
    error: Option<String>,
    /// Marks are being written; further marking waits.
    marking: bool,
    generation: u64,
    scroll: UniformListScrollHandle,
    /// Threshold selectors: video, then photo.
    select_open: [bool; 2],
    select_active: [usize; 2],
    select_focus: [FocusHandle; 2],
}

impl LargeFilesView {
    /// Unticks the rows, after their compression started.
    pub(super) fn clear_ticks(&mut self) {
        self.rows.checked.clear();
    }

    pub(super) fn new(cx: &mut Context<Gallery>) -> Self {
        Self {
            rows: Rows::default(),
            truncated: false,
            loaded: false,
            loading: false,
            error: None,
            marking: false,
            generation: 0,
            scroll: UniformListScrollHandle::new(),
            select_open: [false; 2],
            select_active: [0; 2],
            select_focus: [cx.focus_handle(), cx.focus_handle()],
        }
    }

    /// Back to the pending list without a filter or ticks.
    fn reset_view(&mut self) {
        self.rows.accepted_view = false;
        self.rows.kind = Kind::All;
        self.rows.checked.clear();
        self.rows.rebuild();
    }
}

/// Sizes the way the board writes them: "4,8 ГБ", "910 МБ".
pub(super) fn compact_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let english = nexa_util::i18n::english();
    let value = bytes as f64;
    let size = if value >= GB {
        format!("{:.1} {}", value / GB, if english { "GB" } else { "ГБ" })
    } else if value >= MB {
        format!("{:.0} {}", value / MB, if english { "MB" } else { "МБ" })
    } else {
        format!("{:.0} {}", value / KB, if english { "KB" } else { "КБ" })
    };

    if english {
        size
    } else {
        size.replace('.', ",")
    }
}

/// A threshold as the selector shows it: "500 МБ", "1 ГБ".
fn threshold_label(megabytes: u64) -> String {
    let english = nexa_util::i18n::english();

    if megabytes == 0 {
        format!("0 {}", if english { "KB" } else { "КБ" })
    } else if megabytes >= 1024 && megabytes.is_multiple_of(1024) {
        format!("{} {}", megabytes / 1024, if english { "GB" } else { "ГБ" })
    } else {
        format!("{megabytes} {}", if english { "MB" } else { "МБ" })
    }
}

fn check_box(id: impl Into<gpui::ElementId>, checked: bool) -> motion::MotionDiv {
    motion::button(id)
        .size(px(CHECK_WIDTH))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SM))
        .cursor_pointer()
        .border_1()
        .border_color(paint(if checked {
            Role::AccentFill
        } else {
            Role::LineStrong
        }))
        .when(checked, |view| {
            view.bg(paint(Role::AccentFill))
                .text_color(paint(Role::OnAccent))
                .child(icon("check").size(px(12.0)))
        })
}

/// A column of fixed width.
fn cell(width: f32) -> Div {
    div().w(px(width)).flex_shrink_0()
}

/// A column that takes `amount` shares of the remaining width.
fn grow(amount: f32) -> Div {
    let mut column = div().flex_basis(px(0.0)).min_w_0();
    column.style().flex_grow = Some(amount);

    column
}

fn columns() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .px(px(16.0))
        .w_full()
}

fn gradient_fill() -> gpui::Background {
    linear_gradient(
        140.0,
        linear_color_stop(paint(Role::AccentFill), 0.0),
        linear_color_stop(paint(Role::AccentEnd), 1.0),
    )
}

/// A compress button that cannot run, with the reason as its tooltip.
fn disabled(button: motion::MotionDiv, reason: &'static str) -> motion::MotionDiv {
    button
        .opacity(0.35)
        .cursor_default()
        .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(reason).build(window, cx))
}

/// Label drawn over a preview.
fn badge() -> Div {
    div()
        .absolute()
        .right(px(2.0))
        .bottom(px(2.0))
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(radius::SM))
        .bg(tint(Role::MediaScrim, 0xc2))
        .text_color(paint(Role::OnAccent))
        .text_size(px(text::CAPTION))
        .line_height(px(16.0))
}

impl Gallery {
    /// Pending files shown beside the sidebar entry.
    pub(super) fn large_files_count(&self) -> usize {
        self.large_files.rows.pending_count()
    }

    pub(super) fn open_large_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.dialog_open {
            return;
        }

        self.switch_workspace(false, window, cx);
        self.large_files_open = true;
        self.release_player(cx);
        self.viewer = false;
        self.marquee = None;
        self.details_open = false;
        self.drawer_transition = motion::Transition::new(0.0, 220);
        self.sort_open = false;
        self.focus.focus(window);
        self.large_files.reset_view();
        tracing::info!(
            operation = "open_large_files",
            storage = if self.native_catalog {
                "catalog"
            } else {
                "demo_session"
            },
            "Large files workspace opened"
        );
        self.refresh_large_files(cx);
        cx.notify();
    }

    /// Searches the Library for files above the thresholds in the background.
    pub(super) fn refresh_large_files(&mut self, cx: &mut Context<Self>) {
        if !self.native_catalog {
            return;
        }

        let view = &mut self.large_files;
        view.loading = true;
        view.error = None;
        view.generation = view.generation.wrapping_add(1);
        let generation = view.generation;
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        let prefs = self.settings.store.large_files_prefs();
        let task = cx
            .background_executor()
            .spawn(async move { nexa_catalog::catalog_db::large_files(&paths, &config, prefs) });
        tracing::debug!(
            operation = "large_files_search",
            video_mb = prefs.video_mb,
            photo_mb = prefs.photo_mb,
            "Large files search started"
        );

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let view = &mut this.large_files;
                if view.generation != generation {
                    return;
                }

                view.loading = false;
                match result {
                    Ok(LargeFiles { files, truncated }) => {
                        tracing::info!(
                            operation = "large_files_search",
                            files = files.len(),
                            truncated,
                            "Large files search completed"
                        );
                        view.truncated = truncated;
                        view.loaded = true;
                        view.rows.replace(files);
                    }
                    Err(error) => {
                        tracing::warn!(
                            operation = "large_files_search",
                            reason = %error,
                            "Large files search failed"
                        );
                        view.error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Applies a threshold chosen in one of the selectors and searches again.
    pub(super) fn choose_large_file_threshold(
        &mut self,
        video: bool,
        megabytes: u64,
        cx: &mut Context<Self>,
    ) {
        let mut prefs = self.settings.store.large_files_prefs();
        if video {
            prefs.video_mb = megabytes;
        } else {
            prefs.photo_mb = megabytes;
        }

        if let Err(error) = self.settings.store.save_large_files_prefs(prefs) {
            tracing::warn!(
                operation = "large_files_threshold",
                reason = %error,
                "Large files thresholds could not be saved"
            );
            self.toast_notice(error);
        }

        tracing::info!(
            operation = "large_files_threshold",
            video,
            megabytes,
            "Large files threshold changed"
        );
        self.large_files.rows.checked.clear();
        self.refresh_large_files(cx);
        cx.notify();
    }

    /// Marks files as acceptable (`accepted`) or returns them to the list.
    fn mark_large_files(&mut self, ids: BTreeSet<i64>, accepted: bool, cx: &mut Context<Self>) {
        if !self.native_catalog || self.large_files.marking {
            return;
        }

        let changing: Vec<i64> = self
            .large_files
            .rows
            .files
            .iter()
            .filter(|file| ids.contains(&file.id) && file.accepted != accepted)
            .map(|file| file.id)
            .collect();
        if changing.is_empty() {
            return;
        }

        self.large_files.marking = true;
        let paths = self.settings.store.paths().clone();
        let task = cx.background_executor().spawn(async move {
            let result = if accepted {
                catalog_db::accept_large_files(&paths, &changing)
            } else {
                catalog_db::restore_large_files(&paths, &changing)
            };

            (changing, result)
        });

        cx.spawn(async move |this, cx| {
            let (changed, result) = task.await;
            let _ = this.update(cx, |this, cx| {
                this.finish_large_file_marks(&changed, accepted, result, cx);
            });
        })
        .detach();
    }

    fn finish_large_file_marks(
        &mut self,
        ids: &[i64],
        accepted: bool,
        result: Result<usize, String>,
        cx: &mut Context<Self>,
    ) {
        self.large_files.marking = false;

        let changed = match result {
            Ok(changed) => changed,
            Err(error) => {
                tracing::warn!(
                    operation = "large_files_mark",
                    accepted,
                    reason = %error,
                    "Large files marks could not be saved"
                );
                self.toast_notice(error);
                self.refresh_large_files(cx);
                cx.notify();

                return;
            }
        };

        let rows = &mut self.large_files.rows;
        for file in rows.files.iter_mut().filter(|file| ids.contains(&file.id)) {
            file.accepted = accepted;
        }
        rows.checked.clear();
        rows.rebuild();
        tracing::info!(
            operation = "large_files_mark",
            accepted,
            files = changed,
            "Large files marks saved"
        );

        // A search started before the write would bring the old marks back.
        if self.large_files.loading {
            self.refresh_large_files(cx);
        }

        let message = nexa_util::i18n::text(if accepted {
            "Размер принят: {files}"
        } else {
            "Возвращено в список: {files}"
        })
        .replace("{files}", &nexa_util::i18n::files(changed));
        self.toast_notice(message);
        cx.notify();
    }

    fn reveal_large_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.run_system_action(crate::file_operations::Action::Reveal, vec![path], cx);
    }

    pub(super) fn large_files_workspace(&self, cx: &mut Context<Self>) -> Div {
        let view = &self.large_files;
        let rows = &view.rows;
        let accepted_view = rows.accepted_view;
        let counts = rows.counts();
        let mut note = if let Some(error) = &view.error {
            error.clone()
        } else if accepted_view {
            nexa_util::i18n::text(
                "Эти файлы не показываются в списке. Если файл изменится, он проверится заново.",
            )
            .to_owned()
        } else {
            nexa_util::i18n::text("Фото и видео крупнее заданного порога. Всего {size}.")
                .replace("{size}", &compact_size(rows.pending_bytes()))
        };
        if view.truncated && view.error.is_none() {
            note.push(' ');
            note.push_str(
                &nexa_util::i18n::text("Показаны самые большие: {count}.")
                    .replace("{count}", &LARGE_FILE_LIMIT.to_string()),
            );
        }

        let threshold = |label: &str, selector: gpui::AnyElement| {
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(text::SMALL))
                        .text_color(paint(Role::Muted))
                        .child(nexa_util::i18n::text(label).to_owned()),
                )
                .child(selector)
        };
        let actions = div()
            .flex()
            .items_center()
            .gap(px(16.0))
            .child(threshold(
                "Видео от",
                gpui::IntoElement::into_any_element(self.large_file_threshold_select(true, cx)),
            ))
            .child(threshold(
                "Фото от",
                gpui::IntoElement::into_any_element(self.large_file_threshold_select(false, cx)),
            ));

        let chips = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.0))
            .pb(px(12.0))
            .children(Kind::ALL.into_iter().enumerate().map(|(index, kind)| {
                crate::controls::chip(("large-kind", index), rows.kind == kind)
                    .child(icon(kind.icon()).size(px(14.0)))
                    .child(format!(
                        "{} {}",
                        nexa_util::i18n::text(kind.label()),
                        counts[index]
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.large_files.rows.set_kind(kind);
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(
                crate::controls::chip("large-accepted", accepted_view)
                    .child(icon("check").size(px(14.0)))
                    .child(format!(
                        "{} {}",
                        nexa_util::i18n::text("Принятые"),
                        rows.accepted_count()
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.large_files.rows.show_accepted(!accepted_view);
                        cx.notify();
                    })),
            );

        let body = if rows.visible.is_empty() {
            self.large_files_empty()
        } else {
            self.large_files_list(cx)
        };
        let selected = rows.checked.len();

        crate::controls::page()
            .child(crate::controls::page_head(
                nexa_util::i18n::text("Большие файлы"),
                &note,
                actions,
            ))
            .child(chips)
            .children(self.compression_queue(cx))
            .child(
                crate::controls::page_panel()
                    .flex_1()
                    .child(self.large_files_header())
                    .child(body)
                    .when(selected > 0, |panel| panel.child(self.large_files_bar(cx))),
            )
    }

    fn large_files_empty(&self) -> Div {
        let view = &self.large_files;
        let message = if view.loading && !view.loaded {
            nexa_util::i18n::text("Загрузка…")
        } else if !self.native_catalog {
            nexa_util::i18n::text("В демонстрационном каталоге нет больших файлов.")
        } else if view.rows.accepted_view {
            nexa_util::i18n::text("Принятых файлов нет")
        } else {
            nexa_util::i18n::text("Больших файлов нет")
        };

        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_4()
            .text_center()
            .child(
                icon("circle-check")
                    .size(px(40.0))
                    .text_color(paint(Role::Accent)),
            )
            .child(
                div()
                    .text_size(px(text::BODY))
                    .font_weight(FontWeight::BOLD)
                    .child(message),
            )
            .when(
                self.native_catalog && !view.rows.accepted_view && view.loaded,
                |view| {
                    view.child(
                        div()
                            .text_color(paint(Role::Muted))
                            .child(nexa_util::i18n::text(
                                "Файлы крупнее порога появятся здесь после сканирования библиотеки.",
                            )),
                    )
                },
            )
    }

    fn large_files_header(&self) -> Div {
        let heading = |label: &str| div().child(nexa_util::i18n::text(label).to_owned());

        columns()
            .h(px(36.0))
            .flex_shrink_0()
            .border_b_1()
            .border_color(paint(Role::Line))
            .text_size(px(text::CAPTION))
            .text_color(paint(Role::Muted))
            .child(cell(CHECK_WIDTH))
            .child(cell(PREVIEW_WIDTH))
            .child(grow(NAME_GROW).child(heading("Название")))
            .child(
                cell(SIZE_WIDTH)
                    .text_color(paint(Role::Accent))
                    .child(format!("{} ↓", nexa_util::i18n::text("Размер"))),
            )
            .child(cell(FORMAT_WIDTH).child(heading("Формат")))
            .child(grow(RESOLUTION_GROW).child(heading("Разрешение")))
            .child(cell(ACTIONS_WIDTH))
    }

    fn large_files_list(&self, cx: &mut Context<Self>) -> Div {
        let list = uniform_list(
            "large-files-list",
            self.large_files.rows.visible.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                if this.show_previews {
                    let paths: Vec<PathBuf> = range
                        .clone()
                        .filter_map(|position| this.large_files.rows.file_at(position))
                        .filter(|file| !file.entry.demo)
                        .map(|file| file.entry.path.clone())
                        .collect();

                    for path in paths {
                        this.thumbnails.request(path);
                    }
                }

                range
                    .map(|position| this.large_file_row(position, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(self.large_files.scroll.clone())
        .size_full();

        div().relative().flex_1().min_h_0().child(list).child(
            gpui_component::scroll::Scrollbar::vertical(&self.large_files.scroll),
        )
    }

    fn large_file_preview(&self, file: &LargeFile) -> Div {
        let entry = &file.entry;
        let thumbnail = if self.show_previews {
            self.thumbnails.image(&entry.path)
        } else {
            None
        };

        div()
            .relative()
            .w(px(PREVIEW_WIDTH))
            .h(px(PREVIEW_HEIGHT))
            .flex_shrink_0()
            .rounded(px(radius::SM))
            .overflow_hidden()
            .child(match thumbnail {
                Some(image) => div().size_full().child(
                    img(image)
                        .w(px(PREVIEW_WIDTH))
                        .h(px(PREVIEW_HEIGHT))
                        .rounded(px(radius::SM))
                        .object_fit(ObjectFit::Cover),
                ),
                None => crate::collection::placeholder::fill(&entry.path, entry.video, 16.0)
                    .rounded(px(radius::SM)),
            })
            .when_some(entry.duration.clone(), |tile, duration| {
                tile.child(badge().child(duration))
            })
    }

    fn large_file_row(&self, position: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let row = div().id(("large-row", position)).h(px(ROW_HEIGHT)).w_full();
        let rows = &self.large_files.rows;
        let Some(file) = rows.file_at(position) else {
            return row;
        };

        let entry = &file.entry;
        let checked = rows.checked.contains(&file.id);
        let id = file.id;
        let path = entry.path.clone();
        let resolution = entry
            .details
            .resolution
            .map(|(width, height)| format!("{width} × {height}"))
            .unwrap_or_else(|| "—".into());
        let largest = if entry.video {
            rows.max_video
        } else {
            rows.max_other
        };
        let fraction = if largest == 0 {
            0.0
        } else {
            (file.size as f64 / largest as f64).clamp(0.0, 1.0) as f32
        };
        let accepted = file.accepted;
        let video = entry.video;

        let name = grow(NAME_GROW)
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(text::SMALL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(entry.details.filename.clone()),
            )
            .when_some(entry.details.artist.clone(), |view, artist| {
                view.child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(text::CAPTION))
                        .text_color(paint(Role::Muted))
                        .child(artist),
                )
            });
        let size = cell(SIZE_WIDTH)
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(text::BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(compact_size(file.size)),
            )
            .child(
                div().h(px(4.0)).rounded_full().bg(paint(Role::Line)).child(
                    div()
                        .h(px(4.0))
                        .w(gpui::relative(fraction))
                        .rounded_full()
                        .bg(gradient_fill()),
                ),
            );

        let compress = crate::controls::button(("large-compress", position), "")
            .child(icon("video").size(px(16.0)))
            .child(nexa_util::i18n::text("Сжать").to_owned());
        let compress = match self.compression_hint() {
            Some(reason) => disabled(compress, reason),
            None => compress.on_click(cx.listener(move |this, _, window, cx| {
                this.open_compression(vec![id], window, cx);
            })),
        };
        let mark = crate::controls::button(("large-mark", position), "")
            .when(!accepted, |view| {
                view.child(icon("check").size(px(16.0)))
                    .child(nexa_util::i18n::text("Размер в норме").to_owned())
            })
            .when(accepted, |view| {
                view.child(nexa_util::i18n::text("Вернуть в список").to_owned())
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.mark_large_files(BTreeSet::from([id]), !accepted, cx);
            }));
        let reveal = crate::controls::icon_button(
            ("large-reveal", position),
            "folder",
            "Показать в проводнике",
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.reveal_large_file(path.clone(), cx);
        }));
        let actions = cell(ACTIONS_WIDTH)
            .flex()
            .items_center()
            .justify_end()
            .gap(px(4.0))
            .when(video && !accepted, |view| view.child(compress))
            .child(mark)
            .child(reveal);

        row.border_b_1()
            .border_color(paint(Role::Line))
            .text_size(px(text::SMALL))
            .when(checked, |view| view.bg(paint(Role::AccentSoft)))
            .child(
                columns()
                    .h_full()
                    .child(
                        check_box(("large-check", position), checked).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.large_files.rows.toggle(id);
                                cx.notify();
                            },
                        )),
                    )
                    .child(self.large_file_preview(file))
                    .child(name)
                    .child(size)
                    .child(
                        cell(FORMAT_WIDTH)
                            .text_color(paint(Role::Muted))
                            .child(entry.extension.clone()),
                    )
                    .child(
                        grow(RESOLUTION_GROW)
                            .text_color(paint(Role::Muted))
                            .child(resolution),
                    )
                    .child(actions),
            )
    }

    /// The bar at the foot of the list while rows are ticked.
    fn large_files_bar(&self, cx: &mut Context<Self>) -> Div {
        let rows = &self.large_files.rows;
        let accepted_view = rows.accepted_view;
        let videos = rows.checked_videos();
        let keys: BTreeSet<i64> = rows.checked.clone();
        let selected = if nexa_util::i18n::english() {
            format!("Selected: {}", keys.len())
        } else {
            format!("Выбрано: {}", keys.len())
        };

        let clear_selection = crate::controls::button("large-clear", "")
            .border_color(clear())
            .bg(clear())
            .text_color(paint(Role::Muted))
            .child(nexa_util::i18n::text("Снять выбор").to_owned())
            .on_click(cx.listener(|this, _, _, cx| {
                this.large_files.rows.checked.clear();
                cx.notify();
            }));
        let mark = crate::controls::button("large-bar-mark", "")
            .when(!accepted_view, |view| {
                view.child(icon("check").size(px(16.0)))
                    .child(nexa_util::i18n::text("Размер в норме").to_owned())
            })
            .when(accepted_view, |view| {
                view.child(nexa_util::i18n::text("Вернуть в список").to_owned())
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.mark_large_files(keys.clone(), !accepted_view, cx);
            }));
        let video_ids = rows.checked_video_ids();
        let compress = crate::controls::primary(crate::controls::button("large-bar-compress", ""))
            .child(icon("video").size(px(16.0)))
            .child(format!(
                "{} ({videos})",
                nexa_util::i18n::text("Сжать видео")
            ));
        let compress = match self.compression_hint() {
            Some(reason) => disabled(compress, reason),
            None => compress.on_click(cx.listener(move |this, _, window, cx| {
                this.open_compression(video_ids.clone(), window, cx);
            })),
        };

        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(12.0))
            .h(px(56.0))
            .px(px(16.0))
            .border_t_1()
            .border_color(paint(Role::Line))
            .child(
                div()
                    .text_size(px(text::SMALL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(selected),
            )
            .child(
                div()
                    .text_size(px(text::SMALL))
                    .text_color(paint(Role::Muted))
                    .child(compact_size(rows.checked_bytes())),
            )
            .child(div().flex_1())
            .child(clear_selection)
            .child(mark)
            .when(!accepted_view && videos > 0, |bar| bar.child(compress))
    }
}
