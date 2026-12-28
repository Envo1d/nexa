//! Showing the files of the current view, or the selected ones, one by one.
//! Images stay for the chosen interval and videos play to their end.

use std::{path::PathBuf, time::Duration};

use gpui::{BoxShadow, Context, Div, FontWeight, Window, div, point, prelude::*, px};
use nexa_appearance::{Role, paint, radius, text, tint};

use super::presentation::glyph_button;
use crate::{Gallery, controls, motion, shell::icon};

pub(crate) const INTERVALS: [u64; 4] = [3, 5, 10, 20];
pub(crate) const DEFAULT_INTERVAL: u64 = 5;

/// Width a side panel takes from the picture, with its margins.
const PANEL_SPACE: f32 = 400.0;

pub(crate) struct Slideshow {
    /// The selected files; `None` shows the whole view.
    files: Option<Vec<PathBuf>>,
    paused: bool,
    /// Replaces a waiting timer.
    timer: u64,
    /// The folded interval list next to a side panel is open.
    choosing_interval: bool,
}

impl Slideshow {
    pub(super) fn paused(&self) -> bool {
        self.paused
    }

    /// The files of a slideshow over a selection.
    pub(super) fn files(&self) -> Option<&[PathBuf]> {
        self.files.as_deref()
    }
}

/// The position after `current`, starting over at the end.
pub(super) fn following(order: &[usize], current: Option<usize>) -> Option<usize> {
    let next = order
        .iter()
        .position(|index| Some(*index) == current)
        .map_or(0, |position| (position + 1) % order.len().max(1));

    order.get(next).copied()
}

impl Gallery {
    /// Starts over the selection when several files are selected, otherwise
    /// over the current view.
    pub(crate) fn start_slideshow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stage {
            return;
        }

        let selected: Vec<usize> = self
            .visible
            .iter()
            .copied()
            .filter(|index| self.selection.contains(index))
            .collect();
        let selected = (selected.len() > 1).then_some(selected);
        let first = match &selected {
            Some(selected) => selected.first().copied(),
            None => self
                .selected
                .filter(|index| self.visible.contains(index))
                .or_else(|| self.visible.first().copied()),
        };
        let Some(first) = first else {
            return;
        };
        let files = selected.map(|selected| {
            selected
                .iter()
                .map(|&index| self.entries[index].path.clone())
                .collect()
        });

        tracing::info!(
            operation = "viewer_slideshow",
            selection = files.is_some(),
            "Slideshow started"
        );
        self.slideshow = Some(Slideshow {
            files,
            paused: false,
            timer: 0,
            choosing_interval: false,
        });
        self.selected = Some(first);
        self.open_viewer(window, cx);
    }

    pub(super) fn stop_slideshow(&mut self, cx: &mut Context<Self>) {
        if self.slideshow.take().is_some() {
            tracing::info!(operation = "viewer_slideshow", "Slideshow stopped");
            cx.notify();
        }
    }

    /// Starts or stops the slideshow from the open file.
    pub(super) fn toggle_slideshow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.slideshow.is_some() {
            self.stop_slideshow(cx);
            return;
        }
        if self.stage {
            return;
        }

        self.slideshow = Some(Slideshow {
            files: None,
            paused: false,
            timer: 0,
            choosing_interval: false,
        });

        tracing::info!(operation = "viewer_slideshow", "Slideshow started");

        if self.selected.is_some_and(|index| self.entries[index].video) {
            // A finished or repeating video would otherwise never move on.
            if let Some(player) = &self.player {
                player.update(cx, |player, cx| player.play(cx));
            }
        } else {
            self.schedule_slide(window, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_slideshow_pause(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slideshow) = self.slideshow.as_mut() else {
            return;
        };
        slideshow.paused = !slideshow.paused;
        slideshow.timer += 1;
        let paused = slideshow.paused;

        let video = self.selected.is_some_and(|index| self.entries[index].video);
        if video {
            if let Some(player) = &self.player
                && player.read(cx).playing(cx) == paused
            {
                player.update(cx, |player, cx| player.toggle_playback(cx));
            }
        } else if !paused {
            self.schedule_slide(window, cx);
        }
        cx.notify();
    }

    /// Waits for the interval, then shows the next file. Called once the open
    /// image is ready, so a slow disk does not shorten its time on screen.
    pub(super) fn schedule_slide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slideshow) = self.slideshow.as_mut() else {
            return;
        };
        if slideshow.paused {
            return;
        }
        slideshow.timer += 1;
        let timer = slideshow.timer;
        let generation = self.viewer_state.generation;
        let interval = Duration::from_secs(self.slideshow_interval);

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(interval).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let current = this.viewer
                    && this.viewer_state.generation == generation
                    && this
                        .slideshow
                        .as_ref()
                        .is_some_and(|slideshow| slideshow.timer == timer);
                if current {
                    this.advance_slide(window, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn advance_slide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slideshow) = &self.slideshow else {
            return;
        };
        if slideshow.paused {
            return;
        }
        if self.viewer_state.saving {
            self.schedule_slide(window, cx);
            return;
        }

        let order = match &slideshow.files {
            Some(files) => files
                .iter()
                .filter_map(|file| self.entries.iter().position(|entry| entry.path == *file))
                .collect(),
            None => self.visible.clone(),
        };
        let at_end = order.last().copied() == self.selected;
        let more = slideshow.files.is_none()
            && if self.stage {
                self.stage_browse.has_more
            } else {
                self.library_has_more
            };

        if at_end && more {
            // The next page is on its way; try again after another interval.
            if self.stage {
                self.load_more_stage(cx);
            } else {
                self.load_more_library(cx);
            }
            self.schedule_slide(window, cx);
            return;
        }

        let Some(next) = following(&order, self.selected) else {
            self.stop_slideshow(cx);
            return;
        };
        self.selected = Some(next);
        self.open_viewer(window, cx);
    }

    /// A file that cannot be shown is passed over after the interval.
    pub(super) fn slide_past_error(&mut self, cx: &mut Context<Self>) {
        if self.slideshow.is_none() {
            return;
        }
        let Some(window) = self.viewer_state.window else {
            return;
        };
        let gallery = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = gallery.update(cx, |this, cx| this.schedule_slide(window, cx));
            });
        });
    }

    /// The header button, which also stops a running slideshow.
    pub(super) fn viewer_slideshow_button(&self) -> motion::MotionDiv {
        let running = self.slideshow.is_some();
        let label = if running {
            nexa_util::i18n::text("Остановить слайд-шоу")
        } else {
            nexa_util::i18n::text("Слайд-шоу · S")
        };
        let button = glyph_button("viewer-slideshow", "play", label, false, 18.0);

        if running {
            controls::primary(button)
        } else {
            button
        }
    }

    /// Pause, interval and stop, over the picture.
    pub(super) fn slideshow_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let slideshow = self.slideshow.as_ref()?;
        if self.viewer_state.fullscreen && !slideshow.paused {
            return None;
        }

        let paused = slideshow.paused;
        let (glyph, label) = if paused {
            ("play", nexa_util::i18n::text("Продолжить слайд-шоу"))
        } else {
            ("pause", nexa_util::i18n::text("Пауза слайд-шоу"))
        };
        let pause = controls::primary(glyph_button("slideshow-pause", glyph, label, false, 18.0))
            .rounded_full()
            .on_click(cx.listener(|this, _, window, cx| this.toggle_slideshow_pause(window, cx)));
        let stop = glyph_button(
            "slideshow-stop",
            "close",
            nexa_util::i18n::text("Остановить слайд-шоу"),
            false,
            18.0,
        )
        .on_click(cx.listener(|this, _, _, cx| this.stop_slideshow(cx)));
        // A side panel takes part of the picture, so the intervals fold away.
        let beside_panel = self.viewer_state.panel.is_some();
        let intervals = if beside_panel {
            self.folded_intervals(slideshow.choosing_interval, cx)
        } else {
            self.interval_segments(cx)
        };
        let paused_note = paused.then(|| {
            div()
                .text_size(px(text::CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(paint(Role::Warning))
                .child(nexa_util::i18n::text("Пауза"))
        });

        Some(
            div()
                .absolute()
                .top(px(12.0))
                .left_0()
                .right(px(if beside_panel { PANEL_SPACE } else { 0.0 }))
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .px(px(10.0))
                        .py(px(8.0))
                        .occlude()
                        .rounded(px(radius::LG))
                        .border_1()
                        .border_color(paint(Role::LineStrong))
                        .bg(tint(Role::Surface, 0xf0))
                        .text_color(paint(Role::Text))
                        .shadow(vec![BoxShadow {
                            color: tint(Role::Shadow, 0x80).into(),
                            offset: point(px(0.0), px(12.0)),
                            blur_radius: px(32.0),
                            spread_radius: px(0.0),
                            inset: false,
                        }])
                        .child(pause)
                        .children(paused_note)
                        .child(intervals)
                        .child(stop),
                ),
        )
    }

    fn interval_segments(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .p(px(3.0))
            .rounded(px(radius::MD))
            .bg(paint(Role::SurfaceRaised))
            .children(INTERVALS.into_iter().enumerate().map(|(index, seconds)| {
                self.interval_choice(("slideshow-interval", index), seconds, cx)
            }))
    }

    fn folded_intervals(&self, open: bool, cx: &mut Context<Self>) -> Div {
        let current = motion::button("slideshow-interval-list")
            .keyboard_focus(true)
            .flex()
            .items_center()
            .gap(px(4.0))
            .h(px(28.0))
            .px(px(10.0))
            .rounded(px(radius::SM))
            .bg(paint(Role::SurfaceRaised))
            .text_size(px(text::CAPTION))
            .cursor_pointer()
            .child(seconds_label(self.slideshow_interval))
            .child(icon("down").size(px(14.0)))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(slideshow) = this.slideshow.as_mut() {
                    slideshow.choosing_interval = !slideshow.choosing_interval;
                    cx.notify();
                }
            }));
        let list = open.then(|| {
            div()
                .absolute()
                .top(px(40.0))
                .left_0()
                .flex()
                .flex_col()
                .p(px(3.0))
                .occlude()
                .rounded(px(radius::MD))
                .border_1()
                .border_color(paint(Role::LineStrong))
                .bg(paint(Role::SurfaceRaised))
                .children(INTERVALS.into_iter().enumerate().map(|(index, seconds)| {
                    self.interval_choice(("slideshow-interval-item", index), seconds, cx)
                }))
        });

        div().relative().child(current).children(list)
    }

    fn interval_choice(
        &self,
        id: (&'static str, usize),
        seconds: u64,
        cx: &mut Context<Self>,
    ) -> motion::MotionDiv {
        let chosen = self.slideshow_interval == seconds;

        motion::button(id)
            .keyboard_focus(true)
            .flex()
            .items_center()
            .h(px(28.0))
            .px(px(10.0))
            .rounded(px(radius::SM))
            .text_size(px(text::CAPTION))
            .whitespace_nowrap()
            .cursor_pointer()
            .text_color(paint(if chosen {
                Role::TextAccent
            } else {
                Role::Muted
            }))
            .when(chosen, |view| {
                view.bg(paint(Role::AccentSoft))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .child(seconds_label(seconds))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.slideshow_interval = seconds;
                if let Some(slideshow) = this.slideshow.as_mut() {
                    slideshow.choosing_interval = false;
                }
                let image = this
                    .selected
                    .is_some_and(|index| !this.entries[index].video);
                if image {
                    this.schedule_slide(window, cx);
                }
                cx.notify();
            }))
    }
}

fn seconds_label(seconds: u64) -> String {
    nexa_util::i18n::text("{seconds} с").replace("{seconds}", &seconds.to_string())
}
