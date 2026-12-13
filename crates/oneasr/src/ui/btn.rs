use gpui_kit::ElementId;
use gpui_kit::component::button::{Button, ButtonVariants};

pub(crate) fn primary(id: impl Into<ElementId>) -> Button {
    Button::new(id).primary()
}

pub(crate) fn secondary(id: impl Into<ElementId>) -> Button {
    Button::new(id).secondary()
}

pub(crate) fn ghost(id: impl Into<ElementId>) -> Button {
    Button::new(id).ghost()
}

/// 停止按钮的方块图标（队列行 / 详情 / 匹配页共用同一份，不各抄一遍）。
pub(crate) const STOP_GLYPH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor"/></svg>"#;
