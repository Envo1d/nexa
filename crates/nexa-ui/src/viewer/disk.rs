//! Keeps the UI thread away from a stalled disk.
//!
//! The engine reads media synchronously on its own threads, so a disk that
//! stops answering blocks those threads inside the read. Dropping a player
//! joins them, and opening a track reads the file on the calling thread; both
//! would freeze the window. Every such step first asks a probe thread
//! whether the file answers, and the UI waits for that answer without
//! blocking.

use std::{
    fs::File,
    io::Read,
    path::PathBuf,
    time::{Duration, Instant},
};

use async_channel::{Receiver, TryRecvError};
use cadence_gpui::cadence::Player as Engine;
use gpui::{AsyncApp, Context, Entity};

use super::Player;
use crate::Gallery;

/// How often a pending probe is checked.
const POLL: Duration = Duration::from_millis(20);

/// How long a disk may stay silent before a player's release is reported.
const SLOW_RELEASE: Duration = Duration::from_secs(1);

/// How long a file may take to answer before an action on it is refused.
pub(super) const ACTION_TIMEOUT: Duration = Duration::from_secs(2);

/// How long opening a video may take before the viewer says the disk is slow.
pub(super) const SLOW_OPEN: Duration = Duration::from_secs(4);

/// Reads the first byte of `path` on a separate thread.
///
/// The receiver yields once the disk has answered, successfully or not; a
/// failed read is an answer too, and the engine reports it. A receiver that
/// closes without a value means the thread could not run, which also must not
/// hold anything back.
fn probe(path: PathBuf) -> Receiver<bool> {
    let (sender, receiver) = async_channel::bounded(1);
    let spawned = std::thread::Builder::new()
        .name("nexa-disk-probe".into())
        .spawn(move || {
            let mut byte = [0u8; 1];
            let readable = File::open(&path)
                .and_then(|mut file| file.read(&mut byte))
                .is_ok();
            let _ = sender.send_blocking(readable);
        });
    if let Err(error) = spawned {
        tracing::warn!(
            operation = "disk_probe",
            reason = %error,
            "Disk probe thread could not start"
        );
    }

    receiver
}

/// Whether the probe has finished (or cannot run).
fn answered(receiver: &Receiver<bool>) -> bool {
    !matches!(receiver.try_recv(), Err(TryRecvError::Empty))
}

/// Waits until `path` answers, at most `timeout`; `false` for a stalled disk.
pub(super) async fn responds(path: PathBuf, timeout: Duration, cx: &AsyncApp) -> bool {
    let receiver = probe(path);
    let started = Instant::now();
    while !answered(&receiver) {
        if started.elapsed() >= timeout {
            tracing::warn!(
                operation = "disk_probe",
                timeout_ms = timeout.as_millis() as u64,
                "Disk did not answer in time"
            );
            return false;
        }

        cx.background_executor().timer(POLL).await;
    }

    true
}

/// Drops an engine that no view wants on a thread of its own, since that
/// joins its decoder threads.
pub(super) fn discard(engine: Engine) {
    let spawned = std::thread::Builder::new()
        .name("nexa-video-release".into())
        .spawn(move || drop(engine));
    if let Err(error) = spawned {
        tracing::warn!(
            operation = "media_viewer",
            reason = %error,
            "Video release thread could not start"
        );
    }
}

/// Silences players and releases them once their files answer.
///
/// An entity is dropped on the UI thread, where dropping the engine waits for
/// its decoder threads; with a stalled disk they never return. The handle is
/// therefore kept until a probe shows the disk answers, while the player
/// is already silent and out of every view.
pub(crate) fn retire(players: Vec<Entity<Player>>, cx: &mut Context<Gallery>) {
    for player in players {
        player.update(cx, |player, cx| player.silence(cx));
        let path = player.read(cx).source().to_path_buf();

        cx.spawn(async move |_, cx| {
            let receiver = probe(path);
            let started = Instant::now();
            let mut reported = false;
            while !answered(&receiver) {
                if !reported && started.elapsed() >= SLOW_RELEASE {
                    reported = true;
                    tracing::warn!(
                        operation = "media_viewer",
                        "Disk is not answering; the video player is kept until it does"
                    );
                }

                cx.background_executor().timer(POLL).await;
            }

            if reported {
                tracing::info!(
                    operation = "media_viewer",
                    waited_ms = started.elapsed().as_millis() as u64,
                    "Disk answered; releasing the video player"
                );
            }
            drop(player);
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
