//! Keeps the UI thread away from a stalled disk (ADR-191).
//!
//! cadence never waits for a stalled disk when a player is dropped, but the
//! drop still joins decoder threads (milliseconds), so players are taken out
//! of their view and released on a thread of their own. Opening waits for the
//! disk unless [`IO_TIMEOUT`] is set, which every open here does.

use std::time::Duration;

use cadence_gpui::cadence::{Player as Engine, PlayerConfig};
use gpui::{Context, Entity};

use super::Player;
use crate::Gallery;

/// How long the disk may take to answer while a video opens or plays, with
/// room for a sleeping hard disk to spin up.
pub(super) const IO_TIMEOUT: Duration = Duration::from_secs(15);

/// How long opening a video may take before the viewer says the disk is slow.
pub(super) const SLOW_OPEN: Duration = Duration::from_secs(4);

/// The engine configuration of every video opened by the viewer.
pub(super) fn config() -> PlayerConfig {
    PlayerConfig {
        io_timeout: Some(IO_TIMEOUT),
        ..PlayerConfig::default()
    }
}

/// Drops an engine on a thread of its own.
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

/// Silences players, takes their engines out and releases them off the UI
/// thread.
pub(crate) fn retire(players: Vec<Entity<Player>>, cx: &mut Context<Gallery>) {
    for player in players {
        if let Some(engine) = player.update(cx, |player, cx| player.take_engine(cx)) {
            discard(engine);
        }
    }
}
