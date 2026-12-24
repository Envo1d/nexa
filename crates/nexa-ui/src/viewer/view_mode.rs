//! What a view choice means: how it maps to the engine's view mode, which
//! controls it offers and how pointer input on a VR picture is read.
//!
//! cadence does the picture work; nothing here touches the player.

use cadence_gpui::cadence::{Camera, Eye, Projection, StereoLayout, ViewMode};
use gpui::{Pixels, Point, point};
use nexa_platform::config::{ViewCamera, ViewChoice, ViewKind};

/// A top-bottom frame narrower than this (width / height) holds two pictures
/// of full height; a wider one holds two squeezed to half height.
const FULL_TOP_BOTTOM_BELOW: f64 = 1.2;
/// A press that travels no further than this is still a click.
const CLICK_SLOP: f32 = 4.0;
/// One press of a zoom button, in degrees of the field of view.
pub(super) const FOV_STEP: f32 = 10.0;
/// One notch of the wheel multiplies the field of view by this.
pub(super) const WHEEL_ZOOM: f32 = 1.1;
/// The angle a fisheye VR 180 lens covers, in degrees.
const FISHEYE_FOV: f32 = 180.0;

/// The engine view for a choice. `aspect` is the shape of the whole frame as
/// shown, which tells the two kinds of top-bottom files apart.
pub(super) fn engine_view(choice: ViewChoice, aspect: Option<f64>, camera: Camera) -> ViewMode {
    let (projection, layout) = match choice.kind {
        ViewKind::Flat => (Projection::Flat, StereoLayout::Mono),
        ViewKind::Sbs => (Projection::Flat, StereoLayout::HalfSideBySide),
        ViewKind::FullSbs => (Projection::Flat, StereoLayout::SideBySide),
        ViewKind::TopBottom => (Projection::Flat, top_bottom(aspect)),
        ViewKind::Vr180 => (Projection::HalfEquirectangular, StereoLayout::SideBySide),
        ViewKind::Fisheye => (
            Projection::Fisheye { fov: FISHEYE_FOV },
            StereoLayout::SideBySide,
        ),
        ViewKind::Vr360 => (Projection::Equirectangular, StereoLayout::Mono),
        ViewKind::Vr360TopBottom => (Projection::Equirectangular, StereoLayout::TopBottom),
        ViewKind::Vr360Sbs => (Projection::Equirectangular, StereoLayout::SideBySide),
    };
    let eye = if choice.right_eye && has_eye(choice.kind) {
        Eye::Right
    } else {
        Eye::Left
    };

    ViewMode {
        eye,
        camera,
        ..ViewMode::new(projection, layout)
    }
}

fn top_bottom(aspect: Option<f64>) -> StereoLayout {
    let full_height = aspect.is_some_and(|aspect| aspect < FULL_TOP_BOTTOM_BELOW);

    if full_height {
        StereoLayout::TopBottom
    } else {
        StereoLayout::HalfTopBottom
    }
}

/// What to keep of a camera; `None` when it is where every file starts.
pub(super) fn saved_camera(camera: Camera) -> Option<ViewCamera> {
    let start = Camera::default();
    let untouched =
        camera.yaw == start.yaw && camera.pitch == start.pitch && camera.fov == start.fov;

    (!untouched).then_some(ViewCamera {
        yaw: camera.yaw,
        pitch: camera.pitch,
        fov: camera.fov,
    })
}

/// The camera a file opens with.
pub(super) fn starting_camera(saved: Option<ViewCamera>) -> Camera {
    let start = Camera::default();

    saved.map_or(start, |saved| Camera {
        yaw: saved.yaw,
        pitch: saved.pitch,
        fov: saved.fov,
        ..start
    })
}

/// Whether the choice looks into the picture through a camera.
pub(super) fn is_vr(kind: ViewKind) -> bool {
    matches!(
        kind,
        ViewKind::Vr180
            | ViewKind::Fisheye
            | ViewKind::Vr360
            | ViewKind::Vr360TopBottom
            | ViewKind::Vr360Sbs
    )
}

/// Whether the frame holds a picture per eye to choose from.
pub(super) fn has_eye(kind: ViewKind) -> bool {
    !matches!(kind, ViewKind::Flat | ViewKind::Vr360)
}

/// Whether part of the view is past the edge of a half-sphere picture, where
/// there is nothing to show. `aspect` is the shape of the view.
pub(super) fn shows_past_edge(view: ViewMode, aspect: f32) -> bool {
    let Some(rays) = view.rays(aspect) else {
        return false;
    };
    let steps = [-1.0_f32, 0.0, 1.0];

    steps
        .iter()
        .any(|x| steps.iter().any(|y| rays.source(*x, *y).is_none()))
}

/// The field of view at `ratio` of the zoom track, from its bottom (widest)
/// to its top (closest).
pub(super) fn fov_at(ratio: f32) -> f32 {
    Camera::MAX_FOV - ratio.clamp(0.0, 1.0) * (Camera::MAX_FOV - Camera::MIN_FOV)
}

/// Where `fov` sits on the zoom track; the inverse of [`fov_at`].
pub(super) fn fov_ratio(fov: f32) -> f32 {
    ((Camera::MAX_FOV - fov) / (Camera::MAX_FOV - Camera::MIN_FOV)).clamp(0.0, 1.0)
}

/// A press on a VR picture, which turns the camera once it travels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct VrDrag {
    origin: Point<Pixels>,
    last: Point<Pixels>,
    moved: bool,
}

impl VrDrag {
    pub(super) fn new(position: Point<Pixels>) -> Self {
        Self {
            origin: position,
            last: position,
            moved: false,
        }
    }

    /// The movement to apply to the camera, or `None` while the press could
    /// still be a click.
    pub(super) fn advance(&mut self, position: Point<Pixels>) -> Option<Point<Pixels>> {
        let travelled_x = f32::from(position.x - self.origin.x);
        let travelled_y = f32::from(position.y - self.origin.y);
        let beyond_slop = travelled_x.hypot(travelled_y) > CLICK_SLOP;

        if !self.moved && !beyond_slop {
            return None;
        }

        // The first step includes the distance spent inside the slop.
        let delta = point(position.x - self.last.x, position.y - self.last.y);
        self.moved = true;
        self.last = position;

        Some(delta)
    }

    /// Whether the press turned the camera and so is not a click.
    pub(super) fn moved(self) -> bool {
        self.moved
    }
}
