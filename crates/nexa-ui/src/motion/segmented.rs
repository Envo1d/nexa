//! A segmented choice whose thumb slides and resizes to the selected option.

use std::time::Instant;

use gpui::{
    App, Div, ElementId, IntoElement, ParentElement, RenderOnce, StyleRefinement, Styled, Window,
    div, prelude::*, px,
};
use nexa_appearance::{Role, paint};

use super::{MotionDiv, SLIDE, Transition};

/// Padding of the track around its options.
const TRACK_PADDING: f32 = 3.0;
const SLIDE_MS: u64 = 200;

/// Offset and width of every option, measured inside the track, and the thumb.
#[derive(Default)]
struct Slide {
    options: Vec<(f32, f32)>,
    thumb: Option<(Transition, Transition)>,
}

#[derive(IntoElement)]
pub(crate) struct Segmented {
    id: ElementId,
    track: Div,
    options: Vec<MotionDiv>,
    selected: Option<usize>,
}

/// `track` styles the frame; the options must not paint their own selection.
pub(crate) fn segmented(
    id: impl Into<ElementId>,
    track: Div,
    selected: Option<usize>,
    options: impl IntoIterator<Item = MotionDiv>,
) -> Segmented {
    Segmented {
        id: id.into(),
        track,
        options: options.into_iter().collect(),
        selected,
    }
}

impl Styled for Segmented {
    fn style(&mut self) -> &mut StyleRefinement {
        self.track.style()
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id, cx, |_, _| Slide::default());
        let target = self
            .selected
            .and_then(|index| state.read(cx).options.get(index).copied());

        if let Some((left, width)) = target {
            state.update(cx, |slide, _| {
                let now = Instant::now();
                let (x, w) = slide.thumb.get_or_insert_with(|| {
                    (
                        Transition::new(left, SLIDE_MS).with_curve(SLIDE),
                        Transition::new(width, SLIDE_MS).with_curve(SLIDE),
                    )
                });
                x.retarget(left, now);
                w.retarget(width, now);
            });
        }

        let place = match (&state.read(cx).thumb, target) {
            (Some((x, w)), Some(_)) => Some((x.animate(window), w.animate(window))),
            _ => None,
        };
        // Always present, so the measured children keep their positions.
        let thumb = div()
            .absolute()
            .top(px(TRACK_PADDING))
            .bottom(px(TRACK_PADDING))
            .rounded(px(6.0))
            .when_some(place, |view, (left, width)| {
                view.left(px(left)).w(px(width)).bg(paint(Role::AccentSoft))
            });

        self.track
            .relative()
            .flex()
            .p(px(TRACK_PADDING))
            .on_children_prepainted(move |bounds, window, cx| {
                // The thumb is the first child.
                let Some(first) = bounds.get(1) else {
                    return;
                };
                let options: Vec<(f32, f32)> = bounds[1..]
                    .iter()
                    .map(|option| {
                        let offset = f32::from(option.origin.x - first.origin.x);

                        (offset + TRACK_PADDING, f32::from(option.size.width))
                    })
                    .collect();
                if state.read(cx).options != options {
                    state.update(cx, |slide, _| slide.options = options);
                    window.request_animation_frame();
                }
            })
            .child(thumb)
            .children(self.options)
    }
}
