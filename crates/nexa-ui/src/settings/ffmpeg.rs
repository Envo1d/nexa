//! Settings card for the optional FFmpeg: the installation, the user's own
//! program and what the program in use can encode.

use gpui::{Context, Div, div, prelude::*, px};
use nexa_appearance::Role;
use nexa_ffmpeg::encode::Encoder;

use super::Gallery;
use super::presentation::{action, described, notice, panel, row, small, track};
use crate::ffmpeg::{Origin, Phase};

impl Gallery {
    pub(super) fn settings_ffmpeg_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let state = &self.ffmpeg;
        let demo = self.demo_session();
        let complete = state.complete();
        let busy = state.busy();

        let (status, fraction) = match &state.phase {
            _ if demo => (
                nexa_util::i18n::text("Только в настольном приложении").to_owned(),
                None,
            ),
            Phase::Downloading { done, total } if *total > 0 => {
                let fraction = (*done as f32 / *total as f32).clamp(0.0, 1.0);
                let percent = (fraction * 100.0).floor() as u32;

                (
                    nexa_util::i18n::text("Загрузка… {percent}%")
                        .replace("{percent}", &percent.to_string()),
                    Some(fraction),
                )
            }
            Phase::Downloading { .. } => (nexa_util::i18n::text("Загрузка…").to_owned(), None),
            Phase::Verifying => (nexa_util::i18n::text("Проверка файла…").to_owned(), None),
            Phase::Extracting => (nexa_util::i18n::text("Распаковка…").to_owned(), None),
            Phase::Idle | Phase::Failed(_) if complete => {
                (nexa_util::i18n::text("Установлен").to_owned(), None)
            }
            Phase::Idle | Phase::Failed(_) if state.installed() => (
                nexa_util::i18n::text("Установлен только декодер").to_owned(),
                None,
            ),
            Phase::Idle | Phase::Failed(_)
                if state.on_system() || !state.candidates().is_empty() =>
            {
                (nexa_util::i18n::text("Найден в системе").to_owned(), None)
            }
            Phase::Idle | Phase::Failed(_) => {
                (nexa_util::i18n::text("Не установлен").to_owned(), None)
            }
        };
        let failure = match &state.phase {
            Phase::Failed(message) if !demo => Some(message.clone()),
            _ => None,
        };
        let show_track = busy && !demo;

        let button = if demo || complete {
            None
        } else if busy {
            Some(
                action("settings-ffmpeg-cancel", "", None)
                    .child(nexa_util::i18n::text("Отмена"))
                    .on_click(cx.listener(|this, _, _, cx| this.ffmpeg_cancel(cx)))
                    .into_any_element(),
            )
        } else {
            let retry = failure.is_some();
            let update = state.installed();

            Some(
                action("settings-ffmpeg-install", "", Some("download"))
                    .child(if retry {
                        nexa_util::i18n::text("Повторить")
                    } else if update {
                        nexa_util::i18n::text("Обновить")
                    } else {
                        nexa_util::i18n::text("Установить")
                    })
                    .when(locked, |view| view.opacity(0.35).cursor_default())
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.dialog_open {
                            return;
                        }
                        this.ffmpeg_install(window, cx);
                    }))
                    .into_any_element(),
            )
        };

        let chosen = state.chosen().map(|path| path.display().to_string());
        let own = row(true)
            .child(described(
                nexa_util::i18n::text("Свой ffmpeg.exe"),
                chosen.as_deref().unwrap_or_else(|| {
                    nexa_util::i18n::text("Не выбран. Запасной вариант, когда системный и скачанный FFmpeg не подходят.")
                }),
            ))
            .when(!demo, |view| {
                view.child(
                    action("settings-ffmpeg-choose", "", None)
                        .child(nexa_util::i18n::text("Указать…"))
                        .when(locked, |view| view.opacity(0.35).cursor_default())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if !locked {
                                this.choose_ffmpeg(window, cx);
                            }
                        })),
                )
            })
            .when(!demo && chosen.is_some(), |view| {
                view.child(
                    action("settings-ffmpeg-reset", "", None)
                        .child(nexa_util::i18n::text("Сбросить"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_chosen_ffmpeg(None, window, cx);
                        })),
                )
            });
        let program = state.build().filter(|_| !demo).map(|(origin, build)| {
            let license = if build.gpl { "GPL" } else { "LGPL" };
            let text = match origin {
                Origin::System => "Для сжатия используется системный FFmpeg {version} ({license}).",
                Origin::Downloaded => {
                    "Для сжатия используется скачанный FFmpeg {version} ({license})."
                }
                Origin::Chosen => {
                    "Для сжатия используется указанный вручную FFmpeg {version} ({license})."
                }
            };
            let order = nexa_util::i18n::text("Порядок: системный, скачанный, указанный вручную.");

            format!(
                "{} {order}",
                nexa_util::i18n::text(text)
                    .replace("{version}", &build.version)
                    .replace("{license}", license)
            )
        });
        let no_software_hevc = !demo
            && state
                .build()
                .is_some_and(|(_, build)| !build.encoders.contains(&Encoder::X265));

        panel()
            .child(
                row(false)
                    .child(described(
                        nexa_util::i18n::text("FFmpeg"),
                        nexa_util::i18n::text(
                            "Декодер H.264 и HEVC и сжатие видео. Скачивается LGPL-сборка без x265.",
                        ),
                    ))
                    .child(div().flex_none().child(small(status)))
                    .children(button),
            )
            .when(show_track, |card| {
                card.child(
                    div()
                        .px(px(16.0))
                        .pb(px(16.0))
                        .child(track(fraction.unwrap_or(0.0), Role::Accent)),
                )
            })
            .when_some(failure, |card, message| {
                card.child(div().px(px(16.0)).pb(px(16.0)).child(notice(
                    "triangle-alert",
                    Role::Warning,
                    message,
                )))
            })
            .child(own)
            .when_some(program, |card, program| {
                card.child(div().px(px(16.0)).pb(px(12.0)).child(small(program)))
            })
            .when(no_software_hevc, |card| {
                card.child(div().px(px(16.0)).pb(px(16.0)).child(notice(
                    "triangle-alert",
                    Role::Warning,
                    nexa_util::i18n::text(
                        "В этой сборке FFmpeg нет программного x265: HEVC кодирует только видеокарта. Чтобы кодировать HEVC процессором, установите в систему GPL-сборку с libx265 и добавьте её в PATH. Nexa такую сборку не скачивает.",
                    ),
                )))
            })
    }
}
