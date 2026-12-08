use std::time::Instant;

use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, px};
use nexa_appearance::{Role, paint};

use super::super::{ACCENT, TEXT, motion};

#[derive(IntoElement)]
pub(crate) struct Switch {
    pub(crate) active: bool,
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let target = if self.active { 1.0 } else { 0.0 };
        // Scoped by the enclosing toggle row's stable ID. Mount in the actual
        // initial state so enabled-by-default switches do not animate at startup.
        let transition = window.use_keyed_state("switch-motion", cx, |_, _| {
            motion::Transition::new(target, 150)
        });
        let now = Instant::now();
        transition.update(cx, |transition, _| transition.retarget(target, now));
        let (mut amount, moving) = transition.read(cx).sample(now);
        if !motion::enabled() {
            amount = target;
        } else if moving {
            window.request_animation_frame();
        }

        div()
            .relative()
            .w(px(30.0))
            .h(px(18.0))
            .flex_shrink_0()
            .border_1()
            .border_color(motion::mix_color(
                paint(Role::LineStrong),
                paint(ACCENT),
                amount,
            ))
            .rounded_full()
            .bg(motion::mix_color(
                paint(Role::SurfaceRaised),
                paint(Role::AccentFill),
                amount,
            ))
            .child(
                div()
                    .absolute()
                    .left(px(2.0 + 12.0 * amount))
                    .top(px(2.0))
                    .size(px(12.0))
                    .rounded_full()
                    .bg(motion::mix_color(
                        paint(TEXT),
                        paint(Role::OnAccent),
                        amount,
                    )),
            )
    }
}
