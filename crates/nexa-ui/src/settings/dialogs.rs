use std::path::PathBuf;

use crate::closing::Closing;
use crate::closing::RestoreSummary;
use gpui::{Context, FocusHandle, PathPromptOptions, Window};

use super::{Gallery, backup};

mod presentation;
mod updater;

pub use updater::run as run_update_window;

pub(crate) struct Workflow {
    pub(super) preview: Option<backup::Preview>,
    pub confirmed: bool,
    pub(super) update: Update,
    pub(super) update_available: Option<(String, Option<String>)>,
    pending_update: Option<nexa_updater::PendingUpdate>,
    pub(super) update_busy: bool,
    pub(super) update_percent: Option<u8>,
    pub(crate) update_confirmation: Option<String>,
    startup_update_checked: bool,
    pub(super) catalog_busy: bool,
    pub(super) catalog_message: Option<String>,
    pub(super) catalog_error: Option<String>,
    pub modal: bool,
    pub focus: FocusHandle,
    pub cancel: FocusHandle,
    pub install: FocusHandle,
    pub return_focus: Option<FocusHandle>,
}

/// `useUpdater` status line.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Update {
    Unchecked,
    Checking,
    Available(String),
    Latest,
    Downloading,
    Failed(String),
}

impl Update {
    pub(super) fn label(&self) -> String {
        match self {
            Self::Unchecked => nexa_util::i18n::text("Не проверено").to_owned(),
            Self::Checking => nexa_util::i18n::text("Проверка обновлений…").to_owned(),
            Self::Available(version) => {
                nexa_util::i18n::text("Доступна Nexa {version}.").replace("{version}", version)
            }
            Self::Latest => nexa_util::i18n::text("Вы используете последнюю версию.").to_owned(),
            Self::Downloading => {
                nexa_util::i18n::text("Загрузка и проверка обновления…").to_owned()
            }
            Self::Failed(error) => error.clone(),
        }
    }
}

impl Workflow {
    pub fn new(cx: &mut Context<Gallery>) -> Self {
        Self {
            preview: None,
            confirmed: false,
            update: Update::Unchecked,
            update_available: None,
            pending_update: None,
            update_busy: false,
            update_percent: None,
            update_confirmation: None,
            startup_update_checked: false,
            catalog_busy: false,
            catalog_message: None,
            catalog_error: None,
            modal: false,
            focus: cx.focus_handle(),
            cancel: cx.focus_handle().tab_stop(true),
            install: cx.focus_handle().tab_stop(true),
            return_focus: None,
        }
    }
}

impl Workflow {
    pub(super) fn summary(&self) -> Option<RestoreSummary> {
        self.preview.as_ref().map(|preview| RestoreSummary {
            media_count: preview.media_count,
            created_at: preview.created_at,
            path: preview.path.clone(),
            roots: preview.roots.clone(),
            confirmed: self.confirmed,
        })
    }
}

impl Gallery {
    pub(crate) fn settings_browse(
        &mut self,
        section: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let prompt = crate::dialogs::open(
            window,
            cx,
            PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(nexa_util::i18n::text("Выбрать папку").into()),
            },
            "settings_directory",
        );
        cx.spawn(async move |this, cx| {
            let result = prompt.await;
            let _ = this.update(cx, |this, cx| {
                this.dialog_open = false;
                match result {
                    Ok(Some(paths)) => {
                        if let Some(path) = paths.first() {
                            this.settings.paths[section] =
                                Some(path.to_string_lossy().into_owned());
                            this.settings.saved = false;
                        }
                    }
                    Ok(None) => {}
                    Err(error) => this.settings_result(Err(error), "settings_directory"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn settings_export(
        &mut self,
        portable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog_open || self.settings_catalog_demo("catalog_export") {
            return;
        }
        self.dialog_open = true;
        self.settings_catalog_start();
        let paths = self.settings.store.paths().clone();
        let directory = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_default();
        let name = format!(
            "nexa-{}-{}.json",
            if portable { "metadata" } else { "catalog" },
            chrono::Utc::now().format("%Y-%m-%d-%H-%M-%S")
        );
        let prompt = crate::dialogs::save(window, cx, directory, name);
        tracing::info!(
            operation = "catalog_export",
            portable,
            "Catalog export destination requested"
        );
        cx.spawn(async move |this, cx| {
            let result = match prompt.await {
                Ok(Some(path)) => {
                    cx.background_executor()
                        .spawn(async move {
                            let _guard = nexa_util::operations::lock()?;
                            backup::export(&paths, &path, portable).map(|_| {
                                nexa_util::i18n::text("Сохранено: {path}")
                                    .replace("{path}", &path.to_string_lossy())
                            })
                        })
                        .await
                }
                Ok(None) => Ok(String::new()),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| {
                this.dialog_open = false;
                this.settings_catalog_result(result, "catalog_export");
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn settings_choose_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog_open || self.settings_catalog_demo("catalog_backup_inspect") {
            return;
        }
        self.dialog_open = true;
        self.settings.workflow.preview = None;
        self.settings.workflow.confirmed = false;
        self.settings_catalog_start();
        let prompt = crate::dialogs::open(
            window,
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(nexa_util::i18n::text("Выбрать резервную копию каталога Nexa").into()),
            },
            "catalog_backup_inspect",
        );
        cx.spawn(async move |this, cx| {
            let result = match prompt.await {
                Ok(Some(paths)) => match paths.into_iter().next() {
                    Some(path) => {
                        cx.background_executor()
                            .spawn(async move { backup::inspect(path).map(Some) })
                            .await
                    }
                    None => Ok(None),
                },
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| {
                this.dialog_open = false;
                this.settings.workflow.catalog_busy = false;
                match result {
                    Ok(preview) => {
                        this.settings.workflow.preview = preview;
                        tracing::info!(
                            operation = "catalog_backup_inspect",
                            selected = this.settings.workflow.preview.is_some(),
                            "Catalog backup inspection completed"
                        );
                    }
                    Err(error) => {
                        this.settings_catalog_result(Err(error), "catalog_backup_inspect")
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn settings_restore(&mut self, cx: &mut Context<Self>) {
        if self.dialog_open
            || !self.settings.workflow.confirmed
            || self.settings_catalog_demo("catalog_restore")
        {
            return;
        }
        let Some(preview) = self.settings.workflow.preview.take() else {
            return;
        };
        self.dialog_open = true;
        self.settings_catalog_start();
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        tracing::info!(operation = "catalog_restore", "Catalog restore started");
        cx.spawn(async move |this, cx| {
            let (preview, result) = cx
                .background_executor()
                .spawn(async move {
                    let result = match nexa_util::operations::lock() {
                        Ok(_guard) => backup::restore(&paths, &config, &preview),
                        Err(error) => Err(error),
                    };
                    (preview, result)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.dialog_open = false;
                match result {
                    Ok(path) => {
                        this.settings.workflow.confirmed = false;
                        this.reload_catalog(cx);
                        let message = nexa_util::i18n::text(
                            "Каталог восстановлен. Страховочная копия: {path}",
                        )
                        .replace("{path}", &path.to_string_lossy());
                        this.settings_catalog_result(Ok(message), "catalog_restore");
                    }
                    Err(error) => {
                        this.settings.workflow.preview = Some(preview);
                        this.settings_catalog_result(Err(error), "catalog_restore");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The previous version disables catalog backup, export and restore outside native data
    /// and shows `catalogNativeOnly`; a demo session must never restore.
    fn settings_catalog_demo(&mut self, operation: &'static str) -> bool {
        if !self.demo_session() {
            return false;
        }

        tracing::info!(
            operation,
            demo = true,
            "Catalog operation skipped in demo session"
        );
        let workflow = &mut self.settings.workflow;
        workflow.catalog_error = None;
        workflow.catalog_message = Some(
            nexa_util::i18n::text(
                "Резервные копии, экспорт и восстановление доступны в настольном приложении.",
            )
            .to_owned(),
        );

        true
    }

    fn settings_catalog_start(&mut self) {
        let workflow = &mut self.settings.workflow;
        workflow.catalog_busy = true;
        workflow.catalog_message = None;
        workflow.catalog_error = None;
    }

    fn settings_catalog_result(&mut self, result: Result<String, String>, operation: &'static str) {
        let workflow = &mut self.settings.workflow;
        workflow.catalog_busy = false;
        match result {
            Ok(message) => {
                tracing::info!(operation, "Catalog operation completed");
                workflow.catalog_message = (!message.is_empty()).then_some(message);
            }
            Err(error) => {
                tracing::error!(operation, reason = %error, "Catalog operation failed");
                workflow.catalog_error = Some(
                    nexa_util::i18n::text("Ошибка операции с каталогом: {error}")
                        .replace("{error}", &error),
                );
            }
        }
    }

    pub(super) fn settings_result(
        &mut self,
        result: Result<String, String>,
        operation: &'static str,
    ) {
        self.settings.message = Some(match result {
            Ok(message) => {
                tracing::info!(operation, "Settings operation completed");
                message
            }
            Err(error) => {
                tracing::error!(operation, reason = %error, "Settings operation failed");
                let template = match operation {
                    "save_settings" => Some("Не удалось сохранить настройки: {error}"),
                    "open_logs" => Some("Не удалось открыть журналы: {error}"),
                    "settings_directory" => Some("Не удалось выбрать папку: {error}"),
                    _ => None,
                };
                if operation == "media_scan" {
                    error
                } else if let Some(template) = template {
                    nexa_util::i18n::text(template).replace("{error}", &error)
                } else if nexa_util::i18n::english() {
                    format!("Error: {error}")
                } else {
                    format!("Ошибка: {error}")
                }
            }
        });
    }

    /// `useUpdater.check`.
    pub(crate) fn settings_check_update(&mut self, cx: &mut Context<Self>) {
        if self.demo_session() {
            // `useUpdater.check` outside native data.
            self.settings.workflow.update = Update::Failed(
                nexa_util::i18n::text("Обновления доступны в настольном приложении.").to_owned(),
            );
            cx.notify();
            return;
        }

        self.check_for_updates(false, cx);
    }

    /// `checkOnStartup`: checks once when enabled and announces an update.
    pub fn check_updates_on_startup(&mut self, cx: &mut Context<Self>) {
        if self.settings.workflow.startup_update_checked || self.demo_session() {
            return;
        }

        self.settings.workflow.startup_update_checked = true;

        if self.settings.store.config().auto_update_check {
            self.check_for_updates(true, cx);
        }
    }

    fn check_for_updates(&mut self, notify: bool, cx: &mut Context<Self>) {
        let workflow = &mut self.settings.workflow;

        if workflow.update_busy || workflow.update_confirmation.is_some() {
            return;
        }

        workflow.update_busy = true;
        workflow.update_available = None;
        workflow.pending_update = None;
        workflow.update_percent = None;
        workflow.update = Update::Checking;

        #[cfg(debug_assertions)]
        if let Some(simulated) = simulated_update_feed() {
            self.settings_simulate_update(simulated, cx);
            return;
        }

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { nexa_updater::check() })
                .await;
            let _ = this.update(cx, |this, cx| {
                let workflow = &mut this.settings.workflow;
                workflow.update_busy = false;

                match result {
                    Ok(Some(pending)) => {
                        let version = pending.version();
                        workflow.update_available = Some((version.clone(), pending.notes()));
                        workflow.pending_update = Some(pending);
                        workflow.update = Update::Available(version);

                        if notify {
                            let message = workflow.update.label();
                            this.toast_update_available(message);
                        }
                    }
                    Ok(None) => workflow.update = Update::Latest,
                    Err(error) => workflow.update = Update::Failed(error),
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Debug builds only: plays a canned check result so every Updates state
    /// can be inspected without a feed. Nothing is downloaded and the real
    /// updater is not called.
    #[cfg(debug_assertions)]
    fn settings_simulate_update(&mut self, simulated: &'static str, cx: &mut Context<Self>) {
        tracing::warn!(
            operation = "update_check",
            simulated,
            "Update check answered by the debug simulation"
        );

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |this, cx| {
                let workflow = &mut this.settings.workflow;
                workflow.update_busy = false;

                match simulated {
                    "available" | "available-notes" | "available-long" => {
                        let version = "9.9.9".to_owned();
                        let mut notes = "## New
- The app remembers playback settings
- **Ctrl+A** and `Ctrl+D` work in Incoming

## Improvements
- Distribution fits on one screen
- Logs are rotated

## Fixes
- Hints during distribution
- Library placeholders".to_owned();

                        if simulated == "available-long" {
                            for index in 0..40 {
                                notes.push_str(&format!(
                                    "
- Long note {index}: a deliberately long line that must wrap inside the release notes card without being clipped or pushing the install button out of view"
                                ));
                            }
                        }

                        let notes = (simulated != "available").then_some(notes);
                        workflow.update_available = Some((version.clone(), notes));
                        workflow.update = Update::Available(version);
                    }
                    "latest" => workflow.update = Update::Latest,
                    "nonpackage" => {
                        workflow.update = Update::Failed(
                            "Install the new Nexa Setup from GitHub Releases once to enable package updates. Development and old NSIS installations cannot use this updater.".into(),
                        )
                    }
                    "checking" => {
                        workflow.update_busy = true;
                        workflow.update = Update::Checking;
                    }
                    _ => workflow.update = Update::Failed("Simulated feed error".into()),
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// `useUpdater.install`: opens the confirmation for the checked version.
    pub(crate) fn settings_confirm_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workflow = &mut self.settings.workflow;

        if self.dialog_open || workflow.update_busy {
            return;
        }

        let Some((version, _)) = workflow.update_available.clone() else {
            return;
        };

        workflow.update_confirmation = Some(version);
        workflow.return_focus = window.focused(cx);
        workflow.modal = true;
        // Focus the panel so no button shows a focus frame until Tab is pressed;
        // Enter and Space still cancel.
        workflow.focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn settings_close_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workflow = &mut self.settings.workflow;
        let was_open = std::mem::replace(&mut workflow.modal, false);
        let version = workflow.update_confirmation.take();
        workflow
            .return_focus
            .as_ref()
            .unwrap_or(&self.focus)
            .focus(window, cx);
        if was_open {
            self.leave(Closing::Update(version));
        }
        cx.notify();
    }

    pub(crate) fn settings_modal_tab(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workflow = &self.settings.workflow;
        if workflow.cancel.is_focused(window) {
            workflow.install.focus(window, cx);
        } else if workflow.install.is_focused(window) || !backwards {
            workflow.cancel.focus(window, cx);
        } else {
            workflow.install.focus(window, cx);
        }
        cx.notify();
    }

    /// `useUpdater.confirmInstall`: downloads, verifies and hands off the update.
    fn settings_install_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let requested = self.settings.workflow.update_confirmation.clone();
        self.settings_close_modal(window, cx);

        // Installing restarts Nexa, which would interrupt the encodes.
        if self.compression_busy() {
            self.toast_notice(nexa_util::i18n::text(
                "Дождитесь окончания сжатия или отмените его, затем установите обновление.",
            ));
            return;
        }

        let workflow = &mut self.settings.workflow;
        let Some(requested) = requested else {
            return;
        };

        if workflow.update_busy
            || workflow
                .update_available
                .as_ref()
                .map(|(version, _)| version)
                != Some(&requested)
        {
            return;
        }

        let Some(pending) = workflow.pending_update.clone() else {
            workflow.update = Update::Failed(
                nexa_util::i18n::text("Перед установкой проверьте наличие обновления").into(),
            );
            cx.notify();
            return;
        };

        workflow.update_busy = true;
        workflow.update_percent = Some(0);
        workflow.update = Update::Downloading;
        let logs = self.settings.store.paths().logs.clone();
        let config = self.settings.store.config();
        let theme = config.theme;
        let locale = if nexa_util::i18n::english() {
            nexa_platform::config::Locale::English
        } else {
            nexa_platform::config::Locale::Russian
        };
        let (progress_sender, progress_receiver) = async_channel::unbounded::<u8>();

        cx.spawn(async move |this, cx| {
            while let Ok(percent) = progress_receiver.recv().await {
                if this
                    .update(cx, |this, cx| {
                        this.settings.workflow.update_percent = Some(percent);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            let result: Result<(), String> = cx
                .background_executor()
                .spawn(async move {
                    nexa_updater::download(&pending, move |percent| {
                        let _ = progress_sender.try_send(percent);
                    })?;

                    let Some(_operation) = nexa_util::operations::try_lock() else {
                        tracing::warn!("Update deferred because a media operation is running");

                        return Err(nexa_util::i18n::text("Выполняется операция с медиафайлами. Дождитесь её завершения и повторите обновление.").to_owned());
                    };

                    // Launch before exit so a launch failure leaves Nexa usable.
                    // Velopack waits for this PID to exit before replacing files.
                    nexa_updater::launch(&pending, &logs, locale, theme)?;

                    tracing::info!("Independent updater ready; preparing shutdown");
                    // `prepare_exit`: keep the window geometry for the restarted version.
                    crate::window_state::save();
                    // Keep the operation guard until the process terminates.
                    std::process::exit(0)
                })
                .await;

            if let Err(error) = result {
                let _ = this.update(cx, |this, cx| {
                    let workflow = &mut this.settings.workflow;
                    workflow.update_busy = false;
                    workflow.update = Update::Failed(error);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }
}

/// `NEXA_DEV_UPDATE_STATE` (available, latest, nonpackage, checking, error)
/// selects a simulated update check. Compiled out of release builds.
#[cfg(debug_assertions)]
fn simulated_update_feed() -> Option<&'static str> {
    match std::env::var("NEXA_DEV_UPDATE_STATE").ok()?.as_str() {
        "available" => Some("available"),
        "available-notes" => Some("available-notes"),
        "available-long" => Some("available-long"),
        "latest" => Some("latest"),
        "nonpackage" => Some("nonpackage"),
        "checking" => Some("checking"),
        "error" => Some("error"),
        _ => None,
    }
}
