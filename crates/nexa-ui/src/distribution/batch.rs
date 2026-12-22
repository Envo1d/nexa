use gpui::{Context, Div, Window, div, img, prelude::*, px};
use nexa_appearance::{Role, paint};

use super::{Gallery, LINE, MUTED, TEXT, motion, presets::scrolling};

impl Gallery {
    pub(super) fn wizard_scope(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let w = self.distribution.as_ref().unwrap();
        let remaining = w.queue.len() - w.position;
        let mut choices = div()
            .flex()
            .flex_shrink_0()
            .p(px(3.))
            .rounded(px(nexa_appearance::radius::MD))
            .bg(paint(Role::SurfaceAlt))
            .text_size(px(nexa_appearance::text::SMALL));

        for (i, label) in [
            nexa_util::i18n::text("Этот файл").to_string(),
            if nexa_util::i18n::english() {
                format!("All ({remaining})")
            } else {
                format!("Все ({remaining})")
            },
        ]
        .into_iter()
        .enumerate()
        {
            let active = w.all == (i == 1);
            let focus = w.scope_focus[i].clone().tab_stop(active);
            choices = choices.child(
                motion::button(("wizard-scope", i))
                    .with_focus(&focus)
                    .focus_ring(paint(Role::SurfaceAlt))
                    .cursor_pointer()
                    .flex_1()
                    .flex_basis(px(0.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .flex()
                    .justify_center()
                    .line_height(px(16.))
                    .when(active, |d| {
                        d.bg(paint(Role::AccentSoft))
                            .text_color(paint(super::super::ACCENT))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| d.text_color(paint(MUTED)))
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        if matches!(
                            event.keystroke.key.as_str(),
                            "left" | "up" | "right" | "down"
                        ) {
                            let all = !this.distribution.as_ref().unwrap().all;
                            this.wizard_set_scope(all, cx);
                            this.distribution.as_ref().unwrap().scope_focus[usize::from(all)]
                                .focus(window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.wizard_set_scope(i == 1, cx);
                        this.distribution.as_ref().unwrap().scope_focus[i].focus(window, cx);
                    })),
            );
        }
        let _ = window;

        choices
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
                    .relative()
                    .bg(paint(Role::SurfaceAlt))
                    .when_some(preview, |d, source| {
                        d.child(img(source).size_full().object_fit(gpui::ObjectFit::Cover))
                    })
                    .when(!self.show_previews, |d| {
                        d.child(crate::collection::placeholder::fill(
                            &entry.path,
                            entry.video,
                            14.0,
                        ))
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
