use std::sync::atomic::Ordering;

use gpui::Context;

use super::Gallery;

impl Gallery {
    pub fn request_disk_sync(&mut self, cx: &mut Context<Self>) {
        if self.demo_session() {
            tracing::debug!(
                operation = "disk_sync",
                demo = true,
                "Disk synchronization skipped in demo session"
            );
            return;
        }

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
        self.disk_sync_error = None;
        self.disk_sync_status = nexa_library::disk_sync::Status {
            running: true,
            ..Default::default()
        };
        let (sender, receiver) = async_channel::unbounded();
        self.disk_sync_config = Some(config.clone());
        let paths = self.settings.store.paths().clone();
        let allowed = self.disk_sync_allowed.clone();
        let task = cx.background_executor().spawn(async move {
            let _guard = nexa_util::operations::lock()?;
            nexa_library::disk_sync::run(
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
                    let _ = sender.try_send(status.clone());
                },
            )
        });
        cx.spawn(async move |this, cx| {
            while let Ok(status) = receiver.recv().await {
                let _ = this.update(cx, |this, cx| {
                    if this.disk_sync_running {
                        this.disk_sync_status = status;
                        cx.notify();
                    }
                });
            }

            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.disk_sync_running = false;
                this.disk_sync_config = None;

                match result {
                    Ok(status) => {
                        this.health.native.diagnostics.set_sync_error(None);
                        this.disk_sync_status = status.clone();

                        if status.completed > 0 {
                            tracing::info!(
                                completed = status.completed,
                                total = status.total,
                                "Disk synchronization completed"
                            );
                            this.reload_catalog(cx);
                            // Moved files have new cache entries to prepare.
                            this.restart_thumbnail_preparation(cx);
                        }
                    }
                    Err(error) => {
                        tracing::error!(reason = %error, "Disk synchronization failed");
                        this.health
                            .native
                            .diagnostics
                            .set_sync_error(Some(error.clone()));
                        // `disk-sync-status` carries the error; the
                        // synchronization toast offers Retry.
                        this.disk_sync_status.running = false;
                        this.disk_sync_error = Some(error);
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
