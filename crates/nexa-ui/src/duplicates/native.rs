//! Catalog-backed duplicate scanning, saved results and review persistence.
//!
//! Fingerprinting reads content outside write transactions, one bounded batch at a
//! time. Checkpoints are written after every batch so interrupted or stopped scans
//! keep their completed work. Demo mode never reaches these paths.

use std::collections::HashSet;

use gpui::Context;

use super::{Action, Duplicates, Gallery, NativeStatus, Pair, Version};

struct Budget {
    limited: bool,
    more: bool,
    checkpoint: Option<nexa_library::duplicates::Checkpoint>,
}

impl Gallery {
    pub(super) fn load_saved_duplicates(&mut self, cx: &mut Context<Self>) {
        let Some(native) = self.duplicates.native.as_ref() else {
            return;
        };

        if native.busy || native.loading || self.duplicates.running {
            return;
        }

        let native = self.duplicates.native.as_mut().unwrap();
        native.loading = true;
        native.error = None;
        let paths = self.settings.store.paths().clone();
        let settings = self.settings.store.config().clone();
        let task = cx
            .background_executor()
            .spawn(async move { nexa_library::duplicates::load_saved(&paths, &settings) });
        tracing::info!(
            operation = "duplicate_search",
            "Saved duplicate search load started"
        );

        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let Some(native) = this.duplicates.native.as_mut() else {
                    return;
                };
                native.loading = false;

                match result {
                    Ok(loaded) => {
                        this.apply_saved_duplicates(loaded);
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "duplicate_search",
                            reason = %error,
                            "Saved duplicate search load failed"
                        );
                        native.error = Some(error);
                    }
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_saved_duplicates(&mut self, loaded: nexa_library::duplicates::Loaded) {
        let Some(native) = self.duplicates.native.as_mut() else {
            return;
        };

        let rejections = loaded
            .rejections
            .iter()
            .map(|(left, right)| nexa_library::duplicates::pair_key(left, right))
            .collect::<HashSet<_>>();
        native.matcher = nexa_library::duplicates::Matcher::new(
            nexa_library::duplicates::PAIR_LIMIT,
            rejections.clone(),
        );
        native.rejections = rejections.into_iter().collect();
        native.stale = loaded.stale;
        native.inventory = None;
        native.last_rejected = None;
        native.next_id = 0;
        self.duplicates.pairs.clear();
        self.duplicates.selected = None;
        self.duplicates.confirmation = None;
        self.duplicates.stopped = false;
        self.duplicates.message = None;

        let Some(saved) = &loaded.saved else {
            native.total = None;
            native.report = nexa_library::duplicates::Report::default();
            native.status = NativeStatus::Ready;
            self.duplicates.saved_at = None;

            return;
        };

        native.total = Some(saved.report.total);
        native.report = saved.report.clone();
        native.status = if saved.status == "complete" {
            NativeStatus::SavedComplete
        } else {
            NativeStatus::SavedPartial
        };
        self.duplicates.saved_at = Some(format_timestamp(saved.updated_at));

        let files = loaded
            .files
            .into_iter()
            .filter_map(|file| file.entry.native_id.map(|id| (id, file)))
            .collect::<std::collections::HashMap<_, _>>();

        for pair in loaded.pairs {
            let id = native.next_id;
            native.next_id += 1;
            let left = pair
                .left_id
                .parse::<i64>()
                .ok()
                .and_then(|id| files.get(&id).cloned());
            let right = pair
                .right_id
                .parse::<i64>()
                .ok()
                .and_then(|id| files.get(&id).cloned());
            let (Some(left), Some(right)) = (left, right) else {
                continue;
            };

            self.duplicates.pairs.push(Pair {
                id,
                versions: [
                    Version {
                        entry: left.entry,
                        main: left.main,
                    },
                    Version {
                        entry: right.entry,
                        main: right.main,
                    },
                ],
                exact: pair.exact,
                distance: u8::try_from(pair.distance).unwrap_or(u8::MAX),
                hashes: Some((pair.left_hash, pair.right_hash)),
            });
        }

        tracing::info!(
            operation = "duplicate_search",
            pairs = self.duplicates.pairs.len(),
            stale = native.stale,
            "Saved duplicate search loaded"
        );
    }

    pub(super) fn scan_native_duplicates(&mut self, cx: &mut Context<Self>) {
        if self.duplicates.native.is_none()
            || self.duplicates.running
            || self
                .duplicates
                .native
                .as_ref()
                .is_some_and(|native| native.busy || native.loading)
        {
            return;
        }

        self.duplicates.running = true;
        self.duplicates.stopped = false;
        self.duplicates.processed = 0;
        self.duplicates.selected = None;
        self.duplicates.confirmation = None;
        self.duplicates.saved_at = None;
        self.duplicates.message = None;
        self.duplicates.pairs.clear();

        let native = self.duplicates.native.as_mut().unwrap();
        native.reset_scan();
        native.busy = true;
        native.loading = false;
        native.status = NativeStatus::Preparing;
        native.error = None;
        let generation = native.generation;
        let paths = self.settings.store.paths().clone();
        let settings = self.settings.store.config().clone();
        tracing::info!(
            operation = "duplicate_scan",
            storage = "catalog",
            "Duplicate fingerprint scan started"
        );

        cx.spawn(async move |this, cx| {
            let prepare_paths = paths.clone();
            let prepare_settings = settings.clone();
            let prepared = cx
                .background_executor()
                .spawn(async move {
                    nexa_library::duplicates::prepare(&prepare_paths, &prepare_settings)
                })
                .await;
            let inventory = match prepared {
                Ok(inventory) => inventory,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.fail_native_duplicates(generation, error);
                        cx.notify();
                    });

                    return;
                }
            };
            let scope = inventory.scope.clone();
            let upper_id = inventory.upper_id;
            let total = inventory.total;
            let rejections = inventory
                .rejections
                .iter()
                .map(|(left, right)| nexa_library::duplicates::pair_key(left, right))
                .collect::<HashSet<_>>();
            let initialized = this
                .update(cx, |this, cx| {
                    let native = this.duplicates.native.as_mut()?;

                    if native.generation != generation {
                        return None;
                    }

                    native.total = Some(total);
                    native.rejections = rejections.iter().cloned().collect();
                    native.matcher = nexa_library::duplicates::Matcher::new(
                        nexa_library::duplicates::PAIR_LIMIT,
                        rejections,
                    );
                    native.inventory = Some(inventory);

                    if total == 0 {
                        native.status = NativeStatus::Complete;
                        this.duplicates.running = false;
                        native.busy = false;
                    } else {
                        native.status = NativeStatus::Searching;
                    }

                    cx.notify();

                    Some(total > 0)
                })
                .ok()
                .flatten();

            let Some(mut running) = initialized else {
                return;
            };

            if !running {
                let checkpoint = this
                    .update(cx, |this, _| this.duplicates.checkpoint("complete"))
                    .ok()
                    .flatten();

                if let Some(checkpoint) = checkpoint {
                    let save_paths = paths.clone();
                    let save_settings = settings.clone();
                    let _ = cx
                        .background_executor()
                        .spawn(async move {
                            nexa_library::duplicates::save(&save_paths, &save_settings, checkpoint)
                        })
                        .await;
                }

                return;
            }

            let mut after = 0_i64;

            while running {
                let stopped = this
                    .update(cx, |this, _| this.duplicates.stopped)
                    .unwrap_or(true);

                if stopped {
                    let checkpoint = this
                        .update(cx, |this, _| this.duplicates.checkpoint("stopped"))
                        .ok()
                        .flatten();

                    if let Some(checkpoint) = checkpoint {
                        let save_paths = paths.clone();
                        let save_settings = settings.clone();
                        let _ = cx
                            .background_executor()
                            .spawn(async move {
                                nexa_library::duplicates::save(
                                    &save_paths,
                                    &save_settings,
                                    checkpoint,
                                )
                            })
                            .await;
                    }

                    let _ = this.update(cx, |this, cx| {
                        let Some(native) = this.duplicates.native.as_mut() else {
                            return;
                        };

                        native.status = NativeStatus::Stopped;
                        native.busy = false;
                        this.duplicates.running = false;
                        this.duplicates.saved_at =
                            Some(chrono::Local::now().format("%d.%m.%Y %H:%M").to_string());
                        cx.notify();
                    });

                    break;
                }

                let batch_paths = paths.clone();
                let batch_settings = settings.clone();
                let batch_scope = scope.clone();
                let page = cx
                    .background_executor()
                    .spawn(async move {
                        nexa_library::duplicates::batch(
                            &batch_paths,
                            &batch_settings,
                            after,
                            &batch_scope,
                            upper_id,
                        )
                    })
                    .await;
                let page = match page {
                    Ok(page) => page,
                    Err(error) => {
                        let checkpoint = this
                            .update(cx, |this, _| this.duplicates.checkpoint("failed"))
                            .ok()
                            .flatten();

                        if let Some(checkpoint) = checkpoint {
                            let save_paths = paths.clone();
                            let save_settings = settings.clone();
                            let _ = cx
                                .background_executor()
                                .spawn(async move {
                                    nexa_library::duplicates::save(
                                        &save_paths,
                                        &save_settings,
                                        checkpoint,
                                    )
                                })
                                .await;
                        }

                        let _ = this.update(cx, |this, cx| {
                            this.fail_native_duplicates(generation, error);
                            cx.notify();
                        });

                        break;
                    }
                };
                after = page.after.parse::<i64>().unwrap_or(after);
                let outcome = this
                    .update(cx, |this, cx| {
                        let outcome = {
                            let native = this.duplicates.native.as_mut()?;

                            if native.generation != generation {
                                return None;
                            }

                            let base = native.report.processed;
                            let files = page.files.len();

                            for file in page.files {
                                native.matcher.add(file);
                            }

                            let pair_views = native
                                .matcher
                                .pairs
                                .iter()
                                .enumerate()
                                .map(|(id, pair)| Duplicates::pair_view(pair, id))
                                .collect::<Vec<_>>();
                            native.report.processed = base + page.processed;
                            native.report.checked += files - page.skipped;
                            native.report.skipped += page.skipped;
                            native.report.visual_unavailable += page.visual_unavailable;
                            native.report.reused += page.reused;
                            native.report.hashed += page.hashed;
                            let limited = native.matcher.full()
                                || native.report.checked >= nexa_library::duplicates::FILE_LIMIT;
                            let stopped = this.duplicates.stopped;
                            let status = if limited {
                                "limited"
                            } else if stopped {
                                "stopped"
                            } else if !page.more {
                                "complete"
                            } else {
                                "partial"
                            };

                            native.status = match status {
                                "limited" => NativeStatus::Limited,
                                "stopped" => NativeStatus::Stopped,
                                "complete" => NativeStatus::Complete,
                                _ => NativeStatus::Searching,
                            };
                            let done = limited || stopped || !page.more;

                            if done {
                                native.busy = false;
                                tracing::info!(
                                    operation = "duplicate_scan",
                                    status,
                                    pairs = pair_views.len(),
                                    processed = native.report.processed,
                                    total = native.report.total,
                                    skipped = native.report.skipped,
                                    reused = native.report.reused,
                                    hashed = native.report.hashed,
                                    "Duplicate fingerprint scan finished"
                                );
                            }

                            (pair_views, status, done, page.more)
                        };
                        this.duplicates.pairs = outcome.0;
                        let (_, status, done, more) = outcome;

                        if done {
                            this.duplicates.running = false;
                            this.duplicates.saved_at =
                                Some(chrono::Local::now().format("%d.%m.%Y %H:%M").to_string());
                        }

                        let checkpoint = if done {
                            this.duplicates.checkpoint(status)
                        } else {
                            None
                        };
                        cx.notify();

                        Some(Budget {
                            limited: status == "limited",
                            more,
                            checkpoint,
                        })
                    })
                    .ok()
                    .flatten();
                let Some(outcome) = outcome else {
                    break;
                };

                if let Some(checkpoint) = outcome.checkpoint {
                    let save_paths = paths.clone();
                    let save_settings = settings.clone();
                    let _ = cx
                        .background_executor()
                        .spawn(async move {
                            nexa_library::duplicates::save(&save_paths, &save_settings, checkpoint)
                        })
                        .await;
                }

                running = !outcome.limited && outcome.more;
            }
        })
        .detach();
        cx.notify();
    }

    fn fail_native_duplicates(&mut self, generation: u64, error: String) {
        let Some(native) = self.duplicates.native.as_mut() else {
            return;
        };

        if native.generation != generation {
            return;
        }

        tracing::error!(
            operation = "duplicate_scan",
            reason = %error,
            "Duplicate fingerprint scan failed"
        );
        native.error = Some(error);
        native.status = NativeStatus::Failed;
        native.busy = false;
        self.duplicates.running = false;
    }

    pub(super) fn review_native_duplicate(&mut self, undo: bool, cx: &mut Context<Self>) {
        let Some(native) = self.duplicates.native.as_ref() else {
            return;
        };

        if self.duplicates.running || native.busy || native.review_busy {
            return;
        }

        let pair = if undo {
            native.last_rejected.clone()
        } else {
            self.duplicates
                .selected_pair()
                .filter(|pair| !pair.exact)
                .cloned()
        };
        let Some(pair) = pair else {
            return;
        };
        let Some((left, right)) = pair.hashes.clone() else {
            return;
        };
        let native = self.duplicates.native.as_mut().unwrap();
        native.review_busy = true;
        native.review_generation = native.review_generation.wrapping_add(1);
        let generation = native.review_generation;
        native.error = None;
        let paths = self.settings.store.paths().clone();
        let rejected = !undo;
        tracing::info!(
            operation = "duplicate_review",
            rejected,
            "Duplicate similarity review requested"
        );

        cx.spawn(async move |this, cx| {
            let review_paths = paths.clone();
            let left_hash = left.clone();
            let right_hash = right.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    nexa_library::duplicates::set_rejection(
                        &review_paths,
                        left_hash,
                        right_hash,
                        rejected,
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(native) = this.duplicates.native.as_mut() else {
                    return;
                };

                if native.review_generation != generation {
                    return;
                }

                native.review_busy = false;

                match result {
                    Ok(()) => {
                        let key = nexa_library::duplicates::pair_key(&left, &right);

                        if rejected {
                            native.rejections.insert(key.clone());
                            this.duplicates.pairs.retain(|candidate| {
                                candidate.exact
                                    || candidate
                                        .hashes
                                        .as_ref()
                                        .map(|(a, b)| nexa_library::duplicates::pair_key(a, b))
                                        != Some(key.clone())
                            });
                            native.last_rejected = Some(pair);
                            this.duplicates.selected = None;
                        } else {
                            native.rejections.remove(&key);
                            let id = native.next_id;
                            native.next_id += 1;
                            let mut restored = pair;
                            restored.id = id;
                            this.duplicates.pairs.push(restored);
                            native.last_rejected = None;
                            this.duplicates.exact = false;
                            this.duplicates.selected = Some(id);
                        }

                        this.duplicates.confirmation = None;
                        cx.notify();
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "duplicate_review",
                            reason = %error,
                            "Duplicate similarity review failed"
                        );
                        native.error = Some(error);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Confirms a duplicate action. Delete recycles the chosen version and removes
    /// it from the catalog; replacement uses the journaled Stage-into-Main workflow.
    pub(super) fn confirm_duplicate(&mut self, cx: &mut Context<Self>) {
        if self.duplicates.demo {
            if self.duplicates.confirm() {
                tracing::info!(
                    operation = "duplicate_action",
                    storage = "demo_session",
                    "Confirmed demo duplicate action completed"
                );
                cx.notify();
            }

            return;
        }

        let Some(action) = self.duplicates.confirmation else {
            return;
        };
        let Some(pair) = self.duplicates.selected_pair().cloned() else {
            return;
        };

        match action {
            Action::Delete(side) => self.delete_native_duplicate(pair, side, cx),
            Action::Replace => self.replace_native_duplicate(pair, cx),
        }
    }

    fn delete_native_duplicate(&mut self, pair: Pair, side: usize, cx: &mut Context<Self>) {
        let Some(native) = self.duplicates.native.as_ref() else {
            return;
        };

        if native.busy || self.duplicates.running {
            return;
        }

        let Some(version) = pair.versions.get(side) else {
            return;
        };
        let Some(id) = version.entry.native_id else {
            return;
        };
        let library = version.main;
        let native = self.duplicates.native.as_mut().unwrap();
        native.busy = true;
        native.error = None;
        self.duplicates.confirmation = None;
        let paths = self.settings.store.paths().clone();
        let config = self.settings.store.config().clone();
        let pair_id = pair.id;
        tracing::info!(
            operation = "duplicate_delete",
            id,
            library,
            "Duplicate deletion requested"
        );

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let _guard = nexa_util::operations::lock()?;
                    nexa_library::media_files::delete(&paths, &config, library, &[id])
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(native) = this.duplicates.native.as_mut() {
                    native.busy = false;
                }

                let message = match result {
                    Ok(report) => {
                        if !report.succeeded.is_empty() {
                            this.duplicates.removed.insert(pair_id);
                            this.duplicates.selected = None;
                            this.reload_catalog(cx);
                            if library {
                                this.request_disk_sync(cx);
                            }
                        }

                        if let Some(error) = report.failed.first() {
                            nexa_util::i18n::text("Выполнено: {completed}; ошибок: {failed}. {error}")
                                .replace("{completed}", &report.succeeded.len().to_string())
                                .replace("{failed}", &report.failed.len().to_string())
                                .replace("{error}", error)
                        } else {
                            nexa_util::i18n::text("Удалено файлов: {count}.")
                                .replace("{count}", &report.succeeded.len().to_string())
                        }
                    }
                    Err(error) => {
                        tracing::error!(operation = "duplicate_delete", reason = %error, "Duplicate deletion failed");
                        nexa_util::i18n::text("Не удалось выполнить действие с файлом: {error}")
                            .replace("{error}", &error)
                    }
                };
                this.toast_notice(message);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn replace_native_duplicate(&mut self, pair: Pair, cx: &mut Context<Self>) {
        let Some(native) = self.duplicates.native.as_ref() else {
            return;
        };

        if native.busy || self.duplicates.running {
            return;
        }

        let main = pair.versions.iter().find(|version| version.main);
        let stage = pair.versions.iter().find(|version| !version.main);
        let (Some(main), Some(stage)) = (main, stage) else {
            self.duplicates.message =
                Some(nexa_util::i18n::text("Для замены нужны версии Main и Stage.").into());
            cx.notify();

            return;
        };

        if main.entry.video != stage.entry.video {
            self.duplicates.message =
                Some(nexa_util::i18n::text("Версии относятся к разным типам файлов.").into());
            cx.notify();

            return;
        }

        let (Some(main_id), Some(stage_id)) = (main.entry.native_id, stage.entry.native_id) else {
            return;
        };
        let native = self.duplicates.native.as_mut().unwrap();
        native.busy = true;
        native.error = None;
        self.duplicates.confirmation = None;
        let paths = self.settings.store.paths().clone();
        let settings = self.settings.store.config().clone();
        let pair_id = pair.id;
        tracing::info!(
            operation = "duplicate_replace",
            main_id,
            stage_id,
            "Duplicate replacement requested"
        );

        cx.spawn(async move |this, cx| {
            let replace_paths = paths.clone();
            let replace_settings = settings.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let _guard = nexa_util::operations::lock()?;
                    let source = nexa_library::replacement::source(
                        &replace_paths,
                        &replace_settings,
                        stage_id,
                        Some(main_id),
                    )?;
                    let main_token = source
                        .preferred
                        .as_ref()
                        .map(|candidate| candidate.token.clone())
                        .ok_or_else(|| {
                            nexa_util::i18n::text("Файл Main больше недоступен").to_owned()
                        })?;
                    let sync_with_disk = source.sync_with_disk;
                    let stage_token = source.file.token;
                    nexa_library::replacement::replace(
                        &replace_paths,
                        &replace_settings,
                        nexa_library::replacement::Request {
                            main_id,
                            stage_id,
                            main_token,
                            stage_token,
                            sync_with_disk,
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(native) = this.duplicates.native.as_mut() else {
                    return;
                };

                native.busy = false;

                match result {
                    Ok(report) => {
                        this.duplicates.removed.insert(pair_id);
                        this.duplicates.selected = None;
                        this.duplicates.message = Some(
                            nexa_util::i18n::text(
                                "Версия Stage заменила Main. Старый файл удалён.",
                            )
                            .into(),
                        );
                        tracing::info!(
                            operation = "duplicate_replace",
                            old_file_deleted = report.old_file_deleted,
                            "Duplicate replacement completed"
                        );
                        this.reload_catalog(cx);
                        this.request_disk_sync(cx);
                    }
                    Err(error) => {
                        tracing::error!(
                            operation = "duplicate_replace",
                            reason = %error,
                            "Duplicate replacement failed"
                        );
                        native.error = Some(error);
                        this.request_disk_sync(cx);
                    }
                }

                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn format_timestamp(milliseconds: i64) -> String {
    let time = u64::try_from(milliseconds).ok().and_then(|milliseconds| {
        std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_millis(milliseconds))
    });

    time.map(|time| {
        chrono::DateTime::<chrono::Local>::from(time)
            .format("%d.%m.%Y %H:%M")
            .to_string()
    })
    .unwrap_or_else(|| "—".into())
}
