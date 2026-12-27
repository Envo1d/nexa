//! Toast notifications.
//!
//! The stack shows the indexing and disk-synchronization operation cards
//! followed by queued result toasts (oldest first, at most five). Toasts
//! expire after 4.5 s, or 10 s when they carry an action; hovering the stack
//! pauses every timer. A toast slides in from the right, shows its remaining
//! lifetime as a bar and slides out before it is removed.

use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, Context, Div, SharedString, Stateful, Transformation, div,
    percentage, prelude::*, px, relative,
};
use nexa_appearance::{Role, paint, tint};
use nexa_library::{library_metadata::Undo, thumbnails::pregeneration::Progress};

use super::{
    Gallery, motion,
    settings::{DATA_SECTION, INDEXING_SECTION, UPDATES_SECTION},
    shell::icon,
};

const DURATION: Duration = Duration::from_millis(4500);
const ACTION_DURATION: Duration = Duration::from_millis(10_000);
const LIMIT: usize = 5;
const TOAST_WIDTH: f32 = 390.0;
/// Time a toast takes to slide in or out.
const SLIDE_DURATION: Duration = Duration::from_millis(180);
const SLIDE_DISTANCE: f32 = 40.0;
/// The resume notice of a video, shown inside the viewer.
pub(super) const RESUME_TOAST_KEY: &str = "resume-video";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastKind {
    Info,
    Success,
    Error,
    Warning,
    Update,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastAction {
    RetryLibrary,
    RetryStage,
    ViewUpdate,
    ManageCache,
    OpenLogs,
    UndoDistribution,
    InstallFfmpeg,
    ReviewCompression(i64),
    /// Carries the video's file key, so a stale card restarts nothing else.
    RestartVideo(u64),
}

impl ToastAction {
    fn label(self) -> &'static str {
        match self {
            Self::RetryLibrary | Self::RetryStage => nexa_util::i18n::text("Повторить"),
            Self::ViewUpdate => nexa_util::i18n::text("К обновлению"),
            Self::ManageCache => nexa_util::i18n::text("Кэш"),
            Self::OpenLogs => nexa_util::i18n::text("Журналы"),
            Self::UndoDistribution => nexa_util::i18n::text("Отменить"),
            Self::InstallFfmpeg => nexa_util::i18n::text("Установить"),
            Self::ReviewCompression(_) => nexa_util::i18n::text("Результат"),
            Self::RestartVideo(_) => nexa_util::i18n::text("Сначала"),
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
    /// Set once the toast is closed and only its exit is still shown.
    leaving: Option<Instant>,
}

impl Toast {
    fn lifetime(&self) -> Duration {
        if self.action.is_some() {
            ACTION_DURATION
        } else {
            DURATION
        }
    }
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
            leaving: None,
        });
        if self.items.len() > LIMIT {
            let closing = self.items.iter().position(|toast| toast.leaving.is_some());
            self.items.remove(closing.unwrap_or(0));
        }

        id
    }

    /// The toast is still open; one that is sliding out counts as closed.
    fn contains(&self, id: u64) -> bool {
        self.items
            .iter()
            .any(|toast| toast.id == id && toast.leaving.is_none())
    }

    pub(super) fn dismiss(&mut self, id: u64) {
        self.close(id, Instant::now(), exit_duration());
    }

    fn close(&mut self, id: u64, now: Instant, exit: Duration) {
        if exit.is_zero() {
            self.items.retain(|toast| toast.id != id);
        } else if let Some(toast) = self.items.iter_mut().find(|toast| toast.id == id) {
            toast.leaving.get_or_insert(now);
        }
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

    /// Removes toasts whose exit has finished and closes the ones whose time
    /// is up. Returns whether the stack changed.
    fn expire(&mut self, now: Instant, exit: Duration) -> bool {
        let before = self.items.len();
        self.items.retain(|toast| {
            toast
                .leaving
                .is_none_or(|since| now.saturating_duration_since(since) < exit)
        });
        let mut changed = before != self.items.len();

        if self.paused {
            return changed;
        }

        let expired: Vec<u64> = self
            .items
            .iter()
            .filter(|toast| !toast.persistent && toast.leaving.is_none())
            .filter(|toast| now.saturating_duration_since(toast.started) >= toast.remaining)
            .map(|toast| toast.id)
            .collect();
        for id in expired {
            self.close(id, now, exit);
            changed = true;
        }

        changed
    }

    fn next_delay(&self, now: Instant, exit: Duration) -> Option<Duration> {
        self.items
            .iter()
            .filter_map(|toast| {
                if let Some(since) = toast.leaving {
                    return Some(exit.saturating_sub(now.saturating_duration_since(since)));
                }

                let counting = !self.paused && !toast.persistent;
                counting.then(|| {
                    toast
                        .remaining
                        .saturating_sub(now.saturating_duration_since(toast.started))
                })
            })
            .min()
    }
}

/// Zero when Windows animations are turned off, so toasts close at once.
fn exit_duration() -> Duration {
    if motion::enabled() {
        SLIDE_DURATION
    } else {
        Duration::ZERO
    }
}

impl Gallery {
    pub(super) fn toast_error(&mut self, message: impl Into<String>) {
        self.toasts.push(ToastKind::Error, message);
    }

    /// The catalog could not be opened, so the collections stay empty.
    pub(super) fn toast_catalog_failed(&mut self) {
        self.toasts.push_keyed(
            "catalog-failed",
            ToastKind::Error,
            nexa_util::i18n::text("Не удалось открыть каталог"),
            Some(nexa_util::i18n::text("Проверьте журналы в «Настройки» → «Данные».").to_owned()),
            Some(ToastAction::OpenLogs),
            true,
        );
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

    /// Offers to revert a distribution; disk synchronization waits until the
    /// offer is gone.
    pub(super) fn offer_distribution_undo(&mut self, snapshot: Undo, cx: &mut Context<Self>) {
        let mut snapshot = snapshot;
        if let Some((id, mut earlier)) = self.distribution_undo.take() {
            self.toasts.dismiss(id);
            earlier.extend(snapshot);
            snapshot = earlier;
        }

        let count = snapshot.len();
        let message = if nexa_util::i18n::english() {
            format!("Files distributed: {count}")
        } else {
            format!("Распределено файлов: {count}")
        };
        let id =
            self.toasts
                .push_action(ToastKind::Success, message, ToastAction::UndoDistribution);
        self.distribution_undo = Some((id, snapshot));
        self.schedule_toasts(cx);
    }

    /// Starts the postponed synchronization once the Undo offer has left the
    /// stack (expired, dismissed or pushed out).
    fn settle_distribution_undo(&mut self, cx: &mut Context<Self>) {
        let gone = self
            .distribution_undo
            .as_ref()
            .is_some_and(|(id, _)| !self.toasts.contains(*id));
        if gone {
            self.distribution_undo = None;
            tracing::debug!(operation = "distribution_undo", "Undo offer closed");
            self.request_disk_sync(cx);
        }
    }

    fn undo_distribution(&mut self, snapshot: Undo, cx: &mut Context<Self>) {
        let paths = self.settings.store.paths().clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            nexa_library::library_metadata::undo(&paths, &snapshot)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    tracing::error!(
                        operation = "distribution_undo",
                        reason = %error,
                        "Distribution could not be reverted"
                    );
                    this.toast_error(nexa_util::i18n::text(
                        "Не удалось отменить распределение: файлы уже изменены.",
                    ));
                    this.request_disk_sync(cx);
                }
                this.reload_catalog(cx);
                this.schedule_toasts(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn schedule_toasts(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let Some(delay) = self.toasts.next_delay(now, exit_duration()) else {
            return;
        };
        // A later timer does not cover an exit that ends sooner; the replaced
        // one fires harmlessly.
        let due = now + delay;
        if self.toast_timer_due.is_some_and(|pending| pending <= due) {
            return;
        }

        self.toast_timer_due = Some(due);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| {
                if this.toast_timer_due == Some(due) {
                    this.toast_timer_due = None;
                }
                if this.toasts.expire(Instant::now(), exit_duration()) {
                    this.settle_distribution_undo(cx);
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
        let waiting = (self.startup.waiting && !self.startup.opening).then(|| self.waiting_toast());
        // Checking files that are already cached is not worth a card.
        let preparing = self
            .preparation
            .progress
            .filter(|progress| progress.generated > 0)
            .map(|progress| self.preparation_toast(progress, cx));

        // `.notification-stack` / `.toast-list`
        div()
            .id("notification-stack")
            .absolute()
            .bottom(px(16.0))
            .right(px(16.0))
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
            .children(waiting)
            .children(preparing)
            .children(
                self.toasts
                    .items
                    .iter()
                    .filter(|toast| toast.key != Some(RESUME_TOAST_KEY))
                    .map(|toast| self.stacked_toast(toast, cx)),
            )
    }

    /// The viewer covers the stack; its own notice sits at the top right so
    /// that the video controls stay clear.
    pub(super) fn viewer_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let toast = self
            .toasts
            .items
            .iter()
            .find(|toast| toast.key == Some(RESUME_TOAST_KEY))?;

        Some(
            div()
                .absolute()
                .top(px(12.0))
                .right(px(20.0))
                .w(px(TOAST_WIDTH))
                .child(self.stacked_toast(toast, cx)),
        )
    }

    fn stacked_toast(&self, toast: &Toast, cx: &mut Context<Self>) -> AnyElement {
        let id = toast.id;
        let (name, color) = match toast.kind {
            ToastKind::Info => ("info", Role::Accent),
            ToastKind::Success => ("circle-check", Role::Success),
            ToastKind::Error => ("circle-x", Role::Danger),
            ToastKind::Warning => ("triangle-alert", Role::Warning),
            ToastKind::Update => ("download", Role::Accent),
        };
        let group: SharedString = format!("toast-{id}").into();

        let lifetime = (!toast.persistent).then(|| life_bar(toast, self.toasts.paused));

        let card = toast_card(("toast", id as usize))
            .group(group.clone())
            .children(lifetime.flatten())
            .child(mark(icon(name).size(px(18.0)).text_color(paint(color))))
            .child(toast_content(&toast.message, toast.description.clone()))
            .children(toast.action.map(|action| {
                toast_action(("toast-action", id as usize), action.label()).on_click(cx.listener(
                    move |this, _, window, cx| {
                        if !this.toasts.contains(id) {
                            return;
                        }
                        // Taken first: dismissing settles an unused offer.
                        let undo = (action == ToastAction::UndoDistribution)
                            .then(|| this.distribution_undo.take())
                            .flatten();
                        this.toasts.dismiss(id);
                        match action {
                            ToastAction::RetryLibrary => this.retry_library(cx),
                            ToastAction::RetryStage => this.retry_stage(cx),
                            ToastAction::ViewUpdate => {
                                this.open_settings_at(UPDATES_SECTION, window, cx)
                            }
                            ToastAction::ManageCache => {
                                this.open_settings_at(DATA_SECTION, window, cx)
                            }
                            ToastAction::OpenLogs => this.settings_open_logs(cx),
                            ToastAction::UndoDistribution => {
                                if let Some((_, snapshot)) = undo {
                                    this.undo_distribution(snapshot, cx);
                                }
                            }
                            ToastAction::InstallFfmpeg => {
                                this.ffmpeg_install(window, cx);
                            }
                            ToastAction::ReviewCompression(id) => {
                                this.open_review(id, cx);
                            }
                            ToastAction::RestartVideo(key) => this.restart_video(key, cx),
                        }
                        this.settle_distribution_undo(cx);
                        cx.notify();
                    },
                ))
            }))
            .child(
                // `.toast-dismiss`: revealed while the card is hovered. The
                // outer layer is an opaque disc so the card, its border and
                // the glyph mark underneath never show through the button.
                div()
                    .absolute()
                    .top(px(-5.0))
                    .left(px(-5.0))
                    .size(px(22.0))
                    .rounded_full()
                    .bg(paint(Role::Shell))
                    .opacity(0.0)
                    // The disc reaches 5 px outside the card, where the card's
                    // group is not hovered; the disc must stay visible there.
                    .hover(|style| style.opacity(1.0))
                    .group_hover(group, |style| style.opacity(1.0))
                    .child(
                        div()
                            .id(("toast-close", id as usize))
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(paint(Role::LineStrong))
                            // Lighter than the card (which uses SurfaceRaised), so
                            // the button reads as a solid control, not a cut-out.
                            .bg(paint(Role::SurfaceHover))
                            .text_color(paint(Role::Text))
                            .cursor_pointer()
                            .hover(|style| {
                                style
                                    .bg(paint(Role::AccentSoftStrong))
                                    .text_color(paint(Role::TextAccent))
                            })
                            .child(icon("close").size(px(14.0)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toasts.dismiss(id);
                                this.settle_distribution_undo(cx);
                                cx.notify();
                            })),
                    ),
            );

        slide(card, id, toast.leaving.is_some())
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
            .child(mark(spinner("indexing-spinner", Role::Accent)))
            .child(
                toast_content(nexa_util::i18n::text("Индексация файлов"), Some(message))
                    .child(description(counts))
                    .child(progress("indexing-progress", None)),
            )
            .child(
                toast_action("toast-indexing-details", nexa_util::i18n::text("Подробнее"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_settings_at(INDEXING_SECTION, window, cx)
                    })),
            )
    }

    /// Shown while postponed background work waits for the cards on screen.
    fn waiting_toast(&self) -> Stateful<Div> {
        toast_card("toast-startup-waiting")
            .child(mark(spinner("startup-waiting-spinner", Role::Accent)))
            .child(toast_content(
                nexa_util::i18n::text("Загрузка миниатюр"),
                Some(
                    nexa_util::i18n::text(
                        "Фоновые задачи начнутся после загрузки видимых карточек.",
                    )
                    .to_owned(),
                ),
            ))
    }

    /// Operation card of the background thumbnail preparation.
    fn preparation_toast(&self, progress: Progress, cx: &mut Context<Self>) -> Stateful<Div> {
        let counts = format!("{} / {}", progress.done, progress.total);
        let value = progress.done as f32 / progress.total.max(1) as f32;
        let paused = self.preparation.paused;
        let note = paused
            .then(|| description(nexa_util::i18n::text("Пауза на время других задач").to_owned()));
        let glyph = if paused {
            icon("pause")
                .size(px(18.0))
                .text_color(paint(Role::Accent))
                .into_any_element()
        } else {
            spinner("preparation-spinner", Role::Accent).into_any_element()
        };
        let title = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(toast_content(
                nexa_util::i18n::text("Подготовка миниатюр"),
                None,
            ))
            .child(
                div()
                    .flex_shrink_0()
                    .font_family("Consolas")
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .text_color(paint(Role::Muted))
                    .child(counts),
            );

        toast_card("toast-preparation")
            .child(mark(glyph))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(title)
                    .children(note)
                    .child(self::progress("preparation-progress", Some(value))),
            )
            .child(
                toast_action(
                    "toast-preparation-stop",
                    nexa_util::i18n::text("Остановить"),
                )
                .on_click(cx.listener(|this, _, _, cx| this.stop_thumbnail_preparation(cx))),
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
            .child(mark(if failed {
                icon("circle-x")
                    .size(px(18.0))
                    .text_color(paint(Role::Danger))
                    .into_any_element()
            } else {
                spinner("disk-sync-spinner", Role::Accent).into_any_element()
            }))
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

/// The slide from the right edge on the way in, and back on the way out.
fn slide(card: Stateful<Div>, id: u64, leaving: bool) -> AnyElement {
    if !motion::enabled() {
        return card.into_any_element();
    }

    let name = if leaving { "toast-out" } else { "toast-in" };
    card.with_animation(
        SharedString::from(format!("{name}-{id}")),
        Animation::new(SLIDE_DURATION)
            .with_easing(|progress| motion::bezier(motion::ENTER, progress)),
        move |card, progress| {
            let shown = if leaving { 1.0 - progress } else { progress };
            card.left(px(SLIDE_DISTANCE * (1.0 - shown))).opacity(shown)
        },
    )
    .into_any_element()
}

/// The auto-close bar along the bottom edge of a toast. It stands still while
/// the stack is hovered and is left out when Windows animations are off.
fn life_bar(toast: &Toast, paused: bool) -> Option<AnyElement> {
    if !motion::enabled() {
        return None;
    }

    let total = toast.lifetime().as_secs_f32();
    let (remaining, started) = (toast.remaining, toast.started);
    let passed = move |elapsed: Duration| {
        let left = remaining.saturating_sub(elapsed).as_secs_f32();
        (1.0 - left / total).clamp(0.0, 1.0)
    };
    let bar = div().h_full().rounded(px(1.5)).bg(paint(Role::AccentFill));
    let bar = if paused {
        bar.w(relative(passed(Duration::ZERO))).into_any_element()
    } else {
        // The width follows the clock; the animation only asks for frames, so
        // redrawing the stack never restarts the bar.
        bar.with_animation(
            SharedString::from(format!("toast-life-{}", toast.id)),
            Animation::new(Duration::from_secs(1))
                .repeat()
                .with_max_fps(30.0),
            move |bar, _| bar.w(relative(passed(started.elapsed()))),
        )
        .into_any_element()
    };

    Some(
        div()
            .absolute()
            .left(px(12.0))
            .right(px(12.0))
            .bottom_0()
            .h(px(3.0))
            .child(bar)
            .into_any_element(),
    )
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
        .px(px(14.0))
        .py(px(12.0))
        .border_1()
        .border_color(paint(Role::LineStrong))
        .rounded(px(12.0))
        .bg(gpui::linear_gradient(
            125.0,
            gpui::linear_color_stop(paint(Role::SurfaceRaised), 0.0),
            gpui::linear_color_stop(paint(Role::Surface), 1.0),
        ))
        .text_color(paint(Role::Text))
        .text_size(px(12.0))
        .shadow(vec![gpui::BoxShadow {
            color: tint(Role::Shadow, 0x4d).into(),
            offset: gpui::point(px(0.0), px(6.0)),
            blur_radius: px(18.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .occlude()
}

/// Square glyph holder at the start of a toast.
fn mark(glyph: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .rounded(px(nexa_appearance::radius::MD))
        .border_1()
        .border_color(paint(Role::Line))
        .bg(paint(Role::Surface))
        .child(glyph)
}

/// `.toast-content` with `.toast-title` and an optional `.toast-description`.
fn toast_content(title: &str, detail: Option<String>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(px(nexa_appearance::text::SMALL))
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
        .text_size(px(nexa_appearance::text::CAPTION))
        .line_height(px(16.5))
        .text_color(paint(Role::Muted))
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
        .border_color(paint(Role::AccentLine))
        .rounded(px(6.0))
        .bg(paint(Role::AccentSoft))
        .text_color(paint(Role::TextAccent))
        .text_size(px(nexa_appearance::text::CAPTION))
        .line_height(px(13.75))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|style| style.bg(paint(Role::AccentSoftStrong)))
        .child(label.to_owned())
}

/// `.toast-spinner`: the loader icon turning once every 1.2 s.
fn spinner(id: &'static str, color: Role) -> impl IntoElement {
    icon("loader")
        .size(px(18.0))
        .text_color(paint(color))
        .with_animation(
            id,
            Animation::new(Duration::from_millis(1200)).repeat(),
            |icon, delta| icon.transform(Transformation::rotate(percentage(delta))),
        )
}

/// Operation progress: determinate when `value` is known, otherwise an
/// indeterminate bar.
fn progress(id: &'static str, value: Option<f32>) -> Div {
    let track = div()
        .relative()
        .mt(px(10.0))
        .w_full()
        .h(px(6.0))
        .rounded(px(3.0))
        .overflow_hidden()
        .bg(paint(Role::SurfacePressed));

    match value {
        Some(value) => track.child(
            div()
                .h_full()
                .w(relative(value.clamp(0.0, 1.0)))
                .rounded(px(3.0))
                .bg(gpui::linear_gradient(
                    90.0,
                    gpui::linear_color_stop(paint(Role::AccentFill), 0.0),
                    gpui::linear_color_stop(paint(Role::Accent), 1.0),
                )),
        ),

        None => track.child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(relative(0.3))
                .rounded(px(3.0))
                .bg(paint(Role::TextAccent))
                .with_animation(
                    id,
                    Animation::new(Duration::from_millis(1500)).repeat(),
                    |bar, delta| bar.left(relative(delta * 1.3 - 0.3)),
                ),
        ),
    }
}

#[cfg(test)]
mod tests;
