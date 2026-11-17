use gpui::{Context, Div, FontWeight, div, prelude::*, px};

use super::presentation::{action, badge, label, row, small};
use super::{Gallery, LINE, SURFACE, SettingsAction, icon, text};
use crate::appearance::rgb;

fn card() -> Div {
    div()
        .px(px(16.0))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(8.0))
        .bg(rgb(SURFACE))
}

fn scan_summary(status: &crate::indexing::ScanStatus) -> String {
    let counts = text("scanCounts")
        .replace("{scanned}", &status.scanned.to_string())
        .replace("{extracted}", &status.extracted.to_string())
        .replace("{errors}", &status.errors.to_string());
    let message = if status.message.is_empty() {
        crate::i18n::text("В этом сеансе сканирование не выполнялось")
    } else {
        crate::i18n::text(&status.message)
    };

    format!("{message} · {counts}")
}

impl Gallery {
    pub(super) fn settings_path_card(
        &self,
        section: usize,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let card = card();

        card.child(
            row(true)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(text(
                            if section == 0 {
                                "libraryPath"
                            } else {
                                "stagingPath"
                            },
                        )))
                        .child(
                            small(
                                self.settings.paths[section]
                                    .as_deref()
                                    .unwrap_or(text("notSelected")),
                            )
                            .mt(px(6.)),
                        ),
                )
                .child(
                    action(("settings-browse", section), "browse", Some("folder"))
                        .when(locked, |view| view.opacity(0.4).cursor_default())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if this.dialog_open {
                                return;
                            }
                            this.settings_browse(section, window, cx)
                        })),
                ),
        )
    }

    pub(super) fn settings_structure_card(
        &self,
        width: f32,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let card = card();

        card.child(self.settings_toggle(
            0,
            "copyrightDirectory",
            "copyrightDescription",
            false,
            locked,
            cx,
        ))
        .child(self.settings_toggle(1, "artistDirectory", "artistDescription", false, locked, cx))
        .child(self.settings_field(
            0,
            "characterSeparator",
            "separatorDescription",
            width,
            locked,
            cx,
        ))
        .child(self.settings_field(
            1,
            "videoFolder",
            "videoFolderDescription",
            width,
            locked,
            cx,
        ))
        .child(self.settings_field(2, "gifFolder", "gifDescription", width, locked, cx))
        .child(self.settings_toggle(2, "sync", "syncDescription", true, locked, cx))
    }

    pub(super) fn settings_indexing_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let status = &self.settings.scan;
        let scan_locked = locked || status.running;
        let actions = row(false)
            .flex_wrap()
            .justify_start()
            .gap(px(8.0))
            .child(
                action("settings-scan-library", "scanLibrary", Some("scan"))
                    .when(scan_locked, |view| view.opacity(0.4).cursor_default())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings_scan(crate::indexing::SourceKind::Library, cx);
                    })),
            )
            .child(
                action("settings-scan-stage", "scanStage", Some("search"))
                    .when(scan_locked, |view| view.opacity(0.4).cursor_default())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings_scan(crate::indexing::SourceKind::Stage, cx);
                    })),
            );
        let summary = div()
            .p(px(12.0))
            .mb(px(16.0))
            .border_1()
            .border_color(rgb(0x374f72))
            .rounded(px(8.0))
            .bg(rgb(0x152b46))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .line_height(px(19.0))
                    .child(icon("info").size(px(16.0)).text_color(rgb(0x8bbbff)))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text("lastScan")),
                    )
                    .child(badge(
                        text(if status.running { "scanning" } else { "idle" }),
                        true,
                    )),
            )
            .child(
                small(scan_summary(status))
                    .line_height(px(17.0))
                    .mt(px(8.0)),
            );

        card()
            .child(actions)
            .child(self.settings_toggle(3, "autoScan", "autoScanDescription", false, locked, cx))
            .child(summary)
    }

    pub(super) fn settings_cache_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let card = card();
        let max = crate::thumbnails::CACHE_MAX_BYTES;
        let usage = self.settings.cache_usage;
        let usage_label = usage.map_or_else(
            || "… / 512 MB".to_owned(),
            |usage| format!("{:.2} / 512 MB", usage.bytes as f64 / 1_048_576.0),
        );
        let hint = if self.settings.cache_error {
            "cacheUsageUnavailable"
        } else {
            "cacheLimit"
        };
        let fraction = usage
            .map(|usage| (usage.bytes as f32 / max as f32).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let fill = if fraction >= 1.0 {
            rgb(0xff6b81)
        } else if fraction >= 0.9 {
            rgb(0xffc857)
        } else {
            crate::appearance::media_accent()
        };

        card.child(
            div()
                .py(px(16.0))
                .border_b_1()
                .border_color(rgb(LINE))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(16.0))
                        .child(label("thumbnailCache", hint))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(usage_label)),
                )
                .child(
                    div()
                        .mt(px(16.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(rgb(0x30263e))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(fraction))
                                .rounded_full()
                                .bg(fill),
                        ),
                ),
        )
        .child(
            self.settings_action_row(
                "clearCache",
                "clearDescription",
                "clearCache",
                SettingsAction::ClearCache,
                locked || self.settings.cache_clearing,
                cx,
            )
            .when(self.settings.cache_clearing, |row| row.opacity(0.5)),
        )
    }

    pub(super) fn settings_catalog_card(&self, cx: &mut Context<Self>) -> Div {
        let mut content = card();
        for (index, (title, description, button)) in [
            (
                "catalogBackup",
                "catalogBackupDescription",
                "catalogCreateBackup",
            ),
            ("catalogExport", "catalogExportDescription", "catalogExport"),
            (
                "catalogRestore",
                "catalogRestoreDescription",
                "catalogChooseBackup",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            content = content.child(
                row(false).child(label(title, description)).child(
                    action(("catalog-action", index), button, None)
                        .when(self.dialog_open, |d| d.opacity(0.4).cursor_default())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if index == 2 {
                                this.settings_choose_backup(window, cx);
                            } else {
                                this.settings_export(index == 1, window, cx);
                            }
                        })),
                ),
            );
        }
        content.child(self.settings_restore_preview(cx)).child(small(
            crate::i18n::text("Резервная копия охватывает каталог Nexa: записи, словарь, пресеты и порядок файлов. Настройки, миниатюры и исходные файлы не включаются. Экспорт метаданных не подходит для восстановления.")
        ).py(px(16.)).px(px(20.)))
    }
    pub(super) fn settings_logs_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let card = card();
        let path = self.settings.store.paths().logs.display().to_string();

        card.child(self.settings_action_row(
            "applicationLogs",
            &path,
            "openLogs",
            SettingsAction::OpenLogs,
            locked,
            cx,
        ))
    }

    pub(super) fn settings_updates_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        use super::dialogs::Update;
        let status = match self.settings.workflow.update {
            Update::Unchecked => crate::i18n::text("Не проверено"),
            Update::Checking => crate::i18n::text("Проверка обновлений…"),
            Update::Available => crate::i18n::text("Доступна Nexa 2.16.3 · демонстрация"),
            Update::Complete => crate::i18n::text("Предпросмотр установки открыт"),
        };
        card()
            .child(
                row(false)
                    .child(
                        div()
                            .flex_1()
                            .child(label("version", ""))
                            .child(small("Nexa 2.16.2").mt(px(6.))),
                    )
                    .child(badge(status, false)),
            )
            .child(self.settings_toggle(
                4,
                "autoUpdate",
                "autoUpdateDescription",
                false,
                locked,
                cx,
            ))
            .child(
                row(true)
                    .child(label("checkNow", "checkDescription"))
                    .child(
                        action("settings-check-update", "checkNow", Some("reset"))
                            .when(
                                locked || self.settings.workflow.update == Update::Checking,
                                |d| d.opacity(0.4).cursor_default(),
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.settings_check_update(cx))),
                    ),
            )
            .when(self.settings.workflow.update == Update::Available, |d| {
                d.child(
                    div()
                        .pb(px(16.))
                        .child(
                            small(crate::i18n::text(
                                "Демонстрационное обновление. Установщик и сеть не используются.",
                            ))
                            .mb(px(12.)),
                        )
                        .child(
                            action("settings-install-update", "", Some("reset"))
                                .when(locked, |view| view.opacity(0.4).cursor_default())
                                .child(crate::i18n::text("Установить Nexa 2.16.3"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.settings_confirm_update(window, cx)
                                })),
                        ),
                )
            })
    }
    pub(super) fn settings_appearance_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let card = card();

        card.child(
            row(false)
                .child(label("language", "languageDescription"))
                .child(self.settings_selector(false, locked, cx)),
        )
        .child(
            row(true)
                .child(label("theme", "themeDescription"))
                .child(self.settings_selector(true, locked, cx)),
        )
    }
}
