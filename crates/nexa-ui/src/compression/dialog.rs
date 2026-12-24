//! The "Compress video" window: settings, and the offer to get FFmpeg.

use gpui::{
    AnyElement, Context, Div, FontWeight, Stateful, Window, anchored, deferred, div, prelude::*, px,
};
use gpui_component::input::Input;
use nexa_appearance::{Role, clear, paint, radius, text, tint};
use nexa_ffmpeg::encode::{AudioMode, Codec, Container, Encoder, Resolution};

use super::{
    Dialog, Form, Select, Stage,
    choices::{FpsChoice, STANDARD_FPS, has_codec, max_fps, max_resolution},
    message,
};
use crate::{Gallery, controls, ffmpeg::Phase, motion, shell::icon};

const LABEL_WIDTH: f32 = 110.0;
const WIDTH: f32 = 720.0;
const SETUP_WIDTH: f32 = 560.0;

/// Applies one option of a drop-down list to the form.
type Choose = Box<dyn Fn(&mut Form)>;

/// The dimmed layer every compression window sits on.
pub(super) fn backdrop(content: Div, exit: f32) -> AnyElement {
    let layer = div()
        .absolute()
        .top(px(crate::layout::TITLEBAR_HEIGHT))
        .left_0()
        .right_0()
        .bottom_0()
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .bg(tint(Role::Backdrop, 0xad))
        .child(motion::rise_in(content, "compression-window", exit));

    motion::dim_in(layer, "compression-dim", exit)
}

/// Title, the files it concerns and a close button.
pub(super) fn head(title: &str, note: String, cx: &mut Context<Gallery>) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(12.0))
        .h(px(64.0))
        .pl(px(20.0))
        .pr(px(12.0))
        .border_b_1()
        .border_color(paint(Role::Line))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(text::TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(message(title)),
                )
                .child(caption(note)),
        )
        .child(
            controls::icon_button("compression-close", "close", "Закрыть").on_click(cx.listener(
                |this, _, _, cx| {
                    this.close_compression(cx);
                },
            )),
        )
}

pub(super) fn caption(value: String) -> Div {
    div()
        .text_size(px(text::CAPTION))
        .line_height(px(17.0))
        .text_color(paint(Role::Muted))
        .child(value)
}

fn field(label: &str, content: impl IntoElement) -> Div {
    div()
        .flex()
        .gap(px(16.0))
        .child(
            div()
                .w(px(LABEL_WIDTH))
                .flex_shrink_0()
                .pt(px(8.0))
                .text_size(px(text::SMALL))
                .text_color(paint(Role::Muted))
                .child(message(label)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(6.0))
                .child(content),
        )
}

fn segmented(
    id: &'static str,
    selected: Option<usize>,
    options: impl IntoIterator<Item = motion::MotionDiv>,
) -> motion::Segmented {
    let track = div()
        .gap(px(2.0))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(paint(Role::Line))
        .bg(paint(Role::SurfaceRaised));

    motion::segmented(id, track, selected, options)
}

fn segment(
    id: impl Into<gpui::ElementId>,
    label: String,
    selected: bool,
    enabled: bool,
) -> motion::MotionDiv {
    motion::button(id)
        .keyboard_focus(enabled)
        .flex()
        .items_center()
        .h(px(28.0))
        .px(px(12.0))
        .rounded(px(6.0))
        .text_size(px(text::SMALL))
        .bg(clear())
        .text_color(paint(if selected { Role::Accent } else { Role::Text }))
        .when(selected, |view| view.font_weight(FontWeight::SEMIBOLD))
        .when(enabled, |view| view.cursor_pointer())
        .when(!enabled, |view| view.opacity(0.35).line_through())
        .child(label)
}

impl Gallery {
    /// Changes the form of the open dialog, when it shows one.
    fn edit_form(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Form)) {
        if let Some(dialog) = &mut self.compression.dialog
            && let Stage::Form(form) = &mut dialog.stage
        {
            edit(form);
            cx.notify();
        }
    }

    pub(crate) fn compression_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(dialog) = &self.compression.dialog else {
            return div().into_any_element();
        };

        let content = match &dialog.stage {
            Stage::Preparing | Stage::Starting => controls::dialog()
                .w(px(SETUP_WIDTH))
                .child(head("Сжать видео", String::new(), cx))
                .child(
                    div()
                        .p(px(24.0))
                        .text_size(px(text::SMALL))
                        .text_color(paint(Role::Muted))
                        .child(message(if matches!(dialog.stage, Stage::Starting) {
                            "Запуск…"
                        } else {
                            "Проверяю FFmpeg и читаю видео…"
                        })),
                ),
            Stage::Setup { names, note } => self.compression_setup(names, note.as_deref(), cx),
            Stage::Form(form) => self.compression_form(dialog, form, window, cx),
        };

        backdrop(content, self.exit).into_any_element()
    }

    fn compression_setup(
        &self,
        names: &[String],
        note: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let source = match names {
            [name] => name.clone(),
            _ => format!("{} {}", names.len(), message("видео")),
        };
        let busy = self.ffmpeg.busy();
        let complete = self.ffmpeg.complete();
        let progress = match self.ffmpeg.phase {
            Phase::Downloading { done, total } if total > 0 => Some(
                message("Загрузка FFmpeg: {percent}%")
                    .replace("{percent}", &(done.saturating_mul(100) / total).to_string()),
            ),
            Phase::Downloading { .. } => Some(message("Загрузка…")),
            Phase::Verifying => Some(message("Проверка загрузки…")),
            Phase::Extracting => Some(message("Распаковка…")),
            Phase::Idle | Phase::Failed(_) => None,
        };
        let actions = div()
            .flex()
            .gap(px(8.0))
            .pt(px(4.0))
            .when(!busy && !complete, |view| {
                view.child(
                    controls::primary(controls::button("compression-download", ""))
                        .child(icon("folder-input").size(px(16.0)))
                        .child(message("Скачать FFmpeg"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.ffmpeg_install(window, cx);
                        })),
                )
            })
            .when(!busy, |view| {
                view.child(
                    controls::button("compression-own", "")
                        .child(icon("folder").size(px(16.0)))
                        .child(message("Указать свой ffmpeg.exe…"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.choose_ffmpeg(window, cx);
                        })),
                )
            })
            .when(busy, |view| {
                view.child(
                    controls::button("compression-stop-download", "")
                        .child(message("Отмена"))
                        .on_click(cx.listener(|this, _, _, cx| this.ffmpeg_cancel(cx))),
                )
            });

        controls::dialog()
            .w(px(SETUP_WIDTH))
            .child(head("Сжать видео", source, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .px(px(24.0))
                    .pt(px(20.0))
                    .pb(px(28.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(message("Для сжатия нужен FFmpeg")),
                    )
                    .child(
                        div()
                            .text_size(px(text::SMALL))
                            .line_height(px(20.0))
                            .text_color(paint(Role::Muted))
                            .child(message(
                                "Nexa может скачать проверенную LGPL-сборку или использовать вашу. Без вашего согласия ничего не скачивается.",
                            )),
                    )
                    .when_some(note, |view, note| {
                        view.child(
                            div()
                                .text_size(px(text::SMALL))
                                .text_color(paint(Role::Danger))
                                .child(note.to_owned()),
                        )
                    })
                    .when_some(progress, |view, progress| view.child(caption(progress)))
                    .child(actions),
            )
    }

    fn compression_form(
        &self,
        dialog: &Dialog,
        form: &Form,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let choices = form.choices;
        let infos = || form.files.iter().map(|item| &item.info);
        let custom = dialog.custom.read(cx).value().to_string();
        let count = form.files.len();
        let largest = max_resolution(infos());
        let source_fps = max_fps(infos());
        let codec = choices.encoder.codec();
        let hevc = has_codec(&form.selection.encoders, Codec::Hevc);
        let ready = choices
            .settings(&form.selection.encoders, &custom)
            .is_some();
        let ten_bit = form
            .selection
            .encoders
            .iter()
            .any(|item| item.encoder == choices.encoder && item.ten_bit);

        let offered: Vec<Codec> = [Codec::Av1, Codec::Hevc]
            .into_iter()
            .filter(|&option| has_codec(&form.selection.encoders, option))
            .collect();
        let codecs = segmented(
            "compression-codecs",
            offered.iter().position(|&option| option == codec),
            offered.into_iter().enumerate().map(|(index, option)| {
                segment(
                    ("compression-codec", index),
                    option.label().to_owned(),
                    codec == option,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.edit_form(cx, |form| {
                        form.choices.set_codec(option, &form.selection.encoders);
                    });
                }))
            }),
        );
        let software_hevc = form
            .selection
            .encoders
            .iter()
            .any(|item| item.encoder == Encoder::X265);
        let codec_hint = if !hevc {
            "HEVC скрыт: ни один кодировщик видеокарты не прошёл пробное кодирование. Его можно включить, указав в настройках свою GPL-сборку FFmpeg с libx265."
        } else if codec == Codec::Hevc && software_hevc {
            "HEVC кодируют видеокарта или процессор (x265)."
        } else if codec == Codec::Hevc {
            "HEVC кодирует только видеокарта: в этой сборке FFmpeg нет x265. Программный вариант появится, если установить в систему GPL-сборку с libx265 и добавить её в PATH."
        } else {
            "AV1 работает на любом процессоре и обычно даёт меньший файл."
        };
        let encoders: Vec<Encoder> = form
            .selection
            .encoders
            .iter()
            .map(|item| item.encoder)
            .filter(|encoder| encoder.codec() == codec)
            .collect();
        let encoder_select = self.select(
            Select::Encoder,
            self.popovers.compression.shown().map(|shown| shown.0) == Some(Select::Encoder),
            encoder_label(choices.encoder),
            encoders
                .into_iter()
                .map(|encoder| {
                    (
                        encoder_label(encoder),
                        Box::new(move |form: &mut Form| form.choices.set_encoder(encoder))
                            as Choose,
                    )
                })
                .collect(),
            cx,
        );

        let resolutions = segmented(
            "compression-resolutions",
            Resolution::ALL
                .into_iter()
                .position(|option| option == choices.resolution),
            Resolution::ALL
                .into_iter()
                .enumerate()
                .map(|(index, option)| {
                    let enabled = option <= largest;

                    segment(
                        ("compression-resolution", index),
                        option.label().to_owned(),
                        choices.resolution == option,
                        enabled,
                    )
                    .when(enabled, |view| {
                        view.on_click(cx.listener(move |this, _, _, cx| {
                            this.edit_form(cx, |form| form.choices.resolution = option);
                        }))
                    })
                }),
        );

        let rates: Vec<FpsChoice> = STANDARD_FPS
            .into_iter()
            .map(FpsChoice::Standard)
            .chain([FpsChoice::Custom])
            .collect();
        let fps_selected = rates.iter().position(|&option| option == choices.fps);
        let fps_options = rates.into_iter().enumerate().map(|(index, option)| {
            let label = match option {
                FpsChoice::Standard(value) => value.to_string(),
                FpsChoice::Custom => message("Свой"),
            };

            segment(
                ("compression-fps", index),
                label,
                choices.fps == option,
                true,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.edit_form(cx, |form| form.choices.fps = option);
            }))
        });
        let fps = segmented("compression-rates", fps_selected, fps_options);
        let requested = choices.requested_fps(&custom);
        let decimal = if nexa_util::i18n::english() { '.' } else { ',' };
        let warning = match (requested, source_fps) {
            (None, _) => Some(message("Введите число от 1 до 1000")),
            (Some(requested), Some(source)) if requested.exceeds(source) => Some(
                message(
                    "В исходнике {max} fps. Значение {value} будет ограничено до {max}: дубли кадров только увеличат файл.",
                )
                .replace("{max}", &source.label(decimal))
                .replace("{value}", &requested.label(decimal)),
            ),
            _ => None,
        };
        let fps_column = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.0))
            .child(fps)
            .when(choices.fps == FpsChoice::Custom, |view| {
                view.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().w(px(120.0)).child(Input::new(&dialog.custom)))
                        .child(caption("fps".into())),
                )
            })
            .when_some(warning, |view, warning| {
                view.child(caption(warning).text_color(paint(Role::Warning)))
            });

        let audio_label = |mode: AudioMode| {
            message(match mode {
                AudioMode::CopyOrOpus => "Копировать, если подходит, иначе Opus 128 кбит/с",
                AudioMode::Opus => "Opus 128 кбит/с",
            })
        };
        let audio_select = self.select(
            Select::Audio,
            self.popovers.compression.shown().map(|shown| shown.0) == Some(Select::Audio),
            audio_label(choices.audio),
            [AudioMode::CopyOrOpus, AudioMode::Opus]
                .into_iter()
                .map(|mode| {
                    (
                        audio_label(mode),
                        Box::new(move |form: &mut Form| form.choices.audio = mode) as Choose,
                    )
                })
                .collect(),
            cx,
        );

        let containers = segmented(
            "compression-containers",
            [Container::Mp4, Container::WebM]
                .into_iter()
                .position(|option| option == choices.container),
            [Container::Mp4, Container::WebM]
                .into_iter()
                .enumerate()
                .map(|(index, option)| {
                    let enabled = option == Container::Mp4 || codec == Codec::Av1;
                    let label = match option {
                        Container::Mp4 => "MP4",
                        Container::WebM => "WebM",
                    };

                    segment(
                        ("compression-container", index),
                        label.to_owned(),
                        choices.container == option,
                        enabled,
                    )
                    .when(enabled, |view| {
                        view.on_click(cx.listener(move |this, _, _, cx| {
                            this.edit_form(cx, |form| form.choices.container = option);
                        }))
                    })
                }),
        );

        let start_label = if count > 1 {
            message("Сжать {count} видео").replace("{count}", &count.to_string())
        } else {
            message("Начать сжатие")
        };
        let start = controls::primary(controls::button("compression-start", ""))
            .child(icon("video").size(px(16.0)))
            .child(start_label)
            .when(!ready, |view| view.opacity(0.35).cursor_default())
            .when(ready, |view| {
                view.on_click(cx.listener(|this, _, _, cx| this.start_compression(cx)))
            });
        let foot = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.0))
            .h(px(64.0))
            .px(px(20.0))
            .border_t_1()
            .border_color(paint(Role::Line))
            .child(caption(message("Оригинал не изменится, пока вы не решите")))
            .child(div().flex_1())
            .child(
                controls::button("compression-cancel", "")
                    .child(message("Отмена"))
                    .on_click(cx.listener(|this, _, _, cx| this.close_compression(cx))),
            )
            .child(start);

        controls::dialog()
            .w(px(WIDTH))
            .child(head("Сжать видео", source_note(form), cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .p(px(20.0))
                    .child(field(
                        "Кодек",
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(px(6.0))
                            .child(codecs)
                            .child(caption(message(codec_hint))),
                    ))
                    .child(field(
                        "Кодировщик",
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(px(6.0))
                            .child(encoder_select)
                            .when(codec == Codec::Hevc, |view| {
                                view.child(caption(message(
                                    "Показаны только те, что прошли пробное кодирование.",
                                )))
                            }),
                    ))
                    .child(field(
                        "Разрешение",
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(px(6.0))
                            .child(resolutions)
                            .when(largest < Resolution::P2160, |view| {
                                view.child(caption(message("Увеличивать разрешение нельзя.")))
                            }),
                    ))
                    .child(field("Кадров/с", fps_column))
                    .child(field("Звук", audio_select))
                    .child(field(
                        "Контейнер",
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(px(6.0))
                            .child(containers)
                            .child(caption(message(if ten_bit {
                                "10 бит, качество подбирается под разрешение и fps."
                            } else {
                                "8 бит: эта видеокарта не кодирует 10 бит. Качество подбирается под разрешение и fps."
                            }))),
                    )),
            )
            .child(foot)
    }

    /// A drop-down list under the value it chooses.
    fn select(
        &self,
        kind: Select,
        open: bool,
        value: String,
        options: Vec<(String, Choose)>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = match kind {
            Select::Encoder => "compression-encoder",
            Select::Audio => "compression-audio",
        };
        let button = controls::button((id, 0usize), "")
            .h(px(34.0))
            .px(px(12.0))
            .bg(paint(Role::SurfaceRaised))
            .font_weight(FontWeight::NORMAL)
            .child(value)
            .child(icon("chevron-down").size(px(14.0)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.edit_form(cx, |form| {
                    form.open = (form.open != Some(kind)).then_some(kind);
                });
            }));
        let list = open.then(|| {
            let items = options
                .into_iter()
                .enumerate()
                .map(|(index, (label, apply))| {
                    motion::button((id, index + 1))
                        .keyboard_focus(true)
                        .flex()
                        .items_center()
                        .h(px(32.0))
                        .px(px(12.0))
                        .rounded(px(6.0))
                        .text_size(px(text::SMALL))
                        .cursor_pointer()
                        .hover_colors(Some(paint(Role::SurfaceHover).into()), None, None)
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit_form(cx, |form| {
                                apply(form);
                                form.open = None;
                            });
                        }))
                });

            let menu = controls::dialog()
                .mt(px(4.0))
                .p(px(4.0))
                .min_w(px(220.0))
                .children(items);

            let exit = self
                .popovers
                .compression
                .shown()
                .map_or(0.0, |shown| shown.1);
            let menu = menu.when(exit > 0.0, |menu| menu.child(motion::blocker()));

            deferred(
                anchored()
                    .snap_to_window_with_margin(px(8.0))
                    .child(div().child(motion::menu_in(menu, "compression-options", exit))),
            )
        });

        div()
            .id(id)
            .flex()
            .flex_col()
            .items_start()
            .child(button)
            .children(list)
    }
}

fn encoder_label(encoder: Encoder) -> String {
    match encoder {
        Encoder::SvtAv1 => format!("{} · SVT-AV1", message("Процессор")),
        Encoder::HevcNvenc => "NVIDIA GeForce · HEVC NVENC".into(),
        Encoder::HevcAmf => "AMD Radeon · HEVC AMF".into(),
        Encoder::HevcQsv => "Intel · HEVC Quick Sync".into(),
        Encoder::X265 => format!("{} · x265", message("Процессор")),
    }
}

/// "2 видео · 3840 × 2160 · 60 fps · 8,4 ГБ"; values that differ are left out.
fn source_note(form: &Form) -> String {
    let decimal = if nexa_util::i18n::english() { '.' } else { ',' };
    let first = &form.files[0];
    let mut parts = vec![if form.files.len() == 1 {
        first.source.name()
    } else {
        format!("{} {}", form.files.len(), message("видео"))
    }];

    let size = (first.info.width, first.info.height);
    if form
        .files
        .iter()
        .all(|item| (item.info.width, item.info.height) == size)
    {
        parts.push(format!("{} × {}", size.0, size.1));
    }
    if let Some(fps) = first.info.fps
        && form.files.iter().all(|item| item.info.fps == Some(fps))
    {
        parts.push(format!("{} fps", fps.label(decimal)));
    }
    let bytes = form.files.iter().map(|item| item.source.size).sum();
    parts.push(crate::large_files::compact_size(bytes));

    parts.join(" · ")
}
