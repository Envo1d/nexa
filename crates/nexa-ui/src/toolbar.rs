use std::time::Duration;

use gpui::{
    Animation, AnimationExt, BoxShadow, Context, Div, Focusable, Stateful, Transformation, div,
    percentage, point, prelude::*, px,
};
use gpui_component::input::{Backspace, Input};
use nexa_appearance::{Role, paint, tint};

use super::{ACCENT, Gallery, LINE, MUTED, TEXT, motion, shell::icon};
use nexa_library::{indexing::SourceKind, taxonomy::Category};

/// Filters shown inside the field before they collapse into "+N".
const VISIBLE_CHIPS: usize = 2;

/// Window width below which toolbar actions drop their labels.
pub(crate) const NARROW_TOOLBAR_BELOW: f32 = 1100.0;

/// A toolbar action: a quiet 36 px button that lights up while in use. A narrow
/// toolbar shows only the icon and keeps the label as its tooltip.
pub(crate) fn toolbar_button(
    id: &'static str,
    name: &'static str,
    label: &str,
    lit: bool,
    narrow: bool,
) -> motion::MotionDiv {
    let glyph = icon(name).size(px(16.0)).into_any_element();

    toolbar_action(id, glyph, label, lit, narrow)
}

/// The same button with a prepared glyph, such as a turning one.
fn toolbar_action(
    id: &'static str,
    glyph: gpui::AnyElement,
    label: &str,
    lit: bool,
    narrow: bool,
) -> motion::MotionDiv {
    let tooltip = label.to_owned();

    crate::controls::button(id, "")
        .bg(if lit {
            paint(Role::AccentSoft)
        } else {
            nexa_appearance::clear()
        })
        .border_color(nexa_appearance::clear())
        .text_color(paint(if lit { Role::Accent } else { MUTED }))
        .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
        .child(glyph)
        .when(!narrow, |view| view.child(label.to_owned()))
        .when(narrow, |view| {
            view.w(px(36.0)).px(px(0.0)).tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
            })
        })
}

impl Gallery {
    pub(super) fn search_box(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let chips: Vec<String> = if self.stage {
            Vec::new()
        } else {
            crate::search_suggestions::terms(&self.search_suggestions.applied)
                .map(str::to_owned)
                .collect()
        };
        let hidden = chips.len().saturating_sub(VISIBLE_CHIPS);

        div()
            .id("collection-search")
            .relative()
            .capture_key_down(cx.listener(|this, event, window, cx| {
                this.search_suggestion_key(event, window, cx);
            }))
            .track_focus(&self.search.focus_handle(cx))
            .capture_action(cx.listener(|this, _: &Backspace, _, cx| {
                // Backspace in an empty field removes the last filter.
                let empty = this.search.read(cx).value().is_empty();
                let count =
                    crate::search_suggestions::terms(&this.search_suggestions.applied).count();
                if !this.stage && empty && count > 0 {
                    this.remove_search_term(count - 1, cx);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .items_center()
            .h(px(36.0))
            .rounded(px(nexa_appearance::radius::MD))
            .bg(nexa_appearance::pane(Role::Surface))
            .border_1()
            .border_color(paint(LINE))
            .focus(|style| style.border_color(paint(ACCENT)))
            .gap(px(8.0))
            .px(px(10.0))
            .child(
                icon("search")
                    .size(px(16.0))
                    .flex_shrink_0()
                    .text_color(paint(MUTED)),
            )
            .children(
                chips
                    .iter()
                    .take(VISIBLE_CHIPS)
                    .enumerate()
                    .map(|(position, term)| self.search_chip(position, term.clone(), cx)),
            )
            .when(hidden > 0, |view| {
                view.child(
                    crate::controls::chip("more-filters", false)
                        .child(format!("+{hidden}"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.filters_popover = !this.filters_popover;
                            cx.notify();
                        })),
                )
            })
            .child(
                Input::new(&self.search)
                    .appearance(false)
                    .h(px(34.0))
                    .flex_1()
                    .min_w(px(120.0))
                    .px(px(0.0))
                    .py(px(0.0))
                    .text_color(paint(TEXT))
                    .text_size(px(nexa_appearance::text::SMALL))
                    .suffix(crate::controls::key_hint("Ctrl F")),
            )
            .when_some(
                self.popovers.filters.shown().filter(|_| hidden > 0),
                |view, (_, exit)| view.child(self.filters_panel(&chips, exit, cx)),
            )
            .when(!self.stage && self.search_suggestions.open, |d| {
                d.children(self.search_suggestion_popup(cx))
            })
    }

    /// One applied Library filter with its dictionary icon.
    fn search_chip(
        &self,
        position: usize,
        term: String,
        cx: &mut Context<Self>,
    ) -> motion::MotionDiv {
        let key = nexa_util::naming::name_key(term.trim_start_matches('-'));
        let category = self
            .search_suggestions
            .catalog
            .records
            .iter()
            .find(|record| nexa_util::naming::name_key(&record.name) == key)
            .map(|record| record.category);
        // A leading hyphen excludes, unless a name itself is spelled with it.
        let literal = self
            .search_suggestions
            .catalog
            .records
            .iter()
            .any(|record| {
                nexa_util::naming::name_key(&record.name) == nexa_util::naming::name_key(&term)
            });
        let excluded = term.strip_prefix('-').filter(|_| !literal);
        let shown = excluded.map_or_else(|| term.clone(), |name| format!("−{name}"));
        let name = match category {
            _ if excluded.is_some() => "minus",
            Some(Category::Copyright) => "copyright",
            Some(Category::Artist) => "artist",
            Some(Category::Character) => "person",
            Some(Category::Tag) | None => "tag",
        };

        crate::controls::chip(("search-chip", position), true)
            .child(icon(name).size(px(14.0)))
            .child(shown)
            .child(icon("close").size(px(12.0)))
            .on_click(cx.listener(move |this, _, _, cx| this.remove_search_term(position, cx)))
    }

    /// Every applied filter, shown when the field cannot hold them all.
    fn filters_panel(&self, chips: &[String], exit: f32, cx: &mut Context<Self>) -> gpui::Deferred {
        let count = chips.len();
        let heading = if nexa_util::i18n::english() {
            format!("All filters: {count}")
        } else {
            format!("Все фильтры: {count}")
        };

        gpui::deferred(motion::menu_in(
            div()
                .id("filters-panel")
                .absolute()
                .top(px(42.0))
                .left(px(120.0))
                .w(px(320.0))
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .occlude()
                .rounded(px(nexa_appearance::radius::MD))
                .bg(paint(Role::SurfaceRaised))
                .border_1()
                .border_color(paint(Role::LineStrong))
                .shadow(vec![BoxShadow {
                    color: tint(Role::Shadow, 0x8c).into(),
                    offset: point(px(0.0), px(20.0)),
                    blur_radius: px(56.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.filters_popover = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .text_color(paint(MUTED))
                        .child(heading)
                        .child(
                            crate::controls::button("filters-reset", "")
                                .h(px(24.0))
                                .px(px(6.0))
                                .bg(nexa_appearance::clear())
                                .border_color(nexa_appearance::clear())
                                .text_color(paint(MUTED))
                                .text_size(px(nexa_appearance::text::CAPTION))
                                .child(icon("close").size(px(14.0)))
                                .child(nexa_util::i18n::text("Сбросить все"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.filters_popover = false;
                                    this.reset_filters(window, cx);
                                })),
                        ),
                )
                .child(
                    div().flex().flex_wrap().gap(px(6.0)).children(
                        chips
                            .iter()
                            .enumerate()
                            .map(|(position, term)| self.search_chip(position, term.clone(), cx)),
                    ),
                ),
            "filters-panel-in",
            exit,
        ))
        .with_priority(40)
    }

    pub(super) fn toolbar(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        // In the Library table the column headers sort and filter.
        let table = self.list_mode && !self.stage;
        let images_label = if narrow {
            nexa_util::i18n::text("Фото")
        } else {
            nexa_util::i18n::text("Изображения")
        };

        let row = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                type_chip(
                    "all",
                    nexa_util::i18n::text("Все"),
                    "files",
                    self.type_counts[0],
                    !self.videos_only && !self.images_only && !self.gifs_only,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.videos_only = false;
                    this.images_only = false;
                    this.gifs_only = false;
                    this.refilter(true, cx);
                })),
            )
            .child(
                type_chip(
                    "videos",
                    nexa_util::i18n::text("Видео"),
                    "video",
                    self.type_counts[1],
                    self.videos_only,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.videos_only = true;
                    this.images_only = false;
                    this.gifs_only = false;
                    this.refilter(true, cx);
                })),
            )
            .child(
                type_chip(
                    "images",
                    images_label,
                    "image",
                    self.type_counts[2],
                    self.images_only,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.videos_only = false;
                    this.images_only = true;
                    this.gifs_only = false;
                    this.refilter(true, cx);
                })),
            )
            .child(
                type_chip(
                    "gifs",
                    nexa_util::i18n::text("GIF"),
                    "film",
                    self.type_counts[3],
                    self.gifs_only,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.videos_only = false;
                    this.images_only = false;
                    this.gifs_only = true;
                    this.refilter(true, cx);
                })),
            )
            .child(div().flex_1())
            .when(self.stage, |view| view.child(self.scan_button(narrow, cx)))
            // Incoming is a queue to sort through, so it offers no slideshow.
            .when(!self.stage, |view| {
                view.child(
                    toolbar_button(
                        "start-slideshow",
                        "play",
                        nexa_util::i18n::text("Слайд-шоу"),
                        false,
                        narrow,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.start_slideshow(window, cx))),
                )
            })
            .when(!table, |view| {
                view.child(self.facets_select(narrow, cx))
                    .child(self.sort_select(narrow, cx))
            })
            .child(
                view_button("grid", "grid", !self.list_mode).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.list_mode = false;
                        this.close_column_menu();
                        this.marquee = None;
                        this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    },
                )),
            )
            .child(
                view_button("list", "list", self.list_mode).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.list_mode = true;
                        this.facets_open = false;
                        this.sort_open = false;
                        this.marquee = None;
                        this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    },
                )),
            )
            .child(
                view_button("previews", "eye", self.show_previews).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.show_previews = !this.show_previews;
                        if this.taxonomy_open && this.show_previews {
                            this.load_linked_files(cx);
                        }
                        cx.notify();
                    },
                )),
            );

        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .pt(px(4.0))
            .pb(px(12.0))
            .gap(px(8.0))
            .child(row)
            .children(self.filter_strip(cx))
    }
}

impl Gallery {
    fn scan_button(&self, narrow: bool, cx: &mut Context<Self>) -> motion::MotionDiv {
        let running = self.settings.scan.running;
        let (name, label) = if running {
            ("loader", nexa_util::i18n::text("Сканирование…"))
        } else {
            ("scan", nexa_util::i18n::text("Сканировать"))
        };
        let glyph = scan_icon(name, running);

        toolbar_action("toolbar-scan", glyph, label, false, narrow)
            .when(running, |view| view.opacity(0.6).cursor_default())
            .on_click(cx.listener(|this, _, _, cx| this.settings_scan(SourceKind::Stage, cx)))
    }
}

/// The scan glyph; while a scan runs the loader turns once every 1.2 s.
fn scan_icon(name: &'static str, running: bool) -> gpui::AnyElement {
    let glyph = icon(name).size(px(16.0));
    if !running {
        return glyph.into_any_element();
    }

    glyph
        .with_animation(
            "toolbar-scan-spinner",
            Animation::new(Duration::from_millis(1200)).repeat(),
            |glyph, delta| glyph.transform(Transformation::rotate(percentage(delta))),
        )
        .into_any_element()
}

fn type_chip(
    id: &'static str,
    label: &str,
    name: &'static str,
    count: usize,
    active: bool,
) -> motion::MotionDiv {
    crate::controls::chip(id, active)
        .child(icon(name).size(px(14.0)))
        .child(format!("{label} {count}"))
}

fn view_button(id: &'static str, name: &'static str, active: bool) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(true)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(36.0))
        .rounded(px(nexa_appearance::radius::MD))
        .cursor_pointer()
        .bg(if active {
            paint(Role::AccentSoft)
        } else {
            nexa_appearance::clear()
        })
        .text_color(paint(if active { Role::Accent } else { MUTED }))
        .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
        .child(icon(name).size(px(18.0)))
}
