use std::{collections::BTreeSet, path::PathBuf};

use gpui::{Context, Div, PathPromptOptions, Window, div, prelude::*, px};
use nexa_appearance::{Role, paint};

use super::{Gallery, LINE, MUTED, SURFACE, shell::icon};
use nexa_catalog::catalog::Entry;

const LABELS: [&str; 4] = [
    "Нет файла",
    "Незавершённые операции",
    "Ошибки превью",
    "Неполные метаданные",
];
const ICONS: [&str; 4] = ["circle-alert", "undo-2", "image", "info"];
const PATHS: [&str; 4] = [
    r"C:\Media\missing-image.png",
    "",
    r"C:\Media\preview-image.webp",
    r"C:\Media\untitled-video.mp4",
];
const REASONS: [&str; 4] = [
    "Запись каталога сохранена, но файла по прежнему пути нет.",
    "Перемещение файла не завершено.",
    "Превью недоступно.",
    "Технические данные не прочитаны",
];
const DEMO: &str = "Демонстрационные данные. Исправления действуют только на этом экране и не затрагивают реальные файлы.";

struct PreviewReturn {
    entries: Vec<Entry>,
    visible: Vec<usize>,
    selected: Option<usize>,
    tag_counts: Vec<(String, usize)>,
}

#[derive(Default)]
pub(super) struct Native {
    page: nexa_library::health::HealthPage,
    offset: usize,
    selected: String,
    /// Keys of the rows ticked for the batch re-read; always rows of the shown page.
    checked: BTreeSet<String>,
    details: Option<Entry>,
    proposal: Option<nexa_library::health::Proposal>,
    confirmed: bool,
    loading: bool,
    detail_loading: bool,
    busy: bool,
    error: Option<String>,
    message: Option<String>,
    pub(super) diagnostics: nexa_library::health::Diagnostics,
    generation: u64,
    detail_generation: u64,
    selected_collection: String,
}

impl Native {
    /// Catalog rows of the ticked issues whose technical properties can be read again.
    fn rereadable_checked(&self) -> Vec<i64> {
        self.page
            .issues
            .iter()
            .filter(|issue| issue.technical && self.checked.contains(&issue.key))
            .filter_map(|issue| issue.media_id)
            .collect()
    }

    /// Rows of the shown page that the batch re-read can process.
    fn rereadable_rows(&self) -> impl Iterator<Item = &str> {
        self.page
            .issues
            .iter()
            .filter(|issue| issue.technical && issue.media_id.is_some())
            .map(|issue| issue.key.as_str())
    }

    /// Ticks every eligible row of the page, or clears the ticks when all are set.
    fn toggle_all_checked(&mut self) {
        let rows: Vec<String> = self.rereadable_rows().map(str::to_owned).collect();
        let all = !rows.is_empty() && rows.iter().all(|key| self.checked.contains(key));

        if all {
            self.checked.clear();
        } else {
            self.checked = rows.into_iter().collect();
        }
    }

    fn toggle_checked(&mut self, key: &str) {
        if !self.checked.remove(key) {
            self.checked.insert(key.to_owned());
        }
    }

    fn reset_view(&mut self) {
        let diagnostics = std::mem::take(&mut self.diagnostics);
        *self = Self::default();
        self.diagnostics = diagnostics;
    }
}

pub(super) struct Health {
    preview_return: Option<PreviewReturn>,
    pub(super) metadata_entry: nexa_catalog::catalog::Entry,
    category: usize,
    remaining: [bool; 4],
    proposal: bool,
    confirmed: bool,
    message: Option<String>,
    pub(super) native: Native,
}

impl Health {
    pub(super) fn new() -> Self {
        let mut metadata_entry = nexa_catalog::catalog::demo_entries().remove(1);
        metadata_entry.details.filename = "untitled-video.mp4".into();
        metadata_entry.details.relative_path = PATHS[3].into();
        metadata_entry.details.demo_path = Some(PATHS[3].into());
        metadata_entry.details.artist = Some("Demo artist".into());
        metadata_entry.details.copyrights = vec!["Demo collection".into()];
        metadata_entry.details.character_copyrights.clear();
        metadata_entry.characters.clear();
        metadata_entry.tags = vec!["favorite".into(), "landscape".into()];
        metadata_entry.title.clear();

        Self {
            metadata_entry,
            preview_return: None,
            category: 3,
            remaining: [true; 4],
            proposal: false,
            confirmed: false,
            message: None,
            native: Native::default(),
        }
    }

    pub(super) fn metadata_saved(&mut self) {
        self.remaining[3] = false;
        self.message =
            Some(nexa_util::i18n::text("Метаданные обновлены на время демосеанса.").into());
    }

    fn choose(&mut self, category: usize) {
        self.category = category;
        self.proposal = false;
        self.confirmed = false;
        self.message = None;
    }

    fn can_repair(&self) -> bool {
        let relink_confirmed = self.category != 0 || (self.proposal && self.confirmed);

        self.remaining[self.category] && relink_confirmed
    }

    fn repair(&mut self) {
        if !self.can_repair() {
            return;
        }

        self.remaining[self.category] = false;
        self.proposal = false;
        self.confirmed = false;
        self.message = Some(
            nexa_util::i18n::text(
                "Демонстрационная проблема устранена. Реальные файлы и каталог не изменены.",
            )
            .into(),
        );
    }
}

fn category_name(index: usize) -> &'static str {
    ["missing", "operations", "previews", "metadata"][index.min(3)]
}

fn muted(text: impl Into<String>) -> Div {
    div()
        .text_color(paint(MUTED))
        .line_height(px(19.5))
        .child(text.into())
}

fn panel() -> Div {
    div()
        .min_w_0()
        .min_h_0()
        .rounded(px(nexa_appearance::radius::LG))
        .border_1()
        .border_color(paint(LINE))
        .bg(nexa_appearance::pane(SURFACE))
}

fn empty() -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .p_4()
        .gap_3()
        .min_h(px(220.0))
        .text_center()
        .child(
            icon("circle-check")
                .size(px(40.0))
                .text_color(paint(Role::Accent)),
        )
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(gpui::FontWeight::BOLD)
                .child(nexa_util::i18n::text("В этой категории проблем нет")),
        )
        .child(muted(nexa_util::i18n::text(
            "Обновите список после исправлений или проверьте файлы на внешние изменения.",
        )))
}

impl Gallery {
    pub(super) fn refresh_health_locale(&mut self) {
        self.health.message = None;
        self.health.native.error = None;
        self.health.native.message = None;
    }

    pub(super) fn open_health_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.health.preview_return = Some(PreviewReturn {
            entries: std::mem::replace(&mut self.entries, vec![self.health.metadata_entry.clone()]),
            visible: std::mem::replace(&mut self.visible, vec![0]),
            selected: self.selected.replace(0),
            tag_counts: std::mem::take(&mut self.tag_counts),
        });
        self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
        self.open_viewer(window, cx);
    }

    pub(super) fn previewing_health_file(&self) -> bool {
        self.health.preview_return.is_some()
    }

    pub(super) fn restore_health_preview(&mut self) {
        if let Some(saved) = self.health.preview_return.take() {
            self.health.metadata_entry = self.entries[0].clone();
            self.entries = saved.entries;
            self.visible = saved.visible;
            self.selected = saved.selected;
            self.tag_counts = saved.tag_counts;
        }
    }

    pub(super) fn open_health(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.dialog_open {
            return;
        }
        self.switch_workspace(false, window, cx);
        self.health_open = true;
        self.release_player(cx);
        self.viewer = false;
        self.marquee = None;
        self.details_open = false;
        self.drawer_transition = super::motion::Transition::new(0.0, 220);
        self.sort_open = false;
        self.focus.focus(window, cx);
        if self.native_catalog {
            self.health.category = 3;
            self.health.native.reset_view();
            self.load_health(cx);
        }
        tracing::info!(
            operation = "open_health",
            storage = if self.native_catalog {
                "catalog"
            } else {
                "demo_session"
            },
            "Library health workspace opened"
        );
        cx.notify();
    }

    fn repair_health(&mut self, cx: &mut Context<Self>) {
        let category = self.health.category;
        if !self.health.can_repair() {
            return;
        }
        tracing::info!(
            operation = "health_repair",
            category,
            storage = "demo_session",
            "Demo repair started"
        );
        self.health.repair();
        tracing::info!(
            operation = "health_repair",
            category,
            storage = "demo_session",
            "Demo repair completed"
        );
        cx.notify();
    }

    pub(super) fn health_workspace(&self, cx: &mut Context<Self>) -> Div {
        if self.native_catalog {
            return self.native_health_workspace(cx);
        }
        let category = self.health.category;
        let present = self.health.remaining[category];
        let total = self.health.remaining.iter().filter(|&&value| value).count();
        let filename = PATHS[category]
            .rsplit('\\')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(nexa_util::i18n::text("Восстановление файловой операции"));
        let mut detail = panel()
            .id("health-detail")
            .flex()
            .flex_col()
            .w(gpui::relative(0.390244))
            .flex_shrink_0()
            .min_w(px(290.0))
            .p_4()
            .overflow_y_scroll();

        if present {
            detail = detail
                .child(muted(nexa_util::i18n::text("Подробности проблемы")).text_size(px(12.0)))
                .child(
                    div()
                        .mt_3()
                        .mb_2()
                        .text_size(px(16.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(filename.to_owned()),
                )
                .child(muted(PATHS[category]).my(px(5.0)).text_size(px(12.0)))
                .child(
                    div()
                        .py_3()
                        .text_color(paint(Role::Warning))
                        .flex()
                        .gap_2()
                        .child(icon("warning").size(px(18.0)))
                        .child(nexa_util::i18n::text(REASONS[category])),
                );
            if category != 1 {
                detail = detail.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .py_4()
                        .border_y_1()
                        .border_color(paint(LINE))
                        .children(
                            [
                                (nexa_util::i18n::text("Автор"), "Demo artist"),
                                (nexa_util::i18n::text("Копирайты"), "Demo collection"),
                                (nexa_util::i18n::text("Персонажи"), "—"),
                                (nexa_util::i18n::text("Теги"), "favorite; landscape"),
                                (nexa_util::i18n::text("Название видео"), "—"),
                                (
                                    nexa_util::i18n::text("Избранное"),
                                    nexa_util::i18n::text("Да"),
                                ),
                            ]
                            .into_iter()
                            // `details.kind === 'video'`: only the metadata
                            // demo issue is a video.
                            .filter(|(label, _)| {
                                category == 3 || *label != nexa_util::i18n::text("Название видео")
                            })
                            .map(|(label, value)| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        muted(label)
                                            .line_height(px(16.5))
                                            .text_size(px(nexa_appearance::text::CAPTION)),
                                    )
                                    .child(value)
                            }),
                        ),
                );
            }
            detail = detail.child(self.health_repairs(cx));

            if self.health.proposal {
                detail = detail.child(
                    panel()
                        .mt_4()
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(nexa_util::i18n::text("Восстановление связи с файлом"))
                        .child(muted(r"C:\Media\Found\restored-image.png"))
                        .child(muted(nexa_util::i18n::text(
                            "Демонстрационная привязка не перемещает и не удаляет файлы.",
                        )))
                        .child(
                            button(
                                "health-confirm",
                                if self.health.confirmed {
                                    nexa_util::i18n::text("☑ Подтверждаю выбор файла")
                                } else {
                                    nexa_util::i18n::text("☐ Подтверждаю выбор файла")
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.health.confirmed = !this.health.confirmed;
                                cx.notify();
                            })),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    button("health-cancel", nexa_util::i18n::text("Отмена"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.health.proposal = false;
                                            this.health.confirmed = false;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    button(
                                        "health-relink",
                                        nexa_util::i18n::text("Восстановить связь"),
                                    )
                                    .opacity(if self.health.confirmed { 1.0 } else { 0.4 })
                                    .on_click(cx.listener(|this, _, _, cx| this.repair_health(cx))),
                                ),
                        ),
                );
            }
        } else {
            detail = detail.child(div().flex_1().flex().items_center().justify_center().child(
                muted(nexa_util::i18n::text(
                    "Выберите проблему, чтобы посмотреть разметку и доступные исправления.",
                )),
            ));
        }

        self.health_layout(detail, filename, present, total, cx)
    }

    /// Counts the catalog issues in the background for the sidebar.
    pub(super) fn refresh_health_count(&mut self, cx: &mut Context<Self>) {
        if !self.native_catalog {
            return;
        }

        let paths = self.settings.store.paths().clone();
        let diagnostics = self.health.native.diagnostics.clone();
        let task = cx
            .background_executor()
            .spawn(async move { diagnostics.browse(&paths, category_name(0), 0) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(page) => this.health_count = page.counts.iter().sum(),
                    Err(error) => {
                        tracing::warn!(
                            operation = "health_count",
                            reason = %error,
                            "Library health could not be counted"
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Issues known to the sidebar; the demo counts its sample problems.
    pub(super) fn health_issue_count(&self) -> usize {
        if self.native_catalog {
            return self.health_count;
        }

        self.health.remaining.iter().filter(|&&value| value).count()
    }

    pub(super) fn load_health(&mut self, cx: &mut Context<Self>) {
        if !self.native_catalog {
            return;
        }

        let native = &mut self.health.native;
        native.loading = true;
        native.error = None;
        native.generation = native.generation.wrapping_add(1);
        let generation = native.generation;
        let paths = self.settings.store.paths().clone();
        let category = category_name(self.health.category).to_owned();
        let offset = native.offset;
        let diagnostics = native.diagnostics.clone();
        let task = cx
            .background_executor()
            .spawn(async move { diagnostics.browse(&paths, &category, offset) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let native = &mut this.health.native;
                if native.generation != generation {
                    return;
                }

                native.loading = false;

                match result {
                    Ok(page) => {
                        if native.offset >= page.total && native.offset > 0 {
                            native.offset = (page.total.saturating_sub(1) / 100) * 100;
                            this.load_health(cx);

                            return;
                        }

                        this.health_count = page.counts.iter().sum();
                        native.page = page;
                        let rows: BTreeSet<String> =
                            native.rereadable_rows().map(str::to_owned).collect();
                        native.checked.retain(|key| rows.contains(key));
                        let keep = native
                            .page
                            .issues
                            .iter()
                            .any(|issue| issue.key == native.selected);

                        if !keep {
                            native.selected = native
                                .page
                                .issues
                                .first()
                                .map(|issue| issue.key.clone())
                                .unwrap_or_default();
                        }

                        this.load_health_details(cx);
                    }
                    Err(error) => native.error = Some(error),
                }

                cx.notify();
            });
        })
        .detach();
    }

    fn load_health_details(&mut self, cx: &mut Context<Self>) {
        let native = &mut self.health.native;
        native.detail_generation = native.detail_generation.wrapping_add(1);
        let generation = native.detail_generation;
        let issue = native
            .page
            .issues
            .iter()
            .find(|issue| issue.key == native.selected)
            .map(|issue| (issue.media_id, issue.collection.clone()));
        native.details = None;
        native.proposal = None;
        native.confirmed = false;
        native.detail_loading = issue.as_ref().is_some_and(|entry| entry.0.is_some());
        native.selected_collection = issue
            .as_ref()
            .map(|entry| entry.1.clone())
            .unwrap_or_default();
        let Some((Some(id), _)) = issue else {
            return;
        };
        let paths = self.settings.store.paths().clone();
        let task = cx
            .background_executor()
            .spawn(async move { nexa_catalog::catalog_db::entry_by_id(&paths, id) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let native = &mut this.health.native;
                if native.detail_generation != generation {
                    return;
                }

                native.detail_loading = false;

                match result {
                    Ok(entry) => native.details = Some(entry),
                    Err(error) => native.error = Some(error),
                }

                cx.notify();
            });
        })
        .detach();
    }

    fn choose_health_category(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.health.native.busy || self.health.native.loading {
            return;
        }

        self.health.category = index.min(3);
        let native = &mut self.health.native;
        native.offset = 0;
        native.checked.clear();
        native.selected.clear();
        native.details = None;
        native.proposal = None;
        native.confirmed = false;
        native.message = None;
        native.error = None;
        self.load_health(cx);
    }

    fn change_health_page(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.health.native.busy || self.health.native.loading {
            return;
        }

        let offset = self.health.native.offset as isize + delta * 100;
        self.health.native.offset = offset.max(0) as usize;
        self.health.native.checked.clear();
        self.load_health(cx);
    }

    fn check_health_files(&mut self, cx: &mut Context<Self>) {
        if self.health.native.busy || self.health.native.loading {
            return;
        }

        self.health.native.busy = true;
        self.health.native.error = None;
        self.health.native.message = None;
        let paths = self.settings.store.paths().clone();
        tracing::info!(
            operation = "health_check",
            "Library health file verification started"
        );
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            nexa_library::health::verify(&paths)
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let native = &mut this.health.native;
                native.busy = false;

                match result {
                    Ok(report) => {
                        native.diagnostics.set_roots(report.roots.clone());
                        native.message = Some(if nexa_util::i18n::english() {
                            format!(
                                "Checked {} files; missing: {}; could not verify: {}. Unavailable roots and recovery-owned records are preserved.",
                                report.checked, report.missing, report.unavailable
                            )
                        } else {
                            format!(
                                "Проверено файлов: {}; отсутствуют: {}; не проверены: {}. Недоступные корневые папки и записи незавершённых операций сохранены.",
                                report.checked, report.missing, report.unavailable
                            )
                        });
                        tracing::info!(
                            operation = "health_check",
                            checked = report.checked,
                            missing = report.missing,
                            unavailable = report.unavailable,
                            "Library health file verification completed"
                        );
                        this.reload_catalog(cx);
                        this.load_health(cx);
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "health_check",
                            reason = %error,
                            "Library health file verification failed"
                        );
                        native.error = Some(error);
                    }
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn locate_health_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let native = &self.health.native;
        if native.busy || native.loading {
            return;
        }
        let Some(issue) = native
            .page
            .issues
            .iter()
            .find(|issue| issue.key == native.selected)
        else {
            return;
        };
        let Some(id) = issue.media_id else {
            return;
        };
        let prompt = crate::dialogs::open(
            window,
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(nexa_util::i18n::text("Указать файл…").into()),
            },
            "health_locate",
        );
        self.health.native.busy = true;
        self.health.native.error = None;
        self.health.native.message = None;
        self.dialog_open = true;
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();

        cx.spawn(async move |this, cx| {
            let selected = match prompt.await {
                Ok(Some(paths)) => paths.into_iter().next(),
                Ok(None) => None,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.dialog_open = false;
                        this.health.native.busy = false;
                        this.health.native.error = Some(error);
                        cx.notify();
                    });

                    return;
                }
            };
            let Some(path) = selected else {
                let _ = this.update(cx, |this, cx| {
                    this.dialog_open = false;
                    this.health.native.busy = false;
                    cx.notify();
                });

                return;
            };
            let task = cx
                .background_executor()
                .spawn(async move { nexa_library::health::inspect(&paths, &config, id, &path) });
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.dialog_open = false;
                this.health.native.busy = false;

                match result {
                    Ok(proposal) => {
                        this.health.native.proposal = Some(proposal);
                        this.health.native.confirmed = false;
                        tracing::info!(
                            operation = "health_relink_inspect",
                            media_id = id,
                            "Relink proposal prepared"
                        );
                    }
                    Err(error) => this.health.native.error = Some(error),
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn confirm_health_relink(&mut self, cx: &mut Context<Self>) {
        let native = &self.health.native;
        if native.busy || !native.confirmed {
            return;
        }
        let Some(issue) = native
            .page
            .issues
            .iter()
            .find(|issue| issue.key == native.selected)
        else {
            return;
        };
        let Some(id) = issue.media_id else {
            return;
        };
        let Some(proposal) = native.proposal.clone() else {
            return;
        };
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        self.health.native.busy = true;
        self.health.native.error = None;
        self.health.native.message = None;
        tracing::info!(
            operation = "health_relink",
            media_id = id,
            "Missing file relink started"
        );

        cx.spawn(async move |this, cx| {
            let task = cx.background_executor().spawn(async move {
                let _guard = nexa_util::operations::lock()?;
                nexa_library::health::confirm(
                    &paths,
                    &config,
                    id,
                    PathBuf::from(&proposal.path).as_path(),
                    &proposal.token,
                )
            });
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let native = &mut this.health.native;
                native.busy = false;

                match result {
                    Ok(()) => {
                        native.proposal = None;
                        native.confirmed = false;
                        native.diagnostics.clear_preview(id);
                        native.message = Some(
                            nexa_util::i18n::text(
                                "Связь восстановлена. ID записи и её разметка сохранены.",
                            )
                            .into(),
                        );
                        tracing::info!(
                            operation = "health_relink",
                            media_id = id,
                            "Missing file relink completed"
                        );
                        this.reload_catalog(cx);
                        this.request_disk_sync(cx);
                        this.load_health(cx);
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "health_relink",
                            media_id = id,
                            reason = %error,
                            "Missing file relink failed"
                        );
                        native.error = Some(error);
                    }
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn retry_health(&mut self, cx: &mut Context<Self>) {
        if self.health.native.busy || self.health.native.loading {
            return;
        }
        let category = self.health.category;
        let Some(issue) = self
            .health
            .native
            .page
            .issues
            .iter()
            .find(|issue| issue.key == self.health.native.selected)
        else {
            return;
        };
        let reason = issue.reason.clone();
        let path = PathBuf::from(&issue.path);
        let id = issue.media_id;
        self.health.native.message = None;
        self.health.native.error = None;

        if category == 1 {
            if reason == "source" {
                return;
            }
            self.health.native.message = Some(
                nexa_util::i18n::text(
                    "Восстановление запрошено. Список обновится после завершения синхронизации.",
                )
                .into(),
            );
            self.request_disk_sync(cx);
            cx.notify();

            return;
        }

        if category == 2 {
            if let Some(id) = id {
                self.health.native.diagnostics.clear_preview(id);
            }
            self.thumbnails.retry(&path);
            self.health.native.message = Some(
                nexa_util::i18n::text(
                    "Повторная попытка завершена. Оставшиеся проблемы показаны в списке.",
                )
                .into(),
            );
            self.load_health(cx);
            cx.notify();

            return;
        }

        let Some(id) = id else {
            return;
        };
        let paths = self.settings.store.paths().clone();
        self.health.native.busy = true;

        cx.spawn(async move |this, cx| {
            let task = cx.background_executor().spawn(async move {
                let _guard = nexa_util::operations::lock()?;
                nexa_library::health::refresh_metadata(&paths, id)
            });
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let native = &mut this.health.native;
                native.busy = false;

                match result {
                    Ok(()) => {
                        native.message = Some(
                            nexa_util::i18n::text(
                                "Повторная попытка завершена. Оставшиеся проблемы показаны в списке.",
                            )
                            .into(),
                        );
                        this.reload_catalog(cx);
                        this.load_health(cx);
                    }
                    Err(error) => native.error = Some(error),
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Re-reads technical metadata of the ticked files in one bounded worker.
    fn reread_health_checked(&mut self, cx: &mut Context<Self>) {
        let ids = self.health.native.rereadable_checked();
        if ids.is_empty() || self.health.native.busy || self.health.native.loading {
            return;
        }

        let native = &mut self.health.native;
        native.busy = true;
        native.message = None;
        native.error = None;
        let paths = self.settings.store.paths().clone();
        let count = ids.len();
        tracing::info!(
            operation = "health_metadata_batch",
            files = count,
            "Technical metadata batch requested"
        );
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;

            Ok::<usize, String>(nexa_library::health::refresh_metadata_batch(&paths, &ids))
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let native = &mut this.health.native;
                native.busy = false;

                match result {
                    Ok(failed) => {
                        native.checked.clear();
                        native.message = Some(
                            nexa_util::i18n::text("Обработано файлов: {count}; ошибок: {failed}.")
                                .replace("{count}", &count.to_string())
                                .replace("{failed}", &failed.to_string()),
                        );
                        this.reload_catalog(cx);
                        this.load_health(cx);
                    }
                    Err(error) => native.error = Some(error),
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn edit_native_health_metadata(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.health.native.details.clone() else {
            return;
        };
        self.health.metadata_entry = entry;
        let editing = self.health.native.selected_collection != "stage";
        self.start_metadata_wizard(vec![0], editing, true, window, cx);
    }

    /// Records a session preview failure for the matching catalog record.
    pub(super) fn record_preview_failure(
        &mut self,
        path: &std::path::Path,
        reason: &str,
        cx: &mut Context<Self>,
    ) {
        let entry = self
            .entries
            .iter()
            .chain(self.inactive_workspace.entries.iter())
            .find(|entry| entry.native_id.is_some() && entry.path == path);

        let Some(entry) = entry else {
            return;
        };
        let id = entry.native_id.unwrap_or_default();
        let path = path.to_string_lossy().into_owned();
        self.health
            .native
            .diagnostics
            .record_preview(id, path, reason.to_owned());

        if self.health_open {
            self.load_health(cx);
        }
    }
}

#[cfg(test)]
mod tests;

mod native;
mod presentation;

use presentation::button;
