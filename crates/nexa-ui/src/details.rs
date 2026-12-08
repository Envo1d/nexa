use gpui::{
    BoxShadow, ClipboardItem, Context, Div, SharedString, Stateful, Window, div, point, prelude::*,
    px,
};
use gpui_component::scroll::{Scrollbar, ScrollbarShow};
use nexa_appearance::{Role, clear, paint, tint};

use super::{Gallery, LINE, MUTED, SURFACE, TEXT, shell::icon};

mod scrolling;

pub(super) use scrolling::ScrollMotion;

impl Gallery {
    pub(super) fn details(&mut self, _: &Window, cx: &mut Context<Self>) -> Div {
        let chip_size = nexa_appearance::text::CAPTION;
        let panel = div()
            .flex()
            .flex_col()
            .h_full()
            .w_full()
            .bg(gpui::linear_gradient(
                120.0,
                gpui::linear_color_stop(paint(SURFACE), 0.0),
                gpui::linear_color_stop(paint(Role::SurfaceAlt), 1.0),
            ))
            .rounded(px(10.0))
            .border_1()
            .border_color(paint(LINE))
            .shadow(vec![BoxShadow {
                color: tint(Role::Shadow, 0x80).into(),
                offset: point(px(-12.0), px(0.0)),
                blur_radius: px(36.0),
                spread_radius: px(0.0),
            }])
            .overflow_hidden()
            .occlude()
            .child(
                div()
                    .h(px(56.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .pl(px(16.0))
                    .pr(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(nexa_util::i18n::text("Информация о файле")),
                    )
                    .child(
                        super::motion::button("close-details")
                            .size(px(28.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.0))
                            .text_color(paint(MUTED))
                            .cursor_pointer()
                            .hover_colors(
                                Some(tint(Role::Accent, 0x1a).into()),
                                Some(paint(TEXT).into()),
                                None,
                            )
                            .child(icon("close").size(px(18.0)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.details_open = false;
                                cx.notify();
                            })),
                    ),
            );
        let selected = if self.selection.len() != 1 {
            None
        } else {
            self.selected.filter(|&index| index < self.entries.len())
        };
        let Some(index) = selected else {
            return panel.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .gap_3()
                    .text_color(paint(MUTED))
                    .text_center()
                    .child(icon("info").size(px(32.0)))
                    .child(
                        div()
                            .text_color(paint(TEXT))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(if self.selection.len() > 1 {
                                if nexa_util::i18n::english() {
                                    format!("{} files selected", self.selection.len())
                                } else {
                                    format!("Выбрано файлов: {}", self.selection.len())
                                }
                            } else {
                                nexa_util::i18n::text("Файл не выбран").to_owned()
                            }),
                    )
                    .child(nexa_util::i18n::text(
                        "Выберите один файл, чтобы просмотреть информацию.",
                    )),
            );
        };
        self.request_thumbnail(index);
        let entry = &self.entries[index];
        let entry_favorite = entry.favorite;
        let artist: Vec<_> = entry.details.artist.iter().cloned().collect();
        let characters: Vec<_> = entry
            .characters
            .split(", ")
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .collect();
        let mut fields = vec![
            (
                "Тип файла",
                format!(
                    "{} ({})",
                    entry.extension,
                    if entry.video {
                        nexa_util::i18n::text("Видео")
                    } else {
                        nexa_util::i18n::text("Изображение")
                    }
                ),
            ),
            (
                "Размер",
                entry
                    .details
                    .size
                    .map(format_size)
                    .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into()),
            ),
            (
                "Разрешение",
                entry
                    .details
                    .resolution
                    .map(|(width, height)| format!("{width} × {height}"))
                    .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into()),
            ),
        ];
        if entry.video {
            fields.push((
                "Длительность",
                super::layout::full_duration(entry.duration.as_deref()),
            ));
            fields.push((
                "FPS",
                entry
                    .details
                    .fps
                    .map(format_fps)
                    .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into()),
            ));
        }
        fields.push((
            "Изменён",
            entry
                .date_label
                .clone()
                .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into()),
        ));
        fields.push((
            "Создан",
            entry
                .details
                .created_label
                .clone()
                .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into()),
        ));
        if entry.video {
            fields.push((
                "Кодек",
                entry
                    .details
                    .codec
                    .clone()
                    .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into()),
            ));
            fields.push((
                "Битрейт",
                entry
                    .details
                    .bitrate_mbps
                    .map(|value| {
                        if nexa_util::i18n::english() {
                            format!("{value:.2} Mbit/s")
                        } else {
                            format!("{value:.2} Мбит/с")
                        }
                    })
                    .unwrap_or_else(|| nexa_util::i18n::text("Недоступно").into()),
            ));
        }

        let content = div()
            .id("details-scroll-content")
            .on_scroll_wheel(
                cx.listener(|this, event: &gpui::ScrollWheelEvent, window, cx| {
                    this.scroll_details(event, window, cx);
                }),
            )
            .flex()
            .flex_col()
            .w_full()
            .px(px(15.0))
            .pr(px(21.0))
            .pb(px(14.0))
            .child(
                div()
                    .my(px(14.0))
                    .text_size(px(13.0))
                    .line_height(px(16.0))
                    .whitespace_normal()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(entry.details.filename.clone()),
            )
            .when(entry.details.needs_distribution, |view| {
                // `item.nativeRedistribution` note in FileDetails.vue.
                view.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(paint(MUTED))
                        .whitespace_normal()
                        .child(format!(
                            "{} {}{}",
                            nexa_util::i18n::text("Требуется перераспределение · Файл остаётся в"),
                            entry.path.display(),
                            nexa_util::i18n::text(
                                ". Распределение пока работает в режиме предпросмотра."
                            ),
                        )),
                )
            })
            .when(self.show_previews, |view| {
                view.child(
                    div()
                        .relative()
                        .h(px(201.25))
                        .w_full()
                        .rounded(px(6.0))
                        .overflow_hidden()
                        .border_1()
                        .border_color(paint(LINE))
                        .child(self.picture_fitted(index, true))
                        .child(preview_badge(
                            if entry.video {
                                nexa_util::i18n::text("Предпросмотр видео")
                            } else {
                                nexa_util::i18n::text("Предпросмотр изображения")
                            },
                            false,
                        ))
                        .when_some(entry.duration.clone(), |view, duration| {
                            view.child(preview_badge(&duration, true))
                        }),
                )
            })
            .when(!self.stage, |view| {
                view.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .pt(px(20.0))
                        .pb(px(16.0))
                        .border_b_1()
                        .border_color(paint(LINE))
                        .child(self.metadata_group(
                            "copyrights",
                            nexa_util::i18n::text("Произведение"),
                            &entry.details.copyrights,
                            (Role::DangerBg, Role::CopyrightText, chip_size),
                            cx,
                        ))
                        .child(self.metadata_group(
                            "artist",
                            nexa_util::i18n::text("Автор"),
                            &artist,
                            (Role::ArtistBg, Role::ArtistText, chip_size),
                            cx,
                        ))
                        .child(self.metadata_group(
                            "characters",
                            nexa_util::i18n::text("Персонажи"),
                            &characters,
                            (Role::CharacterBg, Role::CharacterText, chip_size),
                            cx,
                        ))
                        .child(self.metadata_group(
                            "tags",
                            nexa_util::i18n::text("Теги"),
                            &entry.tags,
                            (Role::AccentSoft, Role::TextAccent, chip_size),
                            cx,
                        )),
                )
            })
            .child(
                div()
                    .mt(px(10.0))
                    .mb(px(17.0))
                    .children(fields.into_iter().map(|(label, value)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .py(px(10.0))
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .line_height(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_1()
                                    .gap(px(10.0))
                                    .text_color(paint(MUTED))
                                    .child(
                                        icon(match label {
                                            "Размер" | "Тип файла" => "files",
                                            "Разрешение" => "scan",
                                            "Длительность" => "clock",
                                            "Изменён" | "Создан" => "calendar",
                                            _ => "film",
                                        })
                                        .size(px(16.0))
                                        .flex_shrink_0(),
                                    )
                                    .child(nexa_util::i18n::text(label)),
                            )
                            .child(div().min_w_0().text_right().child(value))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .child(
                        detail_button(
                            "open-detail",
                            nexa_util::i18n::text("Открыть файл"),
                            "arrow",
                            true,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.selected = Some(index);
                                this.open_selected(window, cx);
                            },
                        )),
                    )
                    .child(
                        detail_button(
                            "reveal-detail",
                            nexa_util::i18n::text("Открыть папку"),
                            "folder",
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            tracing::info!(
                                operation = "reveal_file",
                                "File location reveal requested"
                            );
                            cx.reveal_path(&this.entries[index].path);
                        })),
                    )
                    .when(!self.stage, |view| {
                        view.child(
                            detail_button(
                                "copy-detail",
                                nexa_util::i18n::text("Копировать путь"),
                                "copy",
                                false,
                            )
                            .h(px(34.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        this.entries[index].display_path(),
                                    ));
                                    tracing::debug!(
                                        operation = "copy_path",
                                        "Selected path copied"
                                    );
                                },
                            )),
                        )
                    })
                    // `FileDetails.vue`: a plain `secondary-button` with the `share` icon.
                    .when(self.stage, |view| {
                        view.child(
                            detail_button(
                                "detail-distribute",
                                nexa_util::i18n::text("Распределить"),
                                "share",
                                false,
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.open_distribution(window, cx)
                                }),
                            ),
                        )
                    })
                    .when(!self.stage, |view| {
                        view.child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    detail_button("detail-favorite", "", "heart", false)
                                        .flex_1()
                                        .flex_basis(px(0.0))
                                        .when(entry.favorite, |view| {
                                            view.text_color(paint(Role::TextAccent))
                                        })
                                        .tooltip(move |window, cx| {
                                            gpui_component::tooltip::Tooltip::new(
                                                if entry_favorite {
                                                    nexa_util::i18n::text("Убрать из избранного")
                                                } else {
                                                    nexa_util::i18n::text("Добавить в избранное")
                                                },
                                            )
                                            .build(window, cx)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_favorite(index, cx);
                                        })),
                                )
                                .child(
                                    detail_button("detail-share", "", "share", false)
                                        .flex_1()
                                        .flex_basis(px(0.0))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.run_file_action(
                                                index,
                                                super::file_operations::Action::Share,
                                                window,
                                                cx,
                                            )
                                        })),
                                )
                                .child(
                                    detail_button("detail-tags", "", "tag", false)
                                        .flex_1()
                                        .flex_basis(px(0.0))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.open_file_tags(index, window, cx)
                                        })),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .flex_basis(px(0.))
                                        .child(self.file_actions(index, true, cx)),
                                ),
                        )
                    }),
            );

        panel.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, _| {
                        this.details_motion = None;
                    }),
                )
                .child(
                    div()
                        .id("details-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.details_scroll)
                        .child(content),
                )
                .child(
                    div().absolute().top_0().left_0().size_full().child(
                        Scrollbar::vertical(&self.details_scroll)
                            .scrollbar_show(ScrollbarShow::Scrolling),
                    ),
                ),
        )
    }

    fn metadata_group(
        &self,
        id: &'static str,
        label: &str,
        values: &[String],
        style: (Role, Role, f32),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (background, foreground, chip_size) = style;

        div()
            .id(id)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(paint(MUTED))
                    .child(label.to_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(values.iter().enumerate().map(|(index, value)| {
                        let search = value.clone();
                        let hover_background = nexa_appearance::blend(background, foreground, 0.12);

                        super::motion::button(index)
                            .min_w_0()
                            .max_w_full()
                            .whitespace_normal()
                            .rounded(px(12.0))
                            .px(px(7.0))
                            .py(px(3.0))
                            .border_1()
                            .border_color(paint(match id {
                                "copyrights" => Role::CopyrightLine,
                                "artist" => Role::ArtistLine,
                                "characters" => Role::CharacterLine,
                                _ => Role::AccentLine,
                            }))
                            .bg(paint(background))
                            .text_color(paint(foreground))
                            .text_size(px(chip_size))
                            .line_height(px(14.0))
                            .cursor_pointer()
                            .hover_colors(Some(hover_background.into()), None, None)
                            .child(SharedString::from(value.clone()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.add_search(&search, window, cx);
                            }))
                    }))
                    .when(values.is_empty(), |view| {
                        view.child(div().text_size(px(12.0)).text_color(paint(MUTED)).child(
                            if id == "tags" {
                                nexa_util::i18n::text("Тегов пока нет")
                            } else {
                                nexa_util::i18n::text("Недоступно")
                            },
                        ))
                    }),
            )
    }
}

fn preview_badge(label: &str, right: bool) -> Div {
    div()
        .absolute()
        .bottom(px(7.0))
        .when(right, |view| view.right(px(7.0)))
        .when(!right, |view| view.left(px(7.0)))
        .px(px(5.0))
        .py(px(3.0))
        .rounded(px(4.0))
        .bg(tint(Role::MediaScrim, 0xc2))
        .text_color(paint(Role::OnAccent))
        .text_color(paint(Role::OnAccent))
        .text_size(px(12.0))
        .line_height(px(if right { 12.0 } else { 11.0 }))
        .child(label.to_owned())
}

/// `toLocaleString(locale, { maximumFractionDigits: 3 })` for frame rates.
pub(super) fn format_fps(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if nexa_util::i18n::english() {
        text.to_owned()
    } else {
        text.replace('.', ",")
    }
}

pub(super) fn detail_button(
    id: &'static str,
    label: &str,
    name: &'static str,
    primary: bool,
) -> super::motion::MotionDiv {
    let icon_only = label.is_empty();
    let tooltip = if icon_only {
        match name {
            "share" => nexa_util::i18n::text("Поделиться файлом"),
            "tag" => nexa_util::i18n::text("Редактировать теги"),
            "more" => nexa_util::i18n::text("Другие действия"),
            _ => "",
        }
    } else {
        ""
    };

    super::motion::button(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .h(px(crate::controls::BUTTON_HEIGHT))
        .px(px(if icon_only { 0.0 } else { 12.0 }))
        .rounded(px(nexa_appearance::radius::MD))
        .border_1()
        .border_color(if primary { clear() } else { paint(LINE) })
        .bg(paint(Role::SurfaceRaised))
        .when(primary, |view| {
            view.bg(super::motion::Surface::gradient(
                120.0,
                paint(Role::AccentFill),
                paint(Role::AccentEnd),
            ))
        })
        .text_color(paint(if primary { Role::OnAccent } else { TEXT }))
        .text_size(px(nexa_appearance::text::SMALL))
        .line_height(px(16.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover_colors(
            Some(
                paint(if primary {
                    Role::AccentHover
                } else {
                    Role::SurfaceHover
                })
                .into(),
            ),
            None,
            Some(if primary {
                clear().into()
            } else {
                paint(Role::AccentLine).into()
            }),
        )
        .child(icon(name).size(px(if icon_only {
            18.0
        } else if name == "copy" {
            16.0
        } else {
            17.0
        })))
        // A shrinkable, centered label lets long button text wrap like CSS.
        .when(!icon_only, |view| {
            view.child(div().min_w_0().text_center().child(label.to_owned()))
        })
        .when(!tooltip.is_empty(), |view| {
            view.tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tooltip).build(window, cx)
            })
        })
}

pub(super) fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        if nexa_util::i18n::english() {
            format!("{:.2} GB", bytes as f64 / 1024.0_f64.powi(3))
        } else {
            format!("{:.2} ГБ", bytes as f64 / 1024.0_f64.powi(3))
        }
    } else {
        if nexa_util::i18n::english() {
            format!("{:.2} MB", bytes as f64 / 1024.0_f64.powi(2))
        } else {
            format!("{:.2} МБ", bytes as f64 / 1024.0_f64.powi(2))
        }
    }
}

#[cfg(test)]
mod tests;
