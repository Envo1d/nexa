use gpui::{Context, Div, IntoElement, Stateful, Window, div, prelude::*, px, uniform_list};

use gpui_component::{
    IconName, Sizable,
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
};

use super::{
    ACCENT, Gallery, LINE, MUTED, TEXT,
    shell::{control, icon},
};
use crate::appearance::rgb;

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

impl Gallery {
    pub(super) fn collection(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let navigation = if self.sidebar_expanded { 146.0 } else { 60.0 };
        let width = if self.collection_width > 0.0 {
            self.collection_width
        } else {
            f32::from(window.viewport_size().width) - navigation - 274.0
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
        let collection_loading = if self.stage {
            self.stage_browse.loading
        } else {
            self.library_loading
        };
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
                let heading = if collection_loading {
                    crate::i18n::text("Чтение файлов…")
                } else if collection_error.is_some() {
                    if self.stage {
                        crate::i18n::text("Не удалось загрузить очередь")
                    } else {
                        crate::i18n::text("Не удалось загрузить библиотеку")
                    }
                } else if self.stage {
                    crate::i18n::text("Входящие файлы не найдены")
                } else {
                    crate::i18n::text("Файлы не найдены")
                };
                let body = if let Some(error) = collection_error.clone() {
                    error
                } else if collection_loading {
                    if self.stage {
                        crate::i18n::text("Подождите, очередь загружается.").to_owned()
                    } else {
                        crate::i18n::text("Подождите, библиотека загружается.").to_owned()
                    }
                } else if filtered {
                    crate::i18n::text("Попробуйте изменить поиск или сбросить фильтры.").to_owned()
                } else if self.stage {
                    crate::i18n::text("Очередь входящих пуста.").to_owned()
                } else {
                    crate::i18n::text("В этой коллекции пока нет файлов.").to_owned()
                };

                view.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .text_center()
                        .text_color(rgb(MUTED))
                        .child(icon("search").size(px(32.0)))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(TEXT))
                                .child(heading),
                        )
                        .child(div().max_w(px(360.0)).text_size(px(12.0)).child(body))
                        .when(collection_error.is_some(), |view| {
                            view.child(
                                control(
                                    "retry-collection",
                                    crate::i18n::text("Повторить"),
                                    "reset",
                                    false,
                                )
                                .h(px(34.0))
                                .justify_center()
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
                        .when(
                            filtered && collection_error.is_none() && !collection_loading,
                            |view| {
                                view.child(
                                    control(
                                        "empty-reset",
                                        crate::i18n::text("Сбросить фильтры"),
                                        "reset",
                                        false,
                                    )
                                    .h(px(34.0))
                                    .justify_center()
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.reset_filters(window, cx);
                                        },
                                    )),
                                )
                            },
                        ),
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
                        .border_color(rgb(ACCENT))
                        .bg(crate::appearance::rgba(0xa786ff2e)),
                )
            })
            .child(gpui_component::scroll::Scrollbar::vertical(&self.scroll))
            .when(show_back_to_top, |view| {
                view.child(
                    super::motion::button("back-to-top")
                        .absolute()
                        .bottom(px(18.0))
                        .right(px(18.0))
                        .size(px(38.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(rgb(LINE))
                        .bg(rgb(0x1a1827))
                        .text_color(rgb(TEXT))
                        .cursor_pointer()
                        .hover_colors(Some(rgb(0x242034).into()), None, None)
                        .child(icon("up").size(px(20.0)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.collection_focus.focus(window);
                            this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                            cx.notify();
                        })),
                )
            })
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
            crate::i18n::text("Без тегов").into()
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
                .unwrap_or_else(|| crate::i18n::text("Дата недоступна").into())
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
                    .bg(rgb(0x242034))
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
                        gpui::linear_color_stop(crate::appearance::rgba(0x0a0a1200), 0.0),
                        gpui::linear_color_stop(crate::appearance::rgba(0x0a0a1226), 1.0),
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
                    .bg(crate::appearance::rgba(0x0a0a12c2))
                    .text_color(rgb(0xffffff))
                    .text_size(px(if list { 8.0 } else { 10.0 }))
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
                        .bg(crate::appearance::rgba(0x0a0a12c2))
                        .text_color(rgb(0xffffff))
                        .text_size(px(if list { 8.0 } else { 10.0 }))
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
                            .text_size(px(10.4))
                            .line_height(px(16.9))
                            .text_color(rgb(MUTED))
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
                    .bg(rgb(0x10101a))
                    .flex_shrink_0()
                    .px(px(7.8))
                    .border_t_1()
                    .border_color(rgb(LINE))
            })
            .text_color(rgb(MUTED))
            .text_size(px(if wide { 11.0 } else { 10.4 }))
            .line_height(px(if wide { 13.75 } else { 13.0 }))
            .child(div().flex_shrink_0().child(date))
            .when(self.stage, |view| {
                view.child(div().flex_1()).child(
                    entry
                        .details
                        .size
                        .map(super::details::format_size)
                        .unwrap_or_else(|| crate::i18n::text("Недоступно").into()),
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
                        .text_color(rgb(if characters { 0xb0dfc7 } else { 0xd0b4fa }))
                        .text_size(px(11.05))
                        .line_height(px(13.8125))
                        .child(
                            icon(if characters { "person" } else { "tag" })
                                .size(px(15.0))
                                .text_color(rgb(if characters { 0xb0dfc7 } else { ACCENT })),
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
            .border_color(rgb(if selected { ACCENT } else { LINE }))
            .bg(rgb(0x10101a))
            .when(list, |view| view.flex_row())
            .cursor_pointer()
            .hover(move |view| {
                view.border_color(rgb(if selected { ACCENT } else { 0x514361 }))
                    .bg(rgb(0x242034))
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
                        .child(icon("heart").size(px(17.0)))
                        .absolute()
                        .top(px(if list { 10.0 } else { 4.0 }))
                        .right(px(if list { 8.0 } else { 4.0 }))
                        .size(px(28.0))
                        .px(px(5.0))
                        .py(px(5.0))
                        .border_0()
                        .bg(crate::appearance::rgba(0x0a0a1273))
                        .text_color(rgb(0xffffff))
                        .text_color(if entry.favorite {
                            crate::appearance::media_accent()
                        } else {
                            rgb(0xffffff)
                        })
                        .hover(|view| view.bg(crate::appearance::rgba(0x0a0a1273)))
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

    pub(super) fn file_actions(
        &self,
        index: usize,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let gallery = cx.weak_entity();
        let source = self.entries[index].path.clone();
        let stage = self.stage;
        let video = self.entries[index].video;
        let selected_count = if self.selection.contains(&index) {
            self.selection.len()
        } else {
            1
        };
        let build_menu =
            move |menu: gpui_component::menu::PopupMenu,
                  _: &mut Window,
                  _: &mut Context<gpui_component::menu::PopupMenu>| {
                let open = gallery.clone();
                let details = gallery.clone();
                let open_source = source.clone();
                let details_source = source.clone();

                menu.item(PopupMenuItem::new(crate::i18n::text("Открыть")).on_click(
                    move |_, window, cx| {
                        let _ = open.update(cx, |this, cx| {
                            if this.stage == stage
                                && this
                                    .entries
                                    .get(index)
                                    .is_some_and(|entry| entry.path == open_source)
                            {
                                this.run_file_action(
                                    index,
                                    super::file_operations::Action::Open,
                                    window,
                                    cx,
                                );
                            }
                        });
                    },
                ))
                .item(
                    PopupMenuItem::new(crate::i18n::text("Информация о файле")).on_click(
                        move |_, _, cx| {
                            let _ = details.update(cx, |this, cx| {
                                if this.stage == stage
                                    && this
                                        .entries
                                        .get(index)
                                        .is_some_and(|entry| entry.path == details_source)
                                {
                                    this.select_card(index, gpui::Modifiers::default());
                                    this.details_open = true;
                                    cx.notify();
                                }
                            });
                        },
                    ),
                )
                .item(super::file_operations::menu_action(
                    crate::i18n::text("Показать в Проводнике"),
                    super::file_operations::Action::Reveal,
                    index,
                    stage,
                    source.clone(),
                    gallery.clone(),
                ))
                .when(!stage, |menu| {
                    menu.item(super::file_operations::menu_action(
                        crate::i18n::text("Изменить порядок файлов"),
                        super::file_operations::Action::Order,
                        index,
                        stage,
                        source.clone(),
                        gallery.clone(),
                    ))
                })
                .when(!stage, |menu| {
                    let edit = gallery.clone();
                    let source = source.clone();
                    menu.item(
                        PopupMenuItem::new(crate::i18n::text("Редактировать метаданные")).on_click(
                            move |_, window, cx| {
                                let _ = edit.update(cx, |this, cx| {
                                    let target_matches = !this.stage
                                        && this
                                            .entries
                                            .get(index)
                                            .is_some_and(|entry| entry.path == source);
                                    if target_matches {
                                        this.edit_file_metadata(index, window, cx);
                                    }
                                });
                            },
                        ),
                    )
                })
                .when(stage, |menu| {
                    let distribute = gallery.clone();
                    let source = source.clone();
                    menu.item(
                        PopupMenuItem::new(crate::i18n::text("Распределить")).on_click(
                            move |_, window, cx| {
                                let _ = distribute.update(cx, |this, cx| {
                                    if this.stage
                                        && this
                                            .entries
                                            .get(index)
                                            .is_some_and(|entry| entry.path == source)
                                    {
                                        if !this.selection.contains(&index) {
                                            this.select_card(index, gpui::Modifiers::default());
                                        }
                                        this.open_distribution(window, cx);
                                    }
                                });
                            },
                        ),
                    )
                })
                .when(stage && selected_count == 1, |menu| {
                    menu.item(super::file_operations::menu_action(
                        crate::i18n::text("Заменить в Main Library…"),
                        super::file_operations::Action::Replace,
                        index,
                        stage,
                        source.clone(),
                        gallery.clone(),
                    ))
                })
                .when(!stage && video, |menu| {
                    menu.item(super::file_operations::menu_action(
                        crate::i18n::text("Копировать имя файла"),
                        super::file_operations::Action::CopyName,
                        index,
                        stage,
                        source.clone(),
                        gallery.clone(),
                    ))
                })
                .item(super::file_operations::menu_action(
                    &if selected_count > 1 {
                        if crate::i18n::english() {
                            format!("Delete {selected_count} files")
                        } else {
                            format!("Удалить {selected_count} файлов")
                        }
                    } else {
                        crate::i18n::text("Удалить файл").into()
                    },
                    super::file_operations::Action::Delete,
                    index,
                    stage,
                    source.clone(),
                    gallery.clone(),
                ))
            };

        if wide {
            super::details::detail_button("detail-more", "", "more", false)
                .w_full()
                .dropdown_menu(build_menu)
                .into_any_element()
        } else {
            Button::new("card-actions")
                .child(
                    super::motion::button("card-actions-content")
                        .size(px(28.6))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.0))
                        .text_color(rgb(MUTED))
                        .hover_colors(
                            Some(rgb(0x242034).into()),
                            Some(rgb(super::TEXT).into()),
                            None,
                        )
                        .child(gpui_component::Icon::new(IconName::Ellipsis).size(px(17.0))),
                )
                .text()
                .with_size(gpui_component::Size::Size(px(28.6)))
                .w(px(28.6))
                .h(px(28.6))
                .p_0()
                .rounded(px(5.0))
                .text_color(rgb(MUTED))
                .dropdown_menu(build_menu)
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests;
