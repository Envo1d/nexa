//! The "Видео от" and "Фото от" threshold selectors of the Large files screen.

use gpui::{
    Animation, AnimationExt, App, BoxShadow, Context, Focusable, IntoElement, RenderOnce,
    WeakEntity, Window, div, point, prelude::*, px,
};
use gpui_component::{Selectable, popover::Popover};
use nexa_appearance::{Role, paint, tint};
use nexa_platform::config::LargeFilePrefs;

use super::threshold_label;
use crate::{ACCENT, Gallery, MUTED, TEXT, motion, shell::icon};

/// Thresholds a selector offers.
fn choices(video: bool) -> &'static [u64] {
    if video {
        LargeFilePrefs::VIDEO_CHOICES_MB
    } else {
        LargeFilePrefs::PHOTO_CHOICES_MB
    }
}

fn current(video: bool, prefs: LargeFilePrefs) -> u64 {
    if video {
        prefs.video_mb
    } else {
        prefs.photo_mb
    }
}

impl Gallery {
    pub(super) fn large_file_threshold_select(
        &self,
        video: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let slot = usize::from(!video);
        let options = choices(video);
        let selected_value = current(video, self.settings.store.large_files_prefs());
        let selected = options.iter().position(|value| *value == selected_value);
        let open = self.large_files.select_open[slot];
        let gallery = cx.weak_entity();
        let open_gallery = gallery.clone();

        Popover::new(if video {
            "large-video-select"
        } else {
            "large-photo-select"
        })
        .appearance(false)
        .open(open)
        .on_open_change(move |opened, window, cx| {
            let _ = open_gallery.update(cx, |this, cx| {
                let view = &mut this.large_files;
                view.select_open[slot] = *opened;
                view.select_active[slot] = selected.unwrap_or(0);

                if !opened {
                    view.select_focus[slot].focus(window, cx);
                }

                cx.notify();
            });
        })
        .trigger(Trigger {
            gallery: gallery.clone(),
            video,
            label: threshold_label(selected_value),
            open,
            focus: self.large_files.select_focus[slot].clone(),
        })
        // Popover adds a 4px anchor offset; the board leaves 6px.
        .pt(px(2.0))
        .content(move |state, window, cx| {
            state.focus_handle(cx).focus(window, cx);

            let Some(entity) = gallery.upgrade() else {
                return div().id("large-select-unavailable").into_any_element();
            };
            let active = entity.read(cx).large_files.select_active[slot];
            let key_gallery = gallery.clone();

            div()
                .id("large-select-options")
                .track_focus(&state.focus_handle(cx))
                .flex()
                .flex_col()
                .w(px(150.0))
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
                .on_key_down(
                    cx.listener(move |state, event: &gpui::KeyDownEvent, window, cx| {
                        let key = event.keystroke.key.as_str();
                        if key == "tab" {
                            state.dismiss(window, cx);
                            return;
                        }

                        if !matches!(key, "up" | "down" | "home" | "end" | "enter" | "space") {
                            return;
                        }

                        let choose = matches!(key, "enter" | "space");
                        let count = options.len();
                        let _ = key_gallery.update(cx, |this, cx| {
                            let view = &mut this.large_files;
                            let active = view.select_active[slot];
                            view.select_active[slot] = match key {
                                "up" => (active + count - 1) % count,
                                "down" => (active + 1) % count,
                                "home" => 0,
                                "end" => count - 1,
                                _ => active,
                            };

                            if choose {
                                let megabytes = options[view.select_active[slot]];
                                this.choose_large_file_threshold(video, megabytes, cx);
                            }

                            cx.notify();
                        });

                        if choose {
                            state.dismiss(window, cx);
                        }

                        cx.stop_propagation();
                    }),
                )
                .children(options.iter().enumerate().map(|(index, megabytes)| {
                    let hover_gallery = gallery.clone();
                    let click_gallery = gallery.clone();
                    let megabytes = *megabytes;

                    div()
                        .id(("large-select-option", index))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .px(px(7.0))
                        .py(px(9.0))
                        .rounded(px(5.0))
                        .text_size(px(nexa_appearance::text::CAPTION))
                        .line_height(px(15.0))
                        .text_color(paint(if Some(index) == selected {
                            ACCENT
                        } else {
                            TEXT
                        }))
                        .when(index == active, |view| view.bg(paint(Role::AccentSoft)))
                        .cursor_pointer()
                        .child(threshold_label(megabytes))
                        .when(Some(index) == selected, |view| {
                            view.child(icon("check").size(px(14.0)))
                        })
                        .on_hover(move |hovered, _, cx| {
                            if !hovered {
                                return;
                            }

                            let _ = hover_gallery.update(cx, |this, cx| {
                                if this.large_files.select_active[slot] != index {
                                    this.large_files.select_active[slot] = index;
                                    cx.notify();
                                }
                            });
                        })
                        .on_click(cx.listener(move |state, _, window, cx| {
                            let _ = click_gallery.update(cx, |this, cx| {
                                this.choose_large_file_threshold(video, megabytes, cx);
                            });
                            state.dismiss(window, cx);
                        }))
                }))
                .with_animation(
                    "large-select-entrance",
                    Animation::new(std::time::Duration::from_millis(if motion::enabled() {
                        150
                    } else {
                        1
                    }))
                    .with_easing(motion::ease),
                    |view, progress| view.opacity(progress).top(px(-4.0 * (1.0 - progress))),
                )
                .into_any_element()
        })
    }
}

#[derive(IntoElement)]
struct Trigger {
    gallery: WeakEntity<Gallery>,
    video: bool,
    label: String,
    open: bool,
    focus: gpui::FocusHandle,
}

impl Selectable for Trigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Trigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let slot = usize::from(!self.video);
        let video = self.video;

        motion::button(if video {
            "large-video-trigger"
        } else {
            "large-photo-trigger"
        })
        .track_focus(&self.focus)
        .tab_index(0)
        .flex()
        .items_center()
        .gap(px(8.0))
        .h(px(32.0))
        .px(px(10.0))
        .rounded(px(nexa_appearance::radius::MD))
        .border_1()
        .border_color(paint(if self.open { ACCENT } else { Role::Line }))
        .bg(paint(Role::SurfaceRaised))
        .text_size(px(nexa_appearance::text::SMALL))
        .text_color(paint(TEXT))
        .whitespace_nowrap()
        .cursor_pointer()
        .child(self.label)
        .child(icon("down").size(px(14.0)).text_color(paint(MUTED)))
        .on_key_down(move |event, _, cx| {
            if matches!(
                event.keystroke.key.as_str(),
                "enter" | "space" | "up" | "down"
            ) {
                let _ = self.gallery.update(cx, |this, cx| {
                    let selected = current(video, this.settings.store.large_files_prefs());
                    this.large_files.select_open[slot] = true;
                    this.large_files.select_active[slot] = choices(video)
                        .iter()
                        .position(|value| *value == selected)
                        .unwrap_or(0);
                    cx.notify();
                });
                cx.stop_propagation();
            }
        })
    }
}
