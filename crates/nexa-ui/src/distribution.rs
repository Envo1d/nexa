use gpui::{Context, Div, Entity, Focusable, Window, div, img, prelude::*, px};
use gpui_component::input::{Input, InputEvent, InputState};

use super::{Gallery, LINE, MUTED, SHELL, SURFACE, TEXT, metadata_options, motion, shell};
use nexa_appearance::rgb;
use nexa_catalog::catalog_db::Dictionary;

mod batch;
mod metadata;
mod presets;
mod workflow;

const STEPS: [&str; 6] = [
    "Информация",
    "Произведения",
    "Теги",
    "Персонажи",
    "Сведения",
    "Подтверждение",
];

const SUGGESTION_LIMIT: usize = 30;
/// Five 36.25px rows plus 5px padding and a 1px border on each side.
const ARTIST_SUGGESTIONS_MAX_HEIGHT: f32 = 5. * 36.25 + 12.;

pub(super) struct Wizard {
    editing: bool,
    health_target: bool,
    queue: Vec<usize>,
    position: usize,
    step: usize,
    done: bool,
    completed: usize,
    dirty: bool,
    saving: bool,
    all: bool,
    retain: bool,
    batch_expanded: bool,
    batch_scroll: presets::scrolling::ScrollState,
    scope_focus: [gpui::FocusHandle; 2],
    values: [Vec<String>; 3],
    query: Entity<InputState>,
    artist: Entity<InputState>,
    title: Entity<InputState>,
    scroll: gpui::ScrollHandle,
    suggestion_scroll: gpui::ScrollHandle,
    backdrop: Option<std::sync::Arc<gpui::RenderImage>>,
    source_previews: std::collections::HashMap<usize, std::sync::Arc<gpui::RenderImage>>,
    presets: bool,
    preset_state: presets::State,
    save_preset_focus: gpui::FocusHandle,
    focus: gpui::FocusHandle,
    close_focus: gpui::FocusHandle,
    next_focus: gpui::FocusHandle,
    copyright: usize,
    assignment: Option<String>,
    focused: bool,
    artist_focused: bool,
    active: Option<usize>,
    _artist_subscription: gpui::Subscription,
    error: Option<String>,
    _query_subscription: gpui::Subscription,
}

impl Wizard {
    /// Values offered by the preset editor.
    pub(super) fn set_dictionary(&mut self, dictionary: &Dictionary) {
        self.preset_state.catalog = [
            dictionary.copyrights.clone(),
            dictionary.tags.clone(),
            dictionary
                .characters
                .iter()
                .map(|(name, copyright)| format!("{name} ({copyright})"))
                .collect(),
            dictionary.artists.clone(),
        ];
    }
}

impl Gallery {
    pub(super) fn open_distribution(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let queue: Vec<_> = self.selection.iter().copied().collect();
        if queue.is_empty() {
            return;
        }
        self.start_metadata_wizard(queue, false, false, window, cx);
    }

    pub(super) fn edit_file_metadata(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let queue = if self.selection.contains(&index) && !self.selection.is_empty() {
            self.selection.iter().copied().collect()
        } else {
            vec![index]
        };
        self.start_metadata_wizard(queue, true, false, window, cx);
    }

    pub(super) fn edit_health_metadata(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_metadata_wizard(vec![0], true, true, window, cx);
    }

    fn wizard_entry(&self, health: bool, index: usize) -> &nexa_catalog::catalog::Entry {
        if health {
            &self.health.metadata_entry
        } else {
            &self.entries[index]
        }
    }

    /// The card thumbnail of the current queue file. Videos cannot be decoded
    /// as images, so the source file is only the last resort.
    fn wizard_preview(
        &self,
        wizard: &Wizard,
        entry: &nexa_catalog::catalog::Entry,
    ) -> gpui::ImageSource {
        let index = wizard.queue[wizard.position];
        let loaded = (!wizard.health_target)
            .then(|| self.previews.get(&index).cloned())
            .flatten();

        wizard
            .source_previews
            .get(&index)
            .cloned()
            .or(loaded)
            .or_else(|| self.thumbnails.image(&entry.path))
            .map(gpui::ImageSource::Render)
            .unwrap_or_else(|| entry.path.clone().into())
    }

    /// Asks for the thumbnail of a queue file whose card was never rendered.
    fn request_wizard_preview(&mut self, health: bool, index: usize) {
        let entry = self.wizard_entry(health, index);
        if entry.demo {
            return;
        }

        let path = entry.path.clone();
        self.thumbnails.request(path);
    }

    pub(super) fn start_metadata_wizard(
        &mut self,
        queue: Vec<usize>,
        editing: bool,
        health_target: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.distribution.is_some() || self.tag_editor.is_some() || self.loading {
            return;
        }
        self.request_wizard_preview(health_target, queue[0]);
        let current = self.wizard_entry(health_target, queue[0]).clone();
        let source_previews = queue
            .iter()
            .filter_map(|&index| {
                let source = image::open(&self.wizard_entry(health_target, index).path).ok()?;
                let mut pixels = source
                    .resize_to_fill(440, 330, image::imageops::FilterType::Triangle)
                    .to_rgba8();
                for pixel in pixels.pixels_mut() {
                    pixel.0.swap(0, 2);
                }
                Some((
                    index,
                    std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)])),
                ))
            })
            .collect();
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder(nexa_util::i18n::text("Добавить значение…"))
        });
        let subscription = cx.subscribe_in(&query, window, |this, input, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let active = this.distribution.as_ref().and_then(|w| w.active);
                let value = active
                    .and_then(|i| this.wizard_matches(false, cx).get(i).cloned())
                    .unwrap_or_else(|| input.read(cx).value().to_string());
                this.wizard_add(value, window, cx);
            } else if let Some(w) = &mut this.distribution {
                match event {
                    InputEvent::Focus => w.focused = true,
                    InputEvent::Blur => w.focused = false,
                    InputEvent::Change => {
                        w.active = None;
                        w.suggestion_scroll.set_offset(gpui::point(px(0.), px(0.)));
                    }
                    _ => {}
                }
            }
            cx.notify();
        });
        let artist = cx.new(|cx| {
            InputState::new(window, cx).placeholder(nexa_util::i18n::text("Введите: автор…"))
        });
        let artist_subscription = cx.subscribe_in(&artist, window, |this, _, event, _, cx| {
            if let Some(w) = &mut this.distribution {
                match event {
                    InputEvent::Focus => w.artist_focused = true,
                    InputEvent::Blur => w.artist_focused = false,
                    InputEvent::Change => {
                        w.active = None;
                        w.suggestion_scroll.set_offset(gpui::point(px(0.), px(0.)));
                    }
                    _ => {}
                }
            }
            cx.notify();
        });
        self.distribution = Some(Wizard {
            editing,
            health_target,
            queue,
            position: 0,
            step: 0,
            done: false,
            completed: 0,
            dirty: false,
            saving: false,
            all: false,
            retain: false,
            batch_expanded: true,
            batch_scroll: presets::scrolling::ScrollState::default(),
            scope_focus: std::array::from_fn(|_| cx.focus_handle()),
            values: Default::default(),
            query,
            _query_subscription: subscription,
            artist,
            _artist_subscription: artist_subscription,
            focused: false,
            artist_focused: false,
            active: None,
            title: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(nexa_util::i18n::text("Введите название видео"))
            }),
            scroll: gpui::ScrollHandle::new(),
            suggestion_scroll: gpui::ScrollHandle::new(),
            backdrop: super::modal_backdrop::capture(window.scale_factor()),
            source_previews,
            presets: false,
            preset_state: presets::State::new(window, cx),
            save_preset_focus: cx.focus_handle().tab_stop(true),
            focus: cx.focus_handle(),
            close_focus: cx.focus_handle().tab_stop(true),
            next_focus: cx.focus_handle().tab_stop(true),
            copyright: 0,
            assignment: None,
            error: None,
        });
        if editing {
            let w = self.distribution.as_mut().unwrap();
            w.values = metadata::entry_values(&current);
            w.artist.update(cx, |s, cx| {
                s.set_value(current.details.artist.unwrap_or_default(), window, cx)
            });
            w.title.update(cx, |s, cx| {
                s.set_value(
                    if current.video {
                        current.title
                    } else {
                        String::new()
                    },
                    window,
                    cx,
                )
            });
        }
        if let Some(dictionary) = &self.library_dictionary
            && let Some(wizard) = &mut self.distribution
        {
            wizard.set_dictionary(dictionary);
        }
        self.load_presets(cx);
        self.distribution.as_ref().unwrap().focus.focus(window);
        tracing::info!(
            operation = "distribution",
            count = self.distribution.as_ref().unwrap().queue.len(),
            editing,
            health_target,
            "Demo wizard opened"
        );
        cx.notify();
    }

    fn wizard_step(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.distribution.as_mut() else {
            return;
        };
        w.step = step;
        w.error = None;
        w.active = None;
        w.focused = false;
        w.artist_focused = false;
        w.assignment = None;
        w.query.update(cx, |s, cx| s.set_value("", window, cx));
        w.query.update(cx, |s, cx| {
            s.set_placeholder(
                match step {
                    1 => nexa_util::i18n::text("Добавить: произведения…"),
                    2 => nexa_util::i18n::text("Добавить: теги…"),
                    3 if w.values[0].is_empty() => {
                        nexa_util::i18n::text("Сначала выберите произведение")
                    }
                    3 => nexa_util::i18n::text("Добавить: персонажи…"),
                    _ => nexa_util::i18n::text("Добавить значение…"),
                },
                window,
                cx,
            )
        });
        w.scroll.set_offset(gpui::point(px(0.), px(0.)));
        w.focus.focus(window);
        cx.notify();
    }

    fn wizard_add(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.distribution.as_mut() else {
            return;
        };
        let category = w.step.saturating_sub(1).min(2);
        let value = value.trim().to_string();
        if value.is_empty() || (category == 2 && w.values[0].is_empty()) {
            return;
        }
        let qualified = w.values[0].iter().any(|c| metadata::belongs_to(&value, c));
        if category == 2 && !qualified && w.values[0].len() > 1 {
            w.assignment = Some(value);
            cx.notify();
            return;
        }
        let value = if category == 2 && !w.values[0].iter().any(|c| metadata::belongs_to(&value, c))
        {
            format!(
                "{} ({})",
                value,
                w.values[0][w.copyright.min(w.values[0].len() - 1)]
            )
        } else {
            value
        };
        metadata::insert_value(&mut w.values[category], value);
        w.query.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    fn wizard_complete(&mut self, cx: &mut Context<Self>) {
        let Some(w) = self.distribution.as_mut() else {
            return;
        };
        if w.saving {
            return;
        }
        let count = if w.all { w.queue.len() - w.position } else { 1 };
        w.error = None;
        let artist = w.artist.read(cx).value().trim().to_string();
        let title = w.title.read(cx).value().trim().to_string();
        let needs_title = w.queue[w.position..w.position + count]
            .iter()
            .any(|&index| {
                if w.health_target {
                    self.health.metadata_entry.video
                } else {
                    self.entries[index].video
                }
            });
        if artist.trim().is_empty() || (needs_title && title.trim().is_empty()) {
            tracing::warn!(
                operation = "file_metadata",
                editing = w.editing,
                reason = "required_fields",
                "Metadata confirmation rejected"
            );
            w.error = Some(nexa_util::i18n::text("Укажите художника и название для видео.").into());
            w.scroll.scroll_to_bottom();
            cx.notify();
            return;
        }
        if self.native_catalog {
            let draft = match metadata::draft(&w.values, &artist, &title) {
                Ok(draft) => draft,
                Err(error) => {
                    w.error = Some(localized_error(&error));
                    cx.notify();
                    return;
                }
            };
            let ids = if w.health_target {
                self.health.metadata_entry.native_id.map(|id| vec![id])
            } else {
                w.queue[w.position..w.position + count]
                    .iter()
                    .map(|&index| self.entries[index].native_id)
                    .collect::<Option<Vec<i64>>>()
            };
            let Some(ids) = ids else {
                w.error = Some(
                    nexa_util::i18n::text(
                        "Этот файл доступен только в демосеансе и не сохраняется в каталог.",
                    )
                    .into(),
                );
                cx.notify();
                return;
            };
            let editing = w.editing;
            let health_target = w.health_target;
            let paths = self.settings.store.paths().clone();
            let config = self.settings.store.config().clone();
            w.saving = true;
            tracing::info!(
                operation = if editing {
                    "file_metadata"
                } else {
                    "distribution"
                },
                count,
                "Catalog metadata save requested"
            );
            let task = cx.background_executor().spawn(async move {
                let _guard = nexa_util::operations::lock()?;
                nexa_library::library_metadata::save(&paths, &config, !editing, &ids, &draft)
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |this, cx| {
                    let Some(w) = this.distribution.as_mut() else {
                        return;
                    };
                    w.saving = false;
                    let saved = result.is_ok();
                    match result {
                        Ok(()) => {
                            w.completed = count;
                            w.done = true;
                            w.dirty = true;
                            tracing::info!(
                                operation = if editing {
                                    "file_metadata"
                                } else {
                                    "distribution"
                                },
                                count,
                                health = health_target,
                                "Catalog metadata saved; completion displayed"
                            );
                        }
                        Err(error) => {
                            tracing::error!(
                                operation = if editing { "file_metadata" } else { "distribution" },
                                reason = %error,
                                "Catalog metadata could not be saved"
                            );
                            w.error = Some(localized_error(&error));
                            w.scroll.scroll_to_bottom();
                        }
                    }
                    if saved {
                        this.refresh_dictionary(cx);
                    }
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
            return;
        }
        for &index in &w.queue[w.position..w.position + count] {
            let entry = if w.health_target {
                &mut self.health.metadata_entry
            } else {
                &mut self.entries[index]
            };
            metadata::apply_entry(entry, &w.values, &artist, &title);
            if !w.editing {
                self.selection.remove(&index);
            }
        }
        if w.health_target {
            self.health.metadata_saved();
        }
        w.completed = count;
        w.done = true;
        tracing::info!(
            operation = "distribution",
            count,
            editing = w.editing,
            health = w.health_target,
            "Demo metadata applied; completion displayed"
        );
        cx.notify();
    }

    fn wizard_next_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.distribution.as_mut() else {
            return;
        };
        let completed: Vec<_> = w.queue[w.position..w.position + w.completed].to_vec();
        if !workflow::advance_position(&mut w.position, w.completed, w.queue.len()) {
            self.close_distribution(cx);
            return;
        }
        w.done = false;
        w.step = 0;
        w.all = false;
        w.error = None;
        if !w.retain {
            w.values = Default::default();
            w.artist.update(cx, |s, cx| s.set_value("", window, cx));
            w.title.update(cx, |s, cx| s.set_value("", window, cx));
        }
        let health = w.health_target;
        let next = w.queue[w.position];
        // Keep stable queue indices until the wizard closes.
        tracing::debug!(
            operation = "distribution",
            count = completed.len(),
            "Advancing wizard queue"
        );
        self.request_wizard_preview(health, next);
        cx.notify();
    }

    pub(super) fn close_distribution(&mut self, cx: &mut Context<Self>) {
        if self.distribution.as_ref().is_some_and(|w| w.saving) {
            return;
        }
        if let Some(w) = self.distribution.take() {
            if self.native_catalog {
                if w.dirty {
                    self.reload_catalog(cx);
                    self.request_disk_sync(cx);
                }
                if w.health_target {
                    self.load_health(cx);
                }
                tracing::info!(
                    operation = if w.editing {
                        "file_metadata"
                    } else {
                        "distribution"
                    },
                    saved = w.dirty,
                    completed = w.position + if w.done { w.completed } else { 0 },
                    "Catalog wizard closed"
                );
                return;
            }
            if w.editing {
                self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
                self.refilter(false, cx);
                tracing::info!(
                    operation = "file_metadata",
                    saved = w.done,
                    health = w.health_target,
                    "Session metadata editor closed"
                );
                return;
            }
            let end = w.position + if w.done { w.completed } else { 0 };
            let mut completed = workflow::distribution_moves(w.editing, &w.queue, end);
            completed.sort_unstable();
            for &index in completed.iter().rev() {
                self.inactive_workspace
                    .entries
                    .push(self.entries.remove(index));
            }
            // The previous version only empties the wizard queue on close: files still in
            // Incoming keep their selection, distributed ones leave it.
            if !completed.is_empty() {
                let shift = |index: usize| {
                    completed
                        .binary_search(&index)
                        .err()
                        .map(|removed| index - removed)
                };
                self.selection = self.selection.iter().filter_map(|&i| shift(i)).collect();
                self.selected = self.selected.and_then(shift);
                self.selection_anchor = self.selection_anchor.and_then(shift);
                if self.selected.is_none() {
                    self.details_open = false;
                }
                self.previews.clear();
            }
            self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
            self.refilter(false, cx);
            tracing::info!(
                operation = "distribution",
                completed = end,
                "Demo wizard closed"
            );
        }
    }

    pub(super) fn distribution_dialog(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let w = self.distribution.as_ref().expect("open wizard");
        let entry = self.wizard_entry(w.health_target, w.queue[w.position]);
        let remaining = w.queue.len() - w.position;
        let persisted = self.native_catalog && !w.health_target;
        let compact = f32::from(window.viewport_size().height) <= 650.;
        let height = (f32::from(window.viewport_size().height) - 24.).min(820.);
        let width = (f32::from(window.viewport_size().width) - 48.).min(680.);
        let mut body = div()
            .id("wizard-body")
            .w_full()
            .px(px(24.))
            .pt(px(if compact {
                16.
            } else if w.step == 0 {
                15.
            } else {
                25.
            }))
            .pb(px(if w.step == 0 { 14. } else { 24. }))
            .flex()
            .flex_col();
        if w.done {
            let mut summary = div()
                .w_full()
                .mt(px(24.))
                .px(px(14.))
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(rgb(LINE))
                .bg(rgb(SURFACE))
                .child(row(
                    nexa_util::i18n::text("Действие"),
                    if w.editing {
                        nexa_util::i18n::text("Метаданные обновлены")
                    } else {
                        nexa_util::i18n::text("Распределение завершено")
                    }
                    .into(),
                ))
                .child(row(nexa_util::i18n::text("Файлы"), w.completed.to_string()))
                .child(row(
                    nexa_util::i18n::text("Очередь"),
                    if nexa_util::i18n::english() {
                        format!("{} remaining", remaining - w.completed)
                    } else {
                        format!("{} осталось", remaining - w.completed)
                    },
                ));
            if remaining > w.completed {
                summary = summary
                    .child(row(
                        nexa_util::i18n::text("Следующий файл"),
                        self.entries[w.queue[w.position + w.completed]]
                            .details
                            .filename
                            .clone(),
                    ))
                    .child(row(
                        nexa_util::i18n::text("Введённые сведения"),
                        if w.editing {
                            nexa_util::i18n::text("Загрузить метаданные следующего файла")
                        } else if w.retain {
                            nexa_util::i18n::text("Сохранить для следующего файла")
                        } else {
                            nexa_util::i18n::text("Очистить для следующего файла")
                        }
                        .into(),
                    ));
            }
            body = body.child(
                div()
                    .w_full()
                    .pt_2()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .relative()
                            .w(px(160.))
                            .h(px(120.))
                            .mb_3()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(super::ACCENT))
                            .child(shell::icon("folder").size(px(92.)))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(48.))
                                    .left(px(63.))
                                    .size(px(38.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(rgb(0xd0b4fa))
                                    .bg(rgb(0x7b43d9))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(rgb(0xffffff))
                                    .child(shell::icon("check").size(px(28.))),
                            ),
                    )
                    .child(
                        heading(nexa_util::i18n::text("Готово!"))
                            .text_size(px(22.))
                            .line_height(px(27.))
                            .mb_2(),
                    )
                    .child(note(&{
                        let template = match (w.completed == 1, persisted, w.editing) {
                            (true, true, true) => "Файл обновлён в Nexa.",
                            (true, true, false) => "Файл распределён в библиотеку.",
                            (true, false, true) => "Файл обновлён на время демосеанса.",
                            (true, false, false) => "Файл распределён на время демосеанса.",
                            (false, true, true) => "Файлы ({count}) обновлены в Nexa.",
                            (false, true, false) => "Файлы ({count}) распределены в библиотеку.",
                            (false, false, true) => {
                                "Файлы ({count}) обновлены на время демосеанса."
                            }
                            (false, false, false) => {
                                "Файлы ({count}) распределены на время демосеанса."
                            }
                        };
                        nexa_util::i18n::text(template).replace("{count}", &w.completed.to_string())
                    }))
                    .child(summary),
            );
        } else {
            let descriptions = [
                nexa_util::i18n::text(
                    "Проверьте исходный файл перед добавлением сведений в библиотеку.",
                ),
                nexa_util::i18n::text("Выберите произведения, к которым относятся персонажи."),
                nexa_util::i18n::text(
                    "Добавьте теги, чтобы проще находить этот файл в библиотеке.",
                ),
                nexa_util::i18n::text(
                    "Добавьте персонажей и укажите для каждого выбранное произведение.",
                ),
                nexa_util::i18n::text(
                    "Укажите автора и название, используемое в именах видеофайлов.",
                ),
                nexa_util::i18n::text("Проверьте сведения перед подтверждением."),
            ];
            body = body
                .child(
                    heading(if w.step == 0 {
                        nexa_util::i18n::text("Информация о файле")
                    } else {
                        match w.step {
                            4 => nexa_util::i18n::text("Дополнительные сведения"),
                            5 if w.editing => {
                                nexa_util::i18n::text("Подтвердить изменения метаданных")
                            }
                            5 => nexa_util::i18n::text("Подтвердить распределение"),
                            _ => nexa_util::i18n::text(STEPS[w.step]),
                        }
                    })
                    .when(compact && w.step == 0, |d| d.mb(px(10.))),
                )
                .when(!(compact && w.step == 0), |d| {
                    d.child(
                        div()
                            .mt(px(if w.step == 0 { 6. } else { 8. }))
                            .mb(px(if w.step == 0 { 12. } else { 22. }))
                            .child(
                                note(if w.editing && w.step == 0 {
                                    nexa_util::i18n::text(
                                        "Проверьте файл перед изменением сведений в библиотеке.",
                                    )
                                } else {
                                    descriptions[w.step]
                                })
                                .line_height(px(19.2)),
                            ),
                    )
                });
            match w.step {
                0 => {
                    let preview = div()
                        .w(px(220.))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap_3()
                        .child(
                            div()
                                .relative()
                                .w(px(220.))
                                .h(px(165.))
                                .flex_shrink_0()
                                .rounded_lg()
                                .overflow_hidden()
                                .child(
                                    img(self.wizard_preview(w, entry))
                                        .size_full()
                                        .rounded_lg()
                                        .object_fit(gpui::ObjectFit::Fill),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(8.))
                                        .left(px(8.))
                                        .px(px(6.))
                                        .py(px(4.))
                                        .rounded(px(4.))
                                        .bg(nexa_appearance::rgba(0x0a0a12c2))
                                        .text_color(rgb(0xffffff))
                                        .text_size(px(10.))
                                        .line_height(px(12.))
                                        .child(entry.extension.clone()),
                                )
                                .when_some(entry.duration.clone(), |d, duration| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .bottom(px(8.))
                                            .right(px(8.))
                                            .px(px(6.))
                                            .py(px(4.))
                                            .rounded(px(4.))
                                            .bg(nexa_appearance::rgba(0x0a0a12c2))
                                            .text_color(rgb(0xffffff))
                                            .text_size(px(10.))
                                            .line_height(px(12.))
                                            .child(duration),
                                    )
                                }),
                        )
                        .child(
                            button("wizard-open", "")
                                .w_auto()
                                .child(shell::icon("arrow").size(px(14.)))
                                .child(nexa_util::i18n::text("Открыть файл"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let index = this.distribution.as_ref().unwrap().queue
                                        [this.distribution.as_ref().unwrap().position];
                                    if this.distribution.as_ref().unwrap().health_target {
                                        this.open_health_preview(window, cx);
                                        return;
                                    }
                                    this.selected = Some(index);
                                    this.open_viewer(window, cx);
                                })),
                        );
                    let data = div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(if compact { 6. } else { 8. }))
                        .child(technical_inline(
                            compact,
                            nexa_util::i18n::text("Имя файла"),
                            entry.details.filename.clone(),
                        ))
                        .child(technical_inline(
                            compact,
                            if w.editing {
                                nexa_util::i18n::text("Путь в библиотеке")
                            } else {
                                nexa_util::i18n::text("Путь во входящих")
                            },
                            // `DistributionDialog.vue` shows `current.path`.
                            entry.display_path(),
                        ))
                        .child(
                            div()
                                .flex()
                                .gap(px(if compact { 6. } else { 8. }))
                                .child(technical(
                                    compact,
                                    nexa_util::i18n::text("Тип файла"),
                                    format!(
                                        "{} ({})",
                                        if entry.video {
                                            nexa_util::i18n::text("Видео")
                                        } else {
                                            nexa_util::i18n::text("Изображение")
                                        },
                                        entry.extension
                                    ),
                                ))
                                .child(technical(
                                    compact,
                                    nexa_util::i18n::text("Изменён"),
                                    entry.date_label.clone().unwrap_or_else(|| {
                                        nexa_util::i18n::text("Недоступно").into()
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(10.))
                                .child(technical(
                                    compact,
                                    nexa_util::i18n::text("Размер"),
                                    entry
                                        .details
                                        .size
                                        .map(super::details::format_size)
                                        .unwrap_or_else(|| {
                                            nexa_util::i18n::text("Недоступно").into()
                                        }),
                                ))
                                .child(technical(
                                    compact,
                                    nexa_util::i18n::text("Разрешение"),
                                    entry
                                        .details
                                        .resolution
                                        .map(|(x, y)| format!("{x} × {y}"))
                                        .unwrap_or_else(|| {
                                            nexa_util::i18n::text("Недоступно").into()
                                        }),
                                )),
                        )
                        .when(entry.video, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .gap(px(10.))
                                    .child(technical(
                                        compact,
                                        nexa_util::i18n::text("Длительность"),
                                        entry
                                            .duration
                                            .as_ref()
                                            .map(|v| {
                                                if v.len() == 5 {
                                                    format!("00:{v}")
                                                } else {
                                                    v.clone()
                                                }
                                            })
                                            .unwrap_or_else(|| {
                                                nexa_util::i18n::text("Недоступно").into()
                                            }),
                                    ))
                                    .child(technical(
                                        compact,
                                        "FPS",
                                        entry
                                            .details
                                            .fps
                                            .map(|fps| fps.to_string())
                                            .unwrap_or("—".into()),
                                    )),
                            )
                        });
                    body = body.child(div().flex().gap(px(22.)).child(preview).child(data));
                }
                1..=3 => {
                    let category = w.step - 1;
                    let mut selected = div()
                        .id("wizard-selected")
                        .flex_1()
                        .min_h(px(100.))
                        .overflow_y_scroll()
                        .p(px(14.))
                        .bg(rgb(SURFACE))
                        .border_1()
                        .border_color(rgb(LINE))
                        .rounded_lg()
                        .flex()
                        .flex_wrap()
                        .content_start()
                        .gap(px(6.));
                    if w.values[category].is_empty() {
                        selected = selected.child(note(
                            &(if nexa_util::i18n::english() {
                                format!(
                                    "Not selected yet: {}.",
                                    nexa_util::i18n::text(STEPS[w.step]).to_lowercase()
                                )
                            } else {
                                format!(
                                    "Пока не выбрано: {}.",
                                    nexa_util::i18n::text(STEPS[w.step]).to_lowercase()
                                )
                            }),
                        ));
                    }
                    for (index, value) in w.values[category].iter().enumerate() {
                        selected = selected.child(
                            button(("wizard-chip", index), value)
                                .child(shell::icon("close").size(px(12.)))
                                .bg(rgb(0x2c263e))
                                .text_color(rgb(0xd0b4fa))
                                .border_0()
                                .rounded(px(12.))
                                .px(px(9.))
                                .text_size(px(10.))
                                .h(px(30.))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let w = this.distribution.as_mut().unwrap();
                                    w.values[category].remove(index);
                                    if category == 0 {
                                        metadata::prune_characters(&mut w.values);
                                    }
                                    cx.notify();
                                })),
                        );
                    }
                    body = body
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .child(note(nexa_util::i18n::text(STEPS[w.step])))
                                .when(!w.values[category].is_empty(), |d| {
                                    d.child(
                                        note(
                                            &(if nexa_util::i18n::english() {
                                                format!("{} selected", w.values[category].len())
                                            } else {
                                                format!("{} выбрано", w.values[category].len())
                                            }),
                                        )
                                        .text_size(px(10.)),
                                    )
                                }),
                        )
                        .child(div().h_3())
                        .child(selected)
                        .child(div().h_3())
                        .child(self.wizard_input(false, cx));
                }
                4 => {
                    body = body
                        .child(note(nexa_util::i18n::text("Автор")))
                        .child(div().h_2())
                        .child(self.wizard_input(true, cx));
                    if entry.video
                        || w.queue[w.position..]
                            .iter()
                            .any(|&i| self.wizard_entry(w.health_target, i).video)
                    {
                        // `.wizard-fields` grid gap exists only between fields.
                        body = body
                            .child(div().h_6())
                            .child(note(nexa_util::i18n::text(if entry.video {
                                "Название видео"
                            } else {
                                "Название видео в очереди"
                            })))
                            .child(div().h_2())
                            .child(
                                input_surface("wizard-title-input", &w.title, false, cx)
                                    .bg(rgb(SURFACE))
                                    .child(input(&w.title).flex_1()),
                            );
                    }
                }
                _ => {
                    if remaining > 1 {
                        body = body.child(self.wizard_scope(window, cx));
                    }
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(15.))
                            .p_3()
                            .rounded_lg()
                            .border_1()
                            .border_color(rgb(LINE))
                            .bg(rgb(0x242034))
                            .child(
                                div()
                                    .w(px(115.))
                                    .h(px(70.))
                                    .flex_shrink_0()
                                    .rounded(px(5.))
                                    .overflow_hidden()
                                    .child(
                                        img(self.wizard_preview(w, entry))
                                            .size_full()
                                            .object_fit(gpui::ObjectFit::Cover)
                                            .rounded(px(5.)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        heading(&if w.all {
                                            format!("{remaining} files · Shared details")
                                        } else {
                                            entry.details.filename.clone()
                                        })
                                        .text_size(px(13.))
                                        .line_height(px(16.25))
                                        .mb(px(6.)),
                                    )
                                    .child(note(&if w.all {
                                        nexa_util::i18n::text("Одинаковые метаданные и название видео будут применены ко всем перечисленным файлам.").into()
                                    } else {
                                        format!(
                                            "{} · {}",
                                            entry
                                                .details
                                                .size
                                                .map(super::details::format_size)
                                                .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into()),
                                            entry
                                                .details
                                                .resolution
                                                .map(|(x, y)| format!("{x} × {y}"))
                                                .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into())
                                        )
                                    })),
                            ),
                    );
                    let mut summary = div()
                        .mt(px(14.))
                        .px(px(14.))
                        .py_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(rgb(LINE))
                        .bg(rgb(SURFACE));
                    for (label, value) in [
                        (
                            nexa_util::i18n::text("Произведения"),
                            w.values[0].join(", "),
                        ),
                        (
                            nexa_util::i18n::text("Автор"),
                            w.artist.read(cx).value().trim().to_string(),
                        ),
                        (nexa_util::i18n::text("Персонажи"), w.values[2].join(", ")),
                        (nexa_util::i18n::text("Теги"), w.values[1].join(", ")),
                        (
                            nexa_util::i18n::text("Название видео"),
                            w.title.read(cx).value().trim().to_string(),
                        ),
                    ] {
                        if label == nexa_util::i18n::text("Название видео") && !entry.video
                        {
                            continue;
                        }

                        summary = summary.child(row(
                            label,
                            if value.is_empty() {
                                "—".into()
                            } else {
                                value
                            },
                        ));
                    }
                    body = body.child(summary);
                    if !w.editing {
                        body = body.child(
                            button("wizard-save-preset", "")
                                .with_focus(
                                    &w.save_preset_focus
                                        .clone()
                                        .tab_stop(!w.artist.read(cx).value().trim().is_empty()),
                                )
                                .w(px(170.))
                                .mt(px(14.))
                                .child(shell::icon("plus").size(px(15.)))
                                .child(nexa_util::i18n::text("Сохранить как пресет…"))
                                .when(w.artist.read(cx).value().trim().is_empty(), |d| {
                                    d.opacity(0.35)
                                        .cursor_default()
                                        .hover_colors(None, None, None)
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let w = this.distribution.as_mut().unwrap();
                                    if w.artist.read(cx).value().trim().is_empty() {
                                        return;
                                    }
                                    this.open_preset_manager(true, window, cx);
                                })),
                        );
                    }
                    if w.all {
                        body = body.child(self.wizard_batch_files(cx));
                    }
                }
            }
        }
        if let Some(error) = &w.error {
            body = body.child(
                div()
                    .mt(px(7.))
                    .text_size(px(11.))
                    .text_color(rgb(0xf292a7))
                    .child(error.clone()),
            );
        }
        body = body.child(
            div()
                .mt(px(if w.step == 0 && compact {
                    8.
                } else if w.step == 0 {
                    12.
                } else {
                    18.
                }))
                .mb(px(if w.step == 0 { 0. } else { 15. }))
                .flex_shrink_0()
                .child(
                    note(if persisted {
                        nexa_util::i18n::text(
                            "Метаданные сохраняются в Nexa. При включённой синхронизации с диском файлы перемещаются и переименовываются в фоне.",
                        )
                    } else {
                        nexa_util::i18n::text("Демосеанс · Изменения не сохраняются на диск.")
                    })
                    .text_size(px(11.))
                    .line_height(px(18.7)),
                ),
        );
        let mut steps = div()
            .flex()
            .px_4()
            .pt(px(if compact { 12. } else { 20. }))
            .pb(px(if compact { 12. } else { 19. }))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(LINE));
        for (i, label) in STEPS.iter().enumerate() {
            steps = steps.child(
                motion::button(("wizard-step", i))
                    .keyboard_focus(!w.done)
                    .quiet_focus()
                    .cursor_pointer()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .flex_col()
                    .gap(px(9.))
                    .border_0()
                    .text_color(rgb(if i == w.step { TEXT } else { MUTED }))
                    .when(i > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(14.))
                                .right(gpui::relative(0.5))
                                .mr(px(17.))
                                .w(px((width - 32.) / 6. - 34.))
                                .h(px(1.))
                                .bg(rgb(if i <= w.step || w.done {
                                    0x372f56
                                } else {
                                    LINE
                                })),
                        )
                    })
                    .child(
                        div()
                            .size(px(29.))
                            .border_1()
                            .border_color(rgb(if i == w.step && !w.done {
                                super::ACCENT
                            } else if i < w.step || w.done {
                                0x6d568f
                            } else {
                                LINE
                            }))
                            .when(i < w.step || w.done, |d| d.text_color(rgb(0xd0b4fa)))
                            .when(i == w.step && !w.done, |d| d.text_color(rgb(0xffffff)))
                            .rounded_full()
                            .bg(rgb(0x10101a))
                            .when(i == w.step && !w.done, |d| {
                                d.bg(gpui::linear_gradient(
                                    140.,
                                    gpui::linear_color_stop(rgb(0x7b43d9), 0.),
                                    gpui::linear_color_stop(rgb(0x6839ce), 1.),
                                ))
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(i < w.step || w.done, |d| {
                                d.child(shell::icon("check").size(px(14.)))
                            })
                            .when(i >= w.step && !w.done, |d| d.child((i + 1).to_string())),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(13.75))
                            .when(i == w.step && !w.done, |d| {
                                d.font_weight(gpui::FontWeight::SEMIBOLD)
                            })
                            .child(nexa_util::i18n::text(label)),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if !this.distribution.as_ref().unwrap().done {
                            this.wizard_step(i, window, cx);
                        }
                    })),
            );
        }
        let mut footer = div()
            .flex()
            .gap_2()
            .px(px(22.))
            .py(px(14.))
            .border_t_1()
            .border_color(rgb(LINE));
        if w.step > 0 && !w.done {
            footer = footer.child(
                button("wizard-back", "")
                    .px(px(18.))
                    .child(
                        gpui_component::Icon::default()
                            .path("icons/arrow-left.svg")
                            .size(px(15.)),
                    )
                    .child(nexa_util::i18n::text("Назад"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let step = this.distribution.as_ref().unwrap().step;
                        this.wizard_step(step - 1, window, cx);
                    })),
            );
        }
        let all_label = if nexa_util::i18n::english() {
            format!("Distribute all ({remaining})")
        } else {
            format!("Распределить все ({remaining})")
        };
        footer = footer
            .child(div().flex_1())
            .when(!w.done || remaining > w.completed, |d| {
                d.child(
                    button(
                        "wizard-cancel",
                        if w.done {
                            nexa_util::i18n::text("Закрыть")
                        } else {
                            nexa_util::i18n::text("Отмена")
                        },
                    )
                    .px(px(18.))
                    .on_click(cx.listener(|this, _, _, cx| this.close_distribution(cx))),
                )
            })
            .child(
                button(
                    "wizard-next",
                    if w.saving {
                        nexa_util::i18n::text("Сохранение…")
                    } else if w.done {
                        if remaining > w.completed {
                            nexa_util::i18n::text("Следующий файл")
                        } else {
                            nexa_util::i18n::text("Готово")
                        }
                    } else if w.step == 5 {
                        if w.all {
                            &all_label
                        } else {
                            if w.editing {
                                nexa_util::i18n::text("Сохранить изменения")
                            } else {
                                nexa_util::i18n::text("Распределить файл")
                            }
                        }
                    } else {
                        nexa_util::i18n::text("Далее")
                    },
                )
                .with_focus(&w.next_focus)
                .px(px(18.))
                .when(w.saving, |d| {
                    d.opacity(0.6)
                        .cursor_default()
                        .hover_colors(None, None, None)
                })
                .when(!w.done || remaining > w.completed, |d| {
                    d.child(if w.step == 5 && !w.done {
                        shell::icon("check").size(px(16.))
                    } else {
                        shell::icon("arrow").size(px(16.))
                    })
                })
                .bg(motion::Surface::gradient(
                    120.,
                    rgb(0x7b43d9),
                    rgb(0x6839ce),
                ))
                .hover_colors(
                    Some(rgb(0x8853e1).into()),
                    None,
                    Some(nexa_appearance::rgba(0).into()),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    let w = this.distribution.as_ref().unwrap();
                    if w.saving {
                        return;
                    }
                    if w.done {
                        this.wizard_next_file(window, cx);
                    } else if w.step == 5 {
                        this.wizard_complete(cx);
                    } else {
                        this.wizard_step(w.step + 1, window, cx);
                    }
                })),
            );
        div()
            .absolute()
            .inset_0()
            .bg(nexa_appearance::rgba(0x05040cab))
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .when_some(w.backdrop.clone(), |d, backdrop| {
                d.child(super::modal_backdrop::layer(backdrop))
            })
            .child(
                div()
                    .w(px(width))
                    .h(px(height))
                    .track_focus(&w.focus)
                    .relative()
                    .flex()
                    .flex_col()
                    .bg(rgb(SHELL))
                    .child(wizard_glow(width, height))
                    .border_1()
                    .border_color(rgb(LINE))
                    .rounded(px(14.))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px_6()
                            .py_4()
                            .h(px(74.))
                            .flex_shrink_0()
                            .border_b_1()
                            .border_color(rgb(LINE))
                            .child(
                                div()
                                    .size(px(34.))
                                    .flex_shrink_0()
                                    .rounded(px(9.))
                                    .bg(rgb(0x29203d))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        gpui_component::Icon::default()
                                            .path("icons/folder-input.svg")
                                            .size(px(19.))
                                            .text_color(rgb(super::ACCENT)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        heading(if w.editing { nexa_util::i18n::text("Редактировать метаданные") } else { nexa_util::i18n::text("Распределить в библиотеку") })
                                            .text_size(px(14.))
                                            .line_height(px(17.))
                                            .truncate(),
                                    )
                                    .child(div().mt(px(5.)).child(note(
                                        &(if w.done {
                                            nexa_util::i18n::text("Обработано файлов: {count} · Осталось: {remaining}").replace("{count}", &w.completed.to_string()).replace("{remaining}", &(remaining - w.completed).to_string())
                                        } else if w.queue.len() == 1 {
                                            entry.details.filename.clone()
                                        } else {
                                            if nexa_util::i18n::english() { format!("File {} of {} · {}",
                                                w.position + 1,
                                                w.queue.len(),
                                                entry.details.filename
                                            ) } else { format!("Файл {} из {} · {}",
                                                w.position + 1,
                                                w.queue.len(),
                                                entry.details.filename
                                            ) }
                                        }),
                                    ).line_clamp(1).text_ellipsis())),
                            )
                            .when(!w.done && !w.editing, |header| header.child(self.preset_control(window, cx)))
                            .child(
                                motion::button("wizard-close").with_focus(&w.close_focus).focus_ring(rgb(SURFACE)).cursor_pointer().rounded(px(5.)).hover_colors(Some(nexa_appearance::rgba(0xa786ff1a).into()), Some(rgb(TEXT).into()), None)
                                    .size(px(28.))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(rgb(MUTED))
                                    .child(shell::icon("close").size(px(18.)))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.close_distribution(cx)),
                                    ),
                            ),
                    )
                    .child(steps)
                    .child(if !w.done && (1..=3).contains(&w.step) {
                        body.flex_1().min_h_0()
                    } else {
                        div()
                            .id("wizard-body-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&w.scroll)
                            .child(body.flex_shrink_0())
                    })
                    .when(w.queue.len() > 1 && !w.done && !w.editing, |d| {
                        d.child(
                            motion::button("wizard-retain").keyboard_focus(true).quiet_focus().cursor_pointer()
                            .mx(px(22.)).py_3().border_t_1().border_color(rgb(LINE)).flex().items_center().justify_between().gap_4().flex_shrink_0()
                            .child(div().flex_1().text_size(px(13.)).line_height(px(16.)).child(nexa_util::i18n::text("Сохранять введённые сведения между файлами"))
                                .child(div().mt_1().text_size(px(11.)).text_color(rgb(MUTED)).child(nexa_util::i18n::text("Произведения, автор, персонажи, теги и название видео"))))
                            .child(super::filters::Switch { active: w.retain })
                            .on_click(cx.listener(|this, _, _, cx| {
                                let w = this.distribution.as_mut().unwrap();
                                w.retain = !w.retain;
                                cx.notify();
                            })),
                        )
                    })
                    .child(footer),
            )
            .when(w.preset_state.editor.is_some(), |d| {
                d.child(self.preset_manager(window, cx))
            })
    }
}

fn heading(text: &str) -> Div {
    div()
        .text_size(px(15.))
        .line_height(px(18.75))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(TEXT))
        .child(text.to_owned())
}
fn localized_error(error: &str) -> String {
    if nexa_util::i18n::english() {
        format!("Could not save metadata: {error}")
    } else {
        format!("Не удалось сохранить метаданные: {error}")
    }
}

fn note(text: &str) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(15.6))
        .text_color(rgb(MUTED))
        .child(text.to_owned())
}
fn row(label: &str, value: String) -> Div {
    div()
        .w_full()
        .py(px(9.))
        .when(
            label != nexa_util::i18n::text("Название видео"),
            |d| d.border_b_1(),
        )
        .border_color(rgb(LINE))
        .flex()
        .gap(px(16.))
        .child(div().w(px(115.)).child(note(label)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .line_height(px(18.))
                .child(value),
        )
}

fn button(id: impl Into<gpui::ElementId>, title: &str) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .focus_ring(rgb(SURFACE))
        .cursor_pointer()
        .hover_colors(Some(rgb(0x242034).into()), None, Some(rgb(0x6d568f).into()))
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .px(px(12.))
        .h(px(34.))
        .rounded(px(6.))
        .bg(rgb(0x1a1827))
        .border_1()
        .border_color(rgb(LINE))
        .text_size(px(11.))
        .line_height(px(13.75))
        .font_weight(gpui::FontWeight::MEDIUM)
        .when(!title.is_empty(), |d| d.child(title.to_owned()))
}

fn input(state: &Entity<InputState>) -> Input {
    Input::new(state)
        .appearance(false)
        .h(px(38.))
        .px(px(12.))
        .py(px(11.))
        .text_size(px(12.))
        .line_height(px(15.))
        .line_height(px(16.))
}

fn input_surface(
    id: &'static str,
    state: &Entity<InputState>,
    search_icon: bool,
    cx: &Context<Gallery>,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .track_focus(&state.focus_handle(cx))
        .relative()
        .w_full()
        .h(px(40.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(0x10101a))
        .focus(|style| style.border_color(rgb(super::ACCENT)))
        .when(search_icon, |field| {
            field.child(
                div()
                    .ml_3()
                    .text_color(rgb(MUTED))
                    .child(shell::icon("search").size(px(15.))),
            )
        })
}

fn technical(compact: bool, label: &str, value: String) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(if compact { 3. } else { 5. }))
        .child(
            div()
                .text_size(px(if compact { 10. } else { 11. }))
                .line_height(px(if compact { 13. } else { 15. }))
                .text_color(rgb(MUTED))
                .child(label.to_owned()),
        )
        .child(
            div()
                .px(px(if compact { 8. } else { 9. }))
                .py(px(if compact { 5. } else { 7. }))
                .bg(rgb(SURFACE))
                .border_1()
                .border_color(rgb(LINE))
                .rounded(px(5.))
                .text_size(px(if compact { 11. } else { 12. }))
                .line_height(px(if compact { 14. } else { 16. }))
                .child(value),
        )
}

fn technical_inline(compact: bool, label: &str, value: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(80.))
                .text_size(px(if compact { 10. } else { 11. }))
                .line_height(px(if compact { 13. } else { 15. }))
                .mb(px(5.))
                .text_color(rgb(MUTED))
                .child(label.to_owned()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .px(px(if compact { 8. } else { 9. }))
                .py(px(if compact { 5. } else { 7. }))
                .bg(rgb(SURFACE))
                .border_1()
                .border_color(rgb(LINE))
                .rounded(px(5.))
                .text_size(px(if compact { 11. } else { 12. }))
                .line_height(px(if compact { 14. } else { 16. }))
                .child(value),
        )
}

impl Gallery {
    fn wizard_matches(&self, artist: bool, cx: &Context<Self>) -> Vec<String> {
        let Some(w) = &self.distribution else {
            return vec![];
        };
        let query = if artist { &w.artist } else { &w.query }.read(cx).value();
        let query = query.trim();
        if query.is_empty() {
            return vec![];
        }

        let known = self.known_metadata();
        if artist {
            return metadata_options::name_options(&known.artists, &[], query, SUGGESTION_LIMIT);
        }

        let category = w.step.saturating_sub(1).min(2);
        let selected = &w.values[category];
        match category {
            0 => {
                metadata_options::name_options(&known.copyrights, selected, query, SUGGESTION_LIMIT)
            }
            1 => metadata_options::name_options(&known.tags, selected, query, SUGGESTION_LIMIT),
            _ => metadata_options::character_options(
                &known.characters,
                &w.values[0],
                selected,
                query,
                SUGGESTION_LIMIT,
            ),
        }
    }

    fn wizard_input(&self, artist: bool, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let w = self.distribution.as_ref().unwrap();
        let state = if artist { &w.artist } else { &w.query };
        let options = self.wizard_matches(artist, cx);
        let focused = if artist { w.artist_focused } else { w.focused };
        let disabled = !artist && w.step == 3 && w.values[0].is_empty();
        let mut field = input_surface(
            if artist {
                "wizard-artist-input"
            } else {
                "wizard-metadata-input"
            },
            state,
            true,
            cx,
        )
        .child(input(state).pl(px(9.)).flex_1().disabled(disabled))
        .on_key_down(
            cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                let options = this.wizard_matches(artist, cx);
                let w = this.distribution.as_mut().unwrap();
                match event.keystroke.key.as_str() {
                    "down" | "up" if !options.is_empty() => {
                        let i = w.active.unwrap_or(if event.keystroke.key == "down" {
                            options.len() - 1
                        } else {
                            0
                        });
                        w.active = Some(if event.keystroke.key == "down" {
                            (i + 1) % options.len()
                        } else {
                            (i + options.len() - 1) % options.len()
                        });
                        if let Some(active) = w.active {
                            w.suggestion_scroll.scroll_to_item(active);
                        }
                        cx.stop_propagation();
                    }
                    "enter" if artist => {
                        if let Some(value) = w.active.and_then(|i| options.get(i)) {
                            w.artist
                                .update(cx, |s, cx| s.set_value(value.clone(), window, cx));
                            w.artist_focused = false;
                        }
                    }
                    "escape" => {
                        w.focused = false;
                        w.artist_focused = false;
                        cx.stop_propagation();
                    }
                    _ => {}
                }
                cx.notify();
            }),
        );
        if !artist {
            // `MetadataInput.vue`: `<kbd>Enter</kbd>` while a creatable value is typed.
            let typed = !disabled && !state.read(cx).value().trim().is_empty();
            field = field
                .when(typed, |field| {
                    field.child(
                        div()
                            .flex_shrink_0()
                            .mr(px(9.))
                            .text_size(px(10.))
                            .text_color(rgb(MUTED))
                            .child("Enter"),
                    )
                })
                .child(
                    button("wizard-add", "")
                        .child(shell::icon("plus").size(px(18.)))
                        .text_color(rgb(super::ACCENT))
                        .bg(rgb(0x242034))
                        .hover_colors(Some(rgb(0x37304d).into()), None, None)
                        .when(disabled || state.read(cx).value().trim().is_empty(), |d| {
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
                        .on_click(cx.listener(|this, _, window, cx| {
                            let value = this
                                .distribution
                                .as_ref()
                                .unwrap()
                                .query
                                .read(cx)
                                .value()
                                .to_string();
                            this.wizard_add(value, window, cx);
                        })),
                );
        }
        if let Some(name) = &w.assignment {
            let mut popup = div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(46.))
                .p_4()
                .rounded_lg()
                .border_1()
                .border_color(rgb(LINE))
                .bg(rgb(0x1a1827))
                .occlude()
                .child(note(
                    &(if nexa_util::i18n::english() {
                        format!("Which copyright does {name} belong to?")
                    } else {
                        format!("К какому произведению относится {name}?")
                    }),
                ));
            for (i, copyright) in w.values[0].iter().enumerate() {
                let value = format!("{name} ({copyright})");
                popup = popup.child(
                    button(("wizard-assignment", i), copyright)
                        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                            window.prevent_default()
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.distribution.as_mut().unwrap().assignment = None;
                            this.wizard_add(value.clone(), window, cx);
                        })),
                );
            }
            popup = popup.child(
                button("wizard-assignment-cancel", nexa_util::i18n::text("Отмена")).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.distribution.as_mut().unwrap().assignment = None;
                        cx.notify();
                    }),
                ),
            );
            field = field.child(popup);
        } else if focused && !options.is_empty() && !disabled {
            // Artist suggestions open below the input; tag-like fields keep them above.
            let mut popup = div()
                .absolute()
                .left_0()
                .right_0()
                .when(artist, |d| d.top(px(44.)))
                .when(!artist, |d| d.bottom(px(46.)))
                .p(px(5.))
                .bg(rgb(0x1a1827))
                .border_1()
                .border_color(rgb(LINE))
                .rounded_lg()
                .shadow_lg()
                .flex()
                .flex_col()
                .max_h(px(if artist {
                    ARTIST_SUGGESTIONS_MAX_HEIGHT
                } else {
                    220.
                }))
                .id("wizard-suggestions")
                .overflow_y_scroll()
                .track_scroll(&w.suggestion_scroll)
                .occlude();
            for (i, value) in options.into_iter().enumerate() {
                popup = popup.child(
                    button(("wizard-suggestion", i), &value)
                        .h(px(36.25))
                        .flex_shrink_0()
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::NORMAL)
                        .justify_start()
                        .border_0()
                        .bg(rgb(if w.active == Some(i) {
                            0x2c263e
                        } else {
                            0x1a1827
                        }))
                        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                            window.prevent_default()
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if artist {
                                let w = this.distribution.as_mut().unwrap();
                                w.artist
                                    .update(cx, |s, cx| s.set_value(value.clone(), window, cx));
                                w.artist_focused = false;
                            } else {
                                this.wizard_add(value.clone(), window, cx);
                            }
                            cx.notify();
                        })),
                );
            }
            // Opening below the input overlaps later siblings, so paint the artist list late.
            field = if artist {
                field.child(gpui::deferred(popup).with_priority(1))
            } else {
                field.child(popup)
            };
        }
        field
    }
}

/// Soft accent light at the top of the wizard. It is drawn as a blurred shadow
/// rather than a picture, whose atlas edges would tint the panel border.
fn wizard_glow(width: f32, height: f32) -> Div {
    let glow_width = width * 0.5;
    let glow_height = height * 0.4;

    div()
        .absolute()
        .top(px(-glow_height / 2.))
        .left(px((width - glow_width) / 2.))
        .w(px(glow_width))
        .h(px(glow_height))
        .rounded_full()
        .shadow(vec![gpui::BoxShadow {
            color: nexa_appearance::rgba((super::ACCENT << 8) | 0x21).into(),
            offset: gpui::point(px(0.), px(0.)),
            blur_radius: px(width * 0.14),
            spread_radius: px(0.),
        }])
}
