use gpui::{Context, Div, Focusable, FontWeight, Window, div, point, prelude::*, px};
use gpui_component::input::Input;
use nexa_appearance::{Role, clear, paint};

use super::{
    ACCENT, DATA_SECTION, Gallery, INDEXING_SECTION, LINE, MUTED, SECTIONS, SURFACE,
    SettingsAction, TEXT, UPDATES_SECTION, icon, motion, text,
};

pub(super) fn small(value: impl Into<String>) -> Div {
    div()
        .text_size(px(12.0))
        .line_height(px(19.2))
        .text_color(paint(MUTED))
        .child(value.into())
}

pub(super) fn label(title: &str, description: &str) -> Div {
    described(title, text(description))
}

/// A settings row title with an already-resolved description; an empty
/// description renders no line, matching the reference `SettingsRow`.
pub(super) fn described(title: &str, description: &str) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(px(13.0))
                .line_height(px(17.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(text(title)),
        )
        .when(!description.is_empty(), |view| {
            view.child(small(description.to_owned()).mt(px(6.0)))
        })
}

pub(super) fn row(last: bool) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(24.0))
        .py(px(16.0))
        .min_w_0()
        .when(!last, |view| view.border_b_1().border_color(paint(LINE)))
}

pub(super) fn action(
    id: impl Into<gpui::ElementId>,
    title: &str,
    name: Option<&'static str>,
) -> motion::MotionDiv {
    motion::button(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .min_h(px(32.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(paint(LINE))
        .bg(paint(Role::SurfaceRaised))
        .text_color(paint(TEXT))
        .text_size(px(nexa_appearance::text::CAPTION))
        .line_height(px(13.75))
        .font_weight(FontWeight::MEDIUM)
        .flex_shrink_0()
        .cursor_pointer()
        .hover_colors(
            Some(paint(Role::SurfaceHover).into()),
            None,
            Some(paint(Role::AccentLine).into()),
        )
        .when_some(name, |view, name| {
            let size = if matches!(title, "resetDefaults" | "saveChanges") {
                15.0
            } else {
                16.0
            };
            view.child(icon(name).size(px(size)))
        })
        // An empty label child would still take a flex gap next to the icon.
        .when(!title.is_empty(), |view| view.child(text(title)))
}

impl Gallery {
    pub(super) fn settings_toggle(
        &self,
        index: usize,
        title: &str,
        description: &str,
        last: bool,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        row(last)
            .id(("settings-toggle", index))
            .cursor_pointer()
            .when(locked, |view| view.opacity(0.35).cursor_default())
            .child(label(title, description))
            .child(crate::filters::Switch {
                active: self.settings.toggles[index],
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.dialog_open {
                    return;
                }
                this.settings.toggles[index] = !this.settings.toggles[index];
                cx.notify();
            }))
    }

    pub(super) fn settings_field(
        &self,
        index: usize,
        title: &str,
        description: &str,
        width: f32,
        locked: bool,
        cx: &Context<Self>,
    ) -> Div {
        row(false).child(label(title, description)).child(
            div()
                .id(("settings-field", index))
                .track_focus(&self.settings.fields[index].focus_handle(cx))
                .w(px(width))
                .flex_shrink_0()
                .h(px(36.0))
                .border_1()
                .border_color(paint(Role::LineStrong))
                .rounded(px(6.0))
                .bg(paint(Role::SurfaceAlt))
                .focus(|style| style.border_color(paint(ACCENT)))
                .when(locked, |view| view.opacity(0.35))
                .child(
                    Input::new(&self.settings.fields[index])
                        .appearance(false)
                        .disabled(locked)
                        .h(px(34.0))
                        .text_size(px(12.0))
                        .line_height(px(15.0))
                        .px(px(11.0))
                        .py(px(9.5))
                        .text_color(paint(TEXT)),
                ),
        )
    }

    pub(super) fn settings_action_row(
        &self,
        title: &str,
        description: &str,
        button: &'static str,
        operation: SettingsAction,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = match operation {
            SettingsAction::OpenLogs => "folder",
            SettingsAction::ClearCache => "reset",
        };
        row(true).child(described(title, description)).child(
            action(button, button, Some(name))
                .when(locked, |view| view.opacity(0.35).cursor_default())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.dialog_open {
                        return;
                    }
                    match operation {
                        SettingsAction::OpenLogs => this.settings_open_logs(cx),
                        SettingsAction::ClearCache => this.settings_clear_cache(cx),
                    }
                })),
        )
    }

    fn settings_card(
        &self,
        section: usize,
        width: f32,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let group = || div().flex().flex_col().gap(px(12.0));

        match section {
            0 => group()
                .child(self.settings_path_card(0, locked, cx))
                .child(self.settings_path_card(1, locked, cx)),
            1 => self.settings_structure_card(width, locked, cx),
            INDEXING_SECTION => self.settings_indexing_card(locked, cx),
            DATA_SECTION => group()
                .child(self.settings_cache_card(locked, cx))
                .child(self.settings_catalog_card(cx))
                .child(self.settings_logs_card(locked, cx)),
            UPDATES_SECTION => self.settings_updates_card(locked, cx),
            _ => self.settings_appearance_card(locked, cx),
        }
    }

    pub(crate) fn settings_workspace(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let compact = f32::from(window.viewport_size().width) <= 1100.0;
        let active = self.settings.active_section();
        let locked = self.dialog_open;
        let mut navigation = div().flex().flex_col().gap(px(4.0));
        let mut sections = div()
            .w_full()
            .max_w(px(1040.0))
            .mx_auto()
            .px(px(24.0))
            .pt(px(16.0))
            .pb(px(24.0));
        let notice = self.settings.message.clone().unwrap_or_else(|| {
            text(if self.demo_session() {
                "previewNotice"
            } else if self.settings.saved {
                "saved"
            } else {
                "saveNotice"
            })
            .to_owned()
        });
        sections = sections.child(
            div()
                .text_color(paint(MUTED))
                .text_size(px(nexa_appearance::text::CAPTION))
                .line_height(px(15.0))
                .mb(px(16.0))
                .child(notice),
        );

        for (index, (title, name, description)) in SECTIONS.iter().copied().enumerate() {
            navigation = navigation.child(
                motion::button(("settings-section-link", index))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_h(px(36.0))
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .text_size(px(13.0))
                    .line_height(px(16.25))
                    .text_color(paint(if active == index { TEXT } else { MUTED }))
                    .cursor_pointer()
                    .hover_colors(Some(paint(Role::SurfaceRaised).into()), None, None)
                    .when(active == index, |view| {
                        view.bg(paint(Role::SurfaceHover))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(
                        icon(name)
                            .size(px(18.0))
                            .text_color(paint(if active == index { ACCENT } else { MUTED })),
                    )
                    .child(text(title))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let top = this.settings.positions[index].get() - 24.0;
                        this.settings
                            .scroll
                            .set_offset(point(px(0.0), px(-top.max(0.0))));
                        cx.notify();
                    })),
            );
            let position = self.settings.positions[index].clone();
            let scroll = self.settings.scroll.clone();
            sections = sections.child(
                div()
                    .relative()
                    .when(index > 0, |view| view.pt(px(20.0)))
                    .pb(px(20.0))
                    .border_b_1()
                    .border_color(paint(LINE))
                    .child(
                        gpui::canvas(
                            move |bounds, _, _| {
                                position.set(
                                    f32::from(
                                        bounds.origin.y
                                            - scroll.bounds().origin.y
                                            - scroll.offset().y,
                                    ) - if index > 0 { 20.0 } else { 0.0 },
                                );
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(
                        div()
                            .mb(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .text_size(px(20.0))
                                    .line_height(px(27.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(icon(name).size(px(20.0)).text_color(paint(ACCENT)))
                                    .child(text(title)),
                            )
                            .child(small(text(description)).mt(px(8.0))),
                    )
                    .child(self.settings_card(
                        index,
                        if compact { 210.0 } else { 260.0 },
                        locked,
                        cx,
                    )),
            );
        }
        sections = sections.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pt(px(20.0))
                .child(
                    action("settings-reset", "resetDefaults", Some("reset"))
                        .bg(clear())
                        .border_color(clear())
                        .px(px(0.0))
                        .text_color(paint(ACCENT))
                        .border_0()
                        .py_0()
                        .font_weight(FontWeight::NORMAL)
                        .hover_colors(None, None, None)
                        .when(locked, |view| view.opacity(0.35).cursor_default())
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.dialog_open {
                                return;
                            }
                            this.settings_reset_defaults(window, cx);
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            action("settings-cancel", "cancel", None)
                                .when(locked, |view| view.opacity(0.35).cursor_default())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.dialog_open {
                                        return;
                                    }
                                    this.settings.paths = this.settings.saved_paths.clone();
                                    this.switch_workspace(false, window, cx);
                                })),
                        )
                        .child(
                            action("settings-save", "saveChanges", Some("check"))
                                .when(locked, |view| view.opacity(0.35).cursor_default())
                                .bg(motion::Surface::gradient(
                                    120.0,
                                    paint(Role::AccentFill),
                                    paint(Role::AccentEnd),
                                ))
                                .border_color(clear())
                                .text_color(paint(Role::OnAccent))
                                .hover_colors(Some(paint(Role::AccentHover).into()), None, None)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.settings_save(window, cx);
                                })),
                        ),
                ),
        );

        div()
            .ml(px(1.0))
            .mr(px(1.0))
            .mt(px(1.0))
            .mb(px(1.0))
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .border_1()
            .border_color(paint(LINE))
            .rounded(px(10.0))
            .overflow_hidden()
            .bg(gpui::linear_gradient(
                110.0,
                gpui::linear_color_stop(paint(SURFACE), 0.0),
                gpui::linear_color_stop(paint(Role::SurfaceAlt), 1.0),
            ))
            .child(
                div()
                    .w(px(if compact { 188.0 } else { 220.0 }))
                    .h_full()
                    .flex_shrink_0()
                    .p(px(16.0))
                    .border_r_1()
                    .border_color(paint(LINE))
                    .child(
                        div()
                            .pb(px(16.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .line_height(px(19.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(text("settings")),
                            )
                            .when(self.mode == nexa_platform::config::Mode::Dev, |view| {
                                view.child(
                                    div()
                                        .mt(px(8.0))
                                        .text_size(px(nexa_appearance::text::CAPTION))
                                        .line_height(px(15.0))
                                        .text_color(paint(MUTED))
                                        .child(text("preview")),
                                )
                            }),
                    )
                    .child(navigation),
            )
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.settings.scroll)
                    .on_scroll_wheel(cx.listener(|_, _, _, cx| {
                        let id = cx.entity_id();
                        cx.defer(move |cx| cx.notify(id));
                    }))
                    .child(sections),
            )
    }
}

pub(super) fn badge(value: &str, info: bool) -> Div {
    div()
        .px(px(8.0))
        .py(px(3.0))
        .rounded_full()
        .bg(paint(if info {
            Role::InfoBg
        } else {
            Role::SurfaceHover
        }))
        .text_color(paint(if info { Role::Info } else { MUTED }))
        .text_size(px(nexa_appearance::text::CAPTION))
        .line_height(px(12.5))
        .child(value.to_owned())
}
