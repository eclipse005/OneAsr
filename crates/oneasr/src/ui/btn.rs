use gpui_kit::ElementId;
use gpui_kit::component::button::{Button, ButtonVariants};

pub(crate) fn primary(id: impl Into<ElementId>) -> Button {
    Button::new(id).secondary()
}

pub(crate) fn secondary(id: impl Into<ElementId>) -> Button {
    Button::new(id).secondary()
}

pub(crate) fn ghost(id: impl Into<ElementId>) -> Button {
    Button::new(id).ghost()
}

pub(crate) fn danger(id: impl Into<ElementId>) -> Button {
    Button::new(id).danger()
}
