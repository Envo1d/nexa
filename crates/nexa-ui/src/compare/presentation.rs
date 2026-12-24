//! The comparison dialog.

use gpui::{Context, Div, FontWeight, MouseButton, Stateful, Window, div, img, prelude::*, px};
use nexa_appearance::{Role, paint, text, tint};

use super::{Compare, Gallery, Side, rows};
use crate::{ACCENT, LINE, MUTED, TEXT, controls, motion, shell::icon, viewer::time};

const PREVIEW_HEIGHT: f32 = 188.0;

fn small(button: motion::MotionDiv) -> motion::MotionDiv {
    button.h(px(28.0)).px(px(10.0)).text_size(px(text::CAPTION))
}

impl Gallery {
    /// The picture of one compared file: its video while it plays, the
    /// thumbnail or the image otherwise.
    fn compare_picture(
        &self,
        compare: &Compare,
        side: usize,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let target = &compare.sides[side];
        let preview = match self.thumbnails.image(&target.entry.path) {
            Some(image) => Some(gpui::ImageSource::Render(image)),
            None if target.entry.demo => Some(target.entry.path.clone().into()),
            None => None,
        };

        let frame = div()
            .id(("compare-picture", side))
            .relative()
            .w_full()
            .h(px(PREVIEW_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(nexa_appearance::radius::MD))
            .overflow_hidden()
            .relative()
            .bg(paint(Role::MediaBackdrop))
            .when(compare.has_video(), |view| view.cursor_pointer())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_compare_playback(Some(side), cx);
            }));

        if let Some(player) = &compare.players[side] {
            let natural = player.read(cx).frame_size(cx);
            return match natural.filter(|_| !compare.fitted) {
                Some((width, height)) => frame.child(
                    div()
                        .flex_shrink_0()
                        .w(px(width as f32 / scale))
                        .h(px(height as f32 / scale))
                        .child(player.clone()),
                ),
                None => frame.child(div().size_full().child(player.clone())),
            };
        }

        if !self.show_previews {
            return frame.child(crate::collection::placeholder::fill(
                &target.entry.path,
                target.entry.video,
                40.0,
            ));
        }

        let natural = target.entry.details.resolution.filter(|_| !compare.fitted);

        frame.when_some(preview, |view, source| match natural {
            Some((width, height)) => view.child(
                img(source)
                    .flex_shrink_0()
                    .w(px(width as f32 / scale))
                    .h(px(height as f32 / scale))
                    .object_fit(gpui::ObjectFit::Fill),
            ),
            None => view.child(img(source).size_full().object_fit(gpui::ObjectFit::Contain)),
        })
    }

    fn compare_header(
        &self,
        compare: &Compare,
        side: usize,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let target = &compare.sides[side];
        let workspace = |target: &Side| {
            let (name, label) = if target.stage {
                ("inbox", "Входящие")
            } else {
                ("folder", "Библиотека")
            };

            controls::chip(("compare-workspace", side), true)
                .cursor_default()
                .child(icon(name).size(px(14.0)))
                .child(nexa_util::i18n::text(label))
        };

        div()
            .flex_1()
            .flex_basis(px(0.0))
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(self.compare_picture(compare, side, scale, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(compare.cross(), |view| view.child(workspace(target)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(text::BODY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(target.entry.details.filename.clone()),
                    )
                    .child(
                        small(
                            controls::button(("compare-delete", side), "")
                                .border_color(paint(Role::Line))
                                .text_color(paint(Role::Danger))
                                .child(icon("trash-2").size(px(14.0)))
                                .child(nexa_util::i18n::text("Удалить")),
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.delete_compared(side, window, cx);
                            },
                        )),
                    ),
            )
    }

    fn compare_playback(&self, compare: &Compare, cx: &mut Context<Self>) -> Div {
        let total = compare.total(cx).as_secs_f64();
        let position = compare.position(cx).as_secs_f64();
        let ready = compare.players.iter().any(Option::is_some);
        let playing = compare
            .targets()
            .first()
            .is_some_and(|(_, player)| player.read(cx).playing(cx));
        let progress = if total > 0.0 {
            (position / total).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let gallery = cx.weak_entity();

        let play = motion::button("compare-play")
            .keyboard_focus(true)
            .size(px(36.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(motion::Surface::gradient(
                140.0,
                paint(Role::AccentFill),
                paint(Role::AccentEnd),
            ))
            .text_color(paint(Role::OnAccent))
            .cursor_pointer()
            .hover_colors(Some(paint(Role::AccentHover).into()), None, None)
            .when(!ready, |view| view.opacity(0.35))
            .child(icon(if playing { "pause" } else { "play" }).size(px(18.0)))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_compare_playback(None, cx)));

        let bar = div()
            .id("compare-seek")
            .relative()
            .flex_1()
            .h(px(12.0))
            .cursor_pointer()
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, _, cx| {
                        let _ = gallery.update(cx, |this, _| {
                            if let Some(compare) = this.compare.as_mut() {
                                compare.seek_bounds = bounds;
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top(px(3.0))
                    .h(px(6.0))
                    .w_full()
                    .rounded_full()
                    .bg(paint(Role::LineStrong))
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(progress))
                            .rounded_full()
                            .bg(paint(ACCENT)),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    this.begin_compare_seek(event.position, cx);
                    cx.stop_propagation();
                }),
            );

        let mode = |id: &'static str, label: &'static str, fitted: bool| {
            let active = compare.fitted == fitted;
            let button = small(controls::button(id, nexa_util::i18n::text(label)));

            if active {
                button
            } else {
                button
                    .border_color(nexa_appearance::clear())
                    .bg(nexa_appearance::clear())
                    .text_color(paint(MUTED))
            }
            .on_click(cx.listener(move |this, _, _, cx| this.set_compare_fit(fitted, cx)))
        };

        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(24.0))
            .pb(px(12.0))
            .child(play)
            .child(
                div()
                    .whitespace_nowrap()
                    .text_size(px(text::SMALL))
                    .child(format!("{} / {}", time(position), time(total))),
            )
            .child(bar)
            .child(
                div()
                    .text_size(px(text::CAPTION))
                    .text_color(paint(MUTED))
                    .child(nexa_util::i18n::text("Синхронно")),
            )
            .child(
                motion::button("compare-sync")
                    .keyboard_focus(true)
                    .quiet_focus()
                    .cursor_pointer()
                    .child(crate::filters::Switch {
                        active: compare.synced,
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_compare_sync(cx))),
            )
            .child(mode("compare-fit", "Вписать", true))
            .child(mode("compare-actual", "1:1", false))
    }

    pub(crate) fn compare_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let compare = self.compare.as_ref().expect("comparison is open");
        let [left, right] = &compare.sides;
        let viewport = window.viewport_size();
        let scale = window.scale_factor();
        let width = (f32::from(viewport.width) - 32.0).min(920.0);
        let height = f32::from(viewport.height) - 32.0;

        let table = rows(&left.entry, &right.entry).into_iter().map(|row| {
            let differs = row.differs();
            let value = |text: &str| {
                div()
                    .flex_1()
                    .flex_basis(px(0.0))
                    .min_w_0()
                    .child(if text.is_empty() {
                        "—".to_owned()
                    } else {
                        text.to_owned()
                    })
            };

            div()
                .flex()
                .gap(px(12.0))
                .px(px(24.0))
                .py(px(3.0))
                .when(differs, |view| {
                    view.bg(paint(Role::AccentSoft))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .child(value(&row.values[0]).text_right())
                .child(
                    div()
                        .w(px(140.0))
                        .flex_shrink_0()
                        .text_center()
                        .text_color(paint(MUTED))
                        .font_weight(FontWeight::NORMAL)
                        .child(nexa_util::i18n::text(row.label).to_owned()),
                )
                .child(value(&row.values[1]))
        });

        let head = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.0))
            .h(px(48.0))
            .pl(px(24.0))
            .pr(px(12.0))
            .border_b_1()
            .border_color(paint(LINE))
            .child(
                div()
                    .flex_1()
                    .text_size(px(text::TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(nexa_util::i18n::text("Сравнение файлов")),
            )
            .child(controls::key_hint("Esc"))
            .child(
                controls::icon_button("compare-close", "close", "Закрыть")
                    .on_click(cx.listener(|this, _, window, cx| this.cancel_compare(window, cx))),
            );

        let action = if compare.cross() {
            controls::primary(
                controls::button("compare-replace", "")
                    .child(icon("replace").size(px(16.0)))
                    .child(nexa_util::i18n::text("Заменить в библиотеке…")),
            )
            .on_click(cx.listener(|this, _, window, cx| this.replace_compared(window, cx)))
        } else {
            controls::primary(
                controls::button("compare-open-both", "")
                    .child(icon("external-link").size(px(16.0)))
                    .child(nexa_util::i18n::text("Открыть оба")),
            )
            .on_click(cx.listener(|this, _, _, cx| this.open_compared(cx)))
        };

        let footer = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(12.0))
            .h(px(56.0))
            .px(px(24.0))
            .border_t_1()
            .border_color(paint(LINE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(controls::key_hint(nexa_util::i18n::text("Пробел")))
                    .child(
                        div()
                            .text_color(paint(MUTED))
                            .child(nexa_util::i18n::text("пуск и пауза")),
                    ),
            )
            .child(div().flex_1())
            .child(action);

        let panel = controls::dialog()
            .id("compare-panel")
            .track_focus(&compare.focus)
            .w(px(width))
            .max_h(px(height))
            .text_color(paint(TEXT))
            .text_size(px(text::SMALL))
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "space" {
                    this.toggle_compare_playback(None, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                if event.pressed_button.is_none() {
                    this.end_compare_seek(cx);
                } else if this.compare.as_ref().is_some_and(|compare| compare.seeking) {
                    this.compare_seek_pointer(event.position, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_compare_seek(cx)),
            )
            .child(head)
            .child(
                div()
                    .id("compare-body")
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .gap(px(12.0))
                            .px(px(24.0))
                            .pt(px(12.0))
                            .pb(px(10.0))
                            .child(self.compare_header(compare, 0, scale, cx))
                            .child(self.compare_header(compare, 1, scale, cx)),
                    )
                    .when(compare.has_video(), |view| {
                        view.child(self.compare_playback(compare, cx))
                    })
                    .child(
                        div()
                            .py(px(4.0))
                            .border_t_1()
                            .border_color(paint(LINE))
                            .children(table),
                    ),
            )
            .child(footer);

        let layer = div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .when_some(compare.backdrop.clone(), |view, backdrop| {
                view.child(img(backdrop).absolute().inset_0().size_full())
            })
            .child(div().absolute().inset_0().bg(tint(Role::Backdrop, 0xad)))
            .child(motion::rise_in(
                div().relative().child(panel),
                "compare-window",
                self.exit,
            ));

        motion::dim_in(layer, "compare-dim", self.exit)
    }
}
