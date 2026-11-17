use std::sync::atomic::Ordering;

use gpui::Context;

use super::Gallery;

impl Gallery {
    pub(crate) fn request_disk_sync(&mut self, cx: &mut Context<Self>) {
        let config = self.settings.store.config().clone();
        let enabled = config.sync_structure;
        let structure_changed = self
            .disk_sync_config
            .as_ref()
            .is_some_and(|running| !running.same_disk_structure(&config));

        if self.disk_sync_running {
            if structure_changed || !enabled {
                self.disk_sync_allowed.store(false, Ordering::Release);
            }

            self.disk_sync_pending = true;
            return;
        }

        self.disk_sync_allowed.store(enabled, Ordering::Release);
        self.disk_sync_running = true;
        self.disk_sync_config = Some(config.clone());
        let paths = self.settings.store.paths().clone();
        let allowed = self.disk_sync_allowed.clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = crate::operations::lock()?;
            crate::disk_sync::run(
                &paths,
                &config,
                move || allowed.load(Ordering::Acquire),
                |status| {
                    if status.running {
                        tracing::debug!(
                            completed = status.completed,
                            total = status.total,
                            "Disk synchronization progress"
                        );
                    }
                },
            )
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.disk_sync_running = false;
                this.disk_sync_config = None;

                match result {
                    Ok(status) => {
                        this.health.native.diagnostics.set_sync_error(None);

                        if status.completed > 0 {
                            tracing::info!(
                                completed = status.completed,
                                total = status.total,
                                "Disk synchronization completed"
                            );
                            this.reload_catalog(cx);
                        }
                    }
                    Err(error) => {
                        tracing::error!(reason = %error, "Disk synchronization failed");
                        this.health
                            .native
                            .diagnostics
                            .set_sync_error(Some(error.clone()));
                        let message = if crate::i18n::english() {
                            format!("Disk synchronization failed: {error}")
                        } else {
                            format!("Ошибка синхронизации с диском: {error}")
                        };
                        this.toasts.push_action(
                            super::toasts::ToastKind::Error,
                            message,
                            super::toasts::ToastAction::RetryDiskSync,
                        );
                        this.reload_catalog(cx);
                    }
                }

                if this.disk_sync_pending {
                    this.disk_sync_pending = false;
                    this.request_disk_sync(cx);
                }

                cx.notify();
            });
        })
        .detach();
    }
}
