use gpui::{
    App, BoxShadow, Context, Focusable, IntoElement, RenderOnce, WeakEntity, Window, div, point,
    prelude::*, px,
};
use gpui_component::{Selectable, popover::Popover};
use nexa_appearance::{Role, paint, tint};

use nexa_catalog::catalog::SortMode;

use super::{ACCENT, Gallery, MUTED, TEXT, shell::icon};

const MODES: [SortMode; 9] = [
    SortMode::Newest,
    SortMode::Oldest,
    SortMode::NameAscending,
    SortMode::NameDescending,
    SortMode::LargestFirst,
    SortMode::SmallestFirst,
    SortMode::LongestFirst,
    SortMode::ShortestFirst,
    SortMode::Random(0),
];

/// Whether two modes are the same menu item, whatever their shuffle seed.
fn same_item(left: SortMode, right: SortMode) -> bool {
    std::mem::discriminant(&left) == std::mem::discriminant(&right)
}

/// The mode a menu item applies. Choosing the random order shuffles anew.
fn chosen(item: SortMode) -> SortMode {
    if !matches!(item, SortMode::Random(_)) {
        return item;
    }

    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |since| since.as_nanos() as u32);
    tracing::debug!(operation = "collection_sort", "Random order shuffled");

    SortMode::Random(seed)
}

impl Gallery {
    pub(super) fn sort_select(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let gallery = cx.weak_entity();
        let open_gallery = gallery.clone();

        Popover::new("collection-sort")
            .appearance(false)
            .open(self.sort_open)
            .on_open_change(move |open, window, cx| {
                let _ = open_gallery.update(cx, |this, cx| {
                    this.sort_open = *open;
                    this.sort_active = MODES
                        .iter()
                        .position(|mode| same_item(*mode, this.sort))
                        .unwrap_or(0);

                    if !open {
                        this.sort_focus.focus(window, cx);
                    }

                    cx.notify();
                });
            })
            .trigger(SortTrigger {
                gallery: gallery.clone(),
                sort: self.sort,
                open: self.sort_open,
                focus: self.sort_focus.clone(),
            })
            // Popover adds a 4px anchor offset; the wanted gap is 6px.
            .pt(px(2.0))
            .content(move |state, window, cx| {
                state.focus_handle(cx).focus(window, cx);

                let Some(entity) = gallery.upgrade() else {
                    return div().id("sort-unavailable").into_any_element();
                };
                let view = entity.read(cx);
                let active = view.sort_active;
                let selected = view.sort;
                let key_gallery = gallery.clone();

                div()
                    .id("sort-options")
                    .track_focus(&state.focus_handle(cx))
                    .flex()
                    .flex_col()
                    .w(px(190.0))
                    .p(px(5.0))
                    .rounded(px(9.0))
                    .border_1()
                    .border_color(paint(Role::AccentLine))
                    .bg(paint(Role::SurfaceRaised))
                    .shadow(vec![BoxShadow {
                        color: tint(Role::Shadow, 0x80).into(),
                        offset: point(px(0.0), px(10.0)),
                        blur_radius: px(28.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }])
                    .on_key_down(cx.listener(
                        move |state, event: &gpui::KeyDownEvent, window, cx| {
                            let key = event.keystroke.key.as_str();
                            if key == "tab" {
                                state.dismiss(window, cx);
                                return;
                            }

                            if !matches!(key, "up" | "down" | "home" | "end" | "enter" | "space") {
                                return;
                            }

                            let choose = matches!(key, "enter" | "space");
                            let _ = key_gallery.update(cx, |this, cx| {
                                this.sort_active = match key {
                                    "up" => (this.sort_active + MODES.len() - 1) % MODES.len(),
                                    "down" => (this.sort_active + 1) % MODES.len(),
                                    "home" => 0,
                                    "end" => MODES.len() - 1,
                                    _ => this.sort_active,
                                };

                                if choose {
                                    this.sort = chosen(MODES[this.sort_active]);
                                    this.refilter(true, cx);
                                }

                                cx.notify();
                            });

                            if choose {
                                state.dismiss(window, cx);
                            }

                            cx.stop_propagation();
                        },
                    ))
                    .children(MODES.into_iter().enumerate().map(|(index, mode)| {
                        let hover_gallery = gallery.clone();
                        let click_gallery = gallery.clone();

                        div()
                            .id(("sort-option", index))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .px(px(7.0))
                            .py(px(9.0))
                            .rounded(px(5.0))
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .line_height(px(15.0))
                            .text_color(paint(if same_item(mode, selected) {
                                ACCENT
                            } else {
                                TEXT
                            }))
                            .when(index == active, |view| view.bg(paint(Role::AccentSoft)))
                            .cursor_pointer()
                            .child(mode.label())
                            .when(same_item(mode, selected), |view| {
                                view.child(
                                    gpui_component::Icon::new(gpui_component::IconName::Check)
                                        .size(px(14.0)),
                                )
                            })
                            .on_hover(move |hovered, _, cx| {
                                if !hovered {
                                    return;
                                }

                                let _ = hover_gallery.update(cx, |this, cx| {
                                    if this.sort_active != index {
                                        this.sort_active = index;
                                        cx.notify();
                                    }
                                });
                            })
                            .on_click(cx.listener(move |state, _, window, cx| {
                                let _ = click_gallery.update(cx, |this, cx| {
                                    this.sort = chosen(mode);
                                    this.refilter(true, cx);
                                });
                                state.dismiss(window, cx);
                            }))
                    }))
                    .map(|menu| super::motion::menu_in(menu, "sort-entrance", 0.0))
            })
    }
}

#[derive(IntoElement)]
struct SortTrigger {
    gallery: WeakEntity<Gallery>,
    sort: SortMode,
    open: bool,
    focus: gpui::FocusHandle,
}

impl Selectable for SortTrigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for SortTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        super::motion::button("sort-trigger")
            .track_focus(&self.focus)
            .tab_index(0)
            .flex()
            .items_center()
            .justify_center()
            .h(px(36.0))
            .px(px(14.0))
            .gap(px(8.0))
            .border_1()
            .border_color(if self.open {
                paint(ACCENT)
            } else {
                nexa_appearance::clear()
            })
            .rounded(px(nexa_appearance::radius::MD))
            .text_color(paint(MUTED))
            .text_size(px(nexa_appearance::text::SMALL))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .line_height(px(16.0))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
            .child(icon("arrow-up-down").size(px(16.0)))
            .child(self.sort.label())
            .on_key_down(move |event, _, cx| {
                if matches!(
                    event.keystroke.key.as_str(),
                    "enter" | "space" | "up" | "down"
                ) {
                    let _ = self.gallery.update(cx, |this, cx| {
                        this.sort_open = true;
                        this.sort_active = MODES
                            .iter()
                            .position(|mode| same_item(*mode, this.sort))
                            .unwrap_or(0);
                        cx.notify();
                    });
                    cx.stop_propagation();
                }
            })
    }
}
