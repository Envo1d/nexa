use gpui::{Context, Div, Focusable, FontWeight, Window, div, prelude::*, px};
use gpui_component::input::Input;
use nexa_appearance::{Role, paint, radius};

use super::{
    ACCENT, DATA_SECTION, Gallery, INDEXING_SECTION, LINE, MUTED, SECTIONS, SURFACE,
    SettingsAction, TEXT, UPDATES_SECTION, icon, motion, text,
};
use crate::controls;

const SECTION_LINKS: [&str; 6] = [
    "settings-section-0",
    "settings-section-1",
    "settings-section-2",
    "settings-section-3",
    "settings-section-4",
    "settings-section-5",
];

/// Top of a section entry in the Settings sidebar, below the back control
/// (40 px, its 8 px margin and the column gap).
pub(crate) fn section_top(index: usize) -> f32 {
    52.0 + index as f32 * crate::shell::ENTRY_STEP
}

/// A muted 13 px line.
pub(super) fn small(value: impl Into<String>) -> Div {
    div()
        .text_size(px(nexa_appearance::text::SMALL))
        .line_height(px(18.0))
        .text_color(paint(MUTED))
        .child(value.into())
}

pub(super) fn label(title: &str, description: &str) -> Div {
    described(text(title), text(description))
}

/// A settings row title with an already-resolved description; an empty
/// description renders no line.
pub(super) fn described(title: &str, description: &str) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .text_size(px(nexa_appearance::text::BODY))
                .line_height(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        )
        .when(!description.is_empty(), |view| {
            view.child(small(description.to_owned()))
        })
}

/// One row of a settings panel; `last` drops the divider.
pub(super) fn row(last: bool) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .p(px(16.0))
        .min_w_0()
        .when(!last, |view| view.border_b_1().border_color(paint(LINE)))
}

/// The bordered panel that groups rows.
pub(super) fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .overflow_hidden()
        .border_1()
        .border_color(paint(LINE))
        .rounded(px(radius::LG))
        .bg(nexa_appearance::pane(SURFACE))
}

/// A secondary button with an optional glyph; `title` is a text key.
pub(super) fn action(
    id: impl Into<gpui::ElementId>,
    title: &str,
    name: Option<&'static str>,
) -> motion::MotionDiv {
    controls::button(id, "")
        .when_some(name, |view, name| view.child(icon(name).size(px(16.0))))
        // An empty label child would still take a flex gap next to the icon.
        .when(!title.is_empty(), |view| view.child(text(title)))
}

/// A bordered note line with a leading glyph.
pub(super) fn notice(name: &'static str, color: Role, value: impl Into<String>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(14.0))
        .py(px(12.0))
        .border_1()
        .border_color(paint(LINE))
        .rounded(px(radius::MD))
        .bg(paint(Role::SurfaceAlt))
        .child(icon(name).size(px(16.0)).text_color(paint(color)))
        .child(small(value))
}

/// A thin progress track.
pub(super) fn track(fraction: f32, fill: Role) -> Div {
    div()
        .h(px(6.0))
        .w_full()
        .rounded_full()
        .overflow_hidden()
        .bg(paint(Role::SurfacePressed))
        .child(
            div()
                .h_full()
                .w(gpui::relative(fraction.clamp(0.0, 1.0)))
                .rounded_full()
                .bg(paint(fill)),
        )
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
                .h(px(controls::BUTTON_HEIGHT))
                .border_1()
                .border_color(paint(Role::Line))
                .rounded(px(radius::MD))
                .bg(paint(Role::SurfaceAlt))
                .focus(|style| style.border_color(paint(ACCENT)))
                .when(locked, |view| view.opacity(0.35))
                .child(
                    Input::new(&self.settings.fields[index])
                        .appearance(false)
                        .disabled(locked)
                        .h(px(controls::BUTTON_HEIGHT - 2.0))
                        .text_size(px(nexa_appearance::text::BODY))
                        .line_height(px(16.0))
                        .px(px(11.0))
                        .py_0()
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
            SettingsAction::ClearCache => "trash",
        };
        row(true).child(described(text(title), description)).child(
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

    /// Whether the edited values differ from the saved configuration.
    pub(super) fn settings_dirty(&self, cx: &Context<Self>) -> bool {
        self.settings_draft(cx) != *self.settings.store.config()
    }

    fn settings_page(&self, section: usize, locked: bool, cx: &mut Context<Self>) -> Div {
        let group = || div().flex().flex_col().gap(px(16.0));

        match section {
            0 => self.settings_folders_page(locked, cx),
            1 => self.settings_structure_page(locked, cx),
            INDEXING_SECTION => self.settings_indexing_page(locked, cx),
            DATA_SECTION => group()
                .child(self.settings_group(
                    nexa_util::i18n::text("Кэш"),
                    self.settings_cache_card(locked, cx),
                ))
                .child(self.settings_group(
                    nexa_util::i18n::text("Копии каталога"),
                    self.settings_catalog_card(cx),
                ))
                .child(self.settings_group(
                    nexa_util::i18n::text("Видео"),
                    self.settings_ffmpeg_card(locked, cx),
                ))
                .child(self.settings_group(
                    nexa_util::i18n::text("Журналы"),
                    self.settings_logs_card(locked, cx),
                )),
            UPDATES_SECTION => self.settings_updates_page(locked, cx),
            _ => self.settings_appearance_card(locked, cx),
        }
    }

    /// A captioned group of panels.
    fn settings_group(&self, caption: &str, body: Div) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(nexa_appearance::text::SMALL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(paint(MUTED))
                    .child(caption.to_owned()),
            )
            .child(body)
    }

    /// The sidebar shown while Settings is open: a back control, the section
    /// list and the application version, as drawn on the Settings board.
    pub(crate) fn settings_navigation(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let active = self.settings.section.min(SECTIONS.len() - 1);
        let width = crate::layout::sidebar_width(f32::from(window.viewport_size().width));
        let back = motion::button("settings-back")
            .keyboard_focus(true)
            .flex()
            .items_center()
            .w_full()
            .h(px(40.0))
            .flex_shrink_0()
            .px(px(12.0))
            .mb(px(8.0))
            .gap(px(10.0))
            .rounded(px(radius::MD))
            .text_size(px(nexa_appearance::text::TITLE))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(paint(TEXT))
            .cursor_pointer()
            .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
            .child(icon("arrow-left").size(px(18.0)).text_color(paint(MUTED)))
            .child(text("settingsTitle"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.switch_workspace(false, window, cx);
                this.favorites_only = false;
                this.refilter(true, cx);
            }));
        let marker = self.section_marker.current();
        let mut navigation = div()
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .w(px(width))
            .flex_shrink_0()
            .pr(px(8.0))
            .pb(px(12.0))
            .gap(px(4.0))
            .child(crate::shell::navigation_marker(marker))
            .child(back);

        for (index, (name, glyph, _)) in SECTIONS.iter().copied().enumerate() {
            navigation = navigation.child(
                crate::shell::navigation_button(
                    SECTION_LINKS[index],
                    text(name),
                    glyph,
                    active == index,
                    crate::shell::marker_cover(marker, section_top(index)),
                    None,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.section = index;
                    cx.notify();
                })),
            );
        }

        navigation.child(div().flex_1()).child(
            div()
                .px(px(12.0))
                .pb(px(8.0))
                .text_size(px(nexa_appearance::text::CAPTION))
                .text_color(paint(MUTED))
                .child(format!("Nexa {}", self.app_version)),
        )
    }

    pub(crate) fn settings_workspace(&self, _: &Window, cx: &mut Context<Self>) -> Div {
        let active = self.settings.section.min(SECTIONS.len() - 1);
        let locked = self.dialog_open;
        let dirty = self.settings_dirty(cx);
        let (title, _, description) = SECTIONS[active];
        let mut page = div()
            .w(px(720.0))
            .max_w_full()
            .mx_auto()
            .p(px(24.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::HEADING))
                            .line_height(px(28.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text(title)),
                    )
                    .child(small(text(description))),
            );
        if self.demo_session() {
            page = page.child(notice("info", Role::Accent, text("previewNotice")));
        }
        if let Some(message) = self.settings.message.clone() {
            page = page.child(notice("triangle-alert", Role::Warning, message));
        } else if self.settings.saved && !dirty {
            page = page.child(notice("circle-check", Role::Success, text("saved")));
        }
        page = page.child(self.settings_page(active, locked, cx));

        let save = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(12.0))
            .h(px(64.0))
            .px(px(24.0))
            .border_t_1()
            .border_color(paint(LINE))
            .child(
                icon("triangle-alert")
                    .size(px(16.0))
                    .text_color(paint(Role::Warning)),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(nexa_appearance::text::SMALL))
                    .text_color(paint(Role::Warning))
                    .child(nexa_util::i18n::text("Есть несохранённые изменения")),
            )
            .child(
                action("settings-cancel", "cancel", None)
                    .when(locked, |view| view.opacity(0.35).cursor_default())
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.dialog_open {
                            return;
                        }
                        this.settings.paths = this.settings.saved_paths.clone();
                        this.settings_load_draft(window, cx);
                        cx.notify();
                    })),
            )
            .child(
                controls::primary(action("settings-save", "saveChanges", Some("check")))
                    .when(locked, |view| view.opacity(0.35).cursor_default())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings_save(window, cx);
                    })),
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
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("settings-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.settings.scroll)
                            .child(page),
                    )
                    .when(dirty, |view| view.child(save)),
            )
    }
}

pub(super) fn badge(value: &str, info: bool) -> Div {
    div()
        .px(px(8.0))
        .py(px(3.0))
        .rounded_full()
        .bg(if info {
            paint(Role::InfoBg)
        } else {
            paint(Role::SurfaceHover)
        })
        .text_color(paint(if info { Role::Info } else { MUTED }))
        .text_size(px(nexa_appearance::text::CAPTION))
        .line_height(px(12.5))
        .child(value.to_owned())
}
