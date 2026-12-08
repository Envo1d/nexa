use std::path::{Path, PathBuf};

use gpui::{Context, Div, IntoElement, Stateful, Window, div, prelude::*, px, uniform_list};
use nexa_appearance::{Role, paint, tint};

use super::{ACCENT, Gallery, LINE, MUTED, TEXT, shell::icon};

pub(super) fn first_visible_position(offset_y: f32, columns: usize, row_height: f32) -> usize {
    if row_height <= 0.0 {
        return 0;
    }

    ((-offset_y).max(0.0) / row_height).floor() as usize * columns.max(1)
}

pub(super) fn preserved_scroll_row(
    previous: &[usize],
    next: &[usize],
    offset_y: f32,
    columns: usize,
    row_height: f32,
) -> Option<usize> {
    let first = first_visible_position(offset_y, columns, row_height);
    let position = previous
        .get(first)
        .and_then(|&index| next.iter().position(|&item| item == index));
    if position == Some(first) {
        return None;
    }
    if let Some(position) = position {
        return Some(position / columns.max(1));
    }

    let forward = previous
        .iter()
        .skip(first)
        .find_map(|&index| next.iter().position(|&item| item == index));
    if let Some(position) = forward {
        return Some(position / columns.max(1));
    }

    previous
        .iter()
        .take(first)
        .rev()
        .find_map(|&index| next.iter().position(|&item| item == index))
        .map(|position| position / columns.max(1))
}

/// Row to scroll to after a page reload, only when the first visible record
/// moved. An unmoved record keeps the exact pixel offset instead of snapping.
pub(super) fn moved_anchor_row<'a>(
    paths: impl IntoIterator<Item = &'a Path>,
    anchor: Option<(PathBuf, usize)>,
    columns: usize,
) -> Option<usize> {
    let (path, previous) = anchor?;
    let position = paths.into_iter().position(|item| item == path)?;
    if position == previous {
        return None;
    }

    Some(position / columns.max(1))
}

impl Gallery {
    /// Whether the running page load of the open workspace is presented to the
    /// user. A load started by switching workspaces is not.
    fn announces_loading(&self) -> bool {
        let loading = if self.stage {
            self.stage_browse.loading
        } else {
            self.library_loading
        };

        loading && !self.quiet_reload
    }

    pub(super) fn collection(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let navigation = super::layout::sidebar_width(f32::from(window.viewport_size().width));
        let width = if self.collection_width > 0.0 {
            self.collection_width
        } else {
            f32::from(window.viewport_size().width) - navigation - 48.0
        };
        let layout = super::layout::CollectionLayout::new(width, self.list_mode);
        let columns = layout.columns;
        let rows = self.visible.len().div_ceil(columns);
        let wide = f32::from(window.viewport_size().width) >= 1450.0;
        let filtered = !self.collection_query().trim().is_empty()
            || self.videos_only
            || self.images_only
            || self.tagged_only
            || self.hide_untagged;
        let collection_loading = self.announces_loading();
        let collection_error = if self.stage {
            self.stage_browse.error.clone()
        } else {
            self.library_error.clone()
        };
        let offset = f32::from(self.scroll.0.borrow().base_handle.offset().y);
        let viewport_height = f32::from(self.collection_bounds.size.height);
        let show_back_to_top =
            viewport_height > 0.0 && -offset >= viewport_height * 2.0 && self.marquee.is_none();
        let gallery = cx.weak_entity();
        let pointer_gallery = gallery.clone();
        let release_gallery = gallery.clone();
        let inset = if self.stage {
            super::layout::COLLECTION_INSET
        } else {
            0.0
        };
        let list = uniform_list(
            "media-grid",
            rows,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                if this.stage {
                    if this.stage_browse.has_more
                        && range.end + layout.columns >= this.visible.len()
                    {
                        this.load_more_stage(cx);
                    }
                } else if this.library_has_more && range.end + layout.columns >= this.visible.len()
                {
                    this.load_more_library(cx);
                }
                range
                    .map(|row| {
                        div()
                            .flex()
                            .w_full()
                            .h(px(layout.row_height))
                            .pb(px(super::layout::GAP))
                            .px(px(1.95))
                            .gap(px(super::layout::GAP))
                            .children((0..columns).filter_map(|column| {
                                let &index = this.visible.get(row * columns + column)?;
                                // Never index `entries` through a stale position.
                                if index >= this.entries.len() {
                                    tracing::warn!(
                                        operation = "collection_render",
                                        index,
                                        entries = this.entries.len(),
                                        "Skipped a visible position outside the loaded entries"
                                    );
                                    return None;
                                }
                                this.request_thumbnail(index);
                                Some(
                                    this.card(index, layout.preview_height, wide, cx)
                                        .w(px(layout.card_width))
                                        .flex_none(),
                                )
                            }))
                    })
                    .collect()
            }),
        )
        .track_scroll(self.scroll.clone())
        .w_full()
        .h_full();

        div()
            .id("collection-viewport")
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .pl(px(inset))
            .pr(px(inset + 6.0))
            .overflow_hidden()
            .track_focus(&self.collection_focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if !this.collection_focus.is_focused(window)
                    || event.keystroke.modifiers.control
                    || event.keystroke.modifiers.alt
                    || event.keystroke.modifiers.platform
                {
                    return;
                }
                let key = event.keystroke.key.as_str();
                if this.run_collection_shortcut(key, window, cx) {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if !matches!(
                    key,
                    "left"
                        | "right"
                        | "up"
                        | "down"
                        | "home"
                        | "end"
                        | "pageup"
                        | "pagedown"
                        | "space"
                        | "enter"
                ) {
                    return;
                }
                window.prevent_default();
                cx.stop_propagation();
                this.keyboard_navigate(key, event.keystroke.modifiers, window, cx);
            }))
            .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                cx.notify();
            }))
            .capture_any_mouse_down(cx.listener(move |this, event, window, cx| {
                this.collection_focus.focus(window);
                this.start_marquee(event, layout, window, cx);
            }))
            .child(list)
            .when(rows == 0, |view| {
                // `.empty-state` in MediaCollection.vue, including its copy.
                let heading = if collection_loading {
                    if self.stage {
                        nexa_util::i18n::text("Загрузка входящих…")
                    } else {
                        nexa_util::i18n::text("Загрузка библиотеки…")
                    }
                } else if collection_error.is_some() {
                    if self.stage {
                        nexa_util::i18n::text("Не удалось загрузить входящие")
                    } else {
                        nexa_util::i18n::text("Не удалось загрузить библиотеку")
                    }
                } else if filtered {
                    nexa_util::i18n::text("Подходящих файлов нет")
                } else if self.stage {
                    nexa_util::i18n::text("Входящих файлов нет")
                } else if self.favorites_only {
                    nexa_util::i18n::text("В избранном пока пусто")
                } else {
                    nexa_util::i18n::text("Библиотека пуста")
                };
                let body = if let Some(error) = collection_error.clone() {
                    error
                } else if collection_loading {
                    nexa_util::i18n::text("Чтение сохранённой информации о файлах…").to_owned()
                } else if filtered {
                    nexa_util::i18n::text("Измените запрос или настройки фильтров.").to_owned()
                } else if self.stage {
                    nexa_util::i18n::text("Здесь появятся ваши входящие файлы.").to_owned()
                } else if self.favorites_only {
                    nexa_util::i18n::text("Нажмите на сердечко у файла, чтобы добавить его сюда.")
                        .to_owned()
                } else {
                    nexa_util::i18n::text(
                        "Просканируйте библиотеку в настройках или распределите входящие файлы.",
                    )
                    .to_owned()
                };

                view.child(
                    div()
                        .absolute()
                        .inset_0()
                        .p(px(30.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .text_center()
                        .child(
                            div()
                                .size(px(72.0))
                                .mb(px(24.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(20.0))
                                .border_1()
                                .border_color(paint(LINE))
                                .bg(gpui::linear_gradient(
                                    160.0,
                                    gpui::linear_color_stop(paint(Role::AccentSoftStrong), 0.0),
                                    gpui::linear_color_stop(paint(Role::AccentSoft), 1.0),
                                ))
                                .text_color(paint(Role::TextAccent))
                                .child(icon("search").size(px(32.0))),
                        )
                        .child(
                            div()
                                .mb(px(10.0))
                                .text_size(px(18.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(paint(TEXT))
                                .child(heading),
                        )
                        .child(
                            div()
                                .mb(px(20.0))
                                .text_size(px(12.0))
                                .line_height(px(20.4))
                                .text_color(paint(MUTED))
                                .child(body),
                        )
                        .when(collection_error.is_some(), |view| {
                            view.child(
                                super::controls::button(
                                    "retry-collection",
                                    nexa_util::i18n::text("Повторить"),
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if this.stage {
                                            this.retry_stage(cx);
                                        } else {
                                            this.retry_library(cx);
                                        }
                                    },
                                )),
                            )
                        })
                        .when(filtered, |view| {
                            view.child(
                                super::controls::button(
                                    "empty-reset",
                                    nexa_util::i18n::text("Сбросить фильтры"),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.reset_filters(window, cx);
                                    },
                                )),
                            )
                        }),
                )
            })
            .child(
                gpui::canvas(
                    move |bounds, _, cx| {
                        let width = (f32::from(bounds.size.width) - 2.0 * inset - 6.0).max(1.0);
                        let _ = gallery.update(cx, |this, cx| {
                            if this.collection_bounds != bounds {
                                this.marquee = None;
                                this.collection_bounds = bounds;
                            }
                            if (this.collection_width - width).abs() > 0.5 {
                                let previous_width = this.collection_width;
                                let previous_layout = super::layout::CollectionLayout::new(
                                    previous_width,
                                    this.list_mode,
                                );
                                let offset =
                                    f32::from(this.scroll.0.borrow().base_handle.offset().y);
                                let first_position = first_visible_position(
                                    offset,
                                    previous_layout.columns,
                                    previous_layout.row_height,
                                );
                                let anchor = this.visible.get(first_position).copied();
                                this.collection_width = width;
                                if previous_width > 0.0
                                    && let Some(position) = anchor.and_then(|index| {
                                        this.visible.iter().position(|&item| item == index)
                                    })
                                {
                                    let layout =
                                        super::layout::CollectionLayout::new(width, this.list_mode);
                                    this.scroll.scroll_to_item(
                                        position / layout.columns,
                                        gpui::ScrollStrategy::Top,
                                    );
                                }
                                cx.notify();
                            }
                        });
                    },
                    move |_, (), window, _| {
                        window.on_mouse_event::<gpui::MouseMoveEvent>(
                            move |event, phase, _, cx| {
                                if !phase.capture() {
                                    return;
                                }

                                let _ = pointer_gallery.update(cx, |this, cx| {
                                    if let Some(marquee) = this.marquee.as_mut() {
                                        if event.pressed_button != Some(gpui::MouseButton::Left) {
                                            this.finish_marquee(cx);
                                        } else {
                                            marquee.pointer = event.position;
                                            this.update_marquee(cx);
                                        }
                                    }
                                });
                            },
                        );
                        window.on_mouse_event::<gpui::MouseUpEvent>(move |event, phase, _, cx| {
                            if !phase.capture() || event.button != gpui::MouseButton::Left {
                                return;
                            }

                            let _ = release_gallery.update(cx, |this, cx| {
                                if let Some(marquee) = this.marquee.as_mut() {
                                    marquee.pointer = event.position;
                                    this.update_marquee(cx);
                                    this.finish_marquee(cx);
                                    cx.stop_propagation();
                                }
                            });
                        });
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .when_some(self.marquee.as_ref(), |view, marquee| {
                let offset = self.scroll.0.borrow().base_handle.offset().y;
                let rectangle = marquee.rectangle(offset);

                view.child(
                    div()
                        .absolute()
                        .left(rectangle.origin.x)
                        .top(rectangle.origin.y + offset)
                        .w(rectangle.size.width)
                        .h(rectangle.size.height)
                        .border_1()
                        .border_color(paint(ACCENT))
                        .bg(tint(Role::Accent, 0x2e)),
                )
            })
            .child(gpui_component::scroll::Scrollbar::vertical(&self.scroll))
            .when(show_back_to_top, |view| {
                view.child(
                    // `.back-to-top`: 40px circle on the accent wash.
                    super::motion::button("back-to-top")
                        .absolute()
                        .bottom(px(14.0))
                        .right(px(22.0))
                        .size(px(40.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(paint(Role::AccentLine))
                        .bg(paint(Role::AccentSoft))
                        .text_color(paint(TEXT))
                        .shadow(vec![gpui::BoxShadow {
                            color: tint(Role::Shadow, 0x80).into(),
                            offset: gpui::point(px(0.0), px(4.0)),
                            blur_radius: px(16.0),
                            spread_radius: px(0.0),
                        }])
                        .cursor_pointer()
                        .hover_colors(
                            Some(paint(Role::AccentSoftStrong).into()),
                            None,
                            Some(paint(ACCENT).into()),
                        )
                        .child(icon("up").size(px(20.0)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.collection_focus.focus(window);
                            this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                            cx.notify();
                        })),
                )
            })
    }

    /// `.collection-status` below the collection while loading or failed.
    pub(super) fn collection_status(&self, cx: &mut Context<Self>) -> Option<Div> {
        let loading = self.announces_loading();
        let error = if self.stage {
            self.stage_browse.error.clone()
        } else {
            self.library_error.clone()
        };
        if !loading && error.is_none() {
            return None;
        }
        let failed = error.is_some();

        Some(
            div()
                .flex()
                .flex_shrink_0()
                .justify_center()
                .gap(px(10.0))
                .p(px(10.0))
                .text_size(px(nexa_appearance::text::CAPTION))
                .text_color(paint(MUTED))
                .child(error.unwrap_or_else(|| {
                    nexa_util::i18n::text("Чтение сохранённой информации о файлах…").to_owned()
                }))
                .when(failed, |view| {
                    view.child(
                        div()
                            .id("collection-status-retry")
                            .text_color(paint(ACCENT))
                            .cursor_pointer()
                            .child(nexa_util::i18n::text("Повторить"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.stage {
                                    this.retry_stage(cx);
                                } else {
                                    this.retry_library(cx);
                                }
                            })),
                    )
                }),
        )
    }

    fn card(
        &self,
        index: usize,
        preview_height: f32,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let entry = &self.entries[index];
        let list = self.list_mode;
        let selected = self.selection.contains(&index);
        let characters = entry.video && !entry.characters.is_empty();
        let metadata = if characters {
            entry.characters.clone()
        } else if entry.tags.is_empty() {
            nexa_util::i18n::text("Без тегов").into()
        } else {
            entry.tags.join(", ")
        };
        let title = entry.title.clone();
        let folder = entry
            .details
            .relative_path
            .rsplit_once('/')
            .map(|(folder, _)| folder.to_owned());
        let metadata_tip = metadata.clone();
        let date = if list {
            entry
                .date_label
                .clone()
                .unwrap_or_else(|| nexa_util::i18n::text("Дата недоступна").into())
        } else {
            super::layout::compact_date(entry.date_label.as_deref())
        };
        let preview = div()
            .relative()
            .overflow_hidden()
            .flex_shrink_0()
            .when(list, |view| view.w(px(112.0)).h_full())
            .when(!list, |view| view.w_full().h(px(preview_height)))
            .when(self.show_previews, |view| {
                view.child(self.picture_with_corners(index, true, Some(list)))
            })
            .when(!self.show_previews, |view| {
                view.flex()
                    .items_center()
                    .justify_center()
                    .bg(paint(Role::SurfaceHover))
                    .child(icon(if entry.video { "video" } else { "image" }))
            })
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .w_full()
                    .h(gpui::relative(0.35))
                    .bg(gpui::linear_gradient(
                        180.0,
                        gpui::linear_color_stop(tint(Role::MediaScrim, 0x00), 0.0),
                        gpui::linear_color_stop(tint(Role::MediaScrim, 0x26), 1.0),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .top(px(if list { 5.0 } else { 7.0 }))
                    .left(px(if list { 5.0 } else { 7.0 }))
                    .px(px(5.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .bg(tint(Role::MediaScrim, 0xc2))
                    .text_color(paint(Role::OnAccent))
                    .text_size(px(12.0))
                    .line_height(px(if list { 10.0 } else { 12.5 }))
                    .child(entry.extension.clone()),
            )
            .when_some(entry.duration.clone(), |view, duration| {
                view.child(
                    div()
                        .absolute()
                        .bottom(px(if list { 5.0 } else { 7.0 }))
                        .right(px(if list { 5.0 } else { 7.0 }))
                        .px(px(5.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .bg(tint(Role::MediaScrim, 0xc2))
                        .text_color(paint(Role::OnAccent))
                        .text_size(px(12.0))
                        .line_height(px(if list { 10.0 } else { 12.5 }))
                        .child(duration),
                )
            });
        let title_row = div()
            .h(px(if list {
                if self.stage { 34.0 } else { 19.0 }
            } else {
                39.0
            }))
            .flex_shrink_0()
            .flex()
            .items_center()
            .when(self.stage, |view| {
                view.w_full().flex_col().items_start().justify_center()
            })
            .when(!list, |view| view.pl(px(9.75)).pr(px(39.0)))
            .child(
                div()
                    .id("card-title")
                    .min_w_0()
                    .when(!self.stage, |view| view.truncate())
                    .when(self.stage, |view| {
                        view.w_full().overflow_hidden().whitespace_nowrap()
                    })
                    .text_size(px(if wide { 12.0 } else { 13.0 }))
                    .line_height(px(if list || self.stage {
                        if wide { 16.8 } else { 18.2 }
                    } else {
                        39.0
                    }))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(entry.title.clone())
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(title.clone()).build(window, cx)
                    }),
            )
            .when(self.stage, |view| {
                view.when_some(folder, |view, folder| {
                    view.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .min_w_0()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .line_height(px(16.9))
                            .text_color(paint(MUTED))
                            .child(icon("folder").size(px(12.0)))
                            .child(folder),
                    )
                })
            });
        let footer = div()
            .flex()
            .when(self.stage, |view| view.w_full())
            .items_center()
            .gap(px(8.45))
            .min_w_0()
            .when(!list, |view| {
                view.h(px(35.75))
                    .bg(paint(Role::SurfaceAlt))
                    .flex_shrink_0()
                    .px(px(7.8))
                    .border_t_1()
                    .border_color(paint(LINE))
            })
            .text_color(paint(MUTED))
            .text_size(px(12.0))
            .line_height(px(if wide { 13.75 } else { 13.0 }))
            .child(div().flex_shrink_0().child(date))
            .when(self.stage, |view| {
                view.child(div().flex_1()).child(
                    entry
                        .details
                        .size
                        .map(super::details::format_size)
                        .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into()),
                )
            })
            .when(!self.stage, |view| {
                view.child(
                    div()
                        .id("card-metadata")
                        .flex()
                        .items_center()
                        .gap(px(5.85))
                        .min_w_0()
                        .flex_1()
                        .when(!list, |view| view.justify_end())
                        .text_color(paint(if characters {
                            Role::CharacterText
                        } else {
                            Role::TextAccent
                        }))
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .line_height(px(13.8125))
                        .child(
                            icon(if characters { "person" } else { "tag" })
                                .size(px(15.0))
                                .text_color(paint(if characters {
                                    Role::CharacterText
                                } else {
                                    ACCENT
                                })),
                        )
                        .child(div().min_w_0().truncate().child(metadata))
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(metadata_tip.clone())
                                .build(window, cx)
                        }),
                )
            });
        let body = div()
            .flex()
            .flex_col()
            .min_w_0()
            .when(self.stage && !list, |view| view.w_full())
            .when(list, |view| {
                view.flex_1()
                    .justify_center()
                    .pl(px(12.0))
                    .pr(px(76.0))
                    .py(px(7.0))
                    .gap(px(5.0))
            })
            .child(title_row)
            .child(footer);

        div()
            .id(index)
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .h_full()
            .rounded(px(8.0))
            .overflow_hidden()
            .border_1()
            .border_color(paint(if selected { ACCENT } else { LINE }))
            .bg(paint(Role::SurfaceAlt))
            .when(selected, |view| {
                view.shadow(vec![gpui::BoxShadow {
                    color: tint(Role::Accent, 0x3b).into(),
                    offset: gpui::point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(1.0),
                }])
            })
            .when(list, |view| view.flex_row())
            .cursor_pointer()
            .hover(move |view| {
                view.border_color(paint(if selected { ACCENT } else { Role::LineStrong }))
                    .bg(paint(Role::SurfaceHover))
            })
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    this.collection_focus.focus(window);
                    this.select_card(index, event.modifiers());
                    if event.click_count() == 2 {
                        this.open_selected(window, cx);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    this.open_card_context_menu(index, event.position, window, cx);
                    cx.stop_propagation();
                }),
            )
            .child(preview)
            .child(body)
            .when(!self.stage, |view| {
                view.child(
                    div()
                        .id("favorite")
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .child(
                            // `.is-favorite svg` keeps the outline and fills it
                            // with the accent at 26%.
                            div()
                                .relative()
                                .size(px(17.0))
                                .when(entry.favorite, |view| {
                                    view.child(
                                        div().absolute().inset_0().child(
                                            icon("viewer-heart-filled")
                                                .size(px(17.0))
                                                .text_color(tint(Role::Accent, 0x42)),
                                        ),
                                    )
                                })
                                .child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .child(icon("heart").size(px(17.0))),
                                ),
                        )
                        .absolute()
                        .top(px(if list { 10.0 } else { 4.0 }))
                        .right(px(if list { 8.0 } else { 4.0 }))
                        .size(px(28.0))
                        .px(px(5.0))
                        .py(px(5.0))
                        .border_0()
                        .bg(tint(Role::MediaScrim, 0x73))
                        .text_color(paint(Role::OnAccent))
                        .text_color(if entry.favorite {
                            paint(Role::MediaAccent)
                        } else {
                            paint(Role::OnAccent)
                        })
                        .hover(|view| view.bg(tint(Role::MediaScrim, 0x73)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_favorite(index, cx);
                        })),
                )
            })
            .child(
                div()
                    .absolute()
                    .right(px(if list { 8.0 } else { 5.2 }))
                    .bottom(px(if list { 8.0 } else { 40.3 }))
                    .child(self.file_actions(index, false, cx)),
            )
    }

    /// The card "…" button and the details-panel "more" button both open the
    /// card context menu, like `CardContextMenu` in the reference.
    pub(super) fn file_actions(
        &self,
        index: usize,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if wide {
            return super::details::detail_button("detail-more", "", "more", false)
                .w_full()
                .on_click(cx.listener(move |this, _, window, cx| {
                    // `File options` anchors the menu near the bottom-right corner.
                    let viewport = window.viewport_size();
                    let position =
                        gpui::point(viewport.width - px(320.0), viewport.height - px(250.0));
                    this.open_card_context_menu(index, position, window, cx);
                }))
                .into_any_element();
        }

        super::motion::button(("card-actions", index))
            .size(px(28.6))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.0))
            .text_color(paint(MUTED))
            .cursor_pointer()
            .hover_colors(
                Some(paint(Role::SurfaceHover).into()),
                Some(paint(super::TEXT).into()),
                None,
            )
            .child(icon("more").size(px(17.0)))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                let position = window.mouse_position();
                this.open_card_context_menu(index, position, window, cx);
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests;
