use gpui::{Context, Div, Window, WindowControlArea, div, img, prelude::*, px};
use gpui_component::{
    Icon, IconName,
    scroll::{Scrollbar, ScrollbarShow},
};
use nexa_appearance::{Role, clear, paint};

use super::{Gallery, MUTED, TEXT, button_with_hover, motion};

pub(super) fn navigation_button(
    id: &'static str,
    label: &str,
    name: &'static str,
    active: bool,
    count: Option<usize>,
) -> motion::MotionDiv {
    motion::button(id)
        .flex()
        .items_center()
        .w_full()
        .h(px(36.0))
        .flex_shrink_0()
        .px(px(12.0))
        .gap(px(10.0))
        .rounded(px(nexa_appearance::radius::MD))
        .overflow_hidden()
        .text_size(px(nexa_appearance::text::BODY))
        .line_height(px(18.0))
        .text_color(paint(if active { Role::OnAccent } else { MUTED }))
        .cursor_pointer()
        .when(!active, |view| {
            view.hover_colors(
                Some(paint(Role::SurfaceHover).into()),
                Some(paint(TEXT).into()),
                None,
            )
        })
        .when(active, |view| {
            view.bg(motion::Surface::gradient(
                140.0,
                paint(Role::AccentFill),
                paint(Role::AccentEnd),
            ))
            .font_weight(gpui::FontWeight::SEMIBOLD)
        })
        .child(icon(name).size(px(18.0)).flex_shrink_0())
        .child(
            div()
                .flex_1()
                .min_w_0()
                // GPUI 0.2.2's Windows ellipsis path can split Cyrillic UTF-8.
                .overflow_hidden()
                .whitespace_nowrap()
                .child(label.to_owned()),
        )
        .when_some(count, |view, count| {
            view.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .child(count.to_string()),
            )
        })
}

pub(super) fn icon(name: &'static str) -> Icon {
    let bundled = match name {
        "menu" => Some(IconName::Menu),
        "folder" => Some(IconName::Folder),
        "star" => Some(IconName::Star),
        "heart" => Some(IconName::Heart),
        "settings" => Some(IconName::Settings),
        "search" => Some(IconName::Search),
        "info" => Some(IconName::Info),
        "copy" => Some(IconName::Copy),
        "calendar" => Some(IconName::Calendar),
        "arrow" => Some(IconName::ArrowRight),
        "more" => Some(IconName::Ellipsis),
        "down" => Some(IconName::ChevronDown),
        "minimize" => Some(IconName::Minus),
        "maximize" => Some(IconName::WindowMaximize),
        "close" => Some(IconName::Close),
        _ => None,
    };
    let icon = if let Some(name) = bundled {
        Icon::new(name)
    } else {
        let file = match name {
            "warning" => "circle-alert",
            "check-circle" => "circle-check",
            "loader" => "loader-circle",
            "grid" => "layout-grid",
            "reset" => "rotate-ccw",
            "person" => "user-round",
            "artist" => "palette",
            "trash" => "trash-2",
            "share" => "share-2",
            "staging" => "folder-input",
            "up" => "arrow-up",
            other => other,
        };

        Icon::default().path(format!("icons/{file}.svg"))
    };

    icon.size(px(18.0))
}

fn window_control(
    id: &'static str,
    name: &'static str,
    size: f32,
    hover: Role,
) -> motion::MotionDiv {
    button_with_hover(id, "", hover)
        .w(px(44.0))
        .h_full()
        .p_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .text_color(paint(MUTED))
        .bg(clear())
        .border_0()
        .child(icon(name).size(px(size)))
}

/// How many of the most used tags the sidebar lists.
const SIDEBAR_TAGS: usize = 5;

impl Gallery {
    pub(super) fn titlebar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let searchable = !(self.taxonomy_open
            || self.health_open
            || self.settings_open
            || self.duplicates_open
            || self.large_files_open
            || self.first_run());
        let sidebar = super::layout::sidebar_width(f32::from(window.viewport_size().width));

        div()
            .relative()
            .flex()
            .items_center()
            .h(px(super::layout::TITLEBAR_HEIGHT))
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .w(px(sidebar + 8.0))
                    .flex_shrink_0()
                    .h_full()
                    .pl(px(20.0))
                    .window_control_area(WindowControlArea::Drag)
                    .child(img(crate::app_icon()).size(px(24.0)))
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::TITLE))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Nexa"),
                    ),
            )
            .when(searchable, |view| {
                view.child(
                    div()
                        .relative()
                        // Lines up with the content column (the filter chips and the card grid).
                        .ml(px(18.0))
                        .w(px(640.0))
                        .min_w_0()
                        .child(self.search_box(cx))
                        // The details window starts below the title bar.
                        .when(self.details_open, |view| {
                            view.child(
                                div()
                                    .id("search-behind-details")
                                    .absolute()
                                    .inset_0()
                                    .occlude()
                                    .rounded(px(nexa_appearance::radius::MD))
                                    .bg(nexa_appearance::tint(Role::Backdrop, 0xad))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.details_open = false;
                                        cx.notify();
                                    })),
                            )
                        }),
                )
            })
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .flex()
                    .h(px(44.8))
                    .mr(px(6.5))
                    .child(
                        window_control("minimize", "minimize", 17.0, Role::SurfaceHover)
                            .on_click(|_, window, _| window.minimize_window()),
                    )
                    .child(
                        window_control(
                            "maximize",
                            if window.is_maximized() {
                                "copy"
                            } else {
                                "square"
                            },
                            15.0,
                            Role::SurfaceHover,
                        )
                        .on_click(|_, window, _| window.zoom_window()),
                    )
                    .child(
                        window_control("close-window", "close", 18.0, Role::DangerFill).on_click(
                            cx.listener(|this, _, window, cx| {
                                if !this.request_close(window, cx) {
                                    return;
                                }
                                this.release_player(cx);
                                tracing::info!(operation = "shutdown", "Titlebar close requested");
                                cx.quit();
                            }),
                        ),
                    ),
            )
    }

    /// Library and Favorites sizes shown beside their sidebar entries.
    fn library_nav_counts(&self) -> [usize; 2] {
        if self.native_catalog {
            return self.library_totals;
        }

        let entries = if self.stage {
            &self.inactive_workspace.entries
        } else {
            &self.entries
        };
        let favorites = entries.iter().filter(|entry| entry.favorite).count();

        [entries.len(), favorites]
    }

    pub(super) fn navigation(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        // Settings replaces the application sidebar with its own section list.
        if self.settings_open {
            return self.settings_navigation(window, cx);
        }

        let other_view = self.taxonomy_open
            || self.health_open
            || self.settings_open
            || self.duplicates_open
            || self.large_files_open;
        let library = !other_view && !self.stage;
        let [library_count, favorite_count] = self.library_nav_counts();
        // The first-run board shows the sidebar without counters.
        let first_run = self.first_run();

        div()
            .flex()
            .flex_col()
            .min_h_0()
            .w(px(super::layout::sidebar_width(f32::from(
                window.viewport_size().width,
            ))))
            .flex_shrink_0()
            .pr(px(8.0))
            .pb(px(4.0))
            .gap(px(4.0))
            .child(
                navigation_button(
                    "gallery",
                    nexa_util::i18n::text("Библиотека"),
                    "folder",
                    library && !self.favorites_only,
                    (!first_run).then_some(library_count),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.switch_workspace(false, window, cx);
                    this.favorites_only = false;
                    this.refilter(true, cx);
                })),
            )
            .child(
                navigation_button(
                    "favorites",
                    nexa_util::i18n::text("Избранное"),
                    "nav-star",
                    library && self.favorites_only,
                    (!first_run).then_some(favorite_count),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.switch_workspace(false, window, cx);
                    this.favorites_only = true;
                    this.refilter(true, cx);
                })),
            )
            .child(
                navigation_button(
                    "stage",
                    nexa_util::i18n::text("Входящие"),
                    "inbox",
                    !other_view && self.stage,
                    (!first_run).then_some(self.stage_queue_total()),
                )
                .on_click(
                    cx.listener(|this, _, window, cx| this.switch_workspace(true, window, cx)),
                ),
            )
            .child(
                navigation_button(
                    "tags",
                    nexa_util::i18n::text("Словари"),
                    "tag",
                    self.taxonomy_open,
                    None,
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_taxonomy(window, cx))),
            )
            .child(
                navigation_button(
                    "health",
                    nexa_util::i18n::text("Проверка"),
                    "warning",
                    self.health_open,
                    Some(self.health_issue_count()).filter(|&count| count > 0),
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_health(window, cx))),
            )
            .child(
                navigation_button(
                    "duplicates-nav",
                    nexa_util::i18n::text("Дубликаты"),
                    "copy",
                    self.duplicates_open,
                    None,
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_duplicates(window, cx))),
            )
            .child(
                navigation_button(
                    "large-files-nav",
                    nexa_util::i18n::text("Большие файлы"),
                    "hard-drive",
                    self.large_files_open,
                    Some(self.large_files_count()).filter(|&count| count > 0),
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_large_files(window, cx))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .when(library && !self.tag_counts.is_empty(), |view| {
                        view.child(self.sidebar_tags(cx))
                    }),
            )
            .child(
                navigation_button(
                    "settings",
                    nexa_util::i18n::text("Настройки"),
                    "nav-settings",
                    self.settings_open,
                    None,
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
            )
    }

    /// Frequent tags of the Library; a click adds the tag to the search.
    fn sidebar_tags(&self, cx: &mut Context<Self>) -> Div {
        let mut tags = self.tag_counts.clone();
        tags.truncate(SIDEBAR_TAGS);

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex_shrink_0()
                    .pt(px(16.0))
                    .pb(px(6.0))
                    .px(px(12.0))
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(MUTED))
                    .child(nexa_util::i18n::text("Частые теги")),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("sidebar-tags-scroll")
                            .h_full()
                            .track_scroll(&self.tags_scroll)
                            .overflow_y_scroll()
                            .children(tags.into_iter().enumerate().map(|(index, (tag, count))| {
                                let text = tag.clone();

                                motion::button(("sidebar-tag", index))
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap(px(8.0))
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(nexa_appearance::radius::MD))
                                    .cursor_pointer()
                                    .text_size(px(nexa_appearance::text::SMALL))
                                    .text_color(paint(TEXT))
                                    .hover_colors(
                                        Some(paint(Role::SurfaceHover).into()),
                                        Some(paint(Role::TextAccent).into()),
                                        None,
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(tag),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(px(nexa_appearance::text::CAPTION))
                                            .text_color(paint(MUTED))
                                            .child(count.to_string()),
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.add_search(&text, window, cx);
                                    }))
                            })),
                    )
                    .child(
                        div().absolute().top_0().right_0().bottom_0().child(
                            Scrollbar::vertical(&self.tags_scroll)
                                .scrollbar_show(ScrollbarShow::Scrolling),
                        ),
                    ),
            )
    }
}
