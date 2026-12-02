//! Toast notifications matching `ToastNotifications.vue` and `useToast.ts`.
//!
//! The stack shows the indexing and disk-synchronization operation cards
//! followed by queued result toasts (oldest first, at most five). Toasts
//! expire after 4.5 s, or 10 s when they carry an action; hovering the stack
//! pauses every timer.

use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, Context, Div, SharedString, Stateful, Transformation, div, percentage,
    prelude::*, px, relative,
};

use super::{Gallery, shell::icon};
use nexa_appearance::{rgb, rgba};

const DURATION: Duration = Duration::from_millis(4500);
const ACTION_DURATION: Duration = Duration::from_millis(10_000);
const LIMIT: usize = 5;
const TOAST_WIDTH: f32 = 390.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastKind {
    Info,
    Success,
    Error,
    Update,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastAction {
    RetryLibrary,
    RetryStage,
    ViewUpdate,
    ManageCache,
}

impl ToastAction {
    fn label(self) -> &'static str {
        match self {
            Self::RetryLibrary | Self::RetryStage => nexa_util::i18n::text("Повторить"),
            Self::ViewUpdate => nexa_util::i18n::text("К обновлению"),
            Self::ManageCache => nexa_util::i18n::text("Кэш"),
        }
    }
}

struct Toast {
    id: u64,
    key: Option<&'static str>,
    message: String,
    description: Option<String>,
    kind: ToastKind,
    action: Option<ToastAction>,
    remaining: Duration,
    persistent: bool,
    started: Instant,
}

#[derive(Default)]
pub(super) struct Toasts {
    items: Vec<Toast>,
    next_id: u64,
    paused: bool,
}

impl Toasts {
    pub(super) fn push(&mut self, kind: ToastKind, message: impl Into<String>) -> u64 {
        self.insert(None, kind, message.into(), None, None, false)
    }

    /// `notify` with an `id`: replaces a toast with the same key. A persistent
    /// toast matches `duration: 0` and stays until dismissed.
    pub(super) fn push_keyed(
        &mut self,
        key: &'static str,
        kind: ToastKind,
        message: impl Into<String>,
        description: Option<String>,
        action: Option<ToastAction>,
        persistent: bool,
    ) -> u64 {
        self.items.retain(|toast| toast.key != Some(key));
        self.insert(
            Some(key),
            kind,
            message.into(),
            description,
            action,
            persistent,
        )
    }

    pub(super) fn push_action(
        &mut self,
        kind: ToastKind,
        message: impl Into<String>,
        action: ToastAction,
    ) -> u64 {
        self.insert(None, kind, message.into(), None, Some(action), false)
    }

    fn insert(
        &mut self,
        key: Option<&'static str>,
        kind: ToastKind,
        message: String,
        description: Option<String>,
        action: Option<ToastAction>,
        persistent: bool,
    ) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.items.push(Toast {
            id,
            key,
            message,
            description,
            kind,
            action,
            persistent,
            remaining: if action.is_some() {
                ACTION_DURATION
            } else {
                DURATION
            },
            started: Instant::now(),
        });
        if self.items.len() > LIMIT {
            self.items.remove(0);
        }

        id
    }

    pub(super) fn dismiss(&mut self, id: u64) {
        self.items.retain(|toast| toast.id != id);
    }

    /// `pauseToasts`: freezes the remaining time of every toast.
    fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        let now = Instant::now();
        for toast in &mut self.items {
            if paused {
                toast.remaining = toast
                    .remaining
                    .saturating_sub(now.saturating_duration_since(toast.started));
            } else {
                toast.started = now;
            }
        }
        self.paused = paused;
    }

    fn expire(&mut self, now: Instant) -> bool {
        if self.paused {
            return false;
        }
        let before = self.items.len();
        self.items.retain(|toast| {
            toast.persistent || now.saturating_duration_since(toast.started) < toast.remaining
        });

        before != self.items.len()
    }

    fn next_delay(&self, now: Instant) -> Option<Duration> {
        if self.paused {
            return None;
        }
        self.items
            .iter()
            .filter(|toast| !toast.persistent)
            .map(|toast| {
                toast
                    .remaining
                    .saturating_sub(now.saturating_duration_since(toast.started))
            })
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

    /// The startup `update-available` toast.
    pub(super) fn toast_update_available(&mut self, message: impl Into<String>) {
        self.toasts.push_keyed(
            "update-available",
            ToastKind::Update,
            message,
            Some(
                nexa_util::i18n::text(
                    "Посмотрите, что нового, и установите обновление в настройках.",
                )
                .to_owned(),
            ),
            Some(ToastAction::ViewUpdate),
            true,
        );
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

    pub(super) fn toasts_layer(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let indexing = self.settings.scan.running.then(|| self.indexing_toast(cx));
        let sync = (self.disk_sync_running || self.disk_sync_error.is_some())
            .then(|| self.disk_sync_toast(cx));

        // `.notification-stack` / `.toast-list`
        div()
            .id("notification-stack")
            .absolute()
            .bottom(px(22.0))
            .right(px(22.0))
            .w(px(TOAST_WIDTH))
            .flex()
            .flex_col()
            .gap(px(9.0))
            .on_hover(cx.listener(|this, hovered, _, cx| {
                this.toasts.set_paused(*hovered);
                if !*hovered {
                    this.schedule_toasts(cx);
                }
                cx.notify();
            }))
            .children(indexing)
            .children(sync)
            .children(self.toasts.items.iter().map(|toast| {
                let id = toast.id;
                let (name, color) = match toast.kind {
                    ToastKind::Info => ("info", 0xd0b4fa),
                    ToastKind::Success => ("check-circle", 0xb0dfc7),
                    ToastKind::Error => ("warning", 0xf292a7),
                    ToastKind::Update => ("download", 0xd0b4fa),
                };
                let group: SharedString = format!("toast-{id}").into();

                toast_card(("toast", id as usize))
                    .group(group.clone())
                    .child(icon(name).size(px(18.0)).text_color(rgb(color)))
                    .child(toast_content(&toast.message, toast.description.clone()))
                    .children(toast.action.map(|action| {
                        toast_action(("toast-action", id as usize), action.label()).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.toasts.dismiss(id);
                                match action {
                                    ToastAction::RetryLibrary => this.retry_library(cx),
                                    ToastAction::RetryStage => this.retry_stage(cx),
                                    ToastAction::ViewUpdate => this.open_settings_at(7, window, cx),
                                    ToastAction::ManageCache => {
                                        this.open_settings_at(4, window, cx)
                                    }
                                }
                                cx.notify();
                            }),
                        )
                    }))
                    .child(
                        // `.toast-dismiss`: revealed while the card is hovered.
                        div()
                            .id(("toast-close", id as usize))
                            .absolute()
                            .top(px(-5.0))
                            .left(px(-5.0))
                            .size(px(22.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(0x514361))
                            .bg(rgb(0x1a1827))
                            .text_color(rgb(0xa39bb5))
                            .opacity(0.0)
                            .group_hover(group, |style| style.opacity(1.0))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(0x242034)).text_color(rgb(0xeeedf6)))
                            .child(icon("close").size(px(14.0)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toasts.dismiss(id);
                                cx.notify();
                            })),
                    )
            }))
    }

    /// `file-indexing` operation card.
    fn indexing_toast(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let scan = &self.settings.scan;
        let message = if scan.message.contains("stage") {
            nexa_util::i18n::text("Сканирование входящих…").to_owned()
        } else if scan.message.contains("library") {
            nexa_util::i18n::text("Сканирование библиотеки…").to_owned()
        } else {
            scan.message.clone()
        };
        let counts = if nexa_util::i18n::english() {
            format!(
                "Files: {} · Processed: {} · Issues: {}",
                scan.scanned, scan.extracted, scan.errors
            )
        } else {
            format!(
                "Файлов: {} · Обработано: {} · Проблем: {}",
                scan.scanned, scan.extracted, scan.errors
            )
        };

        toast_card("toast-indexing")
            .child(spinner("indexing-spinner", 0xd0b4fa))
            .child(
                toast_content(nexa_util::i18n::text("Индексация файлов"), Some(message))
                    .child(description(counts))
                    .child(progress("indexing-progress", None)),
            )
            .child(
                toast_action("toast-indexing-details", nexa_util::i18n::text("Подробнее"))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_settings_at(3, window, cx)),
                    ),
            )
    }

    /// `disk-sync` operation card.
    fn disk_sync_toast(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let status = &self.disk_sync_status;
        let error = self.disk_sync_error.clone();
        let failed = error.is_some();
        let description_text = match error {
            Some(error) => error,
            None if status.total > 0 => {
                if nexa_util::i18n::english() {
                    format!(
                        "Disk synchronization: {} / {}",
                        status.completed, status.total
                    )
                } else {
                    format!(
                        "Синхронизация с диском: {} / {}",
                        status.completed, status.total
                    )
                }
            }
            None => nexa_util::i18n::text("Подготовка синхронизации с диском…").to_owned(),
        };
        let value = (status.total > 0 || failed).then(|| {
            let total = status.total.max(1);
            status.completed.min(total) as f32 / total as f32
        });

        toast_card("toast-disk-sync")
            .child(if failed {
                icon("warning")
                    .size(px(18.0))
                    .text_color(rgb(0xf292a7))
                    .into_any_element()
            } else {
                spinner("disk-sync-spinner", 0xd0b4fa).into_any_element()
            })
            .child(
                toast_content(
                    nexa_util::i18n::text(if failed {
                        "Синхронизация приостановлена"
                    } else {
                        "Синхронизация файлов"
                    }),
                    Some(description_text),
                )
                .child(progress("disk-sync-progress", value)),
            )
            .when(failed, |card| {
                card.child(
                    toast_action("toast-disk-sync-retry", nexa_util::i18n::text("Повторить"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.request_disk_sync(cx);
                            cx.notify();
                        })),
                )
            })
    }
}

/// `.toast-card`
fn toast_card(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .flex_shrink_0()
        .gap(px(12.0))
        .w_full()
        .p(px(16.0))
        .border_1()
        .border_color(rgb(0x514361))
        .rounded(px(12.0))
        .bg(gpui::linear_gradient(
            125.0,
            gpui::linear_color_stop(rgb(0x1a1827), 0.0),
            gpui::linear_color_stop(rgb(0x141420), 1.0),
        ))
        .text_color(rgb(0xeeedf6))
        .text_size(px(12.0))
        .shadow(vec![gpui::BoxShadow {
            color: rgba(0x0000004d).into(),
            offset: gpui::point(px(0.0), px(6.0)),
            blur_radius: px(18.0),
            spread_radius: px(0.0),
        }])
        .occlude()
}

/// `.toast-content` with `.toast-title` and an optional `.toast-description`.
fn toast_content(title: &str, detail: Option<String>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(px(12.0))
                .line_height(px(18.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .whitespace_normal()
                .child(title.to_owned()),
        )
        .children(detail.map(description))
}

fn description(text: String) -> Div {
    div()
        .mt(px(3.0))
        .text_size(px(11.0))
        .line_height(px(16.5))
        .text_color(rgb(0xa39bb5))
        .whitespace_normal()
        .child(text)
}

/// `.toast-action`
fn toast_action(id: impl Into<gpui::ElementId>, label: &str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .max_w(px(115.0))
        .px(px(10.0))
        .py(px(7.0))
        .border_1()
        .border_color(rgb(0x6d5aa4))
        .rounded(px(6.0))
        .bg(rgb(0x2c2644))
        .text_color(rgb(0xd0b4fa))
        .text_size(px(11.0))
        .line_height(px(13.75))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|style| style.bg(rgb(0x372f56)))
        .child(label.to_owned())
}

/// `.toast-spinner`: the loader icon turning once every 1.2 s.
fn spinner(id: &'static str, color: u32) -> impl IntoElement {
    icon("loader")
        .size(px(18.0))
        .text_color(rgb(color))
        .with_animation(
            id,
            Animation::new(Duration::from_millis(1200)).repeat(),
            |icon, delta| icon.transform(Transformation::rotate(percentage(delta))),
        )
}

/// `.toast-operation progress`: determinate when `value` is known, otherwise
/// the indeterminate WebView bar.
fn progress(id: &'static str, value: Option<f32>) -> Div {
    let track = div()
        .relative()
        .mt(px(10.0))
        .w_full()
        .h(px(6.0))
        .rounded(px(3.0))
        .overflow_hidden()
        .bg(rgb(0x30263e));

    match value {
        Some(value) => track.child(
            div()
                .h_full()
                .w(relative(value.clamp(0.0, 1.0)))
                .rounded(px(3.0))
                .bg(rgb(0xd0b4fa)),
        ),
        None => track.child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(relative(0.3))
                .rounded(px(3.0))
                .bg(rgb(0xd0b4fa))
                .with_animation(
                    id,
                    Animation::new(Duration::from_millis(1500)).repeat(),
                    |bar, delta| bar.left(relative(delta * 1.3 - 0.3)),
                ),
        ),
    }
}
