use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::motion::{Transition, spring, transition};
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonRounded, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Selectable, Sizable, Size};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Element, ElementId, FocusHandle, GlobalElementId, Hitbox,
    Hsla, InspectorElementId, InteractiveElement, Interactivity, IntoElement, LayoutId,
    MouseButton, ParentElement, Pixels, RenderOnce, Rgba, SharedString, StyleRefinement, Styled,
    Window, px, transparent_black,
};

use crate::design::{ink, motion};

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnRole {
    Primary,
    Secondary,
    Ghost,
    Danger,
    DangerGhost,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Paint {
    bg: Hsla,
    border: Hsla,
    fg: Hsla,
}

pub(super) fn lerp_color(a: Hsla, b: Hsla, t: f32) -> Hsla {
    if t <= 0. || a == b {
        return a;
    }
    if t >= 1. {
        return b;
    }
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let mix = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: mix(a.a, b.a),
    }
    .into()
}

impl Paint {
    fn blend(self, other: Self, t: f32) -> Self {
        Self {
            bg: lerp_color(self.bg, other.bg, t),
            border: lerp_color(self.border, other.border, t),
            fg: lerp_color(self.fg, other.fg, t),
        }
    }
}

impl BtnRole {
    fn states(self, cx: &App) -> [Paint; 3] {
        let p = ink(cx);
        let t = &cx.theme().tokens;
        let clear = transparent_black();
        let solid = |bg| Paint {
            bg,
            border: clear,
            fg: p.on_accent,
        };
        let quiet = |bg, fg| Paint {
            bg,
            border: clear,
            fg,
        };
        match self {
            Self::Primary => [
                t.button_primary,
                t.button_primary_hover,
                t.button_primary_active,
            ]
            .map(|bg| solid(bg.into())),
            Self::Danger => [
                t.button_danger,
                t.button_danger_hover,
                t.button_danger_active,
            ]
            .map(|bg| Paint {
                fg: t.button_danger_foreground.into(),
                ..solid(bg.into())
            }),
            Self::Secondary => [
                Paint {
                    bg: p.raised,
                    border: p.border,
                    fg: p.fg,
                },
                Paint {
                    bg: p.hover,
                    border: p.border,
                    fg: p.fg,
                },
                Paint {
                    bg: p.accent_soft,
                    border: p.accent.alpha(0.45),
                    fg: p.accent_fg,
                },
            ],
            // Ghost 用状态层（前景/强调色的半透明叠底）而不是不透明 `p.hover` / `accent_soft`：
            // 行悬停与按钮悬停叠在同一底色上仍分层，按下/打开态叠在选中行 accent_soft 上也不会同色消失。
            // 静止与悬停底色同为 p.fg 只改 alpha，插值过程纯淡入无偏色。
            Self::Ghost => [
                quiet(p.fg.opacity(0.), p.fg),
                quiet(
                    p.fg.opacity(crate::design::tokens::state_layer::HOVER),
                    p.fg,
                ),
                quiet(
                    p.accent.opacity(crate::design::tokens::state_layer::ACTIVE),
                    p.accent_fg,
                ),
            ],
            Self::DangerGhost => [
                quiet(p.danger_soft.opacity(0.), p.danger),
                quiet(p.danger_soft, p.danger),
                quiet(lerp_color(p.danger_soft, p.danger, 0.17), p.danger),
            ],
        }
    }

    fn resolve_paint(
        self,
        style: &StyleRefinement,
        disabled: bool,
        selected_t: f32,
        hover: f32,
        press: f32,
        cx: &App,
    ) -> Paint {
        let [mut normal, mut over, mut active] = self.states(cx);
        // 调用方自定义的纯色静止底色作为 normal.bg，继续与 hover / active 平滑插值；
        // 渐变等非纯色背景保留原背景，不覆盖 normal.bg。
        if let Some(custom_bg) = style
            .background
            .as_ref()
            .and_then(|fill| fill.color())
            .and_then(|bg| bg.as_solid())
        {
            normal.bg = custom_bg;
        }
        if let Some(border) = style.border_color {
            normal.border = border;
            over.border = border;
            active.border = border;
        }
        if let Some(fg) = style.text.color {
            normal.fg = fg;
        }
        if disabled {
            let p = ink(cx);
            // 禁用只留弱化前景色：透明底 + 透明描边（border_1 几何不变、颜色透明），
            // 不再画一块带框灰底压过旁边的可用按钮或空态主 CTA。
            Paint {
                fg: p.muted,
                bg: transparent_black(),
                border: transparent_black(),
            }
        } else {
            normal
                .blend(over, hover)
                .blend(active, press.max(selected_t))
        }
    }
}

#[derive(Default)]
struct Interaction {
    hovered: Cell<bool>,
    pressed: Cell<bool>,
}

impl Interaction {
    fn sample(
        &self,
        id: ElementId,
        selected: bool,
        blocked: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> (f32, f32, f32) {
        if blocked {
            self.hovered.set(false);
            self.pressed.set(false);
        }
        let tokens = cx.theme().motion_tokens();
        let policy = Transition::new(if blocked {
            std::time::Duration::ZERO
        } else {
            tokens.duration_fast
        })
        .easing(tokens.easing_move.clone());
        let hover = transition(
            (id.clone(), "btn-hover"),
            f32::from(self.hovered.get()),
            policy.clone(),
            window,
            cx,
        );
        let control = motion::spring_control(cx);
        let press = spring(
            (id.clone(), "btn-press"),
            f32::from(self.pressed.get()),
            if blocked {
                control.with_travel(false)
            } else {
                control
            },
            window,
            cx,
        );
        let selected_t = transition(
            (id, "btn-selected"),
            f32::from(selected),
            policy,
            window,
            cx,
        );
        (hover, press, selected_t)
    }
}

#[cfg(test)]
type HoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App)>;

/// 保留原生按钮的焦点、键盘、辅助功能和菜单触发行为，只接管配色和位移。
#[derive(IntoElement)]
pub(crate) struct OneAsrButton {
    #[cfg(test)]
    probe: Option<Rc<Cell<(f32, f32)>>>,
    #[cfg(test)]
    paint_probe: Option<Rc<Cell<Paint>>>,
    #[cfg(test)]
    selected_probe: Option<Rc<Cell<f32>>>,
    pub(super) id: ElementId,
    pub(super) anchor_bounds: Option<Rc<Cell<Bounds<Pixels>>>>,
    inner: Button,
    role: BtnRole,
    disabled: bool,
    #[cfg(test)]
    loading: bool,
    custom: bool,
    #[cfg(test)]
    on_hover: Option<HoverHandler>,
}

fn button(id: impl Into<ElementId>, role: BtnRole) -> OneAsrButton {
    let id = id.into();
    OneAsrButton {
        #[cfg(test)]
        probe: None,
        #[cfg(test)]
        paint_probe: None,
        #[cfg(test)]
        selected_probe: None,
        anchor_bounds: None,
        id: id.clone(),
        inner: Button::new(id),
        role,
        disabled: false,
        #[cfg(test)]
        loading: false,
        custom: false,
        #[cfg(test)]
        on_hover: None,
    }
}

pub(crate) fn primary(id: impl Into<ElementId>) -> OneAsrButton {
    button(id, BtnRole::Primary)
}

/// 同一决策面只有一个主按钮。`owns` 为真时画主按钮，否则降为次按钮。
/// 标识、文案、提示和点击仍由调用方接上。
pub(crate) fn commit(id: impl Into<ElementId>, owns: bool) -> OneAsrButton {
    if owns { primary(id) } else { secondary(id) }
}
pub(crate) fn secondary(id: impl Into<ElementId>) -> OneAsrButton {
    button(id, BtnRole::Secondary)
}
pub(crate) fn ghost(id: impl Into<ElementId>) -> OneAsrButton {
    button(id, BtnRole::Ghost)
}
pub(crate) fn danger(id: impl Into<ElementId>) -> OneAsrButton {
    button(id, BtnRole::Danger)
}
pub(crate) fn danger_ghost(id: impl Into<ElementId>) -> OneAsrButton {
    button(id, BtnRole::DangerGhost)
}
pub(crate) fn icon(
    id: impl Into<ElementId>,
    icon: impl Into<Icon>,
    tip: impl Into<SharedString>,
) -> OneAsrButton {
    let tip = tip.into();
    ghost(id)
        .icon(icon)
        .accessibility_label(tip.clone())
        .tooltip(tip)
}
pub(crate) fn danger_icon(
    id: impl Into<ElementId>,
    icon: impl Into<Icon>,
    tip: impl Into<SharedString>,
) -> OneAsrButton {
    let tip = tip.into();
    danger_ghost(id)
        .icon(icon)
        .accessibility_label(tip.clone())
        .tooltip(tip)
}

impl Styled for OneAsrButton {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}
impl InteractiveElement for OneAsrButton {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}
impl ParentElement for OneAsrButton {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(children)
    }
}
impl Sizable for OneAsrButton {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.inner = self.inner.with_size(size);
        self
    }
}
impl Disableable for OneAsrButton {
    fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self.inner = self.inner.disabled(value);
        self
    }
}
impl Selectable for OneAsrButton {
    fn selected(mut self, value: bool) -> Self {
        self.inner = self.inner.selected(value);
        self
    }
    fn is_selected(&self) -> bool {
        self.inner.is_selected()
    }
    fn open(mut self, value: bool) -> Self {
        self.inner = self.inner.open(value);
        self
    }
    fn is_open(&self) -> bool {
        self.inner.is_open()
    }
}

macro_rules! delegate {
    ($name:ident($($arg:ident: $ty:ty)?)) => {
        pub(crate) fn $name(mut self, $($arg: $ty)?) -> Self {
            self.inner = self.inner.$name($($arg)?);
            self
        }
    };
}

impl OneAsrButton {
    delegate!(label(value: impl Into<SharedString>));
    delegate!(tooltip(value: impl Into<SharedString>));
    delegate!(accessibility_label(value: impl Into<SharedString>));
    delegate!(on_click(handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static));
    delegate!(compact());
    delegate!(rounded(value: impl Into<ButtonRounded>));
    delegate!(aria_expanded(value: bool));
    delegate!(toggled(value: bool));
    delegate!(track_focus(value: &FocusHandle));
    delegate!(role(value: gpui_kit::Role));
    pub(crate) fn icon(mut self, value: impl Into<Icon>) -> Self {
        self.inner = self.inner.icon(value.into());
        self
    }
    pub(crate) fn custom(mut self, value: ButtonCustomVariant) -> Self {
        self.custom = true;
        self.inner = self.inner.custom(value);
        self
    }
    pub(crate) fn secondary(mut self) -> Self {
        self.role = BtnRole::Secondary;
        self
    }
    pub(crate) fn ghost(mut self) -> Self {
        self.role = BtnRole::Ghost;
        self
    }
    pub(crate) fn danger(mut self) -> Self {
        self.role = BtnRole::Danger;
        self
    }
}

// 加载与悬停回调仅用于按钮交互测试。
#[cfg(test)]
impl OneAsrButton {
    pub(crate) fn loading(mut self, value: bool) -> Self {
        self.loading = value;
        self.inner = self.inner.loading(value);
        self
    }
    pub(crate) fn on_hover(
        mut self,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_hover = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for OneAsrButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let blocked = self.disabled;
        #[cfg(test)]
        let blocked = blocked || self.loading;
        let state = window
            .use_keyed_state(self.id.clone(), cx, |_, _| Rc::new(Interaction::default()))
            .read(cx)
            .clone();
        let selected = self.is_selected() || self.is_open();
        let (hover, press, selected_t) =
            state.sample(self.id.clone(), selected, blocked, window, cx);
        #[cfg(test)]
        if let Some(probe) = &self.probe {
            probe.set((hover, press));
        }
        #[cfg(test)]
        if let Some(probe) = &self.selected_probe {
            probe.set(selected_t);
        }
        let mut b = self.inner;
        if !self.custom {
            let non_solid_caller_bg = b
                .style()
                .background
                .as_ref()
                .is_some_and(|fill| fill.color().and_then(|bg| bg.as_solid()).is_none());
            let Paint { bg, border, fg } =
                self.role
                    .resolve_paint(b.style(), self.disabled, selected_t, hover, press, cx);
            #[cfg(test)]
            if let Some(probe) = &self.paint_probe {
                probe.set(Paint { bg, border, fg });
            }
            let outlined = self.role == BtnRole::Secondary;
            b = b
                .custom(
                    ButtonCustomVariant::new(cx)
                        // Custom 的悬停与按下边框均取 color；底色由实例和两个状态分别指定。
                        .color(if outlined { border } else { bg })
                        .foreground(fg)
                        .hover_foreground(fg)
                        .hover(bg)
                        .active(bg)
                        .shadow(false),
                )
                // 纯色背景统一用插值后的 bg 覆盖实例底色，否则 instance_style 会在
                // selected / disabled 语义样式里盖掉我们算出的背景。
                .when(!non_solid_caller_bg, |b| b.bg(bg))
                .border_color(border)
                .text_color(fg)
                .when(outlined, |b| b.border_1());
        }
        if blocked {
            return b.into_any_element();
        }
        if !cx.reduce_motion() && press > 0.001 {
            b = b.relative().top(px(press));
        }
        let down = state.clone();
        let up = state.clone();
        let outside = state.clone();
        let mut listener = Interactivity::default();
        listener.on_hover(move |value, w, _cx| {
            state.hovered.set(*value);
            #[cfg(test)]
            if let Some(handler) = &self.on_hover {
                handler(value, w, _cx)
            }
            w.refresh();
        });
        let inner = b
            .on_mouse_down(MouseButton::Left, move |_, w, _| {
                down.pressed.set(true);
                w.refresh();
            })
            .on_mouse_up(MouseButton::Left, move |_, w, _| {
                if up.pressed.replace(false) {
                    w.refresh();
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |_, w, _| {
                if outside.pressed.replace(false) {
                    w.refresh();
                }
            })
            .into_any_element();
        HoverSurface {
            anchor_bounds: self.anchor_bounds,
            id: ElementId::NamedChild(self.id.into(), "btn-pointer".into()),
            inner,
            listener,
        }
        .into_any_element()
    }
}

/// Kit 的托管提示独占按钮的 on_hover 槽。复用按钮布局和命中范围，
/// 让动效单独监听悬停；不添加布局节点，也不改变原按钮的辅助功能路径。
struct HoverSurface {
    anchor_bounds: Option<Rc<Cell<Bounds<Pixels>>>>,
    id: ElementId,
    inner: AnyElement,
    listener: Interactivity,
}

impl Element for HoverSurface {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.inner.request_layout(w, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) -> Option<Hitbox> {
        if let Some(anchor) = &self.anchor_bounds {
            anchor.set(bounds);
        }
        let hit = w.with_global_id(self.id.clone(), |id, w| {
            self.listener.prepaint(
                Some(id),
                None,
                bounds,
                bounds.size,
                w,
                cx,
                |_, _, hit, _, _| hit,
            )
        });
        self.inner.prepaint(w, cx);
        hit
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        hit: &mut Option<Hitbox>,
        w: &mut Window,
        cx: &mut App,
    ) {
        w.with_global_id(self.id.clone(), |id, w| {
            self.listener
                .paint(Some(id), None, bounds, hit.as_ref(), w, cx, |_, _, _| {})
        });
        self.inner.paint(w, cx);
    }
}

/// 停止按钮的方块图标（队列行 / 详情 / 匹配页共用同一份，不各抄一遍）。
pub(crate) const STOP_GLYPH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor"/></svg>"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::theme;
    use crate::ui::menu::DropdownMenuExt;
    use gpui_kit::base::test_support::find;
    use gpui_kit::component::{IconName, popover::Popover};
    use gpui_kit::{Context, Render, Role, TestAppContext, VisualTestContext, div, point, rgb};
    use std::time::Duration;

    #[test]
    fn lerp_color_interpolates_linearly_in_rgb() {
        let a: Hsla = rgb(0x808080).into();
        let b: Hsla = rgb(0x1060d0).into();
        assert_eq!(lerp_color(a, b, 0.), a);
        assert_eq!(lerp_color(a, b, 1.), b);
        let mid = Rgba::from(lerp_color(a, b, 0.5));
        let expected = rgb(0x4870a8);
        for (x, y) in [
            (mid.r, expected.r),
            (mid.g, expected.g),
            (mid.b, expected.b),
        ] {
            assert!((x - y).abs() < 0.00001, "{mid:?}");
        }
        assert_eq!(lerp_color(a.opacity(0.), b, 0.5).a, 0.5);
    }

    #[gpui_kit::test]
    fn all_button_roles_have_distinct_interaction_states_in_light_and_dark_themes(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            for theme in theme::ALL {
                theme::apply_by_id(theme.id, cx);
                let p = ink(cx);
                for role in [
                    BtnRole::Primary,
                    BtnRole::Danger,
                    BtnRole::Secondary,
                    BtnRole::Ghost,
                    BtnRole::DangerGhost,
                ] {
                    let [normal, hover, active] = role.states(cx);
                    assert_ne!(normal.bg, hover.bg, "{}", theme.id);
                    assert_ne!(hover.bg, active.bg, "{}", theme.id);
                    match role {
                        BtnRole::Secondary => {
                            assert!(normal.border.a > 0.);
                            assert_eq!(normal.border, p.border);
                        }
                        BtnRole::Ghost => {
                            use crate::design::tokens::state_layer;
                            assert_eq!(normal.bg.a, 0.);
                            assert_eq!(hover.bg, p.fg.opacity(state_layer::HOVER));
                            assert_eq!(active.bg, p.accent.opacity(state_layer::ACTIVE));
                            assert_eq!(active.fg, p.accent_fg);
                        }
                        BtnRole::DangerGhost => {
                            assert_eq!(normal.bg.a, 0.);
                            assert_eq!(normal.fg, p.danger, "静止时就要看得出是危险操作");
                            assert_eq!(hover.bg, p.danger_soft);
                            assert_eq!(hover.fg, p.danger);
                            let disabled = role.resolve_paint(
                                &StyleRefinement::default(),
                                true,
                                0.,
                                0.,
                                0.,
                                cx,
                            );
                            assert_eq!(disabled.fg, p.muted, "禁用仍是弱化色，不保持危险色");
                            assert_eq!(disabled.bg.a, 0.);
                        }
                        _ => assert!(active.bg.l < hover.bg.l),
                    }
                }
            }
        });
    }

    fn composite_over(top: Hsla, bottom: Rgba) -> Rgba {
        let top = Rgba::from(top);
        let a = top.a + bottom.a * (1. - top.a);
        assert!(a > 0.);
        Rgba {
            r: (top.r * top.a + bottom.r * bottom.a * (1. - top.a)) / a,
            g: (top.g * top.a + bottom.g * bottom.a * (1. - top.a)) / a,
            b: (top.b * top.a + bottom.b * bottom.a * (1. - top.a)) / a,
            a,
        }
    }

    fn rgba_contrast(a: Rgba, b: Rgba) -> f32 {
        fn lum(c: Rgba) -> f32 {
            let ch = |v: f32| {
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
        }
        let (la, lb) = (lum(a), lum(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    // 行容器与行内 Ghost 按钮的状态层必须在「静止 / 行悬停 / 选中 / raised」四种父底色上
    // 都保持单调分层，且按钮菜单打开后鼠标移进菜单（hover=0、open=1）也不能融进选中行底色。
    #[gpui_kit::test]
    fn nested_row_and_ghost_states_never_share_a_fill(cx: &mut TestAppContext) {
        use crate::design::tokens::state_layer;
        cx.update(gpui_kit::init);
        cx.update(theme::init);
        cx.update(|cx| {
            for theme in theme::ALL {
                theme::apply_by_id(theme.id, cx);
                let p = ink(cx);
                assert_eq!(
                    p.row_hover,
                    p.fg.opacity(state_layer::ROW_HOVER),
                    "{}: 行悬停 token 必须走半透明状态层",
                    theme.id
                );
                let surface = Rgba::from(p.surface);
                let row_hover = composite_over(p.row_hover, surface);
                let row_ratio = rgba_contrast(row_hover, surface);
                assert!(
                    (1.04..=1.18).contains(&row_ratio),
                    "{}: 行悬停对比 {row_ratio:.3}:1 超出轻反馈区间",
                    theme.id
                );
                if theme.mode.is_dark() {
                    assert!(
                        row_hover.r > surface.r,
                        "{}: 暗色行悬停应略亮于底色",
                        theme.id
                    );
                } else {
                    assert!(
                        row_hover.r < surface.r,
                        "{}: 亮色行悬停应略深于底色",
                        theme.id
                    );
                }

                let style = StyleRefinement::default();
                for (name, parent) in [
                    ("行静止", surface),
                    ("行悬停", row_hover),
                    ("行选中", Rgba::from(p.accent_soft)),
                    ("行 raised 底", Rgba::from(p.raised)),
                    ("菜单高亮胶囊底", Rgba::from(p.hover)),
                ] {
                    let hover_bg = composite_over(BtnRole::Ghost.states(cx)[1].bg, parent);
                    let hover_ratio = rgba_contrast(hover_bg, parent);
                    assert!(
                        hover_ratio >= 1.15,
                        "{} {name}: 按钮悬停底与行底撞色（{hover_ratio:.3}:1）",
                        theme.id
                    );
                    let open_paint = BtnRole::Ghost.resolve_paint(&style, false, 1., 0., 0., cx);
                    let open_bg = composite_over(open_paint.bg, parent);
                    let open_ratio = rgba_contrast(open_bg, parent);
                    assert!(
                        open_ratio >= 1.20,
                        "{} {name}: 菜单打开态底色与行底撞色（{open_ratio:.3}:1）",
                        theme.id
                    );
                    let fg_ratio = rgba_contrast(Rgba::from(open_paint.fg), open_bg);
                    assert!(
                        fg_ratio >= 4.5,
                        "{} {name}: 打开态图标对比 {fg_ratio:.2}:1 < 4.5",
                        theme.id
                    );
                }
            }
        });
    }

    #[gpui_kit::test]
    fn disabled_buttons_drop_fill_and_border_emphasis(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            let p = ink(cx);
            for role in [BtnRole::Primary, BtnRole::Secondary, BtnRole::Ghost] {
                let disabled =
                    role.resolve_paint(&StyleRefinement::default(), true, 0., 0., 0., cx);
                assert_eq!(disabled.fg, p.muted);
                assert_eq!(disabled.bg.a, 0., "禁用按钮不应再保留色块底色");
                assert_eq!(disabled.border.a, 0., "禁用次按钮不应再保留描边框");
            }
            // 可用次按钮仍有完整边框与底色，层级对比保留。
            let normal = BtnRole::Secondary.resolve_paint(
                &StyleRefinement::default(),
                false,
                0.,
                0.,
                0.,
                cx,
            );
            assert!(normal.border.a > 0. && normal.bg.a > 0.);
        });
    }

    #[derive(Default)]
    struct Harness {
        sample: Rc<Cell<(f32, f32)>>,
        clicks: Rc<Cell<usize>>,
        hovered: Rc<Cell<bool>>,
        disabled: bool,
        loading: bool,
    }
    impl Render for Harness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let clicks = self.clicks.clone();
            let hovered = self.hovered.clone();
            let mut b = secondary("probe")
                .label("Run")
                .accessibility_label("Start")
                .on_hover(move |v, _, _| hovered.set(*v))
                .disabled(self.disabled)
                .loading(self.loading)
                .on_click(move |_, _, _| clicks.set(clicks.get() + 1));
            b.probe = Some(self.sample.clone());
            div().size_full().p(px(20.)).child(b)
        }
    }

    #[gpui_kit::test]
    fn tactile_motion_lifecycle(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(theme::init);
        let fast = cx.update(|cx| {
            cx.set_reduce_motion(false);
            cx.theme().motion_tokens().duration_fast
        });
        let sample = Rc::new(Cell::new((0., 0.)));
        let hovered = Rc::new(Cell::new(false));
        let (view, cx) = cx.add_window_view(|_, _| Harness {
            hovered: hovered.clone(),
            sample: sample.clone(),
            ..Default::default()
        });
        let pos = point(px(30.), px(30.));
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|w, cx| {
                // 先执行上一次绘制排队的回调，只计本帧新提交的请求。
                w.simulate_next_frame(cx);
                w.refresh();
                w.draw(cx).clear(cx);
                w.simulate_next_frame(cx)
            })
        };
        assert_eq!(draw(cx), 0);
        cx.simulate_mouse_move(pos, None, Default::default());
        assert!(draw(cx) > 0);
        assert!(hovered.get());
        cx.executor().advance_clock(fast / 2);
        draw(cx);
        assert!(
            sample.get().0 > 0. && sample.get().0 < 1.,
            "{:?}",
            sample.get()
        );
        cx.executor().advance_clock(fast);
        assert_eq!(draw(cx), 0);
        assert_eq!(sample.get(), (1., 0.));
        cx.simulate_mouse_down(pos, MouseButton::Left, Default::default());
        draw(cx);
        cx.executor().advance_clock(fast / 2);
        draw(cx);
        assert!(sample.get().1 > 0.);
        let out = point(px(200.), px(200.));
        cx.simulate_mouse_move(out, Some(MouseButton::Left), Default::default());
        cx.simulate_mouse_up(out, MouseButton::Left, Default::default());
        draw(cx);
        cx.executor().advance_clock(Duration::from_secs(2));
        assert_eq!(draw(cx), 0);
        assert_eq!(sample.get(), (0., 0.));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.simulate_mouse_move(pos, None, Default::default());
        cx.simulate_mouse_down(pos, MouseButton::Left, Default::default());
        assert_eq!(draw(cx), 0);
        assert_eq!(sample.get(), (1., 1.));
        cx.update(|_, cx| {
            cx.set_reduce_motion(false);
            view.update(cx, |v, cx| {
                v.disabled = true;
                cx.notify()
            })
        });
        assert_eq!(draw(cx), 0);
        assert_eq!(sample.get(), (0., 0.));
    }

    #[gpui_kit::test]
    fn loading_clears_held_press_and_blocks_click(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| cx.set_reduce_motion(true));
        let sample = Rc::new(Cell::new((0., 0.)));
        let clicks = Rc::new(Cell::new(0));
        let (view, cx) = cx.add_window_view(|_, _| Harness {
            sample: sample.clone(),
            clicks: clicks.clone(),
            ..Default::default()
        });
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let pos = point(px(30.), px(30.));
        cx.simulate_mouse_move(pos, None, Default::default());
        cx.simulate_mouse_down(pos, MouseButton::Left, Default::default());
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
        assert_eq!(sample.get(), (1., 1.));
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.loading = true;
                cx.notify()
            });
            w.refresh();
            w.draw(cx).clear(cx);
        });
        assert_eq!(sample.get(), (0., 0.));
        cx.simulate_mouse_up(pos, MouseButton::Left, Default::default());
        cx.simulate_click(pos, Default::default());
        assert_eq!(clicks.get(), 0);
    }

    #[gpui_kit::test]
    fn native_button_semantics_and_click(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let clicks = Rc::new(Cell::new(0));
        let (view, cx) = cx.add_window_view(|_, _| Harness {
            clicks: clicks.clone(),
            ..Default::default()
        });
        for disabled in [false, true] {
            let b = cx.update(|w, cx| {
                view.update(cx, |v, cx| {
                    v.disabled = disabled;
                    cx.notify()
                });
                w.draw(cx).clear(cx);
                find(w, &[], &"probe".into()).unwrap()
            });
            assert_eq!(b.role(), Some(Role::Button));
            assert_eq!(b.label(), Some("Start"));
            assert_eq!(b.disabled().unwrap_or(false), disabled);
            cx.simulate_click(b.bounds().center(), Default::default());
            assert_eq!(clicks.get(), 1);
        }
    }

    struct Trigger(bool, Rc<Cell<bool>>);
    impl Render for Trigger {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let opened = self.1.clone();
            let trigger = icon("trigger", IconName::Ellipsis, "More");
            if self.0 {
                trigger
                    .dropdown_menu(move |menu, _, _| {
                        opened.set(true);
                        menu
                    })
                    .into_any_element()
            } else {
                Popover::new("popup")
                    .trigger(trigger)
                    .content(|_, _, _| div())
                    .on_open_change(move |v, _, _| opened.set(*v))
                    .into_any_element()
            }
        }
    }
    #[gpui_kit::test]
    fn native_popover_and_dropdown_triggers(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        for dropdown in [false, true] {
            let opened = Rc::new(Cell::new(false));
            let (_, cx) = cx.add_window_view(|_, _| Trigger(dropdown, opened.clone()));
            let b = cx.update(|w, cx| {
                w.draw(cx).clear(cx);
                find(w, &[], &"trigger".into()).unwrap()
            });
            assert_eq!(b.label(), Some("More"));
            assert_eq!(b.description(), Some("More"));
            assert_eq!(b.bounds().size.width, b.bounds().size.height);
            cx.simulate_click(b.bounds().center(), Default::default());
            cx.run_until_parked();
            assert!(opened.get(), "dropdown={dropdown}");
        }
    }

    #[gpui_kit::test]
    fn caller_color_overrides_are_preserved_in_resolved_paint(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(theme::init);
        let custom_fg: Hsla = rgb(0x336699).into();
        let custom_border: Hsla = rgb(0x4488aa).into();
        let mut style = StyleRefinement::default();
        style.text.color = Some(custom_fg);
        style.border_color = Some(custom_border);
        cx.update(|cx| {
            let rest = BtnRole::Ghost.resolve_paint(&style, false, 0., 0., 0., cx);
            assert_eq!(rest.fg, custom_fg);
            assert_eq!(rest.border, custom_border);
            let hovered = BtnRole::Ghost.resolve_paint(&style, false, 0., 1., 0., cx);
            assert_eq!(hovered.fg, ink(cx).fg);
            assert_eq!(hovered.border, custom_border);
        });
    }

    #[gpui_kit::test]
    fn caller_solid_bg_blends_states_and_disabled_stays_transparent(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(theme::init);
        let custom_bg: Hsla = rgb(0x203040).into();
        let style = StyleRefinement {
            background: Some(custom_bg.into()),
            ..StyleRefinement::default()
        };
        cx.update(|cx| {
            let role = BtnRole::Secondary;
            let [normal, over, active] = role.states(cx);
            let rest = role.resolve_paint(&style, false, 0., 0., 0., cx);
            assert_eq!(rest.bg, custom_bg, "静止底色应取调用方纯色背景");
            let mid = role.resolve_paint(&style, false, 0., 0.5, 0., cx);
            assert_eq!(mid.bg, lerp_color(custom_bg, over.bg, 0.5));
            assert_ne!(mid.bg, custom_bg);
            assert_ne!(mid.bg, over.bg);
            let hovered = role.resolve_paint(&style, false, 0., 1., 0., cx);
            assert_eq!(hovered.bg, over.bg);
            let pressed = role.resolve_paint(&style, false, 0., 1., 1., cx);
            assert_eq!(pressed.bg, active.bg);
            let selecting = role.resolve_paint(&style, false, 0.5, 0., 0., cx);
            assert_eq!(selecting.bg, lerp_color(custom_bg, active.bg, 0.5));
            let selected = role.resolve_paint(&style, false, 1., 0., 0., cx);
            assert_eq!(selected, active);
            let disabled = role.resolve_paint(&style, true, 1., 1., 1., cx);
            assert_eq!(disabled.bg, transparent_black());
            assert_eq!(disabled.border, transparent_black());
            assert_eq!(disabled.fg, ink(cx).muted);

            let gradient_style = StyleRefinement {
                background: Some(
                    gpui_kit::linear_gradient(
                        45.,
                        gpui_kit::linear_color_stop(custom_bg, 0.),
                        gpui_kit::linear_color_stop(custom_bg.opacity(0.5), 1.),
                    )
                    .into(),
                ),
                ..StyleRefinement::default()
            };
            let gradient_rest = role.resolve_paint(&gradient_style, false, 0., 0., 0., cx);
            assert_eq!(
                gradient_rest.bg, normal.bg,
                "非纯色背景不应被当成纯色覆盖 normal.bg"
            );
        });
    }

    struct CustomBgView {
        bg: Hsla,
        disabled: bool,
        paint: Rc<Cell<Paint>>,
        hover_sample: Rc<Cell<(f32, f32)>>,
    }
    impl Render for CustomBgView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let mut b = secondary("custom-bg-btn")
                .label("Custom")
                .accessibility_label("Custom bg")
                .bg(self.bg)
                .disabled(self.disabled);
            b.probe = Some(self.hover_sample.clone());
            b.paint_probe = Some(self.paint.clone());
            div().size_full().p(px(20.)).child(b)
        }
    }

    #[gpui_kit::test]
    fn caller_bg_button_keeps_hover_press_and_disabled_paint(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(theme::init);
        let fast = cx.update(|cx| {
            cx.set_reduce_motion(false);
            cx.theme().motion_tokens().duration_fast
        });
        let custom_bg: Hsla = rgb(0x334455).into();
        let paint = Rc::new(Cell::new(Paint::default()));
        let hover_sample = Rc::new(Cell::new((0., 0.)));
        let (view, cx) = cx.add_window_view(|_, _| CustomBgView {
            bg: custom_bg,
            disabled: false,
            paint: paint.clone(),
            hover_sample: hover_sample.clone(),
        });
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|w, cx| {
                w.simulate_next_frame(cx);
                w.refresh();
                w.draw(cx).clear(cx);
                w.simulate_next_frame(cx)
            })
        };
        let center = cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            find(w, &[], &"custom-bg-btn".into())
                .unwrap()
                .bounds()
                .center()
        });
        assert_eq!(draw(cx), 0);
        assert_eq!(paint.get().bg, custom_bg);

        cx.simulate_mouse_move(center, None, Default::default());
        assert!(draw(cx) > 0);
        cx.executor().advance_clock(fast / 2);
        draw(cx);
        let hover = hover_sample.get().0;
        assert!(hover > 0. && hover < 1., "hover={hover}");
        let over_bg = cx.update(|_, cx| BtnRole::Secondary.states(cx)[1].bg);
        assert_eq!(paint.get().bg, lerp_color(custom_bg, over_bg, hover));
        assert_ne!(paint.get().bg, custom_bg);

        cx.executor().advance_clock(Duration::from_secs(1));
        assert_eq!(draw(cx), 0);
        assert_eq!(paint.get().bg, over_bg);

        cx.simulate_mouse_down(center, MouseButton::Left, Default::default());
        draw(cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        draw(cx);
        assert!(hover_sample.get().1 > 0.5, "{:?}", hover_sample.get());
        assert_ne!(paint.get().bg, over_bg);

        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.disabled = true;
                cx.notify()
            });
        });
        assert_eq!(draw(cx), 0);
        assert_eq!(paint.get().bg, transparent_black());
        assert_eq!(paint.get().border, transparent_black());
        cx.update(|_, cx| assert_eq!(paint.get().fg, ink(cx).muted));
    }

    struct SelectedView {
        selected: bool,
        selected_t: Rc<Cell<f32>>,
        paint: Rc<Cell<Paint>>,
    }
    impl Render for SelectedView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let mut b = secondary("sel-btn").label("Sel").selected(self.selected);
            b.paint_probe = Some(self.paint.clone());
            b.selected_probe = Some(self.selected_t.clone());
            div().size_full().p(px(20.)).child(b)
        }
    }

    #[gpui_kit::test]
    fn selected_state_transitions_smoothly_and_respects_reduce_motion(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(theme::init);
        let fast = cx.update(|cx| {
            cx.set_reduce_motion(false);
            cx.theme().motion_tokens().duration_fast
        });
        let selected_t = Rc::new(Cell::new(0.));
        let paint = Rc::new(Cell::new(Paint::default()));
        let (view, cx) = cx.add_window_view(|_, _| SelectedView {
            selected: false,
            selected_t: selected_t.clone(),
            paint: paint.clone(),
        });
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|w, cx| {
                w.simulate_next_frame(cx);
                w.refresh();
                w.draw(cx).clear(cx);
                w.simulate_next_frame(cx)
            })
        };
        assert_eq!(draw(cx), 0);
        let [normal, _, active] = cx.update(|_, cx| BtnRole::Secondary.states(cx));
        assert_eq!(selected_t.get(), 0.);
        assert_eq!(paint.get().bg, normal.bg);

        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.selected = true;
                cx.notify()
            });
        });
        assert!(draw(cx) > 0);
        cx.executor().advance_clock(fast / 2);
        draw(cx);
        let mid = selected_t.get();
        assert!(mid > 0. && mid < 1., "selected_t={mid}");
        assert_eq!(paint.get().bg, lerp_color(normal.bg, active.bg, mid));

        cx.executor().advance_clock(Duration::from_secs(1));
        assert_eq!(draw(cx), 0, "选中过渡落定后不应继续请求帧");
        assert_eq!(selected_t.get(), 1.);
        assert_eq!(paint.get(), active);

        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.selected = false;
                cx.notify()
            });
        });
        assert!(draw(cx) > 0);
        cx.executor().advance_clock(fast / 2);
        draw(cx);
        let mid = selected_t.get();
        assert!(mid > 0. && mid < 1., "unselect selected_t={mid}");
        cx.executor().advance_clock(Duration::from_secs(1));
        assert_eq!(draw(cx), 0);
        assert_eq!(selected_t.get(), 0.);
        assert_eq!(paint.get(), normal);

        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.selected = true;
                cx.notify()
            });
        });
        assert_eq!(draw(cx), 0);
        assert_eq!(selected_t.get(), 1.);
        assert_eq!(paint.get(), active);
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.selected = false;
                cx.notify()
            });
        });
        assert_eq!(draw(cx), 0);
        assert_eq!(selected_t.get(), 0.);
        assert_eq!(paint.get(), normal);
    }
}
