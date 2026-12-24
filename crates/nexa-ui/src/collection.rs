use std::path::{Path, PathBuf};

use gpui::{
    Bounds, Context, Div, IntoElement, Pixels, Point, Size, Window, div, point, prelude::*, px,
    size, uniform_list,
};
use nexa_appearance::{Role, paint, tint};

use super::{ACCENT, Gallery, MUTED, TEXT, shell::icon};

mod card;
mod empty;
mod list;
pub(crate) mod placeholder;

const BACK_TO_TOP_SIZE: f32 = 40.0;
const BACK_TO_TOP_RIGHT: f32 = 22.0;
const BACK_TO_TOP_BOTTOM: f32 = 14.0;
/// Bottom offset that keeps the button clear of the floating selection bar
/// (16px inset + 64px height, less the 12px collection padding, plus a gap).
const BACK_TO_TOP_BOTTOM_ABOVE_BAR: f32 = 80.0;

/// Where the back-to-top button sits inside the collection viewport.
pub(super) fn back_to_top_bounds(
    viewport: Bounds<Pixels>,
    above_selection_bar: bool,
) -> Bounds<Pixels> {
    let bottom = if above_selection_bar {
        BACK_TO_TOP_BOTTOM_ABOVE_BAR
    } else {
        BACK_TO_TOP_BOTTOM
    };
    let extent: Size<Pixels> = size(px(BACK_TO_TOP_SIZE), px(BACK_TO_TOP_SIZE));
    let origin: Point<Pixels> = point(
        viewport.right() - px(BACK_TO_TOP_RIGHT) - extent.width,
        viewport.bottom() - px(bottom) - extent.height,
    );

    Bounds::new(origin, extent)
}

/// Height a card rises under the pointer.
const LIFT_ROOM: f32 = 3.0;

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
    /// The back-to-top button appears after two viewports of scrolling.
    pub(super) fn back_to_top_visible(&self) -> bool {
        let offset = f32::from(self.scroll.0.borrow().base_handle.offset().y);
        let viewport_height = f32::from(self.collection_bounds.size.height);

        viewport_height > 0.0 && -offset >= viewport_height * 2.0 && self.marquee.is_none()
    }

    /// Whether a press at `position` lands on the back-to-top button.
    pub(super) fn back_to_top_at(&self, position: Point<Pixels>) -> bool {
        self.back_to_top_visible()
            && back_to_top_bounds(self.collection_bounds, self.selection_bar_visible())
                .contains(&position)
    }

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
        let show_back_to_top = self.back_to_top_visible();
        let button_lift = if self.selection_bar_visible() {
            BACK_TO_TOP_BOTTOM_ABOVE_BAR
        } else {
            BACK_TO_TOP_BOTTOM
        };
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
                            .pb(px(layout.row_gap))
                            // Part of the gap moves above the cards, so a lifted
                            // card of the top row is not clipped by the list.
                            .when(!this.list_mode, |view| {
                                view.px(px(1.95))
                                    .pt(px(LIFT_ROOM))
                                    .pb(px(layout.row_gap - LIFT_ROOM))
                            })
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
                                let item = if this.list_mode {
                                    this.list_row(index, cx)
                                } else {
                                    this.card(index, layout.preview_height, cx)
                                        .w(px(layout.card_width))
                                        .flex_none()
                                };

                                Some(item)
                            }))
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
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
                if this.details_open && matches!(key, "left" | "right") {
                    let direction = if key == "left" { -1 } else { 1 };
                    this.step_details(direction, cx);
                    return;
                }
                this.keyboard_navigate(key, event.keystroke.modifiers, window, cx);
            }))
            .on_scroll(cx.listener(|_, _, _, cx| {
                cx.notify();
            }))
            .capture_any_mouse_down(cx.listener(move |this, event, window, cx| {
                this.collection_focus.focus(window, cx);
                this.start_marquee(event, layout, window, cx);
            }))
            .child(list)
            .when(rows == 0, |view| view.child(self.empty_state(cx)))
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
                        // Keeps the press away from the card underneath.
                        .block_mouse_except_scroll()
                        .bottom(px(button_lift))
                        .right(px(BACK_TO_TOP_RIGHT))
                        .size(px(BACK_TO_TOP_SIZE))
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
                            inset: false,
                        }])
                        .cursor_pointer()
                        .hover_colors(
                            Some(paint(Role::AccentSoftStrong).into()),
                            None,
                            Some(paint(ACCENT).into()),
                        )
                        .child(icon("up").size(px(20.0)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.collection_focus.focus(window, cx);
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

    /// The card "…" button opens the card context menu.
    pub(super) fn file_actions(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        super::motion::button(("card-actions", index))
            .size(px(if self.list_mode { 36.0 } else { 18.0 }))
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
            .child(icon("more").size(px(if self.list_mode { 18.0 } else { 16.0 })))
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
