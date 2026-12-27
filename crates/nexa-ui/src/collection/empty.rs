//! Empty, search-empty and first-run states of the collection boards.

use gpui::{Context, Div, FontWeight, div, prelude::*, px};
use nexa_appearance::{Role, paint, text};
use nexa_library::indexing::SourceKind;

use crate::{Gallery, controls, motion, shell::icon};

/// Settings row that holds the Library folder.
const LIBRARY_FOLDER: usize = 0;

fn action(id: &'static str, name: &'static str, label: &str) -> motion::MotionDiv {
    controls::button(id, "")
        .child(icon(name).size(px(16.0)))
        .child(label.to_owned())
}

fn state(name: &'static str, title: &str, note: String, actions: Vec<motion::MotionDiv>) -> Div {
    state_in(Role::Accent, name, title, note, actions)
}

fn state_in(
    tone: Role,
    name: &'static str,
    title: &str,
    note: String,
    actions: Vec<motion::MotionDiv>,
) -> Div {
    div()
        .absolute()
        .inset_0()
        .p(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(12.0))
        .text_center()
        .child(icon(name).size(px(48.0)).text_color(paint(tone)))
        .child(
            div()
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(paint(Role::Text))
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_size(px(text::BODY))
                .text_color(paint(Role::Muted))
                .child(note),
        )
        .child(div().flex().gap(px(8.0)).children(actions))
}

impl Gallery {
    /// Whether the Library has no folder yet and nothing to show.
    pub(crate) fn first_run(&self) -> bool {
        self.native_catalog
            && !self.stage
            && self.library_totals[0] == 0
            && SourceKind::Library
                .configured_root(self.settings.store.config())
                .is_none()
    }

    pub(super) fn empty_state(&self, cx: &mut Context<Self>) -> Div {
        let loading = self.announces_loading();
        let error = if self.stage {
            self.stage_browse.error.clone()
        } else {
            self.library_error.clone()
        };

        if let Some(error) = error {
            let title = if self.stage {
                nexa_util::i18n::text("Не удалось загрузить входящие")
            } else {
                nexa_util::i18n::text("Не удалось загрузить библиотеку")
            };
            let retry = action(
                "retry-collection",
                "reset",
                nexa_util::i18n::text("Повторить"),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if this.stage {
                    this.retry_stage(cx);
                } else {
                    this.retry_library(cx);
                }
            }));

            return state("warning", title, error, vec![retry]);
        }
        if loading {
            let title = if self.stage {
                nexa_util::i18n::text("Загрузка входящих…")
            } else {
                nexa_util::i18n::text("Загрузка библиотеки…")
            };
            let note = nexa_util::i18n::text("Чтение сохранённой информации о файлах…");

            return state("loader", title, note.to_owned(), Vec::new());
        }
        if self.catalog_failed && !self.stage {
            return state_in(
                Role::Muted,
                "folder",
                nexa_util::i18n::text("Библиотека пуста"),
                nexa_util::i18n::text("Каталог не открылся, поэтому файлов не видно.").to_owned(),
                Vec::new(),
            );
        }
        if self.first_run() {
            return self.first_run_state(cx);
        }

        let searched = !self.collection_query().trim().is_empty();
        if !searched && self.active_filters() > 0 {
            return self.filtered_empty_state(cx);
        }

        let narrowed = searched || self.videos_only || self.images_only || self.gifs_only;
        if narrowed {
            return self.search_empty_state(cx);
        }
        if self.stage {
            return self.incoming_empty_state(cx);
        }
        if self.favorites_only {
            return state(
                "heart",
                nexa_util::i18n::text("В избранном пока пусто"),
                nexa_util::i18n::text("Нажмите F на файле, чтобы добавить его сюда.").to_owned(),
                Vec::new(),
            );
        }

        let settings = controls::primary(action(
            "empty-settings",
            "settings",
            nexa_util::i18n::text("Открыть настройки"),
        ))
        .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)));

        state(
            "folder",
            nexa_util::i18n::text("Библиотека пуста"),
            nexa_util::i18n::text(
                "Просканируйте библиотеку в настройках или распределите входящие файлы.",
            )
            .to_owned(),
            vec![settings],
        )
    }

    fn first_run_state(&self, cx: &mut Context<Self>) -> Div {
        let choose = controls::primary(action(
            "first-run-folder",
            "folder",
            nexa_util::i18n::text("Выбрать папку"),
        ))
        .on_click(cx.listener(|this, _, window, cx| {
            this.open_settings(window, cx);
            this.settings_browse(LIBRARY_FOLDER, window, cx);
        }));
        let settings = action(
            "first-run-settings",
            "settings",
            nexa_util::i18n::text("Открыть настройки"),
        )
        .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)));

        state(
            "folder",
            nexa_util::i18n::text("Выберите папку библиотеки"),
            nexa_util::i18n::text(
                "Nexa прочитает файлы и покажет их здесь. Сами файлы не перемещаются.",
            )
            .to_owned(),
            vec![choose, settings],
        )
    }

    /// Nothing matches the technical and column filters; nothing was searched.
    fn filtered_empty_state(&self, cx: &mut Context<Self>) -> Div {
        let reset = controls::primary(action(
            "empty-reset-filters",
            "reset",
            nexa_util::i18n::text("Сбросить фильтры"),
        ))
        .on_click(cx.listener(|this, _, _, cx| this.clear_filters(cx)));

        state_in(
            Role::Muted,
            "search",
            nexa_util::i18n::text("Ничего не найдено"),
            nexa_util::i18n::text("Под выбранные фильтры не подходит ни один файл.").to_owned(),
            vec![reset],
        )
    }

    /// Names the filters that matched nothing and offers to drop the last one.
    fn search_empty_state(&self, cx: &mut Context<Self>) -> Div {
        let terms: Vec<String> = if self.stage {
            Vec::new()
        } else {
            crate::search_suggestions::terms(&self.search_suggestions.applied)
                .map(str::to_owned)
                .collect()
        };
        let quoted: Vec<String> = terms.iter().map(|term| format!("«{term}»")).collect();
        let note = if quoted.len() < 2 {
            nexa_util::i18n::text("Измените запрос или настройки фильтров.").to_owned()
        } else if nexa_util::i18n::english() {
            format!("No file matches all of {}.", quoted.join(", "))
        } else {
            format!("Нет файлов, где есть всё сразу: {}.", quoted.join(", "))
        };

        let mut actions = Vec::new();
        if let Some(last) = terms.last() {
            let position = terms.len() - 1;
            let label = if nexa_util::i18n::english() {
                format!("Remove “{last}”")
            } else {
                format!("Убрать «{last}»")
            };
            actions.push(action("empty-remove-term", "close", &label).on_click(
                cx.listener(move |this, _, _, cx| this.remove_search_term(position, cx)),
            ));
        }
        actions.push(
            controls::primary(controls::button(
                "empty-reset",
                nexa_util::i18n::text("Сбросить все фильтры"),
            ))
            .on_click(cx.listener(|this, _, window, cx| this.reset_filters(window, cx))),
        );

        state(
            "search",
            nexa_util::i18n::text("Ничего не найдено"),
            note,
            actions,
        )
    }

    fn incoming_empty_state(&self, cx: &mut Context<Self>) -> Div {
        let scan = controls::primary(action(
            "empty-scan",
            "scan",
            nexa_util::i18n::text("Сканировать папку"),
        ))
        .on_click(cx.listener(|this, _, _, cx| this.settings_scan(SourceKind::Stage, cx)));
        let mut actions = vec![scan];

        let folder = SourceKind::Stage
            .configured_root(self.settings.store.config())
            .map(std::path::PathBuf::from);
        if let Some(folder) = folder {
            actions.push(
                action(
                    "empty-open-folder",
                    "folder",
                    nexa_util::i18n::text("Открыть папку"),
                )
                .on_click(move |_, _, cx| cx.open_with_system(&folder)),
            );
        }

        state(
            "inbox",
            nexa_util::i18n::text("Входящие разобраны"),
            nexa_util::i18n::text("Новые файлы появятся после сканирования папки входящих.")
                .to_owned(),
            actions,
        )
    }
}
