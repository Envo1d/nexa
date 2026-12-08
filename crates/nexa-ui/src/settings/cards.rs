use gpui::{Context, Div, FontWeight, div, prelude::*, px, relative};
use nexa_appearance::{Role, paint};

use super::presentation::{action, badge, described, label, row, small};
use super::{ACCENT, Gallery, LINE, SURFACE, SettingsAction, icon, text};

fn card() -> Div {
    div()
        .px(px(16.0))
        .border_1()
        .border_color(paint(LINE))
        .rounded(px(8.0))
        .bg(paint(SURFACE))
}

fn scan_summary(status: &nexa_library::indexing::ScanStatus) -> String {
    let counts = text("scanCounts")
        .replace("{scanned}", &status.scanned.to_string())
        .replace("{extracted}", &status.extracted.to_string())
        .replace("{errors}", &status.errors.to_string());
    let message = if status.message.is_empty() {
        nexa_util::i18n::text("В этом сеансе сканирование не выполнялось")
    } else {
        nexa_util::i18n::text(&status.message)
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
                        .when(locked, |view| view.opacity(0.35).cursor_default())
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
                    .when(scan_locked, |view| view.opacity(0.35).cursor_default())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings_scan(nexa_library::indexing::SourceKind::Library, cx);
                    })),
            )
            .child(
                action("settings-scan-stage", "scanStage", Some("search"))
                    .when(scan_locked, |view| view.opacity(0.35).cursor_default())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings_scan(nexa_library::indexing::SourceKind::Stage, cx);
                    })),
            );
        let summary = div()
            .p(px(12.0))
            .mb(px(16.0))
            .border_1()
            .border_color(paint(Role::InfoLine))
            .rounded(px(8.0))
            .bg(paint(Role::InfoBg))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .line_height(px(19.0))
                    .child(icon("info").size(px(16.0)).text_color(paint(Role::Info)))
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
        let max = nexa_library::thumbnails::CACHE_MAX_BYTES;
        // The previous version's `useCacheUsage` never reads the cache outside native data.
        let usage = self.settings.cache_usage.filter(|_| !self.demo_session());
        let usage_label = usage.map_or_else(
            || {
                if self.demo_session() {
                    text("desktopOnlyCache").to_owned()
                } else {
                    nexa_util::i18n::text("Недоступно / 512 МБ").to_owned()
                }
            },
            |usage| {
                let value = format!("{:.2}", usage.bytes as f64 / 1_048_576.0);
                let value = value.trim_end_matches('0').trim_end_matches('.');
                nexa_util::i18n::text("{value} / 512 МБ").replace("{value}", value)
            },
        );
        let hint = if self.settings.cache_error {
            "cacheUsageUnavailable"
        } else {
            "cacheLimit"
        };
        let fraction = usage
            .map(|usage| (usage.bytes as f32 / max as f32).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let fill = if fraction >= 1.0 || self.settings.cache_limit_reached {
            paint(Role::Danger)
        } else if fraction >= 0.9 {
            paint(Role::Warning)
        } else {
            paint(Role::Accent)
        };

        card.child(
            div()
                .py(px(16.0))
                .border_b_1()
                .border_color(paint(LINE))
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
                        .bg(paint(Role::SurfacePressed))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(fraction))
                                .rounded_full()
                                .bg(fill),
                        ),
                ),
        )
        .child(self.settings_action_row(
            "clearCache",
            text("clearDescription"),
            if self.settings.cache_clearing {
                "clearingCache"
            } else {
                "clearCache"
            },
            SettingsAction::ClearCache,
            locked || self.settings.cache_clearing,
            cx,
        ))
        .when_some(self.settings.cache_message.clone(), |card, message| {
            card.child(
                div()
                    .text_color(paint(super::MUTED))
                    .text_size(px(nexa_appearance::text::CAPTION))
                    .line_height(px(15.0))
                    .mb(px(16.0))
                    .child(message),
            )
        })
    }

    pub(super) fn settings_catalog_card(&self, cx: &mut Context<Self>) -> Div {
        let demo = self.demo_session();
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
            let busy = self.dialog_open || self.settings.workflow.catalog_busy;
            // The previous version's `CatalogSettings` disables every action when `!native`.
            let disabled = busy || demo;
            content = content.child(
                row(index == 2
                    && !demo
                    && self.settings.workflow.preview.is_none()
                    && !busy
                    && self.settings.workflow.catalog_message.is_none()
                    && self.settings.workflow.catalog_error.is_none())
                .child(label(title, description))
                .child(
                    action(("catalog-action", index), button, None)
                        .when(disabled, |d| d.opacity(0.35).cursor_default())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if this.demo_session() {
                                return;
                            }
                            if index == 2 {
                                this.settings_choose_backup(window, cx);
                            } else {
                                this.settings_export(index == 1, window, cx);
                            }
                        })),
                ),
            );
        }
        let workflow = &self.settings.workflow;
        let status = if workflow.catalog_busy {
            Some(nexa_util::i18n::text("Обработка каталога…").to_owned())
        } else {
            workflow.catalog_message.clone()
        };
        content
            .child(self.settings_restore_preview(cx))
            .when_some(status, |view, message| {
                view.child(div().py(px(16.)).px(px(20.)).child(message))
            })
            .when_some(workflow.catalog_error.clone(), |view, error| {
                view.child(
                    div()
                        .py(px(16.))
                        .px(px(20.))
                        .text_color(paint(Role::Danger))
                        .child(error),
                )
            })
            .when(demo, |view| {
                view.child(
                    div()
                        .py(px(16.))
                        .px(px(20.))
                        .child(text("catalogNativeOnly")),
                )
            })
    }

    pub(super) fn settings_logs_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let card = card();
        // Previous version: `paths?.logsPath || t('logsMissing')`; the demo has no logs path.
        let path = if self.demo_session() {
            String::new()
        } else {
            self.settings.store.paths().logs.display().to_string()
        };
        let description = if path.is_empty() {
            text("logsMissing")
        } else {
            &path
        };

        card.child(self.settings_action_row(
            "applicationLogs",
            description,
            "openLogs",
            SettingsAction::OpenLogs,
            locked,
            cx,
        ))
    }

    pub(super) fn settings_updates_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let workflow = &self.settings.workflow;
        let status = workflow.update.label();
        let busy = workflow.update_busy;
        card()
            .child(
                row(false)
                    .child(described("version", &format!("Nexa {}", self.app_version)))
                    .child(badge(&status, false)),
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
                row(workflow.update_available.is_none())
                    .child(label("checkNow", "checkDescription"))
                    .child(
                        action("settings-check-update", "checkNow", Some("reset"))
                            .when(locked || busy, |d| d.opacity(0.35).cursor_default())
                            .on_click(cx.listener(|this, _, _, cx| this.settings_check_update(cx))),
                    ),
            )
            .when_some(workflow.update_available.clone(), |d, (version, notes)| {
                d.child(
                    row(true)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .line_height(px(17.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(text("installUpdate")),
                                )
                                .child(
                                    small(
                                        notes.unwrap_or_else(|| text("installNotice").to_owned()),
                                    )
                                    .mt(px(6.)),
                                ),
                        )
                        .child(
                            action("settings-install-update", "", Some("download"))
                                .when(locked || busy, |view| view.opacity(0.35).cursor_default())
                                .child(text("installVersion").replace("{version}", &version))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.settings_confirm_update(window, cx)
                                })),
                        ),
                )
            })
            .when_some(workflow.update_percent.filter(|_| busy), |d, percent| {
                d.child(
                    div()
                        .w_full()
                        .h(px(6.))
                        .mt(px(16.))
                        .mb(px(20.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(paint(Role::SurfacePressed))
                        .child(
                            div()
                                .h_full()
                                .w(relative(f32::from(percent) / 100.))
                                .rounded_full()
                                .bg(paint(ACCENT)),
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
