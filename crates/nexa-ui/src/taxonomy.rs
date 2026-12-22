use gpui::{
    BoxShadow, Context, Div, Entity, Focusable, Subscription, UniformListScrollHandle, Window, div,
    point, prelude::*, px, uniform_list,
};
use gpui_component::input::{Input, InputEvent, InputState};
use nexa_appearance::{Role, clear, paint, tint};

use super::{ACCENT, Gallery, LINE, MUTED, TEXT, controls, shell::icon};
use nexa_library::taxonomy::{Catalog, Category};

mod select;

pub(super) struct Editor {
    pub catalog: Catalog,
    pub search: Entity<InputState>,
    name: Entity<InputState>,
    copyright: String,
    category: Category,
    selected: Option<i64>,
    links: Option<usize>,
    repeated: bool,
    deleting: bool,
    merging: bool,
    merge_target: Option<i64>,
    merge_search: Entity<InputState>,
    /// Linked files of the selected entry, shown as a preview strip.
    linked: Vec<std::path::PathBuf>,
    linked_generation: u64,
    loading: bool,
    busy: bool,
    error: Option<String>,
    list_scroll: UniformListScrollHandle,
    detail_scroll: gpui::ScrollHandle,
    select_open: bool,
    select_active: usize,
    select_search: Entity<InputState>,
    select_focus: gpui::FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Editor {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Gallery>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(nexa_util::i18n::text("Поиск по названию…"))
        });
        let name =
            cx.new(|cx| InputState::new(window, cx).placeholder(nexa_util::i18n::text("Имя")));
        let merge_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(nexa_util::i18n::text("Поиск записи…"))
        });
        let select_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(nexa_util::i18n::text("Поиск произведения…"))
        });
        let select_subscription =
            cx.subscribe_in(&select_search, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::Change)
                    && !this.taxonomy.select_search.read(cx).value().is_empty()
                {
                    this.taxonomy.select_active = 0;
                }
                cx.notify();
            });
        let merge_subscription =
            cx.subscribe_in(&merge_search, window, |_, _, _: &InputEvent, _, cx| {
                cx.notify();
            });
        let search_subscription = cx.subscribe_in(&search, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.taxonomy
                    .list_scroll
                    .scroll_to_item(0, gpui::ScrollStrategy::Top);
                this.reset_taxonomy(window, cx);
            }
        });
        let name_subscription = cx.subscribe_in(&name, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.apply_taxonomy(window, cx);
            } else {
                cx.notify();
            }
        });

        Self {
            catalog: Catalog::default(),
            search,
            name,
            copyright: String::new(),
            category: Category::Copyright,
            selected: None,
            links: None,
            repeated: false,
            deleting: false,
            merging: false,
            merge_target: None,
            merge_search,
            linked: Vec::new(),
            linked_generation: 0,
            loading: false,
            busy: false,
            error: None,
            list_scroll: UniformListScrollHandle::new(),
            detail_scroll: gpui::ScrollHandle::new(),
            select_open: false,
            select_active: 0,
            select_search,
            select_focus: cx.focus_handle(),
            _subscriptions: vec![
                search_subscription,
                name_subscription,
                merge_subscription,
                select_subscription,
            ],
        }
    }

    fn visible(&self, cx: &Context<Gallery>) -> Vec<i64> {
        self.catalog.filtered(
            self.category,
            &self.search.read(cx).value(),
            self.links,
            self.repeated,
        )
    }
}

fn field_surface(
    id: &'static str,
    input: &Entity<InputState>,
    cx: &gpui::App,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .track_focus(&input.focus_handle(cx))
        .w_full()
        .h(px(38.0))
        .flex()
        .items_center()
        .rounded(px(8.0))
        .border_1()
        .border_color(paint(LINE))
        .bg(paint(Role::SurfaceRaised))
        .focus(|style| {
            style.border_color(paint(ACCENT)).shadow(vec![BoxShadow {
                color: tint(Role::Accent, 0x1c).into(),
                offset: point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(2.0),
                inset: false,
            }])
        })
}

fn field_input(input: &Entity<InputState>) -> Input {
    Input::new(input)
        .appearance(false)
        .h(px(36.0))
        .line_height(px(15.0))
        .px(px(12.0))
        .py(px(10.5))
        .gap(px(8.0))
        .text_size(px(12.0))
        .text_color(paint(TEXT))
}

fn field(input: &Entity<InputState>, disabled: bool, cx: &Context<Gallery>) -> gpui::Stateful<Div> {
    field_surface("dictionary-name-field", input, cx).child(field_input(input).disabled(disabled))
}
impl Gallery {
    pub(super) fn refresh_taxonomy_locale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.taxonomy.search.update(cx, |state, cx| {
            state.set_placeholder(nexa_util::i18n::text("Поиск по названию…"), window, cx);
        });
        self.taxonomy.name.update(cx, |state, cx| {
            state.set_placeholder(nexa_util::i18n::text("Имя"), window, cx);
        });
        self.taxonomy.merge_search.update(cx, |state, cx| {
            state.set_placeholder(nexa_util::i18n::text("Поиск записи…"), window, cx);
        });
        self.taxonomy.select_search.update(cx, |state, cx| {
            state.set_placeholder(nexa_util::i18n::text("Поиск произведения…"), window, cx);
        });
        self.taxonomy.error = None;
    }

    pub(super) fn open_taxonomy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.dialog_open {
            return;
        }
        self.switch_workspace(false, window, cx);
        self.release_player(cx);
        self.viewer = false;
        self.marquee = None;
        self.details_open = false;
        self.drawer_transition = super::motion::Transition::new(0.0, 220);
        self.sort_open = false;
        self.taxonomy_open = true;

        if self.native_catalog {
            self.taxonomy.catalog = Catalog::default();
            self.taxonomy.loading = true;
            self.taxonomy.busy = false;
            self.taxonomy.error = None;
            self.reset_taxonomy(window, cx);
            self.load_taxonomy(window, cx);
        } else {
            self.taxonomy.catalog.refresh(
                self.entries
                    .iter()
                    .chain(self.inactive_workspace.entries.iter()),
            );
            self.reset_taxonomy(window, cx);
        }

        self.focus.focus(window, cx);
        tracing::info!(
            operation = "open_dictionary",
            records = self.taxonomy.catalog.records.len(),
            storage = if self.native_catalog {
                "catalog"
            } else {
                "session"
            },
            "Dictionary workspace opened"
        );
    }

    /// Loads the complete production dictionary snapshot without deriving it
    /// from the currently loaded Library/Stage pages.
    fn load_taxonomy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.native_catalog {
            return;
        }

        self.taxonomy.loading = true;
        self.taxonomy.error = None;
        let paths = self.settings.store.paths().clone();
        let task = cx
            .background_executor()
            .spawn(async move { nexa_library::taxonomy::native::load(&paths) });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let editor = &mut this.taxonomy;
                editor.loading = false;
                let mut error = None;

                match result {
                    Ok(catalog) => {
                        editor.catalog = catalog;
                        tracing::info!(
                            operation = "load_dictionary",
                            records = editor.catalog.records.len(),
                            "Dictionary catalog loaded"
                        );
                    }
                    Err(reason) => {
                        error = Some(if nexa_util::i18n::english() {
                            format!("Could not load dictionaries: {reason}")
                        } else {
                            format!("Не удалось загрузить справочники: {reason}")
                        });
                        tracing::error!(
                            operation = "load_dictionary",
                            reason = %reason,
                            "Dictionary catalog could not be loaded"
                        );
                    }
                }

                this.reset_taxonomy(window, cx);
                this.taxonomy.error = error;
            });
        })
        .detach();
    }

    pub(super) fn reset_taxonomy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let visible = self.taxonomy.visible(cx);
        if !self
            .taxonomy
            .selected
            .is_some_and(|id| visible.contains(&id))
        {
            self.taxonomy.selected = visible.first().copied();
        }
        let record = self
            .taxonomy
            .selected
            .and_then(|id| self.taxonomy.catalog.record(self.taxonomy.category, id));
        let name = record.map_or_else(String::new, |r| r.name.clone());
        self.taxonomy.copyright = record.map_or_else(String::new, |r| r.copyright.clone());
        self.taxonomy
            .name
            .update(cx, |state, cx| state.set_value(name, window, cx));
        self.taxonomy.deleting = false;
        self.taxonomy.merging = false;
        self.taxonomy.merge_target = None;
        self.taxonomy
            .merge_search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.load_linked_files(cx);
        self.taxonomy.select_open = false;
        self.taxonomy.error = None;
        self.taxonomy
            .detail_scroll
            .set_offset(gpui::point(px(0.0), px(0.0)));
        cx.notify();
    }

    /// Loads a few files linked to the selected entry for the preview strip.
    pub(super) fn load_linked_files(&mut self, cx: &mut Context<Self>) {
        self.taxonomy.linked.clear();
        self.taxonomy.linked_generation = self.taxonomy.linked_generation.wrapping_add(1);
        let generation = self.taxonomy.linked_generation;
        let category = self.taxonomy.category;
        let Some(id) = self.taxonomy.selected.filter(|_| self.native_catalog) else {
            return;
        };
        let show_previews = self.show_previews;
        let paths = self.settings.store.paths().clone();
        let task = cx.background_executor().spawn(async move {
            nexa_library::taxonomy::native::linked_files(&paths, category, id, LINKED_PREVIEWS)
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.taxonomy.linked_generation != generation {
                    return;
                }

                match result {
                    Ok(files) => {
                        if show_previews {
                            for file in &files {
                                this.thumbnails.request(file.clone());
                            }
                        }
                        this.taxonomy.linked = files;
                    }
                    Err(reason) => tracing::warn!(
                        operation = "dictionary_previews",
                        reason = %reason,
                        "Linked files could not be listed"
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Merges the selected entry into the chosen one in a single catalog transaction.
    fn merge_taxonomy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let category = self.taxonomy.category;
        let (Some(source), Some(target)) = (self.taxonomy.selected, self.taxonomy.merge_target)
        else {
            return;
        };
        if self.taxonomy.busy || self.taxonomy.loading || !self.taxonomy.merging {
            return;
        }

        self.taxonomy.busy = true;
        self.taxonomy.error = None;
        let paths = self.settings.store.paths().clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            nexa_library::taxonomy::native::merge(&paths, category, source, target)?;

            nexa_library::taxonomy::native::load(&paths)
        });
        tracing::info!(
            operation = "dictionary_change",
            action = "merge",
            category = category.label(),
            "Dictionary change started"
        );

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.taxonomy.busy = false;

                match result {
                    Ok(catalog) => {
                        this.taxonomy.catalog = catalog;
                        this.taxonomy.selected = Some(target);
                        this.reset_taxonomy(window, cx);
                        this.reload_catalog(cx);
                        if category != Category::Tag {
                            this.request_disk_sync(cx);
                        }
                        this.toast_notice(nexa_util::i18n::text("Записи объединены."));
                        tracing::info!(
                            operation = "dictionary_change",
                            action = "merge",
                            "Dictionary change completed"
                        );
                    }
                    Err(message) => {
                        tracing::warn!(
                            operation = "dictionary_change",
                            action = "merge",
                            reason = %message,
                            "Dictionary merge rejected"
                        );
                        this.taxonomy.error = Some(message);
                    }
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Row of previews of the files that would move; empty until they load.
    fn taxonomy_linked_strip(&self) -> Div {
        let tiles = self.taxonomy.linked.iter().map(|path| {
            div()
                .relative()
                .w_full()
                .h(px(LINKED_TILE_HEIGHT))
                .rounded(px(4.0))
                .overflow_hidden()
                .bg(paint(Role::SurfaceRaised))
                .map(|view| {
                    // The gradient also stands in while a thumbnail loads or
                    // when it could not be produced.
                    let image = self
                        .show_previews
                        .then(|| self.thumbnails.image(path))
                        .flatten();
                    match image {
                        Some(image) => view.child(
                            gpui::img(gpui::ImageSource::Render(image))
                                .size_full()
                                .object_fit(gpui::ObjectFit::Cover),
                        ),
                        None => view.child(super::collection::placeholder::gradient_fill(path)),
                    }
                })
        });

        div()
            .grid()
            .grid_cols(3)
            .flex_shrink_0()
            .gap(px(8.0))
            .children(tiles)
    }

    /// The merge picker, then the confirmation for the chosen entry.
    fn taxonomy_merge_panel(&self, record_id: i64, cx: &mut Context<Self>) -> Div {
        let editor = &self.taxonomy;
        let category = editor.category;
        let Some(source) = editor.catalog.record(category, record_id) else {
            return div();
        };
        let cancel = controls::button("dictionary-merge-cancel", "")
            .child(nexa_util::i18n::text("Отмена"))
            .when(editor.busy, |view| view.opacity(0.35).cursor_default())
            .on_click(cx.listener(|this, _, window, cx| {
                if !this.taxonomy.busy {
                    this.reset_taxonomy(window, cx);
                }
            }));
        let panel = div().flex().flex_col().gap(px(12.0));

        if let Some(target) = editor
            .merge_target
            .and_then(|id| editor.catalog.record(category, id))
        {
            let question = nexa_util::i18n::text(
                "Объединить «{source}» с «{target}»? Файлы ({count}) перейдут к «{target}», а «{source}» будет удалена. Отменить это нельзя.",
            )
            .replace("{source}", &source.name)
            .replace("{target}", &target.name)
            .replace("{count}", &source.count.to_string());

            return panel
                .child(
                    div()
                        .text_size(px(nexa_appearance::text::BODY))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(question),
                )
                .child(
                    div()
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .text_color(paint(MUTED))
                        .child(nexa_util::i18n::text("Файлы, которые будут перенесены")),
                )
                .child(self.taxonomy_linked_strip())
                .child(
                    div().flex().justify_end().gap_2().child(cancel).child(
                        controls::primary(controls::button("dictionary-merge-confirm", ""))
                            .bg(paint(Role::DangerFill))
                            .child(icon("copy").size(px(16.0)))
                            .child(nexa_util::i18n::text("Объединить"))
                            .when(editor.busy, |view| view.opacity(0.35).cursor_default())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.merge_taxonomy(window, cx);
                            })),
                    ),
                );
        }

        let query = nexa_util::naming::name_key(editor.merge_search.read(cx).value().trim());
        let matches: Vec<_> = editor
            .catalog
            .records
            .iter()
            .filter(|record| {
                record.category == category
                    && record.id != record_id
                    && merge_allowed(source, record)
                    && nexa_util::naming::name_key(&record.name).contains(&query)
            })
            .collect();
        let found = matches.len();
        let shown = found.min(MERGE_CANDIDATES);
        let candidates =
            matches
                .into_iter()
                .take(MERGE_CANDIDATES)
                .enumerate()
                .map(|(index, record)| {
                    let id = record.id;

                    super::motion::button(("dictionary-merge-target", id as u64))
                        .keyboard_focus(true)
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .w_full()
                        .h(px(41.0))
                        .px(px(12.0))
                        .gap(px(12.0))
                        .when(index + 1 < shown, |row| {
                            row.border_b_1().border_color(paint(LINE))
                        })
                        .cursor_pointer()
                        .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(nexa_appearance::text::BODY))
                                .child(record.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(nexa_appearance::text::SMALL))
                                .text_color(paint(MUTED))
                                .child(record.count.to_string()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.taxonomy.merge_target = Some(id);
                            cx.notify();
                        }))
                });
        let list = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .overflow_hidden()
            .rounded(px(8.0))
            .border_1()
            .border_color(paint(LINE))
            .children(candidates);

        panel
            .child(
                div()
                    .text_size(px(nexa_appearance::text::SMALL))
                    .line_height(px(19.0))
                    .text_color(paint(MUTED))
                    .child(
                        nexa_util::i18n::text("Выберите запись, в которую объединить «{source}».")
                            .replace("{source}", &source.name),
                    ),
            )
            .child(
                field_surface("dictionary-merge-field", &editor.merge_search, cx)
                    .child(field_input(&editor.merge_search)),
            )
            .when(found > 0, |view| view.child(list))
            .child(
                div()
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(MUTED))
                    .child(
                        nexa_util::i18n::text("Найдено: {count}")
                            .replace("{count}", &found.to_string()),
                    ),
            )
            .child(div().flex().justify_end().child(cancel))
    }

    fn apply_taxonomy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.taxonomy.selected else {
            return;
        };
        if self.taxonomy.busy || self.taxonomy.loading {
            return;
        }

        if self.native_catalog {
            self.apply_taxonomy_native(id, window, cx);
            return;
        }

        let name = self.taxonomy.name.read(cx).value().to_string();
        let copyright = self.taxonomy.copyright.clone();
        let replacement = (!self.taxonomy.deleting).then_some((name.as_str(), copyright.as_str()));
        let action = if replacement.is_some() {
            "edit"
        } else {
            "delete"
        };
        let span = tracing::info_span!(
            "dictionary_change",
            operation = "dictionary_change",
            action,
            storage = "session"
        );
        let _entered = span.enter();
        tracing::info!("Dictionary change started");
        match self.taxonomy.catalog.apply(
            id,
            replacement,
            &mut self.entries,
            &mut self.inactive_workspace.entries,
        ) {
            Ok(queued) => {
                if queued > 0 {
                    // Index-keyed presentation state cannot survive removal/reordering.
                    self.previews.clear();
                    self.inactive_workspace.previews.clear();
                    self.selected = None;
                    self.inactive_workspace.selected = None;
                    self.selection.clear();
                    self.inactive_workspace.selection.clear();
                    self.selection_anchor = None;
                    self.inactive_workspace.selection_anchor = None;
                }
                self.tag_counts = nexa_catalog::catalog::tag_counts(&self.entries);
                self.refilter(false, cx);
                self.reset_taxonomy(window, cx);
                self.toast_notice(if queued > 0 {
                    if nexa_util::i18n::english() {
                        format!("Entry deleted. Files added to Incoming: {queued}.")
                    } else {
                        format!("Запись удалена. Файлов во Входящих: +{queued}.")
                    }
                } else if replacement.is_some() {
                    nexa_util::i18n::text("Запись обновлена.").into()
                } else {
                    nexa_util::i18n::text("Запись удалена.").into()
                });
                tracing::info!(queued, "Dictionary change completed");
            }
            Err(message) => {
                self.taxonomy.error = Some(message.into());
                tracing::warn!(reason = message, "Dictionary change rejected");
                cx.notify();
            }
        }
    }

    /// Persists one dictionary change in the active-mode catalog, reloads the
    /// dictionary and both workspaces, and requests disk synchronization for
    /// categories that affect naming metadata.
    fn apply_taxonomy_native(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let category = self.taxonomy.category;
        let deleting = self.taxonomy.deleting;
        let name = self.taxonomy.name.read(cx).value().to_string();
        let copyright = self.taxonomy.copyright.clone();
        let copyright_id = self
            .taxonomy
            .catalog
            .records
            .iter()
            .find(|record| record.category == Category::Copyright && record.name == copyright)
            .map(|record| record.id);
        let unchanged = self
            .taxonomy
            .catalog
            .record(category, id)
            .is_some_and(|record| {
                !deleting
                    && name == record.name
                    && (category != Category::Character || copyright == record.copyright)
            });

        if unchanged {
            return;
        }

        if !deleting && name.trim().is_empty() {
            self.taxonomy.error = Some("Введите непустое имя без управляющих символов.".into());
            cx.notify();

            return;
        }
        if !deleting && category == Category::Character && copyright_id.is_none() {
            self.taxonomy.error = Some("Выберите произведение персонажа.".into());
            cx.notify();

            return;
        }

        self.taxonomy.busy = true;
        self.taxonomy.error = None;
        let paths = self.settings.store.paths().clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            let count = if deleting {
                nexa_library::taxonomy::native::delete(&paths, category, id)?
            } else if category == Category::Character {
                nexa_library::taxonomy::native::update_character(
                    &paths,
                    id,
                    &name,
                    copyright_id.expect("validated copyright"),
                )?;

                0
            } else {
                nexa_library::taxonomy::native::rename(&paths, category, id, &name)?;

                0
            };
            let catalog = nexa_library::taxonomy::native::load(&paths)?;

            Ok::<_, String>((count, catalog))
        });

        tracing::info!(
            operation = "dictionary_change",
            action = if deleting { "delete" } else { "edit" },
            category = category.label(),
            "Dictionary change started"
        );

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;

            let _ = this.update_in(cx, |this, window, cx| {
                this.taxonomy.busy = false;

                match result {
                    Ok((queued, catalog)) => {
                        this.taxonomy.catalog = catalog;
                        this.reset_taxonomy(window, cx);
                        this.reload_catalog(cx);
                        if category != Category::Tag {
                            this.request_disk_sync(cx);
                        }
                        this.toast_notice(if queued > 0 {
                            if nexa_util::i18n::english() {
                                format!(
                                    "Entry deleted. {queued} file(s) queued in Stage for redistribution."
                                )
                            } else {
                                format!(
                                    "Запись удалена. Файлов добавлено во входящие для перераспределения: {queued}."
                                )
                            }
                        } else if deleting {
                            nexa_util::i18n::text("Запись удалена.").into()
                        } else {
                            nexa_util::i18n::text("Запись обновлена.").into()
                        });
                        tracing::info!(
                            operation = "dictionary_change",
                            queued,
                            "Dictionary change completed"
                        );
                    }
                    Err(message) => {
                        this.taxonomy.error = Some(message.clone());
                        tracing::warn!(
                            operation = "dictionary_change",
                            reason = %message,
                            "Dictionary change rejected"
                        );
                    }
                }

                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn taxonomy_workspace(&self, cx: &mut Context<Self>) -> Div {
        let editor = &self.taxonomy;
        let visible = editor.visible(cx);
        let category = editor.category;
        let total = editor
            .catalog
            .records
            .iter()
            .filter(|r| r.category == category)
            .count();
        let mut categories = div().flex().flex_wrap().gap(px(8.0));
        for (index, category) in Category::ALL.into_iter().enumerate() {
            let count = editor
                .catalog
                .records
                .iter()
                .filter(|r| r.category == category)
                .count();
            categories = categories.child(
                controls::chip(("dictionary-category", index), category == editor.category)
                    .h(px(26.0))
                    .child(icon(category.icon()).size(px(14.0)))
                    .child(format!("{} {count}", category.label()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.taxonomy.busy || this.taxonomy.loading {
                            return;
                        }
                        this.taxonomy.category = category;
                        this.taxonomy.selected = None;
                        this.taxonomy
                            .list_scroll
                            .scroll_to_item(0, gpui::ScrollStrategy::Top);
                        this.reset_taxonomy(window, cx);
                    })),
            );
        }

        let mut filters = div().flex().items_center().gap(px(8.0));
        for (index, (value, label)) in [
            (None, nexa_util::i18n::text("Все")),
            (Some(0), nexa_util::i18n::text("0 файлов")),
            (Some(1), nexa_util::i18n::text("1 файл")),
        ]
        .into_iter()
        .enumerate()
        {
            filters = filters.child(
                controls::chip(("dictionary-links", index), editor.links == value)
                    .h(px(26.0))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.taxonomy.busy || this.taxonomy.loading {
                            return;
                        }
                        this.taxonomy.links = value;
                        this.taxonomy
                            .list_scroll
                            .scroll_to_item(0, gpui::ScrollStrategy::Top);
                        this.reset_taxonomy(window, cx);
                    })),
            );
        }

        let row_ids = visible.clone();
        let list = uniform_list(
            "dictionary-rows",
            visible.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| this.taxonomy_row(row_ids[index], index == 0, cx))
                    .collect()
            }),
        )
        .track_scroll(&editor.list_scroll)
        .size_full();
        let rows = div()
            .flex_1()
            .min_h_0()
            .p(px(0.0))
            .when(editor.loading, |view| {
                view.child(
                    div()
                        .p_4()
                        .text_color(paint(MUTED))
                        .child(nexa_util::i18n::text("Загрузка справочников…")),
                )
            })
            .when(!editor.loading && visible.is_empty(), |view| {
                // `.taxonomy-empty`
                let filtered = !editor.search.read(cx).value().trim().is_empty()
                    || editor.links.is_some()
                    || (category == Category::Character && editor.repeated);
                view.child(
                    div()
                        .p(px(32.0))
                        .text_center()
                        .text_color(paint(MUTED))
                        .child(nexa_util::i18n::text(if filtered {
                            "Подходящих имён нет."
                        } else {
                            "В этой категории пока нет записей."
                        })),
                )
            })
            .when(!editor.loading && !visible.is_empty(), |view| {
                view.child(list)
            });

        let detail = self.taxonomy_detail(cx);

        self.taxonomy_layout(categories, filters, rows, detail, total, cx)
    }

    fn taxonomy_row(
        &self,
        id: i64,
        _first: bool,
        cx: &mut Context<Self>,
    ) -> super::motion::MotionDiv {
        let editor = &self.taxonomy;
        let category = editor.category;
        let record = editor
            .catalog
            .record(category, id)
            .expect("filtered record");
        let selected = editor.selected == Some(id);

        super::motion::button(("dictionary-record", id as u64))
            .keyboard_focus(true)
            .flex()
            .items_center()
            .w_full()
            .h(px(52.0))
            .px(px(16.0))
            .gap(px(12.0))
            .border_b_1()
            .border_color(paint(LINE))
            .cursor_pointer()
            .bg(if selected {
                paint(Role::AccentSoft)
            } else {
                clear()
            })
            .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(28.0))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(paint(Role::AccentSoft))
                    .text_color(paint(ACCENT))
                    .text_size(px(nexa_appearance::text::SMALL))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(
                        record
                            .name
                            .chars()
                            .next()
                            .unwrap_or(' ')
                            .to_uppercase()
                            .to_string(),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::BODY))
                            .truncate()
                            .child(record.name.clone()),
                    )
                    .when(!record.copyright.is_empty(), |view| {
                        view.child(
                            div()
                                .text_size(px(nexa_appearance::text::CAPTION))
                                .text_color(paint(MUTED))
                                .truncate()
                                .child(record.copyright.clone()),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(nexa_appearance::text::SMALL))
                    .text_color(paint(MUTED))
                    .child(record.count.to_string()),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.taxonomy.busy || this.taxonomy.loading {
                    return;
                }
                if this.taxonomy.selected != Some(id) {
                    this.taxonomy.selected = Some(id);
                    this.reset_taxonomy(window, cx);
                }
            }))
    }

    fn taxonomy_detail(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let editor = &self.taxonomy;
        let category = editor.category;
        let selected = editor
            .selected
            .and_then(|id| editor.catalog.record(category, id));

        let mut detail = div()
            .id("dictionary-detail")
            .w(px(360.0))
            .flex_shrink_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&editor.detail_scroll)
            .border_l_1()
            .border_color(paint(LINE))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0));
        if editor.loading {
            detail = detail.child(
                div()
                    .text_color(paint(MUTED))
                    .child(nexa_util::i18n::text("Загрузка справочников…")),
            );
        } else if let Some(record) = selected {
            let dirty = editor.name.read(cx).value().as_ref() != record.name
                || (category == Category::Character && editor.copyright != record.copyright);
            let heading = div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .h(px(17.0))
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .line_height(px(17.0))
                        .text_color(paint(MUTED))
                        .child(
                            icon(category.icon())
                                .size(px(14.0))
                                .text_color(paint(MUTED)),
                        )
                        .child(category.singular()),
                )
                .child(
                    div()
                        .text_size(px(20.0))
                        .line_height(px(28.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(record.name.clone()),
                );
            detail = detail.child(heading);
            if editor.merging {
                return detail.child(self.taxonomy_merge_panel(record.id, cx));
            }
            if editor.deleting {
                detail = detail
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(
                        if nexa_util::i18n::english() {
                            format!("Delete “{}”?", record.name)
                        } else {
                            format!("Удалить «{}»?", record.name)
                        },
                    ))
                    .child(
                        div()
                            .text_color(paint(MUTED))
                            .child(delete_notice(category, record.count)),
                    );
            } else {
                detail = detail.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(nexa_appearance::text::SMALL))
                                .line_height(px(18.0))
                                .text_color(paint(MUTED))
                                .child(nexa_util::i18n::text("Имя")),
                        )
                        .child(field(&editor.name, editor.busy || editor.loading, cx)),
                );
                if category == Category::Character {
                    detail = detail.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(nexa_appearance::text::SMALL))
                                    .line_height(px(18.0))
                                    .text_color(paint(MUTED))
                                    .child(nexa_util::i18n::text("Произведение")),
                            )
                            .child(self.copyright_select(cx)),
                    );
                }
                detail = detail.child(div().text_size(px(nexa_appearance::text::SMALL)).line_height(px(19.0)).text_color(paint(MUTED)).child(if category == Category::Character {
                    nexa_util::i18n::text("Смена произведения обновит все связанные файлы. Прежнее произведение уберётся из файла, если другим персонажам оно не нужно.")
                } else { nexa_util::i18n::text("Изменение применится ко всем связанным файлам.") }));
            }
            let can_save = !editor.busy
                && !editor.loading
                && (editor.deleting || (dirty && !editor.name.read(cx).value().trim().is_empty()));
            detail = detail
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            super::controls::button(
                                "dictionary-cancel",
                                nexa_util::i18n::text("Отмена"),
                            )
                            .when(editor.busy || editor.loading, |v| {
                                v.opacity(0.35).cursor_default()
                            })
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    if this.taxonomy.busy || this.taxonomy.loading {
                                        return;
                                    }
                                    this.reset_taxonomy(window, cx)
                                },
                            )),
                        )
                        .child(
                            controls::primary(controls::button("dictionary-save", ""))
                                .child(
                                    icon(if editor.deleting { "trash" } else { "check" })
                                        .size(px(16.0)),
                                )
                                .child(if editor.busy {
                                    nexa_util::i18n::text("Сохранение…")
                                } else if editor.deleting {
                                    nexa_util::i18n::text("Удалить запись")
                                } else {
                                    nexa_util::i18n::text("Сохранить")
                                })
                                .when(editor.deleting, |view| view.bg(paint(Role::DangerFill)))
                                .when(editor.busy || editor.loading, |v| {
                                    v.opacity(0.35).cursor_default()
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if can_save {
                                        this.apply_taxonomy(window, cx);
                                    }
                                })),
                        ),
                )
                // `.taxonomy-detail-links`: muted 12px row with the `files` icon.
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .pt(px(12.0))
                        .border_t_1()
                        .border_color(paint(LINE))
                        .text_size(px(nexa_appearance::text::BODY))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(div().flex_1().child(if nexa_util::i18n::english() {
                            format!("Linked files: {}", record.count)
                        } else {
                            format!("Связанные файлы: {}", record.count)
                        }))
                        .when(!editor.deleting, |view| {
                            let name = record.name.clone();

                            view.child(
                                controls::button("dictionary-show", "")
                                    .bg(clear())
                                    .border_color(clear())
                                    .text_color(paint(MUTED))
                                    .child(icon("external-link").size(px(16.0)))
                                    .child(nexa_util::i18n::text("Показать"))
                                    .when(editor.busy || editor.loading, |view| {
                                        view.opacity(0.35).cursor_default()
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if this.taxonomy.busy || this.taxonomy.loading {
                                            return;
                                        }
                                        this.switch_workspace(false, window, cx);
                                        this.add_search(&name, window, cx);
                                    })),
                            )
                        }),
                );
            if !editor.linked.is_empty() {
                detail = detail.child(self.taxonomy_linked_strip());
            }
            if !editor.deleting && self.native_catalog {
                detail = detail.child(
                    div().flex().flex_col().child(
                        controls::button("dictionary-merge", "")
                            .w_full()
                            .child(icon("copy").size(px(16.0)))
                            .child(nexa_util::i18n::text("Объединить с другой записью…"))
                            .when(editor.busy || editor.loading, |view| {
                                view.opacity(0.35).cursor_default()
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.taxonomy.busy || this.taxonomy.loading {
                                    return;
                                }
                                this.reset_taxonomy(window, cx);
                                this.taxonomy.merging = true;
                                cx.notify();
                            })),
                    ),
                );
            }
            if !editor.deleting {
                detail = detail
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .text_color(paint(MUTED))
                            .child(nexa_util::i18n::text(match category {
                                Category::Copyright | Category::Artist => {
                                    "При удалении файлы вернутся во входящие для перераспределения."
                                }
                                Category::Character | Category::Tag => {
                                    "При удалении пропадут только запись и её связи, файлы останутся на месте."
                                }
                            })),
                    )
                    .child(
                    controls::button("dictionary-delete", "")
                        .w_full()
                        .justify_center()
                        .child(icon("trash").size(px(16.0)))
                        .child(nexa_util::i18n::text("Удалить запись"))
                        .text_color(paint(Role::Danger))
                        .when(editor.busy || editor.loading, |v| {
                            v.opacity(0.35).cursor_default()
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.taxonomy.busy || this.taxonomy.loading {
                                return;
                            }
                            this.reset_taxonomy(window, cx);
                            this.taxonomy.deleting = true;
                            cx.notify();
                        })),
                );
            }
        } else {
            detail = detail.child(div().text_color(paint(MUTED)).child(nexa_util::i18n::text(
                "Выберите запись, чтобы изменить её данные.",
            )));
        }

        detail
    }

    fn taxonomy_layout(
        &self,
        categories: Div,
        filters: Div,
        rows: Div,
        detail: gpui::Stateful<Div>,
        _total: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let editor = &self.taxonomy;
        let category = editor.category;
        let busy = editor.busy || editor.loading;
        let refresh = if self.native_catalog {
            div().child(
                controls::button("dictionary-refresh", "")
                    .when(busy, |v| v.opacity(0.45))
                    .child(icon("repeat").size(px(16.0)))
                    .child(nexa_util::i18n::text("Обновить"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.taxonomy.busy || this.taxonomy.loading {
                            return;
                        }
                        this.load_taxonomy(window, cx);
                    })),
            )
        } else {
            div()
        };
        let repeated = (category == Category::Character).then(|| {
            controls::chip("dictionary-repeated", editor.repeated)
                .h(px(26.0))
                .child(nexa_util::i18n::text("Одинаковые имена"))
                .child(editor.catalog.repeated().len().to_string())
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.taxonomy.busy || this.taxonomy.loading {
                        return;
                    }
                    this.taxonomy.repeated = !this.taxonomy.repeated;
                    this.reset_taxonomy(window, cx);
                }))
        });
        let search = field_surface("dictionary-search-field", &editor.search, cx)
            .w(px(266.0))
            .child(
                field_input(&editor.search)
                    .disabled(busy)
                    .prefix(icon("search").size(px(16.0)).text_color(paint(MUTED)))
                    .when(!editor.search.read(cx).value().is_empty(), |input| {
                        input.suffix(
                            super::motion::button("dictionary-clear-search")
                                .cursor_pointer()
                                .child(icon("close").size(px(16.0)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.taxonomy.search.update(cx, |state, cx| {
                                        state.set_value("", window, cx);
                                        state.focus(window, cx);
                                    });
                                })),
                        )
                    }),
            );
        let list_head = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.0))
            .h(px(60.0))
            .px(px(16.0))
            .border_b_1()
            .border_color(paint(LINE))
            .child(search)
            .child(div().flex_1())
            .children(repeated)
            .child(filters);

        controls::page()
            .child(controls::page_head(
                nexa_util::i18n::text("Словари"),
                nexa_util::i18n::text("Произведения, авторы, персонажи и теги коллекции"),
                refresh,
            ))
            .child(categories.flex_shrink_0().pb(px(12.0)))
            .when_some(editor.error.clone(), |view, error| {
                view.child(
                    div()
                        .pb(px(12.0))
                        .text_color(paint(Role::Danger))
                        .child(nexa_util::i18n::text(&error).to_owned()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(16.0))
                    .child(controls::page_panel().flex_1().child(list_head).child(rows))
                    .child(
                        controls::page_panel()
                            .w(px(362.0))
                            .flex_shrink_0()
                            .child(detail.border_l_0().flex_1()),
                    ),
            )
            .when(!self.native_catalog, |view| {
                view.child(
                    div()
                        .pt(px(8.0))
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .text_color(paint(MUTED))
                        .child(nexa_util::i18n::text(
                            "Демобиблиотека · Изменения действуют до конца сеанса.",
                        )),
                )
            })
    }
}

/// Deletion copy from TagsPanel.vue, followed by "Files on disk stay unchanged."
/// Icon color of a dictionary category.
const LINKED_PREVIEWS: usize = 6;
/// Three 4:3 tiles fill the 328 px content width of the detail panel.
const LINKED_TILE_HEIGHT: f32 = 78.0;
const MERGE_CANDIDATES: usize = 30;

/// Whether `source` may be merged into `candidate`: characters only inside one copyright.
fn merge_allowed(
    source: &nexa_library::taxonomy::Record,
    candidate: &nexa_library::taxonomy::Record,
) -> bool {
    source.category == candidate.category
        && source.id != candidate.id
        && (source.category != Category::Character || source.copyright == candidate.copyright)
}

fn delete_notice(category: Category, count: usize) -> String {
    let english = nexa_util::i18n::english();
    let body = match category {
        Category::Tag | Category::Character => {
            let name = match (category, english) {
                (Category::Tag, true) => "tag",
                (Category::Tag, false) => "тег",
                (_, true) => "character",
                (_, false) => "персонаж",
            };
            if english {
                format!("This {name} will be removed from all linked files.")
            } else {
                format!("Запись ({name}) будет удалена из всех связанных файлов.")
            }
        }
        Category::Copyright | Category::Artist => {
            let notice = if category == Category::Copyright {
                nexa_util::i18n::text("Персонажи этого произведения также будут удалены.")
            } else {
                ""
            };
            if english {
                format!("All {count} linked file(s) will need redistribution. {notice}")
            } else {
                format!("Всем связанным файлам ({count}) потребуется перераспределение. {notice}")
            }
        }
    };

    format!(
        "{} {}",
        body.trim_end(),
        nexa_util::i18n::text("Файлы на диске остаются без изменений.")
    )
}

#[cfg(test)]
mod tests;
