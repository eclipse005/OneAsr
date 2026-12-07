use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::OneAsrApp;
use crate::design::tokens::{fs, layout, radius, size, space};
use crate::design::{Ink, ink, motion};
use crate::i18n::{L, t};

pub mod btn;
pub mod chrome;
pub mod guide;
mod guide_models;
pub mod history;
pub mod hotwords;
pub(crate) mod lang_picker;
pub mod manual;
pub mod models;
pub mod queue;
pub(crate) mod segmented;
pub mod settings;
pub(crate) mod setup;
pub mod stats;
pub mod timing;
pub mod transcript;

/// `gpui_kit::component::progress::Progress::value` 的取值范围是 `0.0..=100.0`
///（百分比，不是 `0.0..=1.0`）。所有下载进度条统一经这里换算，防止再写错量纲。
pub(crate) fn progress_percent(pct: u32) -> f32 {
    pct.min(100) as f32
}

/// 整页滚动容器：滚条紧贴窗口右缘（永远不压卡片），内容区居中在
/// `layout::SHELL_PAGE_MAX` 并保留左右页边距；紧凑档右侧至少留足
/// `size::SCROLLBAR_GUTTER`（16 px），保证任何宽度下滑块与卡片零重叠。
pub(crate) fn page_scroll(
    id: impl Into<ElementId>,
    handle: &ScrollHandle,
    width: layout::Width,
    content: impl IntoElement,
) -> AnyElement {
    let gutter = width.gutter();
    let right_gutter = gutter.max(size::SCROLLBAR_GUTTER);
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id(id.into())
                .test_support()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .track_scroll(handle)
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .max_w(px(layout::SHELL_PAGE_MAX))
                        .self_center()
                        .pl(px(gutter))
                        .pr(px(right_gutter))
                        .pb(px(gutter))
                        .flex()
                        .flex_col()
                        .child(content),
                ),
        )
        .child(Scrollbar::vertical(handle))
        .into_any_element()
}

/// 消费一次后仍是菜单/浮层触发器的 Button：末尾带一枚静态的下拉提示。
///
/// 这些触发器原本长得像状态徽章。箭头尺寸、颜色固定，悬停/展开只改组件自己的
/// 颜色，不改内边距或尺寸（见 `docs/lessons.md` §1）。
pub(crate) fn dropdown_button(ink: &Ink, button: Button) -> Button {
    button.child(
        Icon::new(IconName::ChevronDown)
            .size(px(12.0))
            .text_color(ink.faint),
    )
}

/// 菜单项动作：`PopupMenuItem` 不可 `Clone`，所以同一份内容要让「…」按钮与
/// 右键菜单各自现搭条目时，动作只能存成这种可共享的回调。
///
/// 两个入口共用一份 spec（文案 / 图标 / 禁用态 / 结果都在 spec 里），是
/// 「同一个动词在每个入口都一致」在结构上的保证，而不是靠人记住两处同步改。
pub(crate) type MenuHandler = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// 空状态的**内容**：图标 / 标题 / 说明 / 主操作，居中一列。
///
/// 只画内容，不画边框与底色：队列的拖放区要换成虚线框，其余页面用
/// [`empty_state`] 的白底卡。标题带 `title_id`，测试与读屏都靠它定位。
pub(crate) fn empty_content(
    ink: &Ink,
    title_id: &'static str,
    icon: IconName,
    title: &str,
    hint: &str,
    actions: AnyElement,
) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S3))
        .child(
            Icon::new(icon)
                .with_size(gpui_kit::component::Size::Large)
                .text_color(ink.faint),
        )
        .child(
            div()
                .id(ElementId::Name(title_id.into()))
                .test_support()
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(600.0))
                .text_color(ink.fg)
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .text_color(ink.muted)
                .child(hint.to_owned()),
        )
        .child(actions)
}

/// 空状态卡：中性描边 + 白底，宽屏下封在 560 px，**不是**拖放区就不用虚线。
///
/// 各页原来各写一份：有的铺满整页（1920 px 下一条空状态横穿 1108 px），
/// 有的用 `ink.hover` 当整块底色，还有的把虚线框带到了不该拖放的屏幕上。
pub(crate) fn empty_card(
    ink: &Ink,
    title_id: &'static str,
    icon: IconName,
    title: &str,
    hint: &str,
    actions: AnyElement,
) -> Div {
    div()
        .w_full()
        .max_w(px(560.0))
        .p(px(space::S6))
        .rounded(px(radius::CARD))
        .border_1()
        .border_color(ink.border)
        .bg(ink.surface)
        .child(empty_content(ink, title_id, icon, title, hint, actions))
}

/// 把空状态卡放在剩余空间正中（页面级空状态都用它，别各写一份居中容器）。
pub(crate) fn empty_state(
    ink: &Ink,
    title_id: &'static str,
    icon: IconName,
    title: &str,
    hint: &str,
    actions: AnyElement,
) -> Div {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(space::S4))
        .child(empty_card(ink, title_id, icon, title, hint, actions))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Queue,
    Transcript,
    Hotwords,
    Stats,
    History,
    Models,
    Settings,
    Guide,
}

impl Screen {
    #[allow(dead_code)]
    pub const ALL: [Screen; 8] = [
        Screen::Queue,
        Screen::Transcript,
        Screen::Hotwords,
        Screen::Stats,
        Screen::History,
        Screen::Models,
        Screen::Settings,
        Screen::Guide,
    ];

    pub fn nav_label(self) -> &'static str {
        match self {
            Screen::Queue => t(L::NAV_QUEUE),
            Screen::Transcript => t(L::NAV_TRANSCRIPT),
            Screen::Hotwords => t(L::NAV_HOTWORDS),
            Screen::Stats => t(L::NAV_STATS),
            Screen::History => t(L::NAV_HISTORY),
            Screen::Models => t(L::NAV_MODELS),
            Screen::Settings => t(L::NAV_SETTINGS),
            Screen::Guide => t(L::NAV_GUIDE),
        }
    }

    /// 与界面语言无关的导航身份，避免切语言时重建选中态与动画。
    pub fn nav_id(self) -> &'static str {
        match self {
            Screen::Queue => "queue",
            Screen::Transcript => "transcript",
            Screen::Hotwords => "hotwords",
            Screen::Stats => "stats",
            Screen::History => "history",
            Screen::Models => "models",
            Screen::Settings => "settings",
            Screen::Guide => "guide",
        }
    }

    /// 所有页面共用一条对齐脊线：标题、工具条与内容卡片的左/右边缘在任意
    /// 视口宽度下都不随切页跳动。正文另用自己的 `max_w` 控阅读行长。
    pub fn page_max(self) -> f32 {
        #[cfg(test)]
        debug_assert!(Self::ALL.contains(&self));
        layout::SHELL_PAGE_MAX
    }
}

pub fn init(cx: &mut App) {
    crate::design::theme::init(cx);
}

impl OneAsrApp {
    /// 渲染时采样进度补间：目标变了就从当前显示值重新起步，
    /// 只有还在补间时才请求下一帧，避免空闲时空转。
    fn update_progress_tween(&mut self, window: &Window, cx: &App) {
        use crate::design::motion::Tween;
        let current_task = self.running_task_id().map(str::to_owned);
        if current_task != self.progress_task_id {
            // 切换到另一条任务时直接丢弃旧补间，防止从上一条的 95% 倒退回新任务的 0%
            // （TLA+ `HistoryMotionLifecycle::InvNoBackwardsProgressOnNewJob`）。
            self.progress_tween = None;
            self.progress_target = None;
            self.progress_task_id = current_task;
        }
        let target = self.progress_fraction();
        if target != self.progress_target {
            let now = cx.background_executor().now();
            if let Some(tween) = self.progress_tween.as_mut() {
                if let Some(target) = target {
                    tween.retarget(target, now);
                } else {
                    self.progress_tween = None;
                }
            } else if let Some(target) = target {
                self.progress_tween = Some(Tween::new(target, now));
            }
            self.progress_target = target;
        }
        let now = cx.background_executor().now();
        if let Some(tween) = self.progress_tween.as_ref()
            && tween.is_running(now)
        {
            window.request_animation_frame();
        }
    }
}

impl Render for OneAsrApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_progress_tween(window, cx);
        let ink = ink(cx);

        // 首启向导：保留共享 TitleBar，仅内容区替换成全页 Setup。
        if self.setup.is_some() {
            return div()
                .id("oneasr-root")
                .relative()
                .track_focus(&self.focus)
                .size_full()
                .flex()
                .flex_col()
                .bg(ink.bg)
                .text_color(ink.fg)
                .child(chrome::titlebar(cx))
                .child(setup::render(self, window, cx))
                .into_any_element();
        }

        div()
            .id("oneasr-root")
            .relative()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &crate::DismissOverlays, window, cx| {
                this.dismiss_overlays(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::SelectPrevRow, _, cx| this.select_prev_row(cx)),
            )
            .on_action(
                cx.listener(|this, _: &crate::SelectNextRow, _, cx| this.select_next_row(cx)),
            )
            .on_action(
                cx.listener(|this, _: &crate::StartSelectedRow, _, cx| this.start_selected_row(cx)),
            )
            .on_action(
                cx.listener(|this, _: &crate::DeleteSelectedRow, _, cx| {
                    this.delete_selected_row(cx)
                }),
            )
            .on_action(cx.listener(|this, _: &crate::AddMedia, _, cx| this.pick_files(cx)))
            .on_action(cx.listener(|this, _: &crate::StartAllRows, _, cx| this.start_all(cx)))
            .on_action(cx.listener(|this, _: &crate::SaveDirty, _, cx| this.save_shortcut(cx)))
            .on_action(cx.listener(|this, _: &crate::UndoLast, _, cx| this.undo_last(cx)))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.modifiers.control
                    && !k.modifiers.shift
                    && !k.modifiers.alt
                    && k.key.eq_ignore_ascii_case("s")
                {
                    this.save_shortcut(cx);
                    cx.stop_propagation();
                    return;
                }

                if k.key.eq_ignore_ascii_case("escape") {
                    this.dismiss_overlays(window, cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(ink.bg)
            .text_color(ink.fg)
            .can_drop(|drag, _, _| drag.is::<ExternalPaths>())
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_paths(paths.paths().to_vec(), cx);
                this.external_drag_over = false;
            }))
            .on_drag_move::<ExternalPaths>(cx.listener(
                |this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                    let inside = ev.bounds.contains(&ev.event.position);
                    if this.external_drag_over != inside {
                        this.external_drag_over = inside;
                        cx.notify();
                    }
                },
            ))
            .on_file_drop_exit(cx.listener(|this, _: &FileDropEvent, _, cx| {
                if this.external_drag_over {
                    this.external_drag_over = false;
                    cx.notify();
                }
            }))
            .group("oneasr-drop-target")
            .child(chrome::titlebar(cx))
            .child(
                div()
                    .id("canvas-wrap")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .child(chrome::sidebar(self, window, cx))
                    .child(self.canvas(window, cx)),
            )
            .child(chrome::status_bar(window, self, cx))
            .child(drop_overlay(&ink, self.external_drag_over))
            .into_any_element()
    }
}

/// 拖放提示层：绝对定位，拖入时只改颜色与透明度，不给根节点加边框
/// （那会把整个界面内缩 2px）。可见性由 `external_drag_over` 驱动，
/// `on_file_drop_exit` 负责拖离窗口后清掉高亮。
fn drop_overlay(ink: &Ink, external_drag_over: bool) -> AnyElement {
    let label = t(L::DROP_TO_ADD);
    let overlay = div()
        .id("drop-overlay")
        .test_support()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .opacity(if external_drag_over { 1.0 } else { 0.0 })
        .child(
            div()
                .border_2()
                .border_dashed()
                .border_color(ink.accent)
                .bg(ink.accent_soft)
                .rounded(px(radius::CARD))
                .px(px(space::S6))
                .py(px(space::S5))
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight(600.0))
                .text_color(ink.accent_fg)
                .child(
                    div()
                        .id("drop-overlay-label")
                        .test_support()
                        .aria_label(label)
                        .child(label),
                ),
        );
    if external_drag_over {
        overlay
            .with_animation(
                ElementId::Name("drop-overlay-fade".into()),
                crate::design::motion::enter(crate::design::motion::DUR_MICRO),
                |this, p| this.opacity(p),
            )
            .into_any_element()
    } else {
        overlay.into_any_element()
    }
}

impl OneAsrApp {
    fn canvas(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = layout::Width::from_px(f32::from(window.viewport_size().width));
        let gutter = width.gutter();
        let page_max = self.screen.page_max();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .id("canvas")
            .role(Role::Group)
            .aria_label(self.screen.nav_label())
            .accessibility_id("canvas")
            .child(self.header(cx, gutter, page_max, width))
            .child({
                let content: AnyElement = match self.screen {
                    Screen::Queue => div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .track_focus(&self.queue_focus)
                        .key_context("Queue")
                        .child(queue::render(self, window, cx))
                        .into_any_element(),
                    Screen::Transcript => transcript::render(self, window, cx),
                    Screen::Settings => settings::render(self, window, cx),
                    Screen::Hotwords => hotwords::render(self, window, cx),
                    Screen::Stats => stats::render(self, window, cx),
                    Screen::History => self.history_view().clone().into_any_element(),
                    Screen::Models => models::render(self, window, cx),
                    Screen::Guide => guide::render(self, window, cx),
                };

                // 整页滚动与全幅队列自己管边距，让竖向滚动条贴到窗口最右缘、永不压住卡片；
                // 其余固定高度的卡内分栏页由壳统一居中并套页边距。
                let full_bleed = matches!(
                    self.screen,
                    Screen::Queue
                        | Screen::Stats
                        | Screen::Models
                        | Screen::Settings
                        | Screen::Guide
                );
                let content = if full_bleed {
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .child(content)
                        .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .max_w(px(page_max))
                        .self_center()
                        .px(px(gutter))
                        .pb(px(gutter))
                        .flex()
                        .flex_col()
                        .child(content)
                        .into_any_element()
                };

                // 切屏只做一次 5px 落位 + 淡入；`relative().top` 不进入 Taffy 布局流，
                // 静止（p = 1）与关动效时 top 为 0，既不改几何也不占空闲帧。
                // 动画包在 Div 上，AnyElement 没有 Styled 接口。
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .with_animation(
                        ElementId::Name(format!("screen-enter-{}", self.screen.nav_id()).into()),
                        motion::enter(motion::DUR_MICRO),
                        |this, p| {
                            this.opacity(0.65 + 0.35 * p)
                                .relative()
                                .top(px((1.0 - p) * 5.0))
                        },
                    )
                    .child(content)
                    .into_any_element()
            })
    }

    /// 全局唯一页头：标题、上下文与动作在同一条水平脊线上。
    ///
    /// 紧凑视口保留 16 px（`fs::CARD_TITLE`）页面标题，并把简短上下文并排在同一基线，
    /// 既消除无标题左上空白，又维持单行页头高度与标题栏下缘的对称留白。
    fn header(
        &self,
        cx: &mut Context<Self>,
        gutter: f32,
        page_max: f32,
        width: layout::Width,
    ) -> impl IntoElement {
        let ink = ink(cx);
        let compact = matches!(width, layout::Width::Compact);
        let transcript_has_task =
            self.screen == Screen::Transcript && self.selected_task().is_some();
        let context: Option<AnyElement> = match self.screen {
            Screen::Transcript if transcript_has_task => Some(transcript::context(self, cx)),
            Screen::Transcript => None,
            Screen::Hotwords => Some(hotwords::context(self, cx).into_any_element()),
            Screen::Stats => Some(stats::context(self, cx)),
            Screen::Guide => Some(guide::context(self, cx).into_any_element()),
            Screen::Queue | Screen::History | Screen::Models | Screen::Settings => None,
        };
        let actions = match self.screen {
            Screen::Queue => queue::actions(self, cx).into_any_element(),
            Screen::Transcript if !width.is_wide() => {
                transcript::actions(self, width, cx).into_any_element()
            }
            Screen::Transcript => div().into_any_element(),
            Screen::Settings => settings::actions(self, cx),
            Screen::Hotwords => hotwords::actions(self, cx).into_any_element(),
            Screen::Models => models::actions(self, cx),
            Screen::History => history::actions(self, cx).into_any_element(),
            Screen::Guide => guide::actions(self, cx).into_any_element(),
            _ => div().into_any_element(),
        };

        let left: AnyElement = if transcript_has_task {
            // 文稿选中任务后，上下文自带返回/翻页/标题/统计，本身已是完整的一行；
            // 再套一层「标题+上下文」竖列会把它压窄，把右侧动作挤出去。
            context.unwrap_or_else(|| div().into_any_element())
        } else if compact {
            div()
                .flex()
                .items_baseline()
                .min_w_0()
                .when(context.is_some(), |this| this.gap(px(space::S2)))
                .child(
                    div()
                        .id("page-title")
                        .test_support()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_size(px(fs::CARD_TITLE))
                        .font_weight(FontWeight(650.0))
                        .text_color(ink.fg)
                        .child(self.screen.nav_label()),
                )
                .children(context)
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .when(context.is_some(), |this| this.gap(px(2.0)))
                .child(
                    div()
                        .id("page-title")
                        .test_support()
                        .text_size(px(fs::SECTION))
                        .font_weight(FontWeight(650.0))
                        .text_color(ink.fg)
                        .child(self.screen.nav_label()),
                )
                .children(context)
                .into_any_element()
        };

        // 统计页与模型页的正文是贴着工具条滚的；分隔线画在容器内的
        // 水平组上，和内卡边缘对齐，不越过 gutter。
        let row: Div = div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S4))
            .pt(px(if compact { space::S3 } else { space::S4 }))
            .pb(px(space::S3))
            .when(
                matches!(self.screen, Screen::Stats | Screen::Models),
                |this| this.border_b_1().border_color(ink.border),
            )
            .child(left)
            .child(actions);
        div()
            .w_full()
            .max_w(px(page_max))
            .self_center()
            .px(px(gutter))
            .child(row.id("page-title-row").test_support())
            .id("context-bar")
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use super::{Screen, progress_percent};

    #[test]
    fn progress_percent_matches_gpui_kit_hundred_scale() {
        assert_eq!(progress_percent(0), 0.0);
        assert_eq!(progress_percent(59), 59.0);
        assert_eq!(progress_percent(97), 97.0);
        assert_eq!(progress_percent(100), 100.0);
        assert_eq!(progress_percent(140), 100.0, "超过 100 时封顶在 100");
    }

    #[test]
    fn navigation_ids_are_unique_and_language_independent() {
        let mut ids = std::collections::HashSet::new();
        for screen in Screen::ALL {
            assert!(
                screen
                    .nav_id()
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            );
            assert!(
                ids.insert(screen.nav_id()),
                "重复导航 ID: {}",
                screen.nav_id()
            );
        }
    }
}
