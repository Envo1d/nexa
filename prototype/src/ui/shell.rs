use std::path::PathBuf;

use gpui::{Context, Div, Window, WindowControlArea, div, img, prelude::*, px};
use gpui_component::{
    Icon, IconName, Sizable,
    button::{Button, ButtonVariants},
    menu::{ContextMenuExt, PopupMenuItem},
};

use super::{ACCENT, Gallery, LINE, MUTED, SURFACE, TEXT, button, button_with_hover, motion};
use crate::appearance::rgb;

fn navigation_button(
    id: &'static str,
    label: &str,
    name: &'static str,
    active: bool,
) -> motion::MotionDiv {
    motion::button(id)
        .relative()
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .h(px(36.0))
        .flex_shrink_0()
        .px(px(10.0))
        .gap(px(12.0))
        .rounded(px(7.0))
        .overflow_hidden()
        .text_size(px(13.0))
        .line_height(px(16.25))
        .text_color(rgb(if active { 0xffffff } else { MUTED }))
        .cursor_pointer()
        .when(!active, |view| {
            view.hover_colors(Some(rgb(0x242034).into()), Some(rgb(TEXT).into()), None)
        })
        .when(active, |view| {
            view.bg(motion::Surface::gradient(
                140.0,
                rgb(0x7b43d9),
                rgb(0x6839ce),
            ))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(7.0))
                    .border_l_2()
                    .border_color(rgb(ACCENT)),
            )
        })
        .child(icon(name).size(px(20.0)).flex_shrink_0())
        .when(!label.is_empty(), |view| {
            view.child(
                div()
                    .relative()
                    .top(px(-1.0))
                    .flex_1()
                    .min_w_0()
                    // GPUI 0.2.2's Windows ellipsis path can split Cyrillic UTF-8.
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(label.to_owned()),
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
        "staging" => Some(IconName::Inbox),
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
            "grid" => "layout-grid",
            "reset" => "rotate-ccw",
            "person" => "user-round",
            "artist" => "pen-tool",
            "trash" => "trash-2",
            "share" => "share-2",
            other => other,
        };

        Icon::default().path(format!("icons/{file}.svg"))
    };

    icon.size(px(18.0))
}

pub(super) fn control(
    id: &'static str,
    label: &str,
    name: &'static str,
    active: bool,
) -> motion::MotionDiv {
    control_with_hover(id, label, name, active, 0x242034)
}

fn control_with_hover(
    id: &'static str,
    label: &str,
    name: &'static str,
    active: bool,
    hover_background: u32,
) -> motion::MotionDiv {
    button_with_hover(id, "", hover_background)
        .h(px(36.0))
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(12.0))
        .when(active, |view| {
            view.bg(rgb(0x30263e)).border_color(rgb(0x6d568f))
        })
        .child(icon(name))
        .when(!label.is_empty(), |view| view.child(label.to_owned()))
}

fn window_control(
    id: &'static str,
    name: &'static str,
    size: f32,
    hover: u32,
) -> motion::MotionDiv {
    button_with_hover(id, "", hover)
        .w(px(44.0))
        .h_full()
        .p_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .text_color(rgb(MUTED))
        .bg(crate::appearance::rgba(0))
        .border_0()
        .child(icon(name).size(px(size)))
}

impl Gallery {
    pub(super) fn titlebar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let tabs = div()
            .absolute()
            .occlude()
            .left(gpui::relative(0.5))
            .ml(px(-110.0))
            .top_0()
            .bottom_0()
            .flex()
            .h_full()
            .pt_2()
            .gap_1()
            .child(
                button("main-tab", crate::i18n::text("Библиотека"))
                    .h_full()
                    .py_0()
                    .border_0()
                    .rounded_b(px(0.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(112.0))
                    .rounded_t(px(9.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .bg(
                        if self.stage
                            || self.taxonomy_open
                            || self.health_open
                            || self.settings_open
                            || self.duplicates_open
                        {
                            crate::appearance::rgba(0)
                        } else {
                            rgb(0x2c263f)
                        },
                    )
                    .border_b_2()
                    .border_color(
                        if self.stage
                            || self.taxonomy_open
                            || self.health_open
                            || self.settings_open
                            || self.duplicates_open
                        {
                            crate::appearance::rgba(0)
                        } else {
                            rgb(ACCENT)
                        },
                    )
                    .text_color(rgb(
                        if self.stage
                            || self.taxonomy_open
                            || self.health_open
                            || self.settings_open
                            || self.duplicates_open
                        {
                            MUTED
                        } else {
                            super::TEXT
                        },
                    ))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.switch_workspace(false, window, cx)),
                    ),
            )
            .child(
                button("stage", crate::i18n::text("Входящие"))
                    .bg(
                        if self.stage
                            && !self.taxonomy_open
                            && !self.health_open
                            && !self.settings_open
                            && !self.duplicates_open
                        {
                            rgb(0x2c263f)
                        } else {
                            crate::appearance::rgba(0)
                        },
                    )
                    .border_0()
                    .border_b_2()
                    .border_color(
                        if self.stage
                            && !self.taxonomy_open
                            && !self.health_open
                            && !self.settings_open
                            && !self.duplicates_open
                        {
                            rgb(ACCENT)
                        } else {
                            crate::appearance::rgba(0)
                        },
                    )
                    .rounded_t(px(9.0))
                    .rounded_b(px(0.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .w(px(104.0))
                    .h_full()
                    .py_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(
                        if self.stage
                            && !self.taxonomy_open
                            && !self.health_open
                            && !self.settings_open
                            && !self.duplicates_open
                        {
                            super::TEXT
                        } else {
                            MUTED
                        },
                    ))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.switch_workspace(true, window, cx)),
                    ),
            );

        div()
            .relative()
            .flex()
            .items_center()
            .h(px(super::layout::TITLEBAR_HEIGHT))
            .flex_shrink_0()
            .pl(px(20.0))
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        img(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../public/icon.png"))
                            .size(px(32.0)),
                    )
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Nexa"),
                    ),
            )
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
                        window_control("minimize", "minimize", 17.0, 0x242034)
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
                            0x242034,
                        )
                        .on_click(|_, window, _| window.zoom_window()),
                    )
                    .child(
                        window_control("close-window", "close", 18.0, 0xa53d5a).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.player = None;
                                tracing::info!(operation = "shutdown", "Titlebar close requested");
                                cx.quit();
                            }),
                        ),
                    ),
            )
            .child(tabs)
    }

    pub(super) fn unavailable(&mut self, feature: &'static str, cx: &mut Context<Self>) {
        self.status = if crate::i18n::english() {
            format!("{feature}: this section has not been ported yet.")
        } else {
            format!("{feature}: перенос этого раздела ещё не выполнен.")
        };
        self.notice = Some(self.status.clone());
        cx.notify();
    }

    pub(super) fn navigation(&self, cx: &mut Context<Self>) -> Div {
        let expanded = self.sidebar_expanded;
        let label = |text| if expanded { text } else { "" };
        let gallery = cx.weak_entity();

        div()
            .flex()
            .flex_col()
            .w(px(if expanded { 146.0 } else { 60.0 }))
            .flex_shrink_0()
            .px(px(8.0))
            .py(px(12.0))
            .overflow_hidden()
            .rounded(px(10.0))
            .border_1()
            .border_color(rgb(LINE))
            .bg(gpui::linear_gradient(
                120.0,
                gpui::linear_color_stop(rgb(SURFACE), 0.0),
                gpui::linear_color_stop(rgb(0x10101a), 1.0),
            ))
            .child(
                navigation_button(
                    "collapse",
                    label(crate::i18n::text("Библиотека")),
                    "nav-menu",
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.sidebar_expanded = !this.sidebar_expanded;
                    cx.notify();
                })),
            )
            .child(div().h(px(12.0)).flex_shrink_0())
            .child(
                navigation_button(
                    "gallery",
                    label(crate::i18n::text("Галерея")),
                    "folder",
                    !self.settings_open
                        && !self.duplicates_open
                        && !self.health_open
                        && !self.taxonomy_open
                        && !self.stage
                        && !self.favorites_only,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.switch_workspace(false, window, cx);
                    this.favorites_only = false;
                    this.refilter(true, cx);
                })),
            )
            .child(div().h(px(4.0)).flex_shrink_0())
            .child(
                navigation_button(
                    "favorites",
                    label(crate::i18n::text("Избранное")),
                    "nav-star",
                    !self.settings_open
                        && !self.duplicates_open
                        && !self.health_open
                        && !self.taxonomy_open
                        && !self.stage
                        && self.favorites_only,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.switch_workspace(false, window, cx);
                    this.favorites_only = true;
                    this.refilter(true, cx);
                })),
            )
            .child(div().h(px(4.0)).flex_shrink_0())
            .child(
                navigation_button(
                    "tags",
                    label(crate::i18n::text("Теги")),
                    "tag",
                    self.taxonomy_open,
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_taxonomy(window, cx))),
            )
            .child(div().h(px(4.0)).flex_shrink_0())
            .child(
                navigation_button(
                    "health",
                    label(crate::i18n::text("Проверка")),
                    "warning",
                    self.health_open,
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_health(window, cx))),
            )
            .child(div().h(px(4.0)).flex_shrink_0())
            .child(
                navigation_button(
                    "duplicates-nav",
                    label(crate::i18n::text("Дубликаты")),
                    "copy",
                    self.duplicates_open,
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_duplicates(window, cx))),
            )
            .child(div().flex_1())
            .child(
                Button::new("settings")
                    .text()
                    .with_size(px(36.0))
                    .w_full()
                    .p_0()
                    .border_0()
                    .rounded(px(7.0))
                    .child(
                        navigation_button(
                            "settings-content",
                            label(crate::i18n::text("Настройки")),
                            "nav-settings",
                            self.settings_open,
                        )
                        // Button's inner label row otherwise shrink-wraps this child.
                        .w(px(if expanded { 128.0 } else { 42.0 })),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)))
                    .context_menu(move |menu, _, _| {
                        let settings = gallery.clone();
                        let files = gallery.clone();

                        menu.item(PopupMenuItem::new(crate::i18n::text("Настройки")).on_click(
                            move |_, window, cx| {
                                let _ =
                                    settings.update(cx, |this, cx| this.open_settings(window, cx));
                            },
                        ))
                        .separator()
                        .item(
                            PopupMenuItem::new(crate::i18n::text("Открыть файлы…")).on_click(
                                move |_, window, cx| {
                                    let _ =
                                        files.update(cx, |this, cx| this.choose_files(window, cx));
                                },
                            ),
                        )
                    }),
            )
    }
}
