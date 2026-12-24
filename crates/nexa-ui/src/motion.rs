use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, App, Background, BoxShadow, Div, ElementId, Entity, Hsla,
    Interactivity, IntoElement, MouseButton, ParentElement, RenderOnce, Rgba, Stateful,
    StyleRefinement, Styled, Window, div, point, prelude::*, px,
};
use nexa_appearance::{Role, clear, paint, tint};

mod leaving;
mod segmented;

pub(super) use leaving::{DIALOG_OUT, Leaving, MENU_OUT, Trail, blocker, leaving_visible};
pub(super) use segmented::{Segmented, segmented};

/// Sliding indicators: `cubic-bezier(.4, 0, .2, 1)`.
pub(super) const SLIDE: Curve = [0.4, 0.0, 0.2, 1.0];
/// Surfaces that appear or leave: `cubic-bezier(.2, .8, .2, 1)`.
pub(super) const ENTER: Curve = [0.2, 0.8, 0.2, 1.0];
/// CSS `ease`.
const EASE: Curve = [0.25, 0.1, 0.25, 1.0];

/// Control points of a CSS `cubic-bezier`: x1, y1, x2, y2.
pub(super) type Curve = [f32; 4];

const DIM_MS: u64 = 150;
const WINDOW_MS: u64 = 180;
const MENU_MS: u64 = 140;
const MARK_MS: u64 = 120;
const LIFT_MS: u64 = 120;
const HOVER_MS: u64 = 140;
const PRESS_MS: u64 = 90;
/// Alpha of the shade laid over a pressed button.
const PRESS_SHADE: u8 = 0x2e;

pub(super) fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        };

        let mut enabled = 1_i32;
        // SAFETY: the OS writes one BOOL into this live, correctly sized local.
        let result = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&mut enabled as *mut i32).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };

        result.is_err() || enabled != 0
    })
}

/// CSS ease, the default curve of color and size transitions.
#[cfg(test)]
fn ease(progress: f32) -> f32 {
    bezier(EASE, progress)
}

/// A CSS `cubic-bezier`, including inversion of the x axis.
pub(super) fn bezier([x1, y1, x2, y2]: Curve, progress: f32) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    if progress == 0.0 || progress == 1.0 {
        return progress;
    }

    let curve = |t: f32, a: f32, b: f32| {
        3.0 * (1.0 - t).powi(2) * t * a + 3.0 * (1.0 - t) * t * t * b + t.powi(3)
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let middle = (low + high) * 0.5;
        if curve(middle, x1, x2) < progress {
            low = middle;
        } else {
            high = middle;
        }
    }

    curve((low + high) * 0.5, y1, y2)
}

pub(super) struct Transition {
    from: f32,
    target: f32,
    started: Instant,
    duration: Duration,
    curve: Curve,
}

impl Transition {
    pub(super) fn new(value: f32, milliseconds: u64) -> Self {
        Self {
            from: value,
            target: value,
            started: Instant::now(),
            duration: Duration::from_millis(milliseconds),
            curve: EASE,
        }
    }

    pub(super) fn with_curve(mut self, curve: Curve) -> Self {
        self.curve = curve;
        self
    }

    pub(super) fn sample(&self, now: Instant) -> (f32, bool) {
        let progress = (now.saturating_duration_since(self.started).as_secs_f32()
            / self.duration.as_secs_f32())
        .min(1.0);
        let moving = self.from != self.target && progress < 1.0;
        let value = if moving {
            self.from + (self.target - self.from) * bezier(self.curve, progress)
        } else {
            self.target
        };

        (value, moving)
    }

    /// The value to draw now: the target itself when Windows animations are
    /// turned off.
    pub(super) fn current(&self) -> f32 {
        if !enabled() {
            return self.target;
        }

        self.sample(Instant::now()).0
    }

    /// `current`, asking for another frame while the value is moving.
    pub(super) fn animate(&self, window: &mut Window) -> f32 {
        if enabled() && self.sample(Instant::now()).1 {
            window.request_animation_frame();
        }

        self.current()
    }

    pub(super) fn retarget(&mut self, target: f32, now: Instant) {
        if self.target == target {
            return;
        }

        self.from = self.sample(now).0;
        self.target = target;
        self.started = now;
    }
}

#[derive(Clone, Copy)]
pub(super) struct Surface {
    angle: f32,
    colors: [Rgba; 2],
}

impl Surface {
    pub(super) fn gradient(angle: f32, from: Rgba, to: Rgba) -> Self {
        Self {
            angle,
            colors: [from, to],
        }
    }

    fn blend(self, other: Self, amount: f32) -> Self {
        Self {
            angle: self.angle,
            colors: [
                mix_color(self.colors[0], other.colors[0], amount),
                mix_color(self.colors[1], other.colors[1], amount),
            ],
        }
    }

    /// The surface with `shade` laid over it at `amount` strength.
    fn shaded(self, shade: Rgba, amount: f32) -> Self {
        Self {
            angle: self.angle,
            colors: self.colors.map(|color| over(shade, amount, color)),
        }
    }

    fn background(self) -> Background {
        gpui::linear_gradient(
            self.angle,
            gpui::linear_color_stop(self.colors[0], 0.0),
            gpui::linear_color_stop(self.colors[1], 1.0),
        )
    }
}

impl From<Rgba> for Surface {
    fn from(color: Rgba) -> Self {
        Self::gradient(0.0, color, color)
    }
}

pub(super) fn mix_color(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    let alpha = from.a + (to.a - from.a) * amount;
    let channel = |a: f32, b: f32| {
        if alpha > 0.0 {
            (a * from.a * (1.0 - amount) + b * to.a * amount) / alpha
        } else {
            0.0
        }
    };

    Rgba {
        r: channel(from.r, to.r),
        g: channel(from.g, to.g),
        b: channel(from.b, to.b),
        a: alpha,
    }
}

/// Source-over composition of `shade`, its alpha scaled by `amount`, on `base`.
fn over(shade: Rgba, amount: f32, base: Rgba) -> Rgba {
    let top = shade.a * amount;
    let alpha = top + base.a * (1.0 - top);
    let channel = |upper: f32, lower: f32| {
        if alpha > 0.0 {
            (upper * top + lower * base.a * (1.0 - top)) / alpha
        } else {
            0.0
        }
    };

    Rgba {
        r: channel(shade.r, base.r),
        g: channel(shade.g, base.g),
        b: channel(shade.b, base.b),
        a: alpha,
    }
}

/// Plays `apply` once, when the element with `id` first appears.
fn appear<E: IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    milliseconds: u64,
    exit: f32,
    apply: impl Fn(E, f32) -> E + 'static,
) -> AnyElement {
    if !enabled() {
        return element.into_any_element();
    }
    // A leaving element is complete; `exit` alone drives it, wherever it is drawn.
    if exit > 0.0 {
        return apply(element, 1.0).into_any_element();
    }

    let animation = Animation::new(Duration::from_millis(milliseconds))
        .with_easing(|progress| bezier(ENTER, progress));

    element
        .with_animation(id, animation, apply)
        .into_any_element()
}

/// The dimming layer of a dialog fades in, and out as `exit` goes to one. The
/// element ids are the same both ways, so leaving does not replay the entrance.
pub(super) fn dim_in<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    exit: f32,
) -> AnyElement {
    appear(element, id, DIM_MS, exit, move |element, progress| {
        element.opacity(progress * (1.0 - exit))
    })
}

/// A dialog window rises into place and sinks a shorter way out.
pub(super) fn rise_in<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    exit: f32,
) -> AnyElement {
    appear(element, id, WINDOW_MS, exit, move |element, progress| {
        element
            .relative()
            .top(px(10.0 * (1.0 - progress) + 6.0 * exit))
    })
}

/// Menus and popovers fade in while moving a short way into place, and back.
pub(super) fn menu_in<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    exit: f32,
) -> AnyElement {
    appear(element, id, MENU_MS, exit, move |element, progress| {
        element
            .opacity(progress * (1.0 - exit))
            .mt(px(-4.0 * (1.0 - progress + exit)))
    })
}

/// A selection mark fades down onto its card.
pub(super) fn mark_in<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
) -> AnyElement {
    appear(element, id, MARK_MS, 0.0, |element, progress| {
        element.opacity(progress).mt(px(-3.0 * (1.0 - progress)))
    })
}

/// A block that rises 3 px while the pointer is over its resting place.
#[derive(IntoElement)]
pub(super) struct Lift {
    content: Div,
}

pub(super) fn lift(content: Div) -> Lift {
    Lift { content }
}

impl RenderOnce for Lift {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let motion = window.use_keyed_state("lift", cx, |_, _| Transition::new(0.0, LIFT_MS));
        let amount = motion.read(cx).animate(window);
        // Without animations the card stays where it is.
        let amount = if enabled() { amount } else { 0.0 };

        // The hover area stays put, so the pointer cannot flicker on the edge
        // that the content leaves behind.
        div()
            .id("lift")
            .size_full()
            .on_hover(move |hovered, _, cx| {
                motion.update(cx, |motion, cx| {
                    motion.retarget(if *hovered { 1.0 } else { 0.0 }, Instant::now());
                    cx.notify();
                });
            })
            .child(
                self.content
                    .relative()
                    .top(px(-3.0 * amount))
                    .when(amount > 0.0, |view| {
                        view.shadow(vec![BoxShadow {
                            color: tint(Role::Shadow, (128.0 * amount) as u8).into(),
                            offset: point(px(0.0), px(10.0 * amount)),
                            blur_radius: px(24.0),
                            spread_radius: px(0.0),
                            inset: false,
                        }])
                    }),
            )
    }
}

/// Hover and press progress of one button.
struct Interaction {
    hover: Transition,
    press: Transition,
}

fn set_press(motion: &Entity<Interaction>, target: f32, cx: &mut App) {
    motion.update(cx, |motion, cx| {
        if motion.press.target != target {
            motion.press.retarget(target, Instant::now());
            cx.notify();
        }
    });
}

/// A normal interactive Div with element-local, reversible color transitions.
#[derive(IntoElement)]
pub(super) struct MotionDiv {
    element: Stateful<Div>,
    id: ElementId,
    background: Surface,
    hover_background: Option<Surface>,
    hover_text: Option<Hsla>,
    hover_border: Option<Hsla>,
    keyboard_focus: bool,
    selected: bool,
    focus_ring: bool,
    quiet_focus: bool,
    focus_handle: Option<gpui::FocusHandle>,
}

pub(super) fn button(id: impl Into<ElementId>) -> MotionDiv {
    let id = id.into();
    MotionDiv {
        element: div().id(id.clone()),
        id,
        background: clear().into(),
        hover_background: None,
        hover_text: None,
        hover_border: None,
        keyboard_focus: false,
        selected: false,
        focus_ring: false,
        quiet_focus: false,
        focus_handle: None,
    }
}

impl MotionDiv {
    pub(super) fn with_focus(mut self, handle: &gpui::FocusHandle) -> Self {
        self.keyboard_focus = true;
        self.focus_handle = Some(handle.clone());
        self
    }

    pub(super) fn focus_ring(mut self) -> Self {
        self.focus_ring = true;
        self
    }

    /// Keeps the element focusable for the keyboard but draws no focus outline.
    pub(super) fn quiet_focus(mut self) -> Self {
        self.quiet_focus = true;
        self
    }

    pub(super) fn keyboard_focus(mut self, enabled: bool) -> Self {
        self.keyboard_focus = enabled;
        self
    }

    pub(super) fn bg(mut self, surface: impl Into<Surface>) -> Self {
        self.background = surface.into();
        self.element = self.element.bg(self.background.background());
        self
    }

    pub(super) fn hover_colors(
        mut self,
        background: Option<Surface>,
        text: Option<Hsla>,
        border: Option<Hsla>,
    ) -> Self {
        self.hover_background = background;
        self.hover_text = text;
        self.hover_border = border;
        self
    }
}

impl Styled for MotionDiv {
    fn style(&mut self) -> &mut StyleRefinement {
        self.element.style()
    }
}

impl ParentElement for MotionDiv {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.element.extend(elements);
    }
}

impl InteractiveElement for MotionDiv {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.element.interactivity()
    }
}

impl StatefulInteractiveElement for MotionDiv {}

impl gpui_component::Selectable for MotionDiv {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl gpui_component::menu::DropdownMenu for MotionDiv {}

impl RenderOnce for MotionDiv {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.keyboard_focus {
            let focus = self.focus_handle.clone().unwrap_or_else(|| {
                window
                    .use_keyed_state(self.id.clone(), cx, |_, cx| {
                        cx.focus_handle().tab_stop(true)
                    })
                    .read(cx)
                    .clone()
            });
            let ringed = self.focus_ring;
            let quiet = self.quiet_focus;
            self.element = self.element.track_focus(&focus).focus(move |style| {
                // Ringed buttons are outlined by the child below; the others
                // tint their border.
                if quiet || ringed {
                    return style;
                }

                style.border_color(paint(super::ACCENT))
            });
            if !quiet && ringed && focus.is_focused(window) {
                self.element = self.element.relative().child(
                    div()
                        .absolute()
                        .top(px(-5.))
                        .right(px(-5.))
                        .bottom(px(-5.))
                        .left(px(-5.))
                        .rounded(px(11.))
                        .border_2()
                        .border_color(paint(super::ACCENT)),
                );
            }
        }

        let motion = window.use_keyed_state(self.id.clone(), cx, |_, _| Interaction {
            hover: Transition::new(0.0, HOVER_MS),
            press: Transition::new(0.0, PRESS_MS),
        });
        let amount = motion.read(cx).hover.animate(window);
        let pressed = motion.read(cx).press.animate(window);

        if self.hover_background.is_some() || pressed > 0.0 {
            let mut surface = self.background;
            if let Some(target) = self.hover_background {
                surface = surface.blend(target, amount);
            }
            let shade = tint(Role::Shadow, PRESS_SHADE);
            self.element = self.element.bg(surface.shaded(shade, pressed).background());
        }
        if let Some(target) = self.hover_text {
            let from = self
                .element
                .style()
                .text
                .color
                .unwrap_or(window.text_style().color);
            self.element = self
                .element
                .text_color(mix_color(from.into(), target.into(), amount));
        }
        if let Some(target) = self.hover_border {
            let from = self
                .element
                .style()
                .border_color
                .unwrap_or(gpui::transparent_black());
            self.element = self
                .element
                .border_color(mix_color(from.into(), target.into(), amount));
        }

        let pressing = motion.clone();
        let releasing = motion.clone();
        let cancelling = motion.clone();

        self.element
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                set_press(&pressing, 1.0, cx)
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                set_press(&releasing, 0.0, cx)
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                set_press(&cancelling, 0.0, cx)
            })
            .on_hover(move |hovered, _, cx| {
                motion.update(cx, |motion, cx| {
                    let target = if *hovered { 1.0 } else { 0.0 };
                    motion.hover.retarget(target, Instant::now());
                    cx.notify();
                });
            })
    }
}

#[cfg(test)]
mod tests;
