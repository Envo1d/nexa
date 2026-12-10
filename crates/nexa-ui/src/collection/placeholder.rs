//! Stable gradient fills for cards and rows shown while previews are hidden.

use std::path::Path;

use gpui::{Background, linear_color_stop, linear_gradient};
use nexa_appearance::{Role, paint};

/// Gradient pairs of the redesign mockup (`art` palette); the same on every theme.
const GRADIENTS: [(Role, Role); 6] = [
    (Role::Placeholder1From, Role::Placeholder1To),
    (Role::Placeholder2From, Role::Placeholder2To),
    (Role::Placeholder3From, Role::Placeholder3To),
    (Role::Placeholder4From, Role::Placeholder4To),
    (Role::Placeholder5From, Role::Placeholder5To),
    (Role::Placeholder6From, Role::Placeholder6To),
];

/// Index of the gradient for a file; FNV-1a keeps it identical across runs.
pub(super) fn gradient_index(path: &Path) -> usize {
    let hash = path
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });

    (hash % GRADIENTS.len() as u64) as usize
}

/// Linear gradient (160 degrees, like the mockup) picked by the file path.
pub(super) fn gradient(path: &Path) -> Background {
    let (from, to) = GRADIENTS[gradient_index(path)];

    linear_gradient(
        160.0,
        linear_color_stop(paint(from), 0.0),
        linear_color_stop(paint(to), 1.0),
    )
}
