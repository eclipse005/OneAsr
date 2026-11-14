//! 需要用户明确回答一次的破坏性动作。
//!
//! 这里只放**数据**，怎么画在 `ui/confirm.rs`，怎么执行在 `app` 的
//! `confirm_primary` / `confirm_secondary`。退出守卫、美化文稿、删除热词组
//! 共用同一条路径：有遮罩、有取消、按钮语义由动作自己决定。

/// 一次确认要做什么。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ConfirmKind {
    /// 退出应用；`running` 表示还有任务会被停掉。
    Quit { running: bool },
    /// 对某条任务的文稿做「美化」。
    Polish { task: String },
    /// 删除一个热词组。
    DeleteHotword { group: String },
    /// 系统页的「恢复默认」。
    ResetSettings,
}

#[derive(Clone, Debug)]
pub(crate) struct Confirm {
    pub(crate) kind: ConfirmKind,
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) primary: String,
    /// 第二个动作（退出时的「放弃并退出」）；没有就只显示取消 + 主按钮。
    pub(crate) secondary: Option<String>,
    pub(crate) cancel: String,
    pub(crate) primary_danger: bool,
    pub(crate) secondary_danger: bool,
}
