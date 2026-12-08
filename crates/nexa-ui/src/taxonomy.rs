use gpui::{
    BoxShadow, Context, Div, Entity, Focusable, Subscription, UniformListScrollHandle, Window, div,
    point, prelude::*, px, uniform_list,
};
use gpui_component::input::{Input, InputEvent, InputState};
use nexa_appearance::{Role, clear, paint, tint};

use super::{ACCENT, Gallery, LINE, MUTED, SURFACE, TEXT, button, shell::icon};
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
    loading: bool,
    busy: bool,
    error: Option<String>,
    list_scroll: UniformListScrollHandle,
    detail_scroll: gpui::ScrollHandle,
    select_open: bool,
    select_active: usize,
    select_focus: gpui::FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Editor {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Gallery>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(nexa_util::i18n::text("Поиск имён…"))
        });
        let name =
            cx.new(|cx| InputState::new(window, cx).placeholder(nexa_util::i18n::text("Имя")));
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
            loading: false,
            busy: false,
            error: None,
            list_scroll: UniformListScrollHandle::new(),
            detail_scroll: gpui::ScrollHandle::new(),
            select_open: false,
            select_active: 0,
            select_focus: cx.focus_handle(),
            _subscriptions: vec![search_subscription, name_subscription],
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
    cx: &Context<Gallery>,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .track_focus(&input.focus_handle(cx))
        .w_full()
        .h(px(36.0))
        .flex()
        .items_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(paint(LINE))
        .bg(paint(Role::SurfaceRaised))
        .focus(|style| {
            style.border_color(paint(ACCENT)).shadow(vec![BoxShadow {
                color: tint(Role::Accent, 0x1c).into(),
                offset: point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(2.0),
            }])
        })
}

fn field_input(input: &Entity<InputState>) -> Input {
    Input::new(input)
        .appearance(false)
        .h(px(34.0))
        .line_height(px(15.0))
        .px(px(12.0))
        .py(px(9.5))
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
            state.set_placeholder(nexa_util::i18n::text("Поиск имён…"), window, cx);
        });
        self.taxonomy.name.update(cx, |state, cx| {
            state.set_placeholder(nexa_util::i18n::text("Имя"), window, cx);
        });
        self.taxonomy.error = None;
    }

    pub(super) fn open_taxonomy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.dialog_open {
            return;
        }
        self.switch_workspace(false, window, cx);
        self.player = None;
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

        self.focus.focus(window);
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
        self.taxonomy.select_open = false;
        self.taxonomy.error = None;
        self.taxonomy
            .detail_scroll
            .set_offset(gpui::point(px(0.0), px(0.0)));
        cx.notify();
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
        let mut categories = div().flex().flex_wrap().gap(px(6.0));
        for (index, category) in Category::ALL.into_iter().enumerate() {
            let count = editor
                .catalog
                .records
                .iter()
                .filter(|r| r.category == category)
                .count();
            categories = categories.child(
                button(("dictionary-category", index), "")
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .px(px(13.0))
                    .h(px(40.0))
                    .bg(if category == editor.category {
                        paint(Role::SurfaceHover)
                    } else {
                        clear()
                    })
                    .border_color(if category == editor.category {
                        paint(LINE)
                    } else {
                        clear()
                    })
                    .text_color(paint(if category == editor.category {
                        TEXT
                    } else {
                        MUTED
                    }))
                    .child(
                        icon(category.icon())
                            .size(px(17.0))
                            .text_color(paint(category_color(category))),
                    )
                    .child(category.label())
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .text_color(paint(MUTED))
                            .child(count.to_string()),
                    )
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

        let mut filters = div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .p(px(3.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(paint(LINE))
            .bg(paint(SURFACE));
        for (index, (value, label)) in [
            (None, nexa_util::i18n::text("Все связи")),
            (Some(0), nexa_util::i18n::text("0 связей")),
            (Some(1), nexa_util::i18n::text("1 связь")),
        ]
        .into_iter()
        .enumerate()
        {
            filters = filters.child(
                super::motion::button(("dictionary-links", index))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(clear())
                    .text_size(px(12.0))
                    .line_height(px(15.0))
                    .bg(if editor.links == value {
                        paint(Role::SurfaceHover)
                    } else {
                        clear()
                    })
                    .text_color(paint(if editor.links == value {
                        Role::TextAccent
                    } else {
                        MUTED
                    }))
                    .when(editor.links != value, |view| {
                        view.hover_colors(
                            Some(tint(Role::Text, 0x0a).into()),
                            Some(paint(TEXT).into()),
                            None,
                        )
                    })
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
        .track_scroll(editor.list_scroll.clone())
        .size_full();
        let rows = div()
            .flex_1()
            .min_h_0()
            .p(px(2.0))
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
        first: bool,
        cx: &mut Context<Self>,
    ) -> super::motion::MotionDiv {
        let editor = &self.taxonomy;
        let category = editor.category;
        let record = editor
            .catalog
            .record(category, id)
            .expect("filtered record");
        super::motion::button(("dictionary-record", id as u64))
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(px(66.0))
            .px(px(18.0))
            .py(px(13.0))
            .gap(px(13.0))
            .rounded(px(5.0))
            // `.taxonomy-entry + .taxonomy-entry` separators only.
            .when(!first, |view| view.border_t_1().border_color(paint(LINE)))
            .cursor_pointer()
            .bg(if editor.selected == Some(id) {
                paint(Role::AccentSoft)
            } else {
                clear()
            })
            .when(editor.selected == Some(id), |view| {
                view.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(3.0))
                        .rounded(px(3.0))
                        .bg(paint(ACCENT)),
                )
            })
            .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(34.0))
                    .flex_shrink_0()
                    .rounded(px(8.0))
                    .bg(paint(Role::SurfaceHover))
                    .text_color(paint(MUTED))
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
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(record.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .text_color(paint(MUTED))
                            .child(if record.copyright.is_empty() {
                                category.singular().to_owned()
                            } else {
                                record.copyright.clone()
                            }),
                    ),
            )
            .child(
                div()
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
            .w(px(330.0))
            .flex_shrink_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&editor.detail_scroll)
            .border_l_1()
            .border_color(paint(LINE))
            .p(px(24.0))
            .bg(paint(Role::SurfaceAlt))
            .flex()
            .flex_col()
            .gap(px(18.0));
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
                .gap(px(8.0))
                // `.taxonomy-detail-heading` margin-bottom 24px plus the
                // `h2` line box the GPUI text height does not include.
                .mb(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .text_color(paint(MUTED))
                        .child(
                            icon(category.icon())
                                .size(px(16.0))
                                .text_color(paint(category_color(category))),
                        )
                        .child(category.singular()),
                )
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(record.name.clone()),
                )
                .when(!record.copyright.is_empty(), |view| {
                    view.child(
                        div()
                            .text_color(paint(MUTED))
                            .child(record.copyright.clone()),
                    )
                });
            detail = detail.child(heading);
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
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(12.0))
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
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(paint(MUTED))
                                    .child(nexa_util::i18n::text("Произведение")),
                            )
                            .child(self.copyright_select(cx)),
                    );
                }
                detail = detail.child(div().text_size(px(12.0)).text_color(paint(MUTED)).child(if category == Category::Character {
                    nexa_util::i18n::text("Смена произведения обновляет все связанные файлы. Предыдущее произведение удаляется, если его больше не использует ни один персонаж файла.")
                } else { nexa_util::i18n::text("Изменения применяются ко всем связанным файлам.") }))
                    .when(dirty, |view| view.child(div().text_size(px(nexa_appearance::text::CAPTION)).text_color(paint(ACCENT)).child(nexa_util::i18n::text("Несохранённые изменения"))));
            }
            let can_save = !editor.busy
                && !editor.loading
                && (editor.deleting || (dirty && !editor.name.read(cx).value().trim().is_empty()));
            detail = detail
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap_2()
                        .child(
                            super::controls::button(
                                "dictionary-cancel",
                                nexa_util::i18n::text("Отмена"),
                            )
                            .when(!dirty && !editor.deleting, |v| {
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
                            button(
                                "dictionary-save",
                                if editor.busy {
                                    nexa_util::i18n::text("Сохранение…")
                                } else if editor.deleting {
                                    nexa_util::i18n::text("Удалить запись")
                                } else {
                                    nexa_util::i18n::text("Сохранить изменения")
                                },
                            )
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .bg(paint(if editor.deleting {
                                Role::DangerFill
                            } else {
                                Role::AccentEnd
                            }))
                            .when(!can_save, |v| v.opacity(0.35).cursor_default())
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    if can_save {
                                        this.apply_taxonomy(window, cx);
                                    }
                                },
                            )),
                        ),
                )
                // `.taxonomy-detail-links`: muted 12px row with the `files` icon.
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .mt(px(4.0))
                        .text_size(px(12.0))
                        .text_color(paint(MUTED))
                        .child(icon("files").size(px(16.0)))
                        .child(if nexa_util::i18n::english() {
                            format!("Linked files: {}", record.count)
                        } else {
                            format!("Связанных файлов: {}", record.count)
                        }),
                )
                .when(!editor.deleting, |view| {
                    // `.taxonomy-delete.secondary-button`: secondary surface, danger text.
                    view.child(
                        div().flex().child(
                            super::controls::button("dictionary-delete", "")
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
                        ),
                    )
                });
            if category == Category::Copyright {
                let related: Vec<_> = editor
                    .catalog
                    .records
                    .iter()
                    .filter(|r| r.category == Category::Character && r.copyright == record.name)
                    .collect();
                // `.taxonomy-related`: heading with a muted count, then wrapping chips.
                let heading = div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .mb(px(12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(nexa_util::i18n::text("Персонажи"))
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .font_weight(gpui::FontWeight::NORMAL)
                            .text_color(paint(MUTED))
                            .child(related.len().to_string()),
                    );
                let chips_empty = related.is_empty();
                let mut chips = div().flex().flex_wrap().gap(px(7.0));
                for character in related {
                    let id = character.id;
                    chips = chips.child(
                        super::motion::button(("dictionary-related", id as u64))
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .max_w_full()
                            .px(px(9.0))
                            .py(px(7.0))
                            .border_1()
                            .border_color(paint(LINE))
                            .rounded(px(6.0))
                            .bg(paint(SURFACE))
                            .cursor_pointer()
                            .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
                            .child(
                                icon("person")
                                    .size(px(14.0))
                                    .text_color(paint(category_color(Category::Character))),
                            )
                            .child(div().min_w_0().child(character.name.clone()))
                            .child(
                                div()
                                    .text_size(px(nexa_appearance::text::CAPTION))
                                    .text_color(paint(MUTED))
                                    .child(character.count.to_string()),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if this.taxonomy.busy || this.taxonomy.loading {
                                    return;
                                }
                                this.taxonomy.category = Category::Character;
                                this.taxonomy.links = None;
                                this.taxonomy.repeated = false;
                                this.taxonomy
                                    .search
                                    .update(cx, |state, cx| state.set_value("", window, cx));
                                this.taxonomy.selected = Some(id);
                                this.reset_taxonomy(window, cx);
                            })),
                    );
                }
                let empty = chips_empty;
                detail = detail.child(
                    div()
                        .border_t_1()
                        .border_color(paint(LINE))
                        .mt(px(6.0))
                        .pt(px(18.0))
                        .child(heading)
                        .map(|view| {
                            if empty {
                                view.child(div().text_color(paint(MUTED)).child(
                                    nexa_util::i18n::text("В этом копирайте пока нет персонажей."),
                                ))
                            } else {
                                view.child(chips)
                            }
                        }),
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
        total: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let editor = &self.taxonomy;
        let category = editor.category;
        let visible = editor.visible(cx).len();

        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .line_height(px(16.25))
            .gap(px(18.0))
            .px(px(32.0))
            .py(px(26.0))
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .line_height(px(15.0))
                                    .text_color(paint(MUTED))
                                    .mb_1()
                                    .child(nexa_util::i18n::text("Метаданные коллекции")),
                            )
                            .child(
                                div()
                                    .text_size(px(24.0))
                                    .line_height(px(30.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child(nexa_util::i18n::text("Справочники")),
                            )
                            .child(div().text_color(paint(MUTED)).child(nexa_util::i18n::text(
                                "Выберите запись слева, чтобы изменить её данные.",
                            ))),
                    )
                    .when(self.native_catalog, |view| {
                        view.child(
                            button("dictionary-refresh", nexa_util::i18n::text("Обновить"))
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(px(nexa_appearance::text::CAPTION))
                                .when(editor.busy || editor.loading, |v| v.opacity(0.45))
                                .child(icon("reset").size(px(15.0)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.taxonomy.busy || this.taxonomy.loading {
                                        return;
                                    }
                                    this.load_taxonomy(window, cx);
                                })),
                        )
                    }),
            )
            .child(categories.flex_shrink_0())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(14.0))
                    .flex_shrink_0()
                    .child(
                        field_surface("dictionary-search-field", &editor.search, cx)
                            .w(px(280.0))
                            .mb(px(8.0))
                            .child(
                                field_input(&editor.search)
                                    .disabled(editor.busy || editor.loading)
                                    .prefix(icon("search").size(px(17.0)).text_color(paint(MUTED)))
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
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(10.0))
                            .child(filters)
                            .when(category == Category::Character, |view| {
                                view.child(
                                    super::motion::button("dictionary-repeated")
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(8.0))
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .border_1()
                                        .border_color(clear())
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .line_height(px(15.0))
                                        .text_color(paint(if editor.repeated {
                                            Role::TextAccent
                                        } else {
                                            MUTED
                                        }))
                                        .bg(if editor.repeated {
                                            paint(Role::SurfaceHover)
                                        } else {
                                            clear()
                                        })
                                        .when(!editor.repeated, |view| {
                                            view.hover_colors(
                                                Some(tint(Role::Text, 0x0a).into()),
                                                Some(paint(TEXT).into()),
                                                None,
                                            )
                                        })
                                        .child(
                                            div()
                                                .size(px(15.0))
                                                .flex_shrink_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .border_1()
                                                .rounded(px(4.0))
                                                .border_color(paint(if editor.repeated {
                                                    ACCENT
                                                } else {
                                                    MUTED
                                                }))
                                                .when(editor.repeated, |view| {
                                                    view.bg(paint(Role::AccentFill))
                                                        .text_color(paint(Role::OnAccent))
                                                        .child(
                                                            gpui_component::Icon::new(
                                                                gpui_component::IconName::Check,
                                                            )
                                                            .size(px(12.0)),
                                                        )
                                                }),
                                        )
                                        .child(nexa_util::i18n::text(
                                            "Одинаковые имена в разных произведениях",
                                        ))
                                        .child(
                                            div()
                                                .text_color(paint(MUTED))
                                                .text_size(px(nexa_appearance::text::CAPTION))
                                                .child(editor.catalog.repeated().len().to_string()),
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            if this.taxonomy.busy || this.taxonomy.loading {
                                                return;
                                            }
                                            this.taxonomy.repeated = !this.taxonomy.repeated;
                                            this.reset_taxonomy(window, cx);
                                        })),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(MUTED))
                    .child(format!("{} · {} / {total}", category.label(), visible))
                    .when(category == Category::Character, |view| {
                        view.child(nexa_util::i18n::text("Имена различаются по копирайту."))
                    }),
            )
            .when_some(editor.error.clone(), |view, error| {
                view.child(
                    div()
                        .text_color(paint(Role::Danger))
                        .child(nexa_util::i18n::text(&error).to_owned()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .border_1()
                    .border_color(paint(LINE))
                    .rounded(px(12.0))
                    .overflow_hidden()
                    .bg(paint(SURFACE))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .rounded_tl(px(11.0))
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_shrink_0()
                                    .justify_between()
                                    .px(px(20.0))
                                    .py(px(13.0))
                                    .text_size(px(nexa_appearance::text::CAPTION))
                                    .text_color(paint(MUTED))
                                    .line_height(px(13.75))
                                    .bg(paint(Role::SurfaceAlt))
                                    .border_b_1()
                                    .border_color(paint(LINE))
                                    .child(nexa_util::i18n::text("Имя"))
                                    .child(nexa_util::i18n::text("Связанные файлы")),
                            )
                            .child(rows),
                    )
                    .child(detail),
            )
            .when(!self.native_catalog, |view| {
                view.child(
                    div()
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
fn category_color(category: Category) -> Role {
    match category {
        Category::Copyright => Role::CopyrightText,
        Category::Artist => Role::Info,
        Category::Character => Role::CharacterText,
        Category::Tag => Role::Accent,
    }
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
