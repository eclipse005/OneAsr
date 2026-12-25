use std::path::PathBuf;

use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use crate::app::{OneAsrApp, pin_test_data_root};

pub(crate) fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3000..=0x303F | 0x4E00..=0x9FFF | 0xFF00..=0xFFEF)
}

pub(crate) fn pin_data_root() -> PathBuf {
    pin_test_data_root()
}

pub(crate) fn start_external_file_drag(
    cx: &mut TestAppContext,
    window: gpui_kit::AnyWindowHandle,
    at: gpui_kit::Point<gpui_kit::Pixels>,
) {
    use gpui_kit::InputEvent as _;
    let paths = gpui_kit::ExternalPaths(vec![std::path::PathBuf::from("drag.wav")].into());
    cx.update_window(window, move |_, window, cx| {
        window.draw(cx).clear(cx);
        window.dispatch_event(
            gpui_kit::FileDropEvent::Entered {
                position: at,
                paths,
            }
            .to_platform_input(),
            cx,
        );
    })
    .expect("dispatch external file drag");
}

pub(crate) fn overlay_label(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
) -> Option<String> {
    use gpui_kit::test::TestWindowExt as _;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.find("drop-overlay-label").label().map(str::to_owned)
    })
    .expect("read drop overlay label")
}

pub(crate) fn app_bounds(
    window: &mut gpui_kit::Window,
    id: &'static str,
) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    use gpui_kit::test::TestWindowExt as _;
    let scoped = window.within("oneasr-root");
    scoped.find(id).bounds()
}

pub(crate) fn fresh_app(cx: &mut TestAppContext) -> gpui_kit::Entity<OneAsrApp> {
    pin_data_root();
    cx.update(gpui_kit::init);
    cx.update(|cx| cx.new(|cx| OneAsrApp::new(cx, Vec::new())))
}

/// Drain a finished gpui Task after `cx.run_until_parked()`.
/// Same pattern as gpui-kit 0.13's own test fixtures.
pub(crate) fn ready<T: 'static>(task: gpui_kit::Task<T>) -> T {
    use std::future::Future as _;
    let mut task = std::pin::pin!(task);
    match task
        .as_mut()
        .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
    {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => {
            panic!("task not finished; call cx.run_until_parked() first")
        }
    }
}

/// gpui-kit 0.13: `open_window` returns a Task and wraps the builder result
/// in `base::Root` itself — return `OneAsrApp`, not another Root.
pub(crate) fn open_app_window(
    cx: &mut TestAppContext,
    app: &gpui_kit::Entity<OneAsrApp>,
    options: gpui_kit::WindowOptions,
) -> gpui_kit::AnyWindowHandle {
    let app = app.clone();
    let opening = cx.update(move |cx| gpui_kit::open_window(options, cx, move |_window, _cx| app));
    cx.run_until_parked();
    ready(opening).expect("open test window").0
}

pub(crate) fn open_sized_window(
    cx: &mut TestAppContext,
    app: &gpui_kit::Entity<OneAsrApp>,
    width: f32,
    height: f32,
) -> gpui_kit::AnyWindowHandle {
    open_app_window(
        cx,
        app,
        gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds {
                origin: Default::default(),
                size: gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)),
            })),
            focus: false,
            show: false,
            ..Default::default()
        },
    )
}

pub(crate) fn clear_rows(cx: &mut TestAppContext, app: &gpui_kit::Entity<OneAsrApp>) {
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.clear_queue_for_test();
        });
    });
}

pub(crate) fn pin_row_controls_settings(
    cx: &mut TestAppContext,
    app: &gpui_kit::Entity<OneAsrApp>,
) {
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.language = "zh".to_owned();
                s.subtitle_length_preset = "standard".to_owned();
                s.select_asr_model(oneasr_core::ModelId::Qwen3Asr06B);
            });
        });
    });
}

pub(crate) fn click_menu_label(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App, label: &str) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};
    let bounds = window.within("popup-menu").find_by_label(label).bounds();
    let at = point(bounds.origin.x + px(8.0), bounds.origin.y + px(8.0));
    window.pointer_move(at, None, cx);
    window.pointer_down(at, MouseButton::Left, cx);
    window.pointer_up(at, MouseButton::Left, cx);
}

pub(crate) fn right_click_at(
    window: &mut gpui_kit::Window,
    id: impl Into<gpui_kit::ElementId>,
    offset: gpui_kit::Point<gpui_kit::Pixels>,
    cx: &mut gpui_kit::App,
) {
    use gpui_kit::MouseButton;
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    let bounds = window.within("oneasr-root").find(id).bounds();
    let at = bounds.origin + offset;
    window.pointer_move(at, None, cx);
    window.pointer_down(at, MouseButton::Right, cx);
    window.pointer_up(at, MouseButton::Right, cx);
}

pub(crate) fn create_stub_ready_model_dir(
    root: &std::path::Path,
    id: oneasr_core::ModelId,
) -> PathBuf {
    oneasr_core::model::testing::install_catalog_dir(id, root)
}

pub(crate) fn assert_settings_cards_inside_the_border(window: &mut gpui_kit::Window) {
    use gpui_kit::test::TestWindowExt as _;

    let right_of = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| {
        f32::from(bounds.origin.x) + f32::from(bounds.size.width)
    };
    let scroll = window.find("settings-scroll").bounds();
    for id in [
        "settings-block-general",
        "settings-block-engine",
        "settings-block-output",
        "settings-block-system",
        "settings-block-shortcuts",
    ] {
        let card = window.find(id).bounds();
        assert!(
            f32::from(card.origin.x) >= f32::from(scroll.origin.x) - 0.5
                && right_of(card) <= right_of(scroll) + 0.5,
            "{id} 自己越过了滚动区边界：{card:?} / {scroll:?}"
        );
        if id == "settings-block-shortcuts" {
            // 宽屏下快捷键卡横跨整行、内部拆成双列；断言单列本身仍不超过 880 px。
            let col = window.find("sc-group-Playback").bounds();
            assert!(
                f32::from(col.size.width) <= 880.5,
                "{id} 内部单栏宽度 {} 超过 880 px",
                col.size.width
            );
        } else {
            assert!(
                f32::from(card.size.width) <= 880.5,
                "{id} 单栏宽度 {} 超过 880 px",
                card.size.width
            );
        }
        let card_left = f32::from(card.origin.x);
        let card_right = right_of(card);
        for element in window.within(id).elements() {
            let bounds = element.bounds();
            assert!(
                f32::from(bounds.origin.x) >= card_left - 0.5
                    && right_of(bounds) <= card_right + 0.5,
                "{id} 里的控件越过卡片边界：{:?} at {bounds:?}",
                element.path()
            );
        }
    }

    let feedback = window.find("settings-feedback").bounds();
    assert!(
        f32::from(feedback.size.width) <= 260.0,
        "「打开 issue 页」必须贴合文案，不能拉伸成整列：{feedback:?}"
    );

    let github = window.find("update-github");
    assert_eq!(
        github.label(),
        Some(crate::i18n::t(crate::i18n::L::S_REPO_PAGE)),
        "GitHub 图标按钮要有可达名称说明去向"
    );
    assert!(
        f32::from(github.bounds().size.width) <= 40.0,
        "GitHub 图标按钮只能是图标宽：{:?}",
        github.bounds()
    );
    let homepage = window.find("update-homepage");
    assert_eq!(
        homepage.label(),
        Some(crate::i18n::t(crate::i18n::L::S_HOMEPAGE)),
        "官网图标按钮要有可达名称说明去向"
    );
    assert!(
        f32::from(homepage.bounds().size.width) <= 40.0,
        "官网图标按钮只能是图标宽：{:?}",
        homepage.bounds()
    );

    let reset = window.find("settings-reset").bounds();
    let gap = f32::from(reset.origin.y)
        - (f32::from(feedback.origin.y) + f32::from(feedback.size.height));
    assert!(
        gap <= 30.0,
        "反馈行下面多了内容（说明文字又回来了？）：与下一行相距 {gap} px"
    );
}
