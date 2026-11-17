//! 按钮只有五类，样式写在这一次，调用点只选类别。
//!
//! 规则（`docs/design/screens.md` §按钮）：**同一区域最多一个主按钮**。
//!
//! | 类 | 样子 | 用在哪 |
//! |---|---|---|
//! | [`primary`] | 实心青绿 | 这个区域的主行动：保存、全部开始、空态的「添加」 |
//! | [`secondary`] | 浅底 + 1px 边 | 主路径上的普通动作：选择目录、下载模型、设置输出 |
//! | [`ghost`] | 无底无边，悬停才出浅底 | 工具条、行内、图标动作 |
//! | [`danger`] | 实心红 | 真正不可撤销的破坏性动作 |
//! | [`link`] | 下划线文字 | **只**用于打开外部网页 / 邮件 |
//!
//! 调用点不再自己写 `bg` / `border_color` / `text_color`：那会让同一层级的两个
//! 按钮长得不一样，而且禁用态要各写一遍。禁用只需 `.disabled(true)`——外观由
//! 组件按变体统一给出；悬停与按下的色来自主题的 `tokens.button_*`。

use gpui_kit::ElementId;
use gpui_kit::component::button::{Button, ButtonVariants};

/// 区域的主行动。一个区域只该有一个。
///
/// 外观与 [`secondary`] 相同：**产品里没有实心填充的按钮**。主次靠位置（顶条
/// 最右、空态正中）与文案承担，不靠一块青绿底色——同一屏里两个实心块会互相
/// 抢注意力，也让人以为颜色是状态。
pub(crate) fn primary(id: impl Into<ElementId>) -> Button {
    Button::new(id).secondary()
}

/// 主路径上的普通动作：有边界，但不是这一屏的主角。
pub(crate) fn secondary(id: impl Into<ElementId>) -> Button {
    Button::new(id).secondary()
}

/// 工具条 / 行内 / 图标动作：无底无边，悬停才出浅底。
pub(crate) fn ghost(id: impl Into<ElementId>) -> Button {
    Button::new(id).ghost()
}

/// 真正不可撤销的破坏性动作。可撤销的删除用 [`ghost`] 加确认，不用它。
pub(crate) fn danger(id: impl Into<ElementId>) -> Button {
    Button::new(id).danger()
}
