//! Task-scoped toast notifications.
//!
//! The reference queues result/error surfaces with actions instead of one
//! shared banner. GPUI renders a bounded stack, pauses expiry while hovered and
//! keeps error toasts until dismissed.

use std::time::{Duration, Instant};

use gpui::{Context, Div, div, prelude::*, px};

use super::{ACCENT, Gallery, LINE, MUTED, SURFACE, TEXT, shell::icon};
use crate::appearance::rgb;

const VISIBLE: Duration = Duration::from_secs(6);
const TOAST_WIDTH: f32 = 360.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastAction {
    RetryDiskSync,
    RetryLibrary,
    RetryStage,
    OpenIndexing,
}

struct Toast {
    id: u64,
    message: String,
    kind: ToastKind,
    action: Option<ToastAction>,
    persistent: bool,
    paused: bool,
    created: Instant,
}

#[derive(Default)]
pub(super) struct Toasts {
    items: Vec<Toast>,
    next_id: u64,
}

impl Toasts {
    pub(super) fn push(&mut self, kind: ToastKind, message: impl Into<String>) -> u64 {
        self.insert(kind, message.into(), None, false)
    }

    pub(super) fn push_action(
        &mut self,
        kind: ToastKind,
        message: impl Into<String>,
        action: ToastAction,
    ) -> u64 {
        self.insert(kind, message.into(), Some(action), false)
    }

    pub(super) fn push_persistent(&mut self, message: impl Into<String>) -> u64 {
        self.insert(
            ToastKind::Info,
            message.into(),
            Some(ToastAction::OpenIndexing),
            true,
        )
    }

    fn insert(
        &mut self,
        kind: ToastKind,
        message: String,
        action: Option<ToastAction>,
        persistent: bool,
    ) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.items.push(Toast {
            id,
            message,
            kind,
            action,
            persistent,
            paused: false,
            created: Instant::now(),
        });

        id
    }

    pub(super) fn update(&mut self, id: u64, message: impl Into<String>) {
        if let Some(toast) = self.items.iter_mut().find(|toast| toast.id == id) {
            toast.message = message.into();
        }
    }

    pub(super) fn finish(
        &mut self,
        id: u64,
        kind: ToastKind,
        message: impl Into<String>,
        action: Option<ToastAction>,
    ) {
        if let Some(toast) = self.items.iter_mut().find(|toast| toast.id == id) {
            toast.kind = kind;
            toast.message = message.into();
            toast.action = action;
            toast.persistent = false;
            toast.created = Instant::now();
        }
    }

    pub(super) fn dismiss(&mut self, id: u64) {
        self.items.retain(|toast| toast.id != id);
    }

    fn set_paused(&mut self, id: u64, paused: bool) {
        if let Some(toast) = self.items.iter_mut().find(|toast| toast.id == id) {
            if toast.paused && !paused {
                toast.created = Instant::now();
            }
            toast.paused = paused;
        }
    }

    fn expire(&mut self, now: Instant) -> bool {
        let before = self.items.len();
        self.items.retain(|toast| {
            toast.persistent
                || toast.paused
                || matches!(toast.kind, ToastKind::Error)
                || now.saturating_duration_since(toast.created) < VISIBLE
        });

        before != self.items.len()
    }

    fn next_delay(&self, now: Instant) -> Option<Duration> {
        self.items
            .iter()
            .filter(|toast| {
                !toast.persistent && !toast.paused && !matches!(toast.kind, ToastKind::Error)
            })
            .map(|toast| VISIBLE.saturating_sub(now.saturating_duration_since(toast.created)))
            .min()
    }
}

impl Gallery {
    pub(super) fn toast_error(&mut self, message: impl Into<String>) {
        self.toasts.push(ToastKind::Error, message);
    }

    pub(super) fn toast_notice(&mut self, message: impl Into<String>) {
        self.toasts.push(ToastKind::Info, message);
    }

    pub(super) fn schedule_toasts(&mut self, cx: &mut Context<Self>) {
        if self.toast_timer_pending {
            return;
        }
        let Some(delay) = self.toasts.next_delay(Instant::now()) else {
            return;
        };

        self.toast_timer_pending = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| {
                this.toast_timer_pending = false;
                let now = Instant::now();
                if this.toasts.expire(now) {
                    cx.notify();
                }
                this.schedule_toasts(cx);
            });
        })
        .detach();
    }

    pub(super) fn toasts_layer(&self, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .bottom(px(20.0))
            .right(px(20.0))
            .w(px(TOAST_WIDTH))
            .flex()
            .flex_col()
            .gap_2()
            .occlude()
            .children(self.toasts.items.iter().rev().map(|toast| {
                let id = toast.id;
                let action = toast.action;
                let border = match toast.kind {
                    ToastKind::Info => ACCENT,
                    ToastKind::Success => 0x4fb284,
                    ToastKind::Error => 0xa53d5a,
                };
                let mut card = div()
                    .id(("toast", id as usize))
                    .w_full()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(border))
                    .bg(rgb(SURFACE))
                    .shadow(vec![gpui::BoxShadow {
                        color: crate::appearance::rgba(0x00000080).into(),
                        offset: gpui::point(px(0.0), px(8.0)),
                        blur_radius: px(24.0),
                        spread_radius: px(0.0),
                    }])
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(rgb(TEXT))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.0))
                            .line_height(px(17.0))
                            .child(toast.message.clone()),
                    )
                    .on_hover(cx.listener(move |this, hovered, _, cx| {
                        this.toasts.set_paused(id, *hovered);
                        cx.notify();
                    }));

                if let Some(action) = action {
                    let label = match action {
                        ToastAction::RetryDiskSync
                        | ToastAction::RetryLibrary
                        | ToastAction::RetryStage => crate::i18n::text("Повторить"),
                        ToastAction::OpenIndexing => crate::i18n::text("Открыть"),
                    };
                    card = card.child(
                        super::motion::button(("toast-action", id as usize))
                            .h(px(28.0))
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(rgb(LINE))
                            .bg(rgb(0x242034))
                            .text_size(px(11.0))
                            .cursor_pointer()
                            .hover_colors(Some(rgb(0x30263e).into()), None, None)
                            .child(label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.toasts.dismiss(id);
                                match action {
                                    ToastAction::RetryDiskSync => this.request_disk_sync(cx),
                                    ToastAction::RetryLibrary => this.retry_library(cx),
                                    ToastAction::RetryStage => this.retry_stage(cx),
                                    ToastAction::OpenIndexing => {
                                        this.open_settings_at(3, window, cx)
                                    }
                                }
                                cx.notify();
                            })),
                    );
                }

                card.child(
                    super::motion::button(("toast-close", id as usize))
                        .size(px(28.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.0))
                        .text_color(rgb(MUTED))
                        .cursor_pointer()
                        .hover_colors(Some(rgb(0x242034).into()), Some(rgb(TEXT).into()), None)
                        .child(icon("close").size(px(14.0)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toasts.dismiss(id);
                            cx.notify();
                        })),
                )
            }))
    }
}
