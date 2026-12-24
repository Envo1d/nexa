//! Side-by-side comparison of two files, from Library or Incoming, with
//! synchronized playback for videos.

use super::closing::Closing;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use gpui::{Bounds, Context, Entity, FocusHandle, Pixels, Point, Subscription, Window};
use nexa_catalog::catalog::Entry;

use super::{Gallery, details, file_operations::Backdrop, viewer::Player};

mod presentation;

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// One compared file and the workspace it was taken from.
#[derive(Clone)]
pub(super) struct Side {
    pub(super) entry: Entry,
    pub(super) stage: bool,
}

pub(crate) struct Compare {
    sides: [Side; 2],
    focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    backdrop: Option<std::sync::Arc<gpui::RenderImage>>,
    generation: u64,
    players: [Option<Entity<Player>>; 2],
    /// Videos that are still opening.
    pending: usize,
    /// Play, pause and seek act on both files.
    synced: bool,
    /// The pictures are fitted to their frames; otherwise one to one.
    fitted: bool,
    seek_bounds: Bounds<Pixels>,
    seeking: bool,
    resume_after_seek: bool,
    _subscriptions: Vec<Subscription>,
}

struct Row {
    label: &'static str,
    values: [String; 2],
}

impl Row {
    fn differs(&self) -> bool {
        self.values[0] != self.values[1]
    }
}

fn joined(values: &[String]) -> String {
    let mut sorted: Vec<&str> = values.iter().map(String::as_str).collect();
    sorted.sort_unstable();

    sorted.join(", ")
}

/// Metadata and technical values of a file, in the order of [`LABELS`].
fn values(entry: &Entry) -> [String; 11] {
    let details = &entry.details;
    let characters: Vec<String> = entry
        .characters
        .split(", ")
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();

    [
        joined(&details.copyrights),
        details.artist.clone().unwrap_or_default(),
        joined(&characters),
        joined(&entry.tags),
        details.size.map(details::format_size).unwrap_or_default(),
        details
            .resolution
            .map(|(width, height)| format!("{width} × {height}"))
            .unwrap_or_default(),
        entry.duration.clone().unwrap_or_default(),
        details.fps.map(details::format_fps).unwrap_or_default(),
        details.codec.clone().unwrap_or_default(),
        details
            .bitrate_mbps
            .map(|bitrate| {
                let unit = if nexa_util::i18n::english() {
                    "Mbit/s"
                } else {
                    "Мбит/с"
                };
                format!("{bitrate:.1} {unit}")
            })
            .unwrap_or_default(),
        entry.date_label.clone().unwrap_or_default(),
    ]
}

const LABELS: [&str; 11] = [
    "Произведение",
    "Автор",
    "Персонажи",
    "Теги",
    "Размер",
    "Разрешение",
    "Длительность",
    "FPS",
    "Кодек",
    "Битрейт",
    "Изменён",
];

/// Video-only rows are left out when both files are pictures.
const VIDEO_ROWS: std::ops::Range<usize> = 6..10;

fn rows(left: &Entry, right: &Entry) -> Vec<Row> {
    let videos = left.video || right.video;

    LABELS
        .into_iter()
        .zip(values(left).into_iter().zip(values(right)))
        .enumerate()
        .filter(|(position, _)| videos || !VIDEO_ROWS.contains(position))
        .map(|(_, (label, (left, right)))| Row {
            label,
            values: [left, right],
        })
        .collect()
}

impl Side {
    /// Whether this remembered file is the one at `path`.
    pub(super) fn is_for(&self, path: &std::path::Path) -> bool {
        self.entry.path == path
    }

    /// Whether this is a video that can be played here.
    fn playable(&self) -> bool {
        self.entry.video && !self.entry.demo
    }
}

impl Compare {
    fn cross(&self) -> bool {
        self.sides[0].stage != self.sides[1].stage
    }

    fn has_video(&self) -> bool {
        self.sides.iter().any(|side| side.entry.video)
    }

    /// The players a play, pause or seek reaches.
    fn targets(&self) -> Vec<(usize, Entity<Player>)> {
        self.players
            .iter()
            .enumerate()
            .filter(|(side, _)| self.synced || *side == 0)
            .filter_map(|(side, player)| player.clone().map(|player| (side, player)))
            .collect()
    }

    /// The longest duration of the opened videos.
    fn total(&self, cx: &gpui::App) -> Duration {
        self.players
            .iter()
            .flatten()
            .filter_map(|player| player.read(cx).total_duration(cx))
            .max()
            .unwrap_or_default()
    }

    fn position(&self, cx: &gpui::App) -> Duration {
        self.players
            .iter()
            .flatten()
            .next()
            .map(|player| player.read(cx).elapsed(cx))
            .unwrap_or_default()
    }
}

impl Gallery {
    fn compare_side(&self, index: usize) -> Option<Side> {
        self.entries.get(index).map(|entry| Side {
            entry: entry.clone(),
            stage: self.stage,
        })
    }

    /// Whether `index` would be compared with the file remembered earlier.
    pub(super) fn compare_pin_for(&self, index: usize) -> Option<&Side> {
        let path = &self.entries.get(index)?.path;

        self.compare_pin
            .as_ref()
            .filter(|pin| pin.entry.path != *path)
    }

    /// Two selected files are compared at once. A single file is remembered
    /// first and compared with the next one, which may be in the other tab.
    pub(super) fn compare_files(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare.is_some() {
            return;
        }
        let selected: Vec<usize> = if self.selection.contains(&index) {
            self.selection.iter().copied().collect()
        } else {
            vec![index]
        };

        let sides = match selected.as_slice() {
            [first, second] => self.compare_side(*first).zip(self.compare_side(*second)),
            [single] => match self.compare_pin_for(*single).cloned() {
                Some(pin) => self.compare_side(*single).map(|side| (pin, side)),
                None => {
                    self.compare_pin = self.compare_side(*single);
                    self.toast_notice(nexa_util::i18n::text(
                        "Файл запомнен. Выберите второй и нажмите «Сравнить».",
                    ));
                    cx.notify();
                    return;
                }
            },
            _ => {
                self.toast_notice(nexa_util::i18n::text("Для сравнения выберите два файла."));
                cx.notify();
                return;
            }
        };
        let Some((left, right)) = sides else {
            return;
        };

        for side in [&left, &right] {
            if !side.entry.demo && self.show_previews {
                self.thumbnails.request(side.entry.path.clone());
            }
        }

        let focus = cx.focus_handle();
        let return_focus = window.focused(cx);
        focus.focus(window, cx);
        tracing::info!(
            operation = "file_compare",
            across_workspaces = left.stage != right.stage,
            "Comparison opened"
        );
        self.compare_pin = None;
        // The viewer's own player must not play under the dialog.
        self.release_player(cx);

        let generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        let sides = [left, right];
        let pending = sides.iter().filter(|side| side.playable()).count();
        let paths: Vec<_> = sides
            .iter()
            .enumerate()
            .filter(|(_, side)| side.playable())
            .map(|(position, side)| (position, side.entry.path.clone()))
            .collect();
        self.compare = Some(Compare {
            sides,
            focus,
            return_focus,
            backdrop: super::modal_backdrop::capture(window.scale_factor()),
            generation,
            players: [None, None],
            pending,
            synced: true,
            fitted: true,
            seek_bounds: Bounds::default(),
            seeking: false,
            resume_after_seek: false,
            _subscriptions: Vec::new(),
        });
        for (position, path) in paths {
            super::viewer::open_compare(self, position, generation, path, cx);
        }
        cx.notify();
    }

    /// Receives an opened video; both files start together once every video
    /// is ready.
    pub(super) fn attach_compare_player(
        &mut self,
        side: usize,
        generation: u64,
        player: Option<Entity<Player>>,
        cx: &mut Context<Self>,
    ) {
        let Some(compare) = self
            .compare
            .as_mut()
            .filter(|compare| compare.generation == generation)
        else {
            // The dialog closed while the video opened.
            if let Some(player) = player {
                super::viewer::retire_players(vec![player], cx);
            }
            return;
        };

        compare.pending = compare.pending.saturating_sub(1);
        if let Some(player) = player {
            compare
                ._subscriptions
                .push(cx.observe(&player, |_, _, cx| cx.notify()));
            compare.players[side] = Some(player);
        }
        if compare.pending == 0 {
            let players: Vec<_> = compare.players.iter().flatten().cloned().collect();
            tracing::info!(
                operation = "file_compare",
                videos = players.len(),
                "Comparison playback started"
            );
            for player in players {
                player.update(cx, |player, cx| player.play(cx));
            }
        }
        cx.notify();
    }

    /// Closes a comparison the user dismissed, which fades out. Videos are
    /// released at once, so their thumbnails stand in for them.
    pub(super) fn cancel_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut compare) = self.take_compare(window, cx) {
            compare.players = Default::default();
            compare._subscriptions.clear();
            self.leave(Closing::Compare(Box::new(compare)));
        }
    }

    /// Closes at once, for an action that opens its own dialog next. That
    /// dialog takes over the backdrop: a new capture would still show the
    /// comparison, and fading a new layer in would blink the window.
    fn close_compare_for_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Backdrop {
        let backdrop = self
            .take_compare(window, cx)
            .and_then(|compare| compare.backdrop);

        Backdrop::Inherited(backdrop)
    }

    fn take_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Compare> {
        let compare = self.compare.take()?;
        {
            // Dropping a player joins its decoder threads, which a stalled
            // disk never lets finish; they are released once it answers.
            let players: Vec<_> = compare.players.iter().flatten().cloned().collect();
            super::viewer::retire_players(players, cx);
            compare
                .return_focus
                .as_ref()
                .unwrap_or(&self.focus)
                .focus(window, cx);
            tracing::debug!(operation = "file_compare", "Comparison closed");
            cx.notify();
        }

        Some(compare)
    }

    /// Plays or pauses the controlled files; `side` limits it to one picture.
    pub(super) fn toggle_compare_playback(&mut self, side: Option<usize>, cx: &mut Context<Self>) {
        let Some(compare) = self.compare.as_mut() else {
            return;
        };
        compare.resume_after_seek = false;
        let targets = match side {
            Some(side) if !compare.synced => compare.players[side]
                .clone()
                .map(|player| vec![(side, player)])
                .unwrap_or_default(),
            _ => compare.targets(),
        };
        let playing = targets
            .first()
            .is_some_and(|(_, player)| player.read(cx).playing(cx));

        for (_, player) in targets {
            // Files that already agree with the first one stay as they are.
            let state = player.read(cx).playing(cx);
            if state == playing {
                player.update(cx, |player, cx| player.toggle_playback(cx));
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_compare_sync(&mut self, cx: &mut Context<Self>) {
        if let Some(compare) = self.compare.as_mut() {
            compare.synced = !compare.synced;
            cx.notify();
        }
    }

    pub(super) fn set_compare_fit(&mut self, fitted: bool, cx: &mut Context<Self>) {
        if let Some(compare) = self.compare.as_mut() {
            compare.fitted = fitted;
            cx.notify();
        }
    }

    /// Starts a progress-bar drag; playback pauses while the position moves.
    fn begin_compare_seek(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(compare) = self.compare.as_mut() else {
            return;
        };
        let playing: Vec<_> = compare
            .targets()
            .into_iter()
            .filter(|(_, player)| player.read(cx).playing(cx))
            .collect();
        compare.resume_after_seek = !playing.is_empty();
        for (_, player) in playing {
            player.update(cx, |player, cx| player.toggle_playback(cx));
        }
        compare.seeking = true;
        self.compare_seek_pointer(position, cx);
    }

    fn compare_seek_pointer(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(compare) = self.compare.as_ref() else {
            return;
        };
        let bounds = compare.seek_bounds;
        if bounds.size.width <= gpui::px(0.0) {
            return;
        }
        let ratio = (f32::from(position.x - bounds.origin.x) / f32::from(bounds.size.width))
            .clamp(0.0, 1.0);
        let to = compare.total(cx).mul_f32(ratio);

        for (_, player) in compare.targets() {
            let limit = player.read(cx).total_duration(cx).unwrap_or(to);
            player.update(cx, |player, cx| player.seek_to(to.min(limit), cx));
        }
        cx.notify();
    }

    fn end_compare_seek(&mut self, cx: &mut Context<Self>) {
        let Some(compare) = self.compare.as_mut().filter(|compare| compare.seeking) else {
            return;
        };
        compare.seeking = false;
        if std::mem::take(&mut compare.resume_after_seek) {
            for (_, player) in compare.targets() {
                player.update(cx, |player, cx| player.play(cx));
            }
        }
        cx.notify();
    }

    /// Finds a compared file in its own workspace, opening that workspace
    /// first when it is not the current one, and returns its index.
    fn locate_compared(
        &mut self,
        target: &Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        if target.stage != self.stage {
            self.switch_workspace(target.stage, window, cx);
            if target.stage != self.stage {
                return None;
            }
        }

        self.entries
            .iter()
            .position(|entry| entry.path == target.entry.path)
    }

    /// Deletes one compared file through the regular confirmation.
    pub(super) fn delete_compared(
        &mut self,
        side: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self
            .compare
            .as_ref()
            .map(|compare| compare.sides[side].clone())
        else {
            return;
        };

        let backdrop = self.close_compare_for_dialog(window, cx);
        let Some(index) = self.locate_compared(&target, window, cx) else {
            self.toast_notice(nexa_util::i18n::text(
                "Не удалось открыть вкладку этого файла.",
            ));
            cx.notify();
            return;
        };

        tracing::info!(
            operation = "file_compare",
            "Delete requested from comparison"
        );
        // Only this file, not the whole selection.
        self.selection = [index].into_iter().collect();
        self.selected = Some(index);
        self.selection_anchor = Some(index);
        self.run_file_action_with(
            index,
            super::file_operations::Action::Delete,
            None,
            backdrop,
            window,
            cx,
        );
    }

    /// Replaces the Library file with the Incoming one.
    pub(super) fn replace_compared(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self
            .compare
            .as_ref()
            .and_then(|compare| compare.sides.iter().find(|side| side.stage).cloned())
        else {
            return;
        };
        let main = self
            .compare
            .as_ref()
            .and_then(|compare| compare.sides.iter().find(|side| !side.stage))
            .map(|side| side.entry.clone());

        let backdrop = self.close_compare_for_dialog(window, cx);
        let Some(index) = self.locate_compared(&target, window, cx) else {
            self.toast_notice(nexa_util::i18n::text(
                "Не удалось открыть вкладку этого файла.",
            ));
            cx.notify();
            return;
        };

        self.selection = [index].into_iter().collect();
        self.selected = Some(index);
        self.selection_anchor = Some(index);
        self.run_file_action_with(
            index,
            super::file_operations::Action::Replace,
            main,
            backdrop,
            window,
            cx,
        );
    }

    /// Opens both files in their default applications.
    pub(super) fn open_compared(&mut self, cx: &mut Context<Self>) {
        let Some(compare) = self.compare.as_ref() else {
            return;
        };
        let paths = compare
            .sides
            .iter()
            .filter(|side| !side.entry.demo)
            .map(|side| side.entry.path.clone())
            .collect::<Vec<_>>();
        if paths.is_empty() || self.file_action_busy {
            self.toast_notice(nexa_util::i18n::text(
                "Открытие файлов недоступно в демосеансе.",
            ));
            cx.notify();
            return;
        }

        self.run_system_action(super::file_operations::Action::Open, paths, cx);
    }
}

#[cfg(test)]
mod tests;
