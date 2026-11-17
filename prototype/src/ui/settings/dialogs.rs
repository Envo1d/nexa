use std::{path::PathBuf, time::Duration};

use gpui::{Context, FocusHandle, PathPromptOptions, Window};

use super::{Gallery, backup};

mod presentation;
mod updater;

pub(in crate::ui) struct Workflow {
    pub(super) preview: Option<backup::Preview>,
    pub confirmed: bool,
    pub(super) update: Update,
    pub modal: bool,
    pub focus: FocusHandle,
    pub cancel: FocusHandle,
    pub install: FocusHandle,
    pub return_focus: Option<FocusHandle>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Update {
    Unchecked,
    Checking,
    Available,
    Complete,
}

impl Workflow {
    pub fn new(cx: &mut Context<Gallery>) -> Self {
        Self {
            preview: None,
            confirmed: false,
            update: Update::Unchecked,
            modal: false,
            focus: cx.focus_handle(),
            cancel: cx.focus_handle().tab_stop(true),
            install: cx.focus_handle().tab_stop(true),
            return_focus: None,
        }
    }
}

impl Gallery {
    pub(in crate::ui) fn settings_browse(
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
                prompt: Some(crate::i18n::text("Выбрать папку").into()),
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

    pub(in crate::ui) fn settings_export(
        &mut self,
        portable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        self.settings.message = None;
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
                            let _guard = crate::operations::lock()?;
                            backup::export(&paths, &path, portable).map(|_| {
                                crate::i18n::text("Сохранено: {path}")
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
                this.settings_result(result, "catalog_export");
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::ui) fn settings_choose_backup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        self.settings.workflow.preview = None;
        self.settings.workflow.confirmed = false;
        self.settings.message = None;
        let prompt = crate::dialogs::open(
            window,
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(crate::i18n::text("Выбрать резервную копию каталога Nexa").into()),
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
                match result {
                    Ok(preview) => {
                        this.settings.workflow.preview = preview;
                        tracing::info!(
                            operation = "catalog_backup_inspect",
                            selected = this.settings.workflow.preview.is_some(),
                            "Catalog backup inspection completed"
                        );
                    }
                    Err(error) => this.settings_result(Err(error), "catalog_backup_inspect"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::ui) fn settings_restore(&mut self, cx: &mut Context<Self>) {
        if self.dialog_open || !self.settings.workflow.confirmed {
            return;
        }
        let Some(preview) = self.settings.workflow.preview.take() else {
            return;
        };
        self.dialog_open = true;
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        tracing::info!(operation = "catalog_restore", "Catalog restore started");
        cx.spawn(async move |this, cx| {
            let (preview, result) = cx
                .background_executor()
                .spawn(async move {
                    let result = match crate::operations::lock() {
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
                        let message =
                            crate::i18n::text("Каталог восстановлен. Страховочная копия: {path}")
                                .replace("{path}", &path.to_string_lossy());
                        this.settings_result(Ok(message), "catalog_restore");
                    }
                    Err(error) => {
                        this.settings.workflow.preview = Some(preview);
                        this.settings_result(Err(error), "catalog_restore");
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
                if crate::i18n::english() {
                    format!("Error: {error}")
                } else {
                    format!("Ошибка: {error}")
                }
            }
        });
    }

    pub(in crate::ui) fn settings_check_update(&mut self, cx: &mut Context<Self>) {
        if self.dialog_open || self.settings.workflow.update == Update::Checking {
            return;
        }
        self.settings.workflow.update = Update::Checking;
        tracing::info!(
            operation = "update_check",
            mode = "simulation",
            "Update check preview started"
        );
        cx.spawn(async |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(800))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.settings.workflow.update = Update::Available;
                tracing::info!(
                    operation = "update_check",
                    mode = "simulation",
                    "Update check preview completed"
                );
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::ui) fn settings_confirm_update(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog_open || self.settings.workflow.update != Update::Available {
            return;
        }
        let workflow = &mut self.settings.workflow;
        workflow.return_focus = window.focused(cx);
        workflow.modal = true;
        workflow.cancel.focus(window);
        cx.notify();
    }

    pub(in crate::ui) fn settings_close_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workflow = &mut self.settings.workflow;
        workflow.modal = false;
        workflow
            .return_focus
            .as_ref()
            .unwrap_or(&self.focus)
            .focus(window);
        cx.notify();
    }

    pub(in crate::ui) fn settings_modal_tab(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workflow = &self.settings.workflow;
        if workflow.cancel.is_focused(window) {
            workflow.install.focus(window);
        } else if workflow.install.is_focused(window) || !backwards {
            workflow.cancel.focus(window);
        } else {
            workflow.install.focus(window);
        }
        cx.notify();
    }

    fn settings_install_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_close_modal(window, cx);
        match updater::open(cx) {
            Ok(()) => self.settings.workflow.update = Update::Complete,
            Err(error) => self.settings_result(Err(error), "update_preview"),
        }
        cx.notify();
    }
}
