//! Closing the application while videos are being compressed.

use gpui::{AnyElement, Context, FontWeight, Window, div, prelude::*, px};
use nexa_appearance::{Role, paint, text};

use super::{Status, dialog::backdrop, message};
use crate::{Gallery, controls};

const WIDTH: f32 = 440.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CloseStep {
    Close,
    /// Ask before interrupting.
    Ask,
    /// Already confirmed; the encode is still stopping.
    Wait,
}

pub(super) fn close_step(busy: bool, closing: bool) -> CloseStep {
    match (busy, closing) {
        (false, _) => CloseStep::Close,
        (true, false) => CloseStep::Ask,
        (true, true) => CloseStep::Wait,
    }
}

impl Gallery {
    /// Whether an encode is running or queued.
    pub(crate) fn compression_busy(&self) -> bool {
        self.compression
            .entries
            .iter()
            .any(|entry| matches!(entry.status, Status::Queued(_) | Status::Running(..)))
    }

    /// Whether the window may close now; otherwise the question is shown.
    pub(crate) fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match close_step(self.compression_busy(), self.compression.closing) {
            CloseStep::Close => true,
            CloseStep::Ask => {
                // The viewer draws no dialogs, so the question needs the library.
                if self.viewer {
                    self.close_viewer(window, cx);
                }
                self.compression.confirm_close = true;
                tracing::info!(
                    operation = "shutdown",
                    "Close waits: compression is running"
                );
                cx.notify();
                false
            }
            CloseStep::Wait => false,
        }
    }

    /// Stops every encode and quits when the running one has removed its file.
    fn interrupt_compression_and_close(&mut self, cx: &mut Context<Self>) {
        tracing::info!(operation = "shutdown", "Compression interrupted to close");
        self.compression.confirm_close = false;
        self.compression.closing = true;
        self.cancel_all_compression(cx);

        if !self.compression_busy() {
            self.quit_after_compression(cx);
        }
        cx.notify();
    }

    pub(super) fn quit_after_compression(&mut self, cx: &mut Context<Self>) {
        self.release_player(cx);
        cx.quit();
    }

    pub(crate) fn compression_close_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let content = controls::dialog()
            .w(px(WIDTH))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .p(px(20.0))
                    .child(
                        div()
                            .text_size(px(text::TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(message("Прервать сжатие?")),
                    )
                    .child(
                        div()
                            .text_size(px(text::SMALL))
                            .line_height(px(20.0))
                            .text_color(paint(Role::Muted))
                            .child(message(
                                "Идёт сжатие видео. Если закрыть Nexa, оно прервётся, а недописанный файл будет удалён. Оригиналы и готовые результаты сохранятся.",
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .h(px(64.0))
                    .items_center()
                    .px(px(20.0))
                    .border_t_1()
                    .border_color(paint(Role::Line))
                    .child(
                        controls::button("compression-close-interrupt", "")
                            .text_color(paint(Role::Danger))
                            .child(message("Закрыть и прервать"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.interrupt_compression_and_close(cx);
                            })),
                    )
                    .child(
                        controls::primary(controls::button("compression-continue", ""))
                            .child(message("Продолжить сжатие"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_compression(cx);
                            })),
                    ),
            );

        backdrop(content, self.exit).into_any_element()
    }
}

impl super::State {
    pub(crate) fn close_shown(&self) -> bool {
        self.confirm_close
    }
}
