//! The result of an encode: replace the original, keep both or delete it.

use std::path::PathBuf;

use gpui::{AnyElement, Context, Div, FontWeight, ObjectFit, div, img, prelude::*, px};
use nexa_appearance::{Role, clear, paint, radius, text};
use nexa_library::compression::Job;

use super::{
    Decision, Review,
    dialog::{backdrop, caption, head},
    message,
};
use crate::{Gallery, controls, large_files::compact_size, shell::icon};

const WIDTH: f32 = 720.0;
const COMPARE_WIDTH: f32 = 1100.0;
const PREVIEW_HEIGHT: f32 = 170.0;
const COMPARE_HEIGHT: f32 = 340.0;

fn technical(width: u32, height: u32, fps: Option<(u32, u32)>, codec: Option<&str>) -> String {
    let mut parts = Vec::new();
    if width > 0 && height > 0 {
        parts.push(format!("{width} × {height}"));
    }
    if let Some((num, den)) = fps
        && den > 0
    {
        let decimal = if nexa_util::i18n::english() { '.' } else { ',' };
        let fps = nexa_ffmpeg::encode::Fps { num, den };
        parts.push(format!("{} fps", fps.label(decimal)));
    }
    if let Some(codec) = codec.filter(|codec| !codec.is_empty()) {
        parts.push(codec.to_owned());
    }

    parts.join(" · ")
}

/// "Меньше на 3,7 ГБ (77%)", and whether the result is in fact smaller.
pub(super) fn saving(original: u64, result: u64) -> (String, bool) {
    let smaller = result <= original;
    let difference = original.abs_diff(result);
    let percent = if original == 0 {
        0
    } else {
        (difference as f64 / original as f64 * 100.0).round() as u64
    };
    let label = if smaller {
        "Меньше на {size} ({percent}%)"
    } else {
        "Больше на {size} ({percent}%)"
    };
    let label = message(label)
        .replace("{size}", &compact_size(difference))
        .replace("{percent}", &percent.to_string());

    (label, smaller)
}

fn picture(frame: Option<&PathBuf>, height: f32) -> Div {
    div()
        .w_full()
        .h(px(height))
        .rounded(px(radius::MD))
        .overflow_hidden()
        .bg(paint(Role::SurfaceRaised))
        .flex()
        .items_center()
        .justify_center()
        .child(match frame {
            Some(path) => img(path.clone())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => icon("video")
                .size(px(24.0))
                .text_color(paint(Role::Muted))
                .into_any_element(),
        })
}

fn column(title: &str, frame: Option<&PathBuf>, height: f32, size: u64, info: String) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(caption(message(title)))
        .child(picture(frame, height))
        .child(
            div()
                .text_size(px(text::HEADING))
                .font_weight(FontWeight::SEMIBOLD)
                .child(compact_size(size)),
        )
        .child(caption(info))
}

fn columns(review: &Review, height: f32) -> Div {
    let Job { source, output, .. } = review.job.as_ref();

    div()
        .flex()
        .gap(px(16.0))
        .child(column(
            "Оригинал",
            review.frames[0].as_ref(),
            height,
            source.size,
            technical(
                source.width,
                source.height,
                source.fps,
                source.codec.as_deref(),
            ),
        ))
        .child(column(
            "Результат",
            review.frames[1].as_ref(),
            height,
            output.size,
            technical(output.width, output.height, output.fps, Some(&output.codec)),
        ))
}

impl Gallery {
    pub(crate) fn compression_review(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(review) = &self.compression.review else {
            return div().into_any_element();
        };

        if review.comparing {
            let content = controls::dialog()
                .w(px(COMPARE_WIDTH))
                .max_w_full()
                .child(head("Сравнить кадры", review.job.source.name(), cx))
                .child(div().p(px(20.0)).child(columns(review, COMPARE_HEIGHT)));

            return backdrop(content, self.exit).into_any_element();
        }

        let job = &review.job;
        let (saved, smaller) = saving(job.source.size, job.output.size);
        let busy = review.busy;
        let compare_ready = review.frames.iter().all(Option::is_some);
        let summary = div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(text::SMALL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(paint(if smaller { Role::Accent } else { Role::Danger }))
                    .child(saved),
            )
            .child(div().flex_1())
            .child(
                controls::button("compression-compare", "")
                    .child(icon("copy").size(px(16.0)))
                    .child(message("Сравнить кадры"))
                    .when(!compare_ready, |view| view.opacity(0.35).cursor_default())
                    .when(compare_ready, |view| {
                        view.on_click(cx.listener(|this, _, _, cx| {
                            if let Some(review) = &mut this.compression.review {
                                review.comparing = true;
                                cx.notify();
                            }
                        }))
                    }),
            );
        let decision = |id: &'static str, decision: Decision, cx: &mut Context<Self>| {
            controls::button(id, "")
                .when(busy, |view| view.opacity(0.35).cursor_default())
                .when(!busy, |view| {
                    view.on_click(cx.listener(move |this, _, _, cx| {
                        this.decide_compression(decision, cx);
                    }))
                })
        };
        let delete = decision("compression-delete", Decision::Delete, cx)
            .border_color(clear())
            .bg(clear())
            .text_color(paint(Role::Danger))
            .child(icon("trash").size(px(16.0)))
            .child(message("Удалить результат"));
        let keep =
            decision("compression-keep", Decision::KeepBoth, cx).child(message("Оставить оба"));
        let replace = controls::primary(decision("compression-replace", Decision::Replace, cx))
            .child(icon("replace").size(px(16.0)))
            .child(message("Заменить оригинал"));
        let content = controls::dialog()
            .w(px(WIDTH))
            .child(head("Сжатие завершено", job.source.name(), cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .p(px(20.0))
                    .child(columns(review, PREVIEW_HEIGHT))
                    .child(summary)
                    .when(job.output.lost_subtitles, |view| {
                        view.child(caption(message(
                            "Графические субтитры не переносятся в этот контейнер: в результате их нет.",
                        )))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(64.0))
                    .px(px(20.0))
                    .border_t_1()
                    .border_color(paint(Role::Line))
                    .child(delete)
                    .child(div().flex_1())
                    .child(keep)
                    .child(replace),
            );

        backdrop(content, self.exit).into_any_element()
    }
}
