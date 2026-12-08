use gpui::{Context, Div, Window, div, img, prelude::*, px};
use nexa_appearance::{Role, paint};

use super::{Gallery, LINE, MUTED, TEXT, motion, presets::scrolling};

impl Gallery {
    pub(super) fn wizard_scope(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let w = self.distribution.as_ref().unwrap();
        let remaining = w.queue.len() - w.position;
        let mut choices = div().flex().flex_wrap().gap(px(18.));

        for (i, label) in [
            nexa_util::i18n::text("Текущий файл").to_string(),
            (if nexa_util::i18n::english() {
                format!("All remaining files ({remaining})")
            } else {
                format!("Все оставшиеся файлы ({remaining})")
            }),
        ]
        .into_iter()
        .enumerate()
        {
            let active = w.all == (i == 1);
            let focus = w.scope_focus[i].clone().tab_stop(active);
            choices = choices.child(
                motion::button(("wizard-scope", i))
                    .with_focus(&focus)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        if matches!(
                            event.keystroke.key.as_str(),
                            "left" | "up" | "right" | "down"
                        ) {
                            let all = !this.distribution.as_ref().unwrap().all;
                            this.wizard_set_scope(all, cx);
                            this.distribution.as_ref().unwrap().scope_focus[usize::from(all)]
                                .focus(window);
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        div()
                            .relative()
                            .size(px(13.))
                            .rounded_full()
                            .border_1()
                            .border_color(paint(if active { super::super::ACCENT } else { MUTED }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(active, |d| {
                                d.child(
                                    div()
                                        .size(px(7.))
                                        .rounded_full()
                                        .bg(paint(super::super::ACCENT)),
                                )
                            })
                            .when(focus.is_focused(window), |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .inset(px(-5.))
                                        .rounded_full()
                                        .border_2()
                                        .border_color(paint(super::super::ACCENT)),
                                )
                            }),
                    )
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.wizard_set_scope(i == 1, cx);
                        this.distribution.as_ref().unwrap().scope_focus[i].focus(window);
                    })),
            );
        }

        // A fieldset legend interrupts the top border and contributes half its
        // line box above it, unlike a separate heading inside a flex column.
        // GPUI paints a border over its element's children, so the legend is a
        // later sibling of the bordered box rather than one of its children.
        div()
            .relative()
            .mt(px(7.))
            .flex_shrink_0()
            .child(
                div()
                    .p_3()
                    .pt(px(19.))
                    .border_1()
                    .border_color(paint(LINE))
                    .rounded_lg()
                    .child(choices),
            )
            .child(
                div()
                    .absolute()
                    .top(px(-8.))
                    .left(px(12.))
                    .px(px(5.))
                    .bg(paint(super::SHELL))
                    .text_size(px(12.))
                    .line_height(px(15.))
                    .text_color(paint(MUTED))
                    .child(nexa_util::i18n::text("Применить эти сведения к")),
            )
    }

    pub(super) fn wizard_batch_files(&self, cx: &mut Context<Self>) -> Div {
        let w = self.distribution.as_ref().unwrap();
        let remaining = w.queue.len() - w.position;
        let mut section = div()
            .flex_shrink_0()
            .text_size(px(12.))
            .line_height(px(16.))
            .child(
                motion::button("wizard-batch-toggle")
                    .keyboard_focus(true)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_color(paint(Role::TextAccent))
                    .child(if w.batch_expanded { "▾" } else { "▸" })
                    .child(format!(
                        "{} ({remaining})",
                        nexa_util::i18n::text(if w.editing {
                            "Файлы для обновления"
                        } else {
                            "Файлы для распределения"
                        })
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let w = this.distribution.as_mut().unwrap();
                        w.batch_expanded = !w.batch_expanded;
                        cx.notify();
                    })),
            );

        if w.batch_expanded {
            let mut list = div()
                .id("wizard-batch-files")
                .relative()
                .mt(px(10.))
                .max_h(px(190.))
                .overflow_y_scroll()
                .track_scroll(&w.batch_scroll.handle)
                .pr(w.batch_scroll.gutter());

            for (offset, &index) in w.queue[w.position..].iter().enumerate() {
                let entry = self.wizard_entry(w.health_target, index);
                let preview = (offset < super::BATCH_THUMBNAILS)
                    .then(|| self.wizard_preview(w.health_target, index))
                    .flatten();
                let thumbnail = div()
                    .w(px(44.))
                    .h(px(32.))
                    .flex_shrink_0()
                    .rounded(px(4.))
                    .overflow_hidden()
                    .bg(paint(Role::SurfaceAlt))
                    .when_some(preview, |d, source| {
                        d.child(img(source).size_full().object_fit(gpui::ObjectFit::Cover))
                    });
                let exclude = motion::button(("wizard-batch-exclude", index))
                    .keyboard_focus(true)
                    .cursor_pointer()
                    .size(px(24.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .text_color(paint(MUTED))
                    .child(super::super::shell::icon("close").size(px(13.)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.wizard_exclude(offset, cx);
                    }));

                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .py(px(4.))
                        .border_b_1()
                        .border_color(paint(LINE))
                        .child(thumbnail)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(paint(TEXT))
                                .child(entry.details.filename.clone()),
                        )
                        .child(exclude),
                );
            }

            section =
                section.child(list.child(scrolling::scrollbar(&w.batch_scroll, cx.entity_id())));
        }

        section
    }
}
