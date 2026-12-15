//! Settings card for the optional FFmpeg video decoder.

use gpui::{Context, Div, div, prelude::*, px};
use nexa_appearance::Role;

use super::Gallery;
use super::presentation::{action, described, notice, panel, row, small, track};
use crate::ffmpeg::Phase;

impl Gallery {
    pub(super) fn settings_ffmpeg_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let state = &self.ffmpeg;
        let demo = self.demo_session();
        let installed = state.available();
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
            Phase::Idle | Phase::Failed(_) if state.installed() => {
                (nexa_util::i18n::text("Установлен").to_owned(), None)
            }
            Phase::Idle | Phase::Failed(_) if state.on_system() => {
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
        let has_extra = show_track || failure.is_some();

        let button = if demo || installed {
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

            Some(
                action("settings-ffmpeg-install", "", Some("download"))
                    .child(if retry {
                        nexa_util::i18n::text("Повторить")
                    } else {
                        nexa_util::i18n::text("Установить")
                    })
                    .when(locked, |view| view.opacity(0.35).cursor_default())
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.dialog_open {
                            return;
                        }
                        this.ffmpeg_install(cx);
                    }))
                    .into_any_element(),
            )
        };

        panel()
            .child(
                row(!has_extra)
                    .child(described(
                        nexa_util::i18n::text("Декодер FFmpeg"),
                        nexa_util::i18n::text("Программный декодер H.264 и HEVC."),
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
    }
}
