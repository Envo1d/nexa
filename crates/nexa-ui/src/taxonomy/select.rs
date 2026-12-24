use gpui::{
    App, BoxShadow, Context, Focusable, IntoElement, RenderOnce, WeakEntity, Window, div, point,
    prelude::*, px,
};
use gpui_component::{Selectable, popover::Popover};
use nexa_appearance::{Role, paint, tint};

use super::super::{ACCENT, Gallery, LINE, MUTED, TEXT, motion, shell::icon};
use crate::reported_input::ReportedValue;
use nexa_library::taxonomy::Category;

impl Gallery {
    pub(super) fn copyright_select(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let gallery = cx.weak_entity();
        let open_gallery = gallery.clone();
        let values: Vec<_> = self
            .taxonomy
            .catalog
            .records
            .iter()
            .filter(|record| record.category == Category::Copyright)
            .map(|record| record.name.clone())
            .collect();
        let selected = self.taxonomy.copyright.clone();
        let search = self.taxonomy.select_search.clone();
        let open_search = search.clone();

        Popover::new("dictionary-copyright")
            .appearance(false)
            .open(self.taxonomy.select_open)
            .on_open_change(move |open, window, cx| {
                let _ = open_gallery.update(cx, |this, cx| {
                    this.taxonomy.select_open = *open;
                    this.taxonomy.select_active = this
                        .taxonomy
                        .catalog
                        .records
                        .iter()
                        .filter(|record| record.category == Category::Copyright)
                        .position(|record| record.name == this.taxonomy.copyright)
                        .unwrap_or(0);
                    if *open {
                        open_search.update(cx, |state, cx| {
                            state.set_value_reported("", window, cx);
                            state.focus(window, cx);
                        });
                    } else {
                        this.taxonomy.select_focus.focus(window, cx);
                    }
                    cx.notify();
                });
            })
            .trigger(CopyrightTrigger {
                gallery: gallery.clone(),
                label: selected.clone(),
                open: self.taxonomy.select_open,
                focus: self.taxonomy.select_focus.clone(),
            })
            .pt(px(7.0))
            .content(move |state, window, cx| {
                let _ = window;
                let active = gallery
                    .upgrade()
                    .map(|view| view.read(cx).taxonomy.select_active)
                    .unwrap_or(0);
                let query = nexa_util::naming::name_key(search.read(cx).value().trim());
                let shown: Vec<String> = values
                    .iter()
                    .filter(|value| nexa_util::naming::name_key(value).contains(&query))
                    .cloned()
                    .collect();
                let keys = gallery.clone();
                let key_values = shown.clone();

                let rows = div()
                    .id("copyright-options-list")
                    .flex()
                    .flex_col()
                    .max_h(px(290.0))
                    .overflow_y_scroll()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(paint(LINE))
                    .children(shown.iter().enumerate().map(|(index, value)| {
                        let click = gallery.clone();
                        let hover = gallery.clone();
                        let value = value.clone();

                        div()
                            .id(("copyright-option", index))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .h(px(36.0))
                            .px(px(12.0))
                            .text_size(px(nexa_appearance::text::BODY))
                            .text_color(paint(if value == selected { ACCENT } else { TEXT }))
                            .when(index == active, |view| view.bg(paint(Role::AccentSoft)))
                            .cursor_pointer()
                            .child(value.clone())
                            .when(value == selected, |view| {
                                view.child(
                                    gpui_component::Icon::new(gpui_component::IconName::Check)
                                        .size(px(14.0)),
                                )
                            })
                            .on_hover(move |hovered, _, cx| {
                                if *hovered {
                                    let _ = hover.update(cx, |this, cx| {
                                        this.taxonomy.select_active = index;
                                        cx.notify();
                                    });
                                }
                            })
                            .on_click(cx.listener(move |state, _, window, cx| {
                                let _ = click.update(cx, |this, cx| {
                                    this.taxonomy.copyright = value.clone();
                                    cx.notify();
                                });
                                state.dismiss(window, cx);
                            }))
                    }));

                div()
                    .id("copyright-options")
                    .track_focus(&state.focus_handle(cx))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .w(px(328.0))
                    .p(px(9.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(paint(Role::AccentLine))
                    .bg(paint(Role::SurfaceRaised))
                    .shadow(vec![BoxShadow {
                        color: tint(Role::Shadow, 0x80).into(),
                        offset: point(px(0.0), px(20.0)),
                        blur_radius: px(50.0),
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
                            if key_values.is_empty()
                                || !matches!(key, "up" | "down" | "home" | "end" | "enter")
                            {
                                return;
                            }

                            let choose = key == "enter";
                            let _ = keys.update(cx, |this, cx| {
                                let count = key_values.len();
                                this.taxonomy.select_active = match key {
                                    "up" => (this.taxonomy.select_active + count - 1) % count,
                                    "down" => (this.taxonomy.select_active + 1) % count,
                                    "home" => 0,
                                    "end" => count - 1,
                                    _ => this.taxonomy.select_active.min(count - 1),
                                };
                                if choose {
                                    this.taxonomy.copyright =
                                        key_values[this.taxonomy.select_active].clone();
                                }
                                cx.notify();
                            });
                            if choose {
                                state.dismiss(window, cx);
                            }
                            cx.stop_propagation();
                        },
                    ))
                    .child(
                        super::field_surface("copyright-search-field", &search, cx).child(
                            super::field_input(&search)
                                .prefix(icon("search").size(px(16.0)).text_color(paint(MUTED))),
                        ),
                    )
                    .child(rows)
                    .map(|menu| motion::menu_in(menu, "copyright-options-entrance", 0.0))
            })
    }
}

#[derive(IntoElement)]
struct CopyrightTrigger {
    gallery: WeakEntity<Gallery>,
    label: String,
    open: bool,
    focus: gpui::FocusHandle,
}

impl Selectable for CopyrightTrigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for CopyrightTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        motion::button("copyright-trigger")
            .track_focus(&self.focus)
            .tab_index(0)
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(38.0))
            .px(px(10.0))
            .gap(px(10.0))
            .border_1()
            .border_color(paint(if self.open { ACCENT } else { LINE }))
            .rounded(px(7.0))
            .bg(paint(Role::SurfaceInput))
            .text_color(paint(TEXT))
            .text_size(px(nexa_appearance::text::CAPTION))
            .line_height(px(13.75))
            .cursor_pointer()
            .focus(|style| style.border_color(paint(ACCENT)))
            .hover_colors(
                Some(paint(Role::SurfaceHover).into()),
                None,
                Some(paint(if self.open { ACCENT } else { Role::AccentLine }).into()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(self.label),
            )
            .child(
                icon("down")
                    .size(px(15.0))
                    .text_color(paint(MUTED))
                    .rotate(gpui::Radians(if self.open {
                        std::f32::consts::PI
                    } else {
                        0.0
                    })),
            )
            .on_key_down(move |event, _, cx| {
                if matches!(
                    event.keystroke.key.as_str(),
                    "enter" | "space" | "up" | "down"
                ) {
                    let _ = self.gallery.update(cx, |this, cx| {
                        this.taxonomy.select_open = true;
                        cx.notify();
                    });
                    cx.stop_propagation();
                }
            })
    }
}
