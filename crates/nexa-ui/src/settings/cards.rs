use gpui::{Context, Div, FontWeight, div, img, prelude::*, px};
use nexa_appearance::{Role, paint, radius};

use super::presentation::{action, badge, described, label, notice, panel, row, small, track};
use super::{ACCENT, Gallery, LINE, MUTED, SettingsAction, THEMES, icon, motion, text};
use crate::controls;
use nexa_platform::config::WindowBackground;

/// A cache limit in the unit that reads best.
pub(crate) fn cache_size_label(megabytes: u64) -> String {
    let (template, value) = if megabytes >= 1024 && megabytes.is_multiple_of(1024) {
        ("{value} ГБ", megabytes / 1024)
    } else {
        ("{value} МБ", megabytes)
    };

    nexa_util::i18n::text(template).replace("{value}", &value.to_string())
}

fn scan_summary(status: &nexa_library::indexing::ScanStatus) -> String {
    if status.message.is_empty() {
        nexa_util::i18n::text("В этом сеансе сканирование не выполнялось").to_owned()
    } else {
        nexa_util::i18n::text(&status.message).to_owned()
    }
}

impl Gallery {
    fn settings_path_row(
        &self,
        section: usize,
        locked: bool,
        last: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        row(last)
            .child(described(
                text(if section == 0 {
                    "libraryPath"
                } else {
                    "stagingPath"
                }),
                self.settings.paths[section]
                    .as_deref()
                    .unwrap_or(text("notSelected")),
            ))
            .child(
                action(("settings-browse", section), "browse", Some("folder"))
                    .when(locked, |view| view.opacity(0.35).cursor_default())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.dialog_open {
                            return;
                        }
                        this.settings_browse(section, window, cx)
                    })),
            )
    }

    pub(super) fn settings_folders_page(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let mut page = div().flex().flex_col().gap(px(16.0)).child(
            panel()
                .child(self.settings_path_row(0, locked, false, cx))
                .child(self.settings_path_row(1, locked, true, cx)),
        );

        if self.settings.paths[1].is_none() {
            page = page.child(notice(
                "triangle-alert",
                Role::Warning,
                nexa_util::i18n::text(
                    "Пока папка входящих не выбрана, раздел «Входящие» остаётся пустым.",
                ),
            ));
        }

        page.child(notice(
            "info",
            Role::Accent,
            nexa_util::i18n::text("Сканирование использует сохранённые папки."),
        ))
    }

    pub(super) fn settings_structure_page(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let width = 200.0;
        let card = panel()
            .child(self.settings_toggle(
                0,
                "copyrightDirectory",
                "copyrightDescription",
                false,
                locked,
                cx,
            ))
            .child(self.settings_toggle(
                1,
                "artistDirectory",
                "artistDescription",
                false,
                locked,
                cx,
            ))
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
            .child(self.settings_toggle(2, "sync", "syncDescription", true, locked, cx));

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(card)
            .child(self.settings_path_example(cx))
    }

    /// A sample path built from the values being edited.
    fn settings_path_example(&self, cx: &Context<Self>) -> Div {
        let draft = self.settings_draft(cx);
        let sample = nexa_library::disk_sync::Naming {
            video: true,
            characters: &[],
            copyright: Some("Wonderland"),
            artist: "Mira 002",
            title: Some("Above the city"),
            fallback: "Above the city",
            extension: "mp4",
        };
        let relative = nexa_library::disk_sync::preview_target(&draft, &sample)
            .unwrap_or_default()
            .replace('\\', " \\ ");
        let path = format!("Library \\ {relative}");

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(small(nexa_util::i18n::text("Пример пути")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(14.0))
                    .py(px(12.0))
                    .border_1()
                    .border_color(paint(LINE))
                    .rounded(px(radius::MD))
                    .bg(paint(Role::SurfaceAlt))
                    .child(icon("folder").size(px(16.0)).text_color(paint(Role::Muted)))
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(nexa_appearance::text::SMALL))
                            .child(path),
                    ),
            )
    }

    pub(super) fn settings_indexing_page(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let status = &self.settings.scan;
        let scan_locked = locked || status.running;
        let actions = row(false)
            .child(described(
                nexa_util::i18n::text("Сканировать сейчас"),
                nexa_util::i18n::text("Прочитать файлы в выбранных папках."),
            ))
            .child(
                div()
                    .flex()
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
                    ),
            );
        let stat = |value: String, caption: &str, color: Role| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(nexa_appearance::text::HEADING))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(paint(color))
                        .child(value),
                )
                .child(small(caption.to_owned()))
        };
        let problems_color = if status.errors > 0 {
            Role::Warning
        } else {
            Role::Text
        };
        let last_scan = panel().child(
            div()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(nexa_appearance::text::BODY))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(text("lastScan")),
                        )
                        .child(badge(
                            text(if status.running { "scanning" } else { "idle" }),
                            true,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(stat(
                            status.scanned.to_string(),
                            nexa_util::i18n::text("Файлов"),
                            Role::Text,
                        ))
                        .child(stat(
                            status.extracted.to_string(),
                            nexa_util::i18n::text("Обработано"),
                            Role::Text,
                        ))
                        .child(stat(
                            status.errors.to_string(),
                            nexa_util::i18n::text("Проблем"),
                            problems_color,
                        ))
                        .child(
                            action("settings-open-health", "", Some("circle-alert"))
                                .child(nexa_util::i18n::text("Открыть проверку"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.dialog_open {
                                        return;
                                    }
                                    this.open_health(window, cx);
                                })),
                        ),
                )
                .child(small(scan_summary(status))),
        );

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(panel().child(actions).child(self.settings_toggle(
                3,
                "autoScan",
                "autoScanDescription",
                true,
                locked,
                cx,
            )))
            .child(last_scan)
    }

    /// Choice of the thumbnail cache limit, part of the settings draft.
    fn settings_cache_limit_row(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let choices = nexa_platform::config::THUMBNAIL_CACHE_CHOICES_MB
            .into_iter()
            .map(|choice| {
                controls::chip(
                    ("settings-cache-limit", choice as usize),
                    self.settings.cache_mb == choice,
                )
                .when(locked, |view| view.opacity(0.35).cursor_default())
                .child(cache_size_label(choice))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.dialog_open {
                        return;
                    }
                    this.settings.cache_mb = choice;
                    cx.notify();
                }))
            });

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(label("cacheLimitTitle", "cacheLimit"))
            .child(div().flex().flex_wrap().gap(px(6.0)).children(choices))
    }

    pub(super) fn settings_cache_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        // Usage is compared with the saved limit, the one in effect.
        let config = self.settings.store.config();
        let max = config.thumbnail_cache_bytes();
        let limit = cache_size_label(config.thumbnail_cache_mb);
        // A demo session never shows cache usage.
        let usage = self.settings.cache_usage.filter(|_| !self.demo_session());
        let usage_label = usage.map_or_else(
            || {
                if self.demo_session() {
                    text("desktopOnlyCache").to_owned()
                } else {
                    nexa_util::i18n::text("Недоступно / {limit}").replace("{limit}", &limit)
                }
            },
            |usage| {
                let value = format!("{:.1}", usage.bytes as f64 / 1_048_576.0);
                let value = value.trim_end_matches('0').trim_end_matches('.');
                let value = if nexa_util::i18n::english() {
                    value.to_owned()
                } else {
                    value.replace('.', ",")
                };

                nexa_util::i18n::text("Занято {value} МБ из {limit}.")
                    .replace("{value}", &value)
                    .replace("{limit}", &limit)
            },
        );
        let hint = if self.settings.cache_error {
            "cacheUsageUnavailable"
        } else {
            ""
        };
        let fraction = usage
            .map(|usage| (usage.bytes as f32 / max as f32).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let fill = if fraction >= 1.0 || self.settings.cache_limit_reached {
            Role::Danger
        } else if fraction >= 0.9 {
            Role::Warning
        } else {
            Role::Accent
        };

        let clear_label = if self.settings.cache_clearing {
            "clearingCache"
        } else {
            "clearCache"
        };
        let clear = action("settings-cache-clear", clear_label, Some("trash"))
            .when(locked || self.settings.cache_clearing, |view| {
                view.opacity(0.35).cursor_default()
            })
            .on_click(cx.listener(|this, _, _, cx| {
                if this.dialog_open {
                    return;
                }
                this.settings_clear_cache(cx)
            }));
        let title = div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(label("thumbnailCache", hint).child(small(usage_label)))
            .child(clear);
        // The toggle is a settings row of its own; the card already pads it.
        let preparation = self
            .settings_toggle(
                5,
                "thumbnailPregeneration",
                "thumbnailPregenerationDescription",
                true,
                locked,
                cx,
            )
            .p(px(0.0));
        let divider = || div().h(px(1.0)).bg(paint(LINE));

        panel().child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .px(px(16.0))
                .py(px(14.0))
                .child(title)
                .child(track(fraction, fill))
                .child(divider())
                .child(self.settings_cache_limit_row(locked, cx))
                .child(divider())
                .child(preparation)
                .when_some(self.settings.cache_message.clone(), |card, message| {
                    card.child(small(message))
                }),
        )
    }

    pub(super) fn settings_catalog_card(&self, cx: &mut Context<Self>) -> Div {
        let demo = self.demo_session();
        let mut content = panel();
        for (index, (title, description, button, name)) in [
            (
                "catalogBackup",
                "catalogBackupDescription",
                "catalogCreateBackup",
                "database",
            ),
            (
                "catalogExport",
                "catalogExportDescription",
                "catalogExport",
                "share",
            ),
            (
                "catalogRestore",
                "catalogRestoreDescription",
                "catalogChooseBackup",
                "reset",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let busy = self.dialog_open || self.settings.workflow.catalog_busy;
            // Every catalog action is disabled in a demo session.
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
                    action(("catalog-action", index), button, Some(name))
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
                view.child(div().p(px(16.0)).child(small(message)))
            })
            .when_some(workflow.catalog_error.clone(), |view, error| {
                view.child(
                    div()
                        .p(px(16.0))
                        .text_color(paint(Role::Danger))
                        .child(error),
                )
            })
            .when(demo, |view| {
                view.child(div().p(px(16.0)).child(small(text("catalogNativeOnly"))))
            })
    }

    pub(super) fn settings_logs_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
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

        panel().child(self.settings_action_row(
            "applicationLogs",
            description,
            "openLogs",
            SettingsAction::OpenLogs,
            locked,
            cx,
        ))
    }

    pub(super) fn settings_updates_page(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let workflow = &self.settings.workflow;
        let busy = workflow.update_busy;
        let status = workflow.update.label();
        let failed = matches!(workflow.update, super::dialogs::Update::Failed(_));
        let mut page = div().flex().flex_col().gap(px(16.0));

        if let Some((version, notes)) = workflow.update_available.clone() {
            let release = panel().child(
                div()
                    .p(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(img(crate::app_icon()).size(px(40.0)).flex_shrink_0())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(small(nexa_util::i18n::text("Доступна новая версия")))
                                    .child(
                                        div()
                                            .text_size(px(nexa_appearance::text::TITLE))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(format!("Nexa {version}")),
                                    ),
                            )
                            .child(
                                controls::primary(action(
                                    "settings-install-update",
                                    "",
                                    Some("download"),
                                ))
                                .when(locked || busy, |view| view.opacity(0.35).cursor_default())
                                .child(text("installVersion").replace("{version}", &version))
                                .on_click(cx.listener(
                                    |this, _, window, cx| this.settings_confirm_update(window, cx),
                                )),
                            ),
                    )
                    .child(
                        div()
                            .pt(px(12.0))
                            .border_t_1()
                            .border_color(paint(LINE))
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(nexa_appearance::text::SMALL))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(nexa_util::i18n::text("Что нового")),
                            )
                            .child(
                                // Long notes scroll inside the card so the install button stays visible.
                                div()
                                    .id("release-notes")
                                    .max_h(px(280.0))
                                    .overflow_y_scroll()
                                    .child(match notes {
                                        Some(notes) => release_notes(&notes),
                                        None => div().child(small(text("installNotice"))),
                                    }),
                            ),
                    ),
            );
            page = page.child(release);
        }

        let version_status = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_end()
            .text_right()
            .gap(px(8.0))
            .when(workflow.update_percent.is_some() && busy, |view| {
                view.child(small(format!(
                    "{}%",
                    workflow.update_percent.unwrap_or_default()
                )))
            })
            .when(!failed, |view| view.child(small(status.clone())));
        let card = panel()
            .child(
                row(false)
                    .child(
                        described(text("version"), &format!("Nexa {}", self.app_version))
                            .flex_none()
                            .min_w(px(120.0)),
                    )
                    .child(version_status)
                    .child(
                        action(
                            "settings-check-update",
                            if failed { "" } else { "checkNow" },
                            Some("reset"),
                        )
                        .flex_shrink_0()
                        .when(failed, |view| {
                            view.child(nexa_util::i18n::text("Повторить"))
                        })
                        .when(locked || busy, |d| d.opacity(0.35).cursor_default())
                        .on_click(cx.listener(|this, _, _, cx| this.settings_check_update(cx))),
                    ),
            )
            .when(failed, |view| {
                // A long failure message gets its own row so it can wrap.
                view.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(10.0))
                        .p(px(16.0))
                        .border_b_1()
                        .border_color(paint(LINE))
                        .text_size(px(nexa_appearance::text::SMALL))
                        .line_height(px(18.0))
                        .text_color(paint(Role::Warning))
                        .child(icon("triangle-alert").size(px(16.0)).flex_shrink_0())
                        .child(div().flex_1().min_w_0().child(status.clone())),
                )
            })
            .child(self.settings_toggle(4, "autoUpdate", "autoUpdateDescription", true, locked, cx))
            .when_some(workflow.update_percent.filter(|_| busy), |d, percent| {
                d.child(
                    div()
                        .px(px(16.0))
                        .pb(px(16.0))
                        .child(track(f32::from(percent) / 100.0, Role::Accent)),
                )
            });

        page.child(card)
    }

    pub(super) fn settings_appearance_card(&self, locked: bool, cx: &mut Context<Self>) -> Div {
        let mut swatches = div().grid().grid_cols(3).gap(px(12.0));

        for (index, key) in THEMES.iter().copied().enumerate() {
            let (backdrop, accent) = nexa_appearance::swatch(index);
            let current = self.settings.theme == index;

            swatches = swatches.child(
                crate::motion::button(("settings-theme", index))
                    .keyboard_focus(true)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .p(px(8.0))
                    .rounded(px(radius::MD))
                    .border_1()
                    .border_color(paint(if current { ACCENT } else { LINE }))
                    .cursor_pointer()
                    .when(locked, |view| view.opacity(0.35).cursor_default())
                    .child(
                        div()
                            .h(px(52.0))
                            .flex()
                            .items_end()
                            .p(px(8.0))
                            .rounded(px(radius::SM))
                            .border_1()
                            .border_color(paint(Role::Line))
                            .bg(backdrop)
                            .child(div().w(px(44.0)).h(px(8.0)).rounded_full().bg(accent)),
                    )
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::CAPTION))
                            .child(text(key)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.dialog_open {
                            return;
                        }
                        this.settings.theme = index;
                        cx.notify();
                    })),
            );
        }

        panel()
            .child(
                row(false)
                    .child(label("language", "languageDescription"))
                    .child(self.settings_selector(false, locked, cx)),
            )
            .child(
                div()
                    .p(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(nexa_appearance::text::BODY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text("theme")),
                    )
                    .child(swatches),
            )
            .child(
                row(true)
                    .border_t_1()
                    .border_color(paint(LINE))
                    .child(described(
                        nexa_util::i18n::text("Фон окна"),
                        nexa_util::i18n::text(
                            "Материал окна. Акрил и Мика работают только в Windows 11.",
                        ),
                    ))
                    .child(self.settings_background_choice(locked, cx)),
            )
    }

    fn settings_background_choice(
        &self,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> motion::Segmented {
        let current = self.settings.window_background();
        let mica = nexa_platform::window_backdrop::mica_supported();
        let options = WindowBackground::ALL.map(|background| {
            let (id, label) = match background {
                WindowBackground::Solid => ("settings-background-solid", "Сплошной"),
                WindowBackground::Acrylic => ("settings-background-acrylic", "Акрил"),
                WindowBackground::Mica => ("settings-background-mica", "Мика"),
            };
            let unavailable = locked || (background == WindowBackground::Mica && !mica);
            let selected = background == current;

            motion::button(id)
                .keyboard_focus(true)
                .flex()
                .items_center()
                .h(px(28.0))
                .px(px(12.0))
                .rounded(px(6.0))
                .text_size(px(nexa_appearance::text::SMALL))
                .whitespace_nowrap()
                .cursor_pointer()
                .when(unavailable, |view| view.opacity(0.35).cursor_default())
                .when(selected, |view| {
                    view.text_color(paint(Role::TextAccent))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!selected, |view| {
                    view.text_color(paint(MUTED)).hover_colors(
                        Some(paint(Role::SurfaceHover).into()),
                        None,
                        None,
                    )
                })
                .child(nexa_util::i18n::text(label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.dialog_open || unavailable {
                        return;
                    }
                    this.settings.background = background.index();
                    cx.notify();
                }))
        });
        let frame = div()
            .flex_shrink_0()
            .gap(px(2.0))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(paint(LINE))
            .bg(paint(Role::SurfaceRaised));

        motion::segmented("settings-background", frame, Some(current.index()), options)
    }
}

/// Renders the feed's Markdown release notes as the board shows them: accent
/// section headings and bulleted lists. Only headings, list items and plain
/// paragraphs are recognised; inline emphasis markers are dropped.
fn release_notes(markdown: &str) -> Div {
    let mut view = div().flex().flex_col().gap(px(6.0));

    for line in markdown
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let plain = |value: &str| value.replace("**", "").replace('`', "");

        if let Some(heading) = line.strip_prefix('#') {
            let heading = plain(heading.trim_start_matches('#').trim());

            view = view.child(
                div()
                    .pt(px(6.0))
                    .text_size(px(nexa_appearance::text::SMALL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(paint(Role::Accent))
                    .child(heading),
            );
        } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            view = view.child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(small("•").flex_shrink_0())
                    .child(small(plain(item)).flex_1().min_w_0()),
            );
        } else {
            view = view.child(small(plain(line)));
        }
    }

    view
}
