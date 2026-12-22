//! Programmatic input values that subscribers hear about.

use gpui::{Context, SharedString, Window};
use gpui_component::input::{InputEvent, InputState};

/// `gpui-component` 1.x assigns values silently, while the screens keep their
/// search drafts, suggestion lists and filtered lists in step with the field
/// through [`InputEvent::Change`].
pub(crate) trait ReportedValue {
    /// Replaces the value and reports it like an edit.
    fn set_value_reported(
        &mut self,
        value: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<InputState>,
    );
}

impl ReportedValue for InputState {
    fn set_value_reported(
        &mut self,
        value: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<InputState>,
    ) {
        self.set_value(value.into(), window, cx);
        cx.emit(InputEvent::Change);
    }
}
