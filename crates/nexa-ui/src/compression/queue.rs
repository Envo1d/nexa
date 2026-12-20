//! The queue panel of the Large files screen.

use gpui::{
    Context, Div, FontWeight, div, linear_color_stop, linear_gradient, prelude::*, px, relative,
};
use nexa_appearance::{Role, clear, paint, radius, text};
use nexa_ffmpeg::encode::{Encoder, Progress, converted_fps};

use super::{Entry, Plan, Status, dialog::caption, message};
use crate::{Gallery, controls};

const NAME_WIDTH: f32 = 340.0;
const PERCENT_WIDTH: f32 = 72.0;
const ROW_HEIGHT: f32 = 44.0;
/// Rows shown before the panel scrolls.
const VISIBLE_ROWS: f32 = 4.0;

/// "9 412"
fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(if nexa_util::i18n::english() { ',' } else { ' ' });
        }
        grouped.push(digit);
    }

    grouped
}

fn running_note(plan: &Plan, progress: &Progress) -> String {
    let rate = converted_fps(plan.settings.fps, plan.info.fps)
        .or(plan.info.fps)
        .map_or(0.0, |fps| fps.value());
    let total = (plan.info.duration_ms as f64 / 1000.0 * rate).round() as u64;
    let mut note = message("кадр {done} из {total}")
        .replace("{done}", &grouped(progress.frame))
        .replace("{total}", &grouped(total.max(progress.frame)));
    if progress.fps > 0.0 {
        note.push_str(" · ");
        note.push_str(&message("{rate} кадр/с").replace("{rate}", &format!("{:.0}", progress.fps)));
    }
    if let Some(seconds) = progress.remaining_seconds(plan.info.duration_ms) {
        let left = if seconds < 60 {
            message("меньше минуты")
        } else {
            message("около {minutes} мин").replace("{minutes}", &seconds.div_ceil(60).to_string())
        };
        note.push_str(" · ");
        note.push_str(&message("осталось {time}").replace("{time}", &left));
    }

    note
}

fn queued_note(plan: &Plan) -> String {
    let fps = converted_fps(plan.settings.fps, plan.info.fps).or(plan.info.fps);
    let mut note = plan.settings.resolution.label().to_owned();
    if let Some(fps) = fps {
        let decimal = if nexa_util::i18n::english() { '.' } else { ',' };
        note.push_str(&format!(" · {} fps", fps.label(decimal)));
    }

    note
}

/// "AV1 · SVT-AV1"
fn encoder_summary(encoder: Encoder) -> String {
    let name = match encoder {
        Encoder::SvtAv1 => "SVT-AV1",
        Encoder::HevcNvenc => "NVENC",
        Encoder::HevcAmf => "AMF",
        Encoder::HevcQsv => "Quick Sync",
        Encoder::X265 => "x265",
    };

    format!("{} · {name}", encoder.codec().label())
}

impl Gallery {
    pub(crate) fn compression_queue(&self, cx: &mut Context<Self>) -> Option<Div> {
        let entries = &self.compression.entries;
        if entries.is_empty() {
            return None;
        }

        let done = entries
            .iter()
            .filter(|entry| matches!(entry.status, Status::Ready))
            .count();
        let running = entries.iter().find_map(|entry| match &entry.status {
            Status::Running(plan, _) => Some(plan.settings.encoder),
            _ => None,
        });
        let summary = match running {
            Some(encoder) => format!(
                "{} · {}",
                message("{current} из {total}")
                    .replace("{current}", &(done + 1).to_string())
                    .replace("{total}", &entries.len().to_string()),
                encoder_summary(encoder)
            ),
            None => message("Ждут решения: {count}").replace("{count}", &done.to_string()),
        };
        let head = div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .h(px(40.0))
            .child(
                div()
                    .text_size(px(text::BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(message("Сжатие видео")),
            )
            .child(caption(summary))
            .child(div().flex_1())
            .when(done < entries.len(), |view| {
                view.child(
                    controls::button("compression-cancel-all", "")
                        .h(px(28.0))
                        .border_color(clear())
                        .bg(clear())
                        .text_color(paint(Role::Muted))
                        .child(message("Отменить всё"))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_all_compression(cx))),
                )
            });
        let rows = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| self.compression_row(index, entry, cx));

        Some(
            controls::page_panel()
                .flex_shrink_0()
                .px(px(16.0))
                .pt(px(4.0))
                .pb(px(8.0))
                .mb(px(12.0))
                .child(head)
                .child(
                    div()
                        .id("compression-queue")
                        .flex()
                        .flex_col()
                        .max_h(px(ROW_HEIGHT * VISIBLE_ROWS))
                        .overflow_y_scroll()
                        .children(rows),
                ),
        )
    }

    fn compression_row(&self, index: usize, entry: &Entry, cx: &mut Context<Self>) -> Div {
        let id = entry.job.source.id;
        let (note, fraction, state) = match &entry.status {
            Status::Running(plan, progress) => {
                let fraction = progress.fraction(plan.info.duration_ms);

                (
                    running_note(plan, progress),
                    fraction,
                    format!("{:.0}%", fraction * 100.0),
                )
            }
            Status::Queued(plan) => (queued_note(plan), 0.0, message("в очереди")),
            Status::Ready => (
                format!(
                    "{} → {}",
                    crate::large_files::compact_size(entry.job.source.size),
                    crate::large_files::compact_size(entry.job.output.size)
                ),
                1.0,
                message("готово"),
            ),
        };
        let action = match entry.status {
            Status::Ready => controls::button(("compression-review", index), "")
                .h(px(28.0))
                .child(message("Результат"))
                .on_click(cx.listener(move |this, _, _, cx| this.open_review(id, cx))),
            Status::Running(..) | Status::Queued(_) => {
                let label = if matches!(entry.status, Status::Queued(_)) {
                    "Убрать из очереди"
                } else {
                    "Отменить"
                };

                controls::icon_button(("compression-stop", index), "close", label)
                    .size(px(28.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.cancel_compression(id, cx);
                    }))
            }
        };

        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(12.0))
            .h(px(ROW_HEIGHT))
            .child(
                div()
                    .w(px(NAME_WIDTH))
                    .flex_shrink_0()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(text::SMALL))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(entry.job.source.name()),
                    )
                    .child(caption(note).overflow_hidden().whitespace_nowrap()),
            )
            .child(
                div()
                    .flex_1()
                    .h(px(6.0))
                    .rounded(px(radius::SM))
                    .bg(paint(Role::Line))
                    .child(
                        div()
                            .h(px(6.0))
                            .w(relative(fraction))
                            .rounded(px(radius::SM))
                            .bg(linear_gradient(
                                140.0,
                                linear_color_stop(paint(Role::AccentFill), 0.0),
                                linear_color_stop(paint(Role::AccentEnd), 1.0),
                            )),
                    ),
            )
            .child(
                div()
                    .w(px(PERCENT_WIDTH))
                    .flex_shrink_0()
                    .text_right()
                    .text_size(px(text::SMALL))
                    .text_color(paint(Role::Muted))
                    .child(state),
            )
            .child(action)
    }
}
