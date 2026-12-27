use gpui::{
    App, BoxShadow, Context, Focusable, IntoElement, RenderOnce, WeakEntity, Window, div, point,
    prelude::*, px,
};
use gpui_component::{Selectable, popover::Popover};
use nexa_appearance::{Role, paint, tint};

use nexa_catalog::catalog::SortMode;

use super::{ACCENT, Gallery, TEXT, shell::icon, toolbar::toolbar_button};

/// Menu positions that start a new group.
const GROUP_STARTS: [usize; 2] = [4, 8];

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
    pub(super) fn sort_select(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let gallery = cx.weak_entity();
        let open_gallery = gallery.clone();

        Popover::new("collection-sort")
            .appearance(false)
            .anchor(gpui::Anchor::TopRight)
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
                narrow,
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
                    .w(px(214.0))
                    .p(px(6.0))
                    .rounded(px(nexa_appearance::radius::MD))
                    .border_1()
                    .border_color(paint(Role::LineStrong))
                    .bg(paint(Role::SurfaceRaised))
                    .shadow(vec![BoxShadow {
                        color: tint(Role::Shadow, 0x8c).into(),
                        offset: point(px(0.0), px(20.0)),
                        blur_radius: px(56.0),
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

                        let chosen_here = same_item(mode, selected);
                        let mark = div()
                            .flex()
                            .flex_shrink_0()
                            .w(px(16.0))
                            .text_color(paint(ACCENT))
                            .when(chosen_here, |view| view.child(icon("check").size(px(16.0))));
                        let item = div()
                            .id(("sort-option", index))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .h(px(32.0))
                            .flex_shrink_0()
                            .px(px(10.0))
                            .rounded(px(6.0))
                            .text_size(px(nexa_appearance::text::SMALL))
                            .text_color(paint(TEXT))
                            .when(index == active, |view| view.bg(paint(Role::SurfaceHover)))
                            .when(chosen_here, |view| view.bg(paint(Role::AccentSoft)))
                            .cursor_pointer()
                            .child(mark)
                            .child(mode.label())
                            .when(matches!(mode, SortMode::Random(_)), |view| {
                                view.child(div().flex_1())
                                    .child(icon("repeat").size(px(14.0)))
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
                            }));

                        div()
                            .flex()
                            .flex_col()
                            .when(GROUP_STARTS.contains(&index), |view| {
                                view.child(div().h(px(1.0)).my(px(4.0)).bg(paint(Role::Line)))
                            })
                            .child(item)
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
    narrow: bool,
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
        let label = if self.narrow {
            nexa_util::i18n::text("Сортировка")
        } else {
            self.sort.label()
        };

        toolbar_button(
            "sort-trigger",
            "arrow-up-down",
            label,
            self.open,
            self.narrow,
        )
        .track_focus(&self.focus)
        .tab_index(0)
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
