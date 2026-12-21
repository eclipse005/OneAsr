use std::path::PathBuf;

use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;

#[gpui_kit::test]
fn history_search_filters_and_blank_query_is_not_active(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_history_query_for_test("", cx);
        });
        let view = history.read(cx);
        assert!(!view.state().search_active(), "空查询不该算搜索中");
        let all = view.state().filtered().len();
        assert_eq!(all, view.state().entries().len(), "空查询应返回全部条目");

        app.update(cx, |app, cx| {
            app.set_history_query_for_test("zzz-no-such-entry-zzz", cx);
        });
        let view = history.read(cx);
        assert!(view.state().search_active(), "有查询时必须算搜索中");
        assert!(view.state().filtered().is_empty(), "无匹配时应过滤为空");

        app.update(cx, |app, cx| {
            app.set_history_query_for_test("", cx);
        });
        let view = history.read(cx);
        assert!(!view.state().search_active());
        assert_eq!(view.state().filtered().len(), all);
    });
}

#[gpui_kit::test]
fn history_view_renders_and_routes_events_without_reentrancy(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

    let entry = crate::history::HistoryEntry {
        id: "phase3-sample".into(),
        created_at: "2026-11-25 12:00:00".into(),
        day: "2026-11-25".into(),
        name: "测试访谈".into(),
        stem: "测试访谈".into(),
        source: PathBuf::from("phase3-sample.wav"),
        language: "zh".into(),
        media_sec: 12.0,
        process_sec: 2.0,
        formats: ["srt".to_owned()].into_iter().collect(),
        dir: pin_data_root().join("history").join("phase3-sample"),
        has_timeline: false,
        preset: "standard".into(),
        script: String::new(),
        beautify: false,
        has_transcript: false,
        alignment: false,
        asr_model: "0.6b".into(),
        aligner_model: "ultra".into(),
        size_bytes: 512,
        stages: Vec::new(),
    };

    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.screen = crate::ui::Screen::History;
            app.ensure_history_search(window, cx);
            cx.notify();
        });
        history.update(cx, |view, cx| {
            view.push_entry(entry, cx);
            view.on_toggle_row_checked("phase3-sample", true, cx);
        });
        app.update(cx, |app, cx| {
            app.begin_history_export(cx);
        });
    })
    .expect("render and open export");
    cx.run_until_parked();

    cx.update(|cx| {
        assert!(
            history.read(cx).state().export().is_some(),
            "勾选含 srt 的条目后应打开导出弹层"
        );
        assert!(
            history.read(cx).state().checked().contains("phase3-sample"),
            "行勾选回调应更新选中集合"
        );
    });

    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.set_history_query_for_test("访谈", cx);
            app.dismiss_overlays(window, cx);
        });
        history.update(cx, |view, cx| {
            view.on_clear_search(window, cx);
            view.on_go_queue(cx);
        });
    })
    .expect("dismiss and emit child events");
    cx.run_until_parked();

    cx.update(|cx| {
        let app_ref = app.read(cx);
        let hist_ref = history.read(cx);
        assert!(hist_ref.state().export().is_none(), "Esc 应关闭导出弹层");
        assert!(
            !hist_ref.state().search_active(),
            "清空搜索后应恢复非搜索态"
        );
        assert_eq!(
            app_ref.screen,
            crate::ui::Screen::Queue,
            "HistoryEvent::GoToQueue 应切回队列页"
        );
    });
}

#[gpui_kit::test]
fn history_row_menu_targets_the_row_it_was_opened_on(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    let entry = |id: &str| crate::history::HistoryEntry {
        id: id.to_owned(),
        created_at: "2026-11-25 12:00:00".to_owned(),
        day: "2026-11-25".to_owned(),
        name: format!("{id}.wav"),
        stem: id.to_owned(),
        source: PathBuf::from(format!("{id}.wav")),
        language: "zh".to_owned(),
        media_sec: 12.0,
        process_sec: 2.0,
        formats: ["srt".to_owned()].into_iter().collect(),
        dir: dir.join("history").join(id),
        has_timeline: false,
        preset: "standard".to_owned(),
        script: String::new(),
        beautify: false,
        has_transcript: false,
        alignment: false,
        asr_model: "0.6b".to_owned(),
        aligner_model: "ultra".to_owned(),
        size_bytes: 512,
        stages: Vec::new(),
    };
    let (first, second) = ("menu-target-a", "menu-target-b");
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            view.push_entry(entry(first), cx);
            view.push_entry(entry(second), cx);
            view.on_toggle_row_checked(first, true, cx);
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.right_click(format!("hist-row-{second}"), cx);
    })
    .expect("right click the second history row");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_some(),
            "历史行右键应开菜单"
        );
        for label in [
            t(L::HISTORY_EDIT),
            t(L::HISTORY_EXPORT_ONE),
            t(L::TASK_OPEN_OUTPUT_DIR),
            t(L::S_COPY_PATH),
            t(L::HISTORY_DELETE),
        ] {
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(label)
                    .is_some(),
                "历史行菜单里缺少 {label}"
            );
        }
        click_menu_label(window, cx, t(L::HISTORY_EXPORT_ONE));
    })
    .expect("click export this one");
    cx.run_until_parked();

    cx.update(|cx| {
        let view = history.read(cx);
        let export = view.state().export().expect("导出浮层应打开");
        assert_eq!(
            export.ids,
            vec![second.to_owned()],
            "导出必须只作用于右键那一行"
        );
        assert!(
            view.state().checked().contains(first),
            "右键不能改动勾选集合"
        );
        assert!(
            !view.state().checked().contains(second),
            "被右键的那一行也不该被勾上：菜单自带目标"
        );
    });
}

#[gpui_kit::test]
fn history_body_selects_and_checkbox_toggles_once(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};

    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    let entry = |id: &str| crate::history::HistoryEntry {
        id: id.to_owned(),
        created_at: "2026-11-25 12:00:00".to_owned(),
        day: "2026-11-25".to_owned(),
        name: format!("{id}.wav"),
        stem: id.to_owned(),
        source: PathBuf::from(format!("{id}.wav")),
        language: "zh".to_owned(),
        media_sec: 12.0,
        process_sec: 2.0,
        formats: ["srt".to_owned()].into_iter().collect(),
        dir: dir.join("history").join(id),
        has_timeline: false,
        preset: "standard".to_owned(),
        script: String::new(),
        beautify: false,
        has_transcript: false,
        alignment: false,
        asr_model: "0.6b".to_owned(),
        aligner_model: "ultra".to_owned(),
        size_bytes: 512,
        stages: Vec::new(),
    };
    let id = "row-click-target";
    cx.update(|cx| {
        history.update(cx, |view, cx| view.push_entry(entry(id), cx));
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    // 点行中间空白处（避开复选框与右侧按钮）：整行就是开关。
    let click_row_blank = |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        window.render_frame(cx);
        let bounds = window.find(format!("hist-row-{id}")).bounds();
        let at = point(bounds.origin.x + px(300.0), bounds.origin.y + px(10.0));
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    };
    cx.update_window(handle, |_, window, cx| click_row_blank(window, cx))
        .expect("点行空白处");
    cx.run_until_parked();
    assert!(
        cx.update(|cx| history.read(cx).state().checked().contains(id)),
        "点行空白处应勾上这一行"
    );

    cx.update_window(handle, |_, window, cx| click_row_blank(window, cx))
        .expect("再点行空白处");
    cx.run_until_parked();
    assert!(
        cx.update(|cx| history.read(cx).state().checked().contains(id)),
        "重复单击行仍应选中"
    );

    // 点复选框本身：只切一次。行点击与复选框自己的点击若叠加，会互相抵消。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("hist-check-{id}"), cx);
    })
    .expect("点复选框");
    cx.run_until_parked();
    assert!(
        !cx.update(|cx| history.read(cx).state().checked().contains(id)),
        "点复选框应取消勾选（且仅一次）"
    );

    // 点导出按钮：导出浮层打开，勾选不变——按钮的点击不许冒泡到行。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("hist-export-{id}"), cx);
    })
    .expect("点导出按钮");
    cx.run_until_parked();
    cx.update(|cx| {
        let view = history.read(cx);
        let export = view.state().export().expect("点导出按钮应打开导出浮层");
        assert_eq!(export.ids, vec![id.to_owned()], "导出只作用于点中的那一行");
        assert!(
            !view.state().checked().contains(id),
            "点导出按钮不许把行勾选切掉（点击不得冒泡）"
        );
    });
}

#[gpui_kit::test]
fn history_rows_do_not_overlap_their_list_slots(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    let entry = |id: &str| crate::history::HistoryEntry {
        id: id.to_owned(),
        created_at: "2026-11-25 12:00:00".to_owned(),
        day: "2026-11-25".to_owned(),
        name: format!("{id}.wav"),
        stem: id.to_owned(),
        source: PathBuf::from(format!("{id}.wav")),
        language: "zh".to_owned(),
        media_sec: 12.0,
        process_sec: 2.0,
        formats: ["srt".to_owned()].into_iter().collect(),
        dir: dir.join("history").join(id),
        has_timeline: false,
        preset: "standard".to_owned(),
        script: String::new(),
        beautify: false,
        has_transcript: false,
        alignment: false,
        asr_model: "0.6b".to_owned(),
        aligner_model: "ultra".to_owned(),
        size_bytes: 512,
        stages: Vec::new(),
    };
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            view.push_entry(entry("slot-a"), cx);
            view.push_entry(entry("slot-b"), cx);
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let a = window.find("hist-row-slot-a").bounds();
        let b = window.find("hist-row-slot-b").bounds();
        // 条目按新→旧排，先 push 的在下面；按上下取，先看上行压不压下行。
        let (top, bottom) = if a.origin.y <= b.origin.y { (a, b) } else { (b, a) };
        let advance = f32::from(bottom.origin.y) - f32::from(top.origin.y);
        let height = f32::from(top.size.height);
        assert!(
            height <= advance + 0.5,
            "行框比列表槽位高（{height}px 高、槽位前进 {advance}px）会溢出压住下一行，边界处两行同时命中 hover"
        );
    })
    .expect("量两行的行框");
}

#[gpui_kit::test]
fn history_right_click_marks_the_menu_target_row(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    let entry = |id: &str| crate::history::HistoryEntry {
        id: id.to_owned(),
        created_at: "2026-11-25 12:00:00".to_owned(),
        day: "2026-11-25".to_owned(),
        name: format!("{id}.wav"),
        stem: id.to_owned(),
        source: PathBuf::from(format!("{id}.wav")),
        language: "zh".to_owned(),
        media_sec: 12.0,
        process_sec: 2.0,
        formats: ["srt".to_owned()].into_iter().collect(),
        dir: dir.join("history").join(id),
        has_timeline: false,
        preset: "standard".to_owned(),
        script: String::new(),
        beautify: false,
        has_transcript: false,
        alignment: false,
        asr_model: "0.6b".to_owned(),
        aligner_model: "ultra".to_owned(),
        size_bytes: 512,
        stages: Vec::new(),
    };
    let id = "menu-target-row";
    cx.update(|cx| {
        history.update(cx, |view, cx| view.push_entry(entry(id), cx));
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.right_click(format!("hist-row-{id}"), cx);
    })
    .expect("右键行");
    cx.run_until_parked();

    // 菜单打开期间，目标行靠常驻底色保持「被指着」的样子（菜单的屏障层
    // 会让 hover 路径丢失，行会变回白底、看起来像没选中）。
    cx.update(|cx| {
        let view = history.read(cx);
        assert_eq!(
            view.menu_target(),
            Some(id),
            "右键按下应记下菜单目标行，行底色靠它常驻"
        );
        assert!(
            !view.state().checked().contains(id),
            "右键只开菜单，不许顺带切换勾选"
        );
    });

    // 选了菜单项，目标行高亮随菜单关闭一并收起。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        click_menu_label(window, cx, t(L::HISTORY_EXPORT_ONE));
    })
    .expect("点菜单里的导出这一行");
    cx.run_until_parked();
    cx.update(|cx| {
        let view = history.read(cx);
        assert_eq!(view.menu_target(), None, "菜单项点击后目标行标记必须清除");
        assert!(view.state().export().is_some(), "导出浮层应已打开");
    });
}

#[gpui_kit::test]
fn history_toolbar_caps_search_width_and_keeps_count_on_compact_and_wide(cx: &mut TestAppContext) {
    use crate::i18n::{history_day_count, history_selected};
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            view.push_entry(
                crate::history::HistoryEntry {
                    id: "toolbar-history".into(),
                    created_at: "2026-11-25 12:00:00".into(),
                    day: "2026-11-25".into(),
                    name: "toolbar-history.wav".into(),
                    stem: "toolbar-history".into(),
                    source: dir.join("toolbar-history.wav"),
                    language: "zh".into(),
                    media_sec: 12.0,
                    process_sec: 2.0,
                    formats: ["srt".to_owned()].into_iter().collect(),
                    dir: dir.join("history").join("toolbar-history"),
                    has_timeline: false,
                    preset: "standard".into(),
                    script: String::new(),
                    beautify: false,
                    has_transcript: false,
                    alignment: false,
                    asr_model: "0.6b".into(),
                    aligner_model: "ultra".into(),
                    size_bytes: 512,
                    stages: Vec::new(),
                },
                cx,
            );
            view.on_toggle_row_checked("toolbar-history", true, cx);
        });
    });
    let app_for_window = app.clone();
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            gpui_kit::WindowOptions {
                window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds {
                    origin: Default::default(),
                    size: gpui_kit::size(gpui_kit::px(960.0), gpui_kit::px(620.0)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                app_for_window.update(cx, |app, cx| {
                    app.setup = None;
                    app.screen = crate::ui::Screen::History;
                    app.ensure_history_search(window, cx);
                    cx.notify();
                });
                app_for_window.clone()
            },
        )
    });
    cx.run_until_parked();
    let handle = ready(opening).expect("open history test window").0;
    let expected = format!("{} · {}", history_day_count(1), history_selected(1));

    for (viewport, height) in [(960.0, 620.0), (1360.0, 760.0)] {
        cx.simulate_window_resize(handle, gpui_kit::size(px(viewport), px(height)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let toolbar = window.find("history-toolbar").bounds();
            let search = window.find("history-search").bounds();
            assert!(
                f32::from(search.size.width) <= 360.0,
                "搜索框被拉到 {}px 宽：{search:?}",
                search.size.width
            );
            assert!(
                search.left() >= toolbar.left() && search.right() <= toolbar.right(),
                "搜索框越出工具条：search={search:?} toolbar={toolbar:?}"
            );
            let summary = window.find("history-summary");
            assert_eq!(summary.label().map(str::to_owned), Some(expected.clone()));
            let bounds = summary.bounds();
            assert!(bounds.size.height > px(0.0), "计数不可见：{bounds:?}");
            assert!(
                bounds.left() >= toolbar.left() && bounds.right() <= toolbar.right(),
                "计数越出工具条：summary={bounds:?} toolbar={toolbar:?}"
            );
            // 计数就贴在搜索框右边（不是被 justify_between 推到最右端）。
            assert!(
                bounds.left() >= search.right() - px(1.0)
                    && bounds.left() <= search.right() + px(24.0),
                "计数应紧跟搜索框：summary={bounds:?} search={search:?}"
            );
            // 整页有 gutter 边距：搜索框左缘距侧栏右缘恰一个 gutter，
            // 不贴边（宽窗口下计数也不会被顶到窗口最右裁掉）。
            let sidebar = window.find("sidebar").bounds();
            let gutter = crate::design::tokens::layout::Width::from_px(viewport).gutter();
            let inset = f32::from(search.origin.x)
                - (f32::from(sidebar.origin.x) + f32::from(sidebar.size.width));
            assert!(
                (inset - gutter).abs() <= 1.0,
                "搜索框应距侧栏一个 gutter：inset={inset} gutter={gutter} search={search:?}"
            );
        })
        .expect("measure history toolbar");
    }
}

#[gpui_kit::test]
fn history_left_mouse_drag_swipe_checks_and_unchecks(cx: &mut TestAppContext) {
    use gpui_kit::MouseButton;
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};

    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            for (ix, id) in ["hs-c", "hs-b", "hs-a"].into_iter().enumerate() {
                view.push_entry(
                    crate::history::HistoryEntry {
                        id: id.into(),
                        created_at: format!("2026-11-25 12:0{ix}:00"),
                        day: "2026-11-25".into(),
                        name: format!("{id}.wav"),
                        stem: id.into(),
                        source: dir.join(format!("{id}.wav")),
                        language: "zh".into(),
                        media_sec: 10.0,
                        process_sec: 1.0,
                        formats: ["srt".to_owned()].into_iter().collect(),
                        dir: dir.join("history").join(id),
                        has_timeline: false,
                        preset: "standard".into(),
                        script: String::new(),
                        beautify: false,
                        has_transcript: false,
                        alignment: false,
                        asr_model: "0.6b".into(),
                        aligner_model: "ultra".into(),
                        size_bytes: 512,
                        stages: Vec::new(),
                    },
                    cx,
                );
            }
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::History;
            cx.notify();
        });
    });

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row_pt = |window: &mut gpui_kit::Window, id: &str| {
            let b = window.find(format!("hist-row-{id}")).bounds();
            gpui_kit::point(b.origin.x + gpui_kit::px(120.0), b.center().y)
        };
        let pa = row_pt(window, "hs-a");
        let pb = row_pt(window, "hs-b");
        let pc = row_pt(window, "hs-c");

        window.click("hist-row-hs-c", cx);
        window.render_frame(cx);
        // 从未勾选的 hs-a 拖过 hs-c 再回退到 hs-b 松开 -> 只勾选 hs-a、hs-b。
        window.pointer_move(pa, None, cx);
        window.pointer_down(pa, MouseButton::Left, cx);
        window.pointer_move(pc, Some(MouseButton::Left), cx);
        window.pointer_move(pb, Some(MouseButton::Left), cx);
        window.pointer_up(pb, MouseButton::Left, cx);
        window.render_frame(cx);
        let checked = history.read(cx).state().checked();
        assert!(checked.contains("hs-a") && checked.contains("hs-b") && !checked.contains("hs-c"));

        // 从已勾选的 hs-b 向上拖回 hs-a 松开 -> 批量取消勾选。
        window.pointer_move(pb, None, cx);
        window.pointer_down(pb, MouseButton::Left, cx);
        window.pointer_move(pa, Some(MouseButton::Left), cx);
        window.pointer_up(pa, MouseButton::Left, cx);
        window.render_frame(cx);
        assert!(history.read(cx).state().checked().is_empty());
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_multi_select_shift_ctrl_a_esc_batch_menu_and_search_isolation(cx: &mut TestAppContext) {
    use crate::i18n;
    use gpui_kit::Focusable as _;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(crate::bind_app_keys);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            for (ix, id) in ["hm-c", "hm-b", "hm-a"].into_iter().enumerate() {
                view.push_entry(
                    crate::history::HistoryEntry {
                        id: id.into(),
                        created_at: format!("2026-11-25 12:0{ix}:00"),
                        day: "2026-11-25".into(),
                        name: format!("{id}.wav"),
                        stem: id.into(),
                        source: dir.join(format!("{id}.wav")),
                        language: "zh".into(),
                        media_sec: 10.0,
                        process_sec: 1.0,
                        formats: ["srt".to_owned()].into_iter().collect(),
                        dir: dir.join("history").join(id),
                        has_timeline: false,
                        preset: "standard".into(),
                        script: String::new(),
                        beautify: false,
                        has_transcript: false,
                        alignment: false,
                        asr_model: "0.6b".into(),
                        aligner_model: "ultra".into(),
                        size_bytes: 512,
                        stages: Vec::new(),
                    },
                    cx,
                );
            }
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::History;
            cx.notify();
        });
    });

    let select_all_key = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.ensure_history_search(window, cx));
        window.render_frame(cx);

        // 复选框保留已有选择，单击行恢复单选，键盘和 Shift 点击共用锚点。
        window.click("hist-row-hm-a", cx);
        window.render_frame(cx);
        window.click("hist-check-hm-b", cx);
        window.render_frame(cx);
        assert_eq!(history.read(cx).state().checked().len(), 2);
        window.find("history-detail-multi");
        window.find("history-batch-bar");
        window.click("hist-row-hm-a", cx);
        window.render_frame(cx);
        assert_eq!(history.read(cx).state().checked().len(), 1);
        window.press("down", cx);
        window.render_frame(cx);
        assert!(history.read(cx).state().checked().contains("hm-b"));
        window.press("up", cx);
        window.render_frame(cx);
        assert!(history.read(cx).state().checked().contains("hm-a"));
        window.press("shift-down", cx);
        window.render_frame(cx);
        assert_eq!(history.read(cx).state().checked().len(), 2);
        window.click_with_modifiers("hist-row-hm-c", gpui_kit::Modifiers::shift(), cx);
        window.render_frame(cx);
        assert_eq!(history.read(cx).state().selected_entries().len(), 3);

        // 右键已勾选行 -> 弹出批量导出/删除菜单。
        window.right_click("hist-row-hm-b", cx);
        window.render_frame(cx);
        let lang = app.read(cx).ui_lang();
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(&i18n::export_selected_in(lang, 3))
                .is_some()
        );
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(&i18n::delete_selected_in(lang, 3))
                .is_some()
        );
        window.within("popup-menu").press("escape", cx);
        window.render_frame(cx);

        // 列表聚焦下按 Esc 清空全部勾选。
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(history.read(cx).state().checked().is_empty());

        // 列表聚焦下按 Ctrl/Cmd+A 全选。
        let list_focus = history.read(cx).focus().clone();
        list_focus.focus(window, cx);
        window.render_frame(cx);
        window.press(select_all_key, cx);
        window.render_frame(cx);
        assert_eq!(history.read(cx).state().selected_entries().len(), 3);

        // Esc 清空后聚焦搜索框再按 Ctrl/Cmd+A，绝不能抢成全选列表行。
        window.press("escape", cx);
        window.render_frame(cx);
        let search_focus = history
            .read(cx)
            .search_input()
            .unwrap()
            .read(cx)
            .focus_handle(cx);
        search_focus.focus(window, cx);
        window.render_frame(cx);
        window.press(select_all_key, cx);
        window.render_frame(cx);
        assert!(
            history.read(cx).state().checked().is_empty(),
            "历史搜索框内的 Ctrl/Cmd+A 不能劫持为列表全选"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_entry_down_moves_selection_without_a_prior_click(cx: &mut TestAppContext) {
    use gpui_kit::Focusable as _;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(crate::bind_app_keys);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            for (ix, id) in ["hd-b", "hd-a"].into_iter().enumerate() {
                view.push_entry(
                    crate::history::HistoryEntry {
                        id: id.into(),
                        created_at: format!("2026-11-26 12:0{ix}:00"),
                        day: "2026-11-26".into(),
                        name: format!("{id}.wav"),
                        stem: id.into(),
                        source: dir.join(format!("{id}.wav")),
                        language: "zh".into(),
                        media_sec: 10.0,
                        process_sec: 1.0,
                        formats: ["srt".to_owned()].into_iter().collect(),
                        dir: dir.join("history").join(id),
                        has_timeline: false,
                        preset: "standard".into(),
                        script: String::new(),
                        beautify: false,
                        has_transcript: false,
                        alignment: false,
                        asr_model: "0.6b".into(),
                        aligner_model: "ultra".into(),
                        size_bytes: 512,
                        stages: Vec::new(),
                    },
                    cx,
                );
            }
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            cx.notify();
        });
    });

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.go_screen(crate::ui::Screen::History, window, cx);
        });
        window.render_frame(cx);
        assert!(
            history.read(cx).focus().is_focused(window),
            "进入历史页应把焦点放在列表上"
        );
        let search_focused = history
            .read(cx)
            .search_input()
            .expect("搜索框应已建好")
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        assert!(!search_focused, "搜索框不应抢走刚进历史页的焦点");
        assert!(
            history.read(cx).state().checked().is_empty(),
            "还没按方向键时不应有选中行"
        );
        window.press("down", cx);
        let first: Vec<_> = history.read(cx).state().checked().iter().cloned().collect();
        assert_eq!(first, vec!["hd-a".to_owned()], "第一次向下应选中最新一条");
        window.press("down", cx);
        let second: Vec<_> = history.read(cx).state().checked().iter().cloned().collect();
        assert_eq!(second, vec!["hd-b".to_owned()], "再按一次向下应移到下一条");
    })
    .unwrap();
}

fn history_fixture_entry(
    dir: &std::path::Path,
    id: &str,
    name: &str,
    body: &str,
) -> crate::history::HistoryEntry {
    let entry_dir = dir.join("history").join(id);
    std::fs::create_dir_all(&entry_dir).unwrap();
    std::fs::write(
        entry_dir.join(format!("{id}.srt")),
        format!("1\n00:00:00,000 --> 00:00:01,000\n{body}\n"),
    )
    .unwrap();
    crate::history::HistoryEntry {
        id: id.into(),
        created_at: "2026-11-25 12:00:00".into(),
        day: "2026-11-25".into(),
        name: name.into(),
        stem: id.into(),
        source: dir.join(format!("{name}.wav")),
        language: "zh".into(),
        media_sec: 10.0,
        process_sec: 1.0,
        formats: vec!["srt".into()],
        dir: entry_dir,
        has_timeline: false,
        preset: "standard".into(),
        script: String::new(),
        beautify: false,
        has_transcript: false,
        alignment: false,
        asr_model: "0.6b".into(),
        aligner_model: "ultra".into(),
        size_bytes: 512,
        stages: Vec::new(),
    }
}

#[gpui_kit::test]
fn history_search_escape_clears_query_then_blurs_without_clearing_checked(cx: &mut TestAppContext) {
    use gpui_kit::Focusable as _;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(crate::bind_app_keys);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            view.push_entry(history_fixture_entry(&dir, "esc-a", "esc-a.wav", "一"), cx);
            view.push_entry(history_fixture_entry(&dir, "esc-b", "esc-b.wav", "二"), cx);
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.ensure_history_search(window, cx));
        window.render_frame(cx);
        window.click("hist-row-esc-a", cx);
        window.render_frame(cx);
        app.update(cx, |app, cx| app.set_history_query_for_test("esc-a", cx));
        let search_focus = history
            .read(cx)
            .search_input()
            .expect("search input")
            .read(cx)
            .focus_handle(cx);
        search_focus.focus(window, cx);
        window.render_frame(cx);
        assert!(history.read(cx).state().search_active());
        assert!(history.read(cx).state().checked().contains("esc-a"));

        window.press("escape", cx);
        window.render_frame(cx);
        assert!(
            !history.read(cx).state().search_active(),
            "搜索框上的 Esc 应先清查询"
        );
        assert!(
            history.read(cx).state().checked().contains("esc-a"),
            "Esc 清查询绝不能顺手清掉勾选行"
        );
        assert!(
            history
                .read(cx)
                .search_input()
                .unwrap()
                .read(cx)
                .focus_handle(cx)
                .is_focused(window),
            "有查询内容时 Esc 只清查询，焦点留在搜索框"
        );

        window.press("escape", cx);
        window.render_frame(cx);
        assert!(
            history.read(cx).focus().is_focused(window),
            "空查询时 Esc 把焦点还给历史列表"
        );
        assert!(
            history.read(cx).state().checked().contains("esc-a"),
            "清焦点也不许清勾选"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_open_edit_checks_dirty_document_before_switching_screen(cx: &mut TestAppContext) {
    use crate::app::subtitle_edit::SubtitleOpenRequest;
    use crate::ui::Screen;
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            view.push_entry(
                history_fixture_entry(&dir, "edit-a", "edit-a.wav", "甲"),
                cx,
            );
            view.push_entry(
                history_fixture_entry(&dir, "edit-b", "edit-b.wav", "乙"),
                cx,
            );
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::History;
            app.load_subtitle(SubtitleOpenRequest::HistoryDone("edit-b".into()), cx);
            app.subtitle
                .as_mut()
                .expect("loaded doc")
                .doc
                .set_text(0, "改过未保存");
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.ensure_history_search(window, cx));
        window.render_frame(cx);
        assert!(app.read(cx).subtitle_dirty(), "测试前提：字幕文档应是脏的");
        window.click("hist-row-edit-a", cx);
        window.render_frame(cx);
        assert_ne!(
            window.find("history-detail-edit").disabled(),
            Some(true),
            "测试前提：目标行应可编辑"
        );
        window.click("history-detail-edit", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).screen,
            Screen::History,
            "脏文稿要先弹确认，确认前不能切到字幕页"
        );
        assert!(window.has_active_dialog(cx), "未保存时需要放弃确认弹窗");
        window.close_dialog(cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).screen,
            Screen::History,
            "取消确认后应留在历史页"
        );
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .map(|state| state.title.as_str()),
            Some("edit-b"),
            "取消确认不能丢掉当前字幕文档"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_detail_refreshes_when_subtitle_files_disappear_or_return(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let mut entry = history_fixture_entry(&dir, "ghost", "ghost.wav", "正文");
    let srt = entry.dir.join("ghost.srt");
    std::fs::remove_file(&srt).unwrap();
    entry.formats = vec!["srt".into()];
    cx.update(|cx| {
        app.read(cx).history_view().clone().update(cx, |view, cx| {
            view.push_entry(entry, cx);
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("hist-row-ghost", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("history-detail-edit").disabled(),
            Some(true),
            "磁盘上没字幕文件时，即使格式清单写着 srt 也不能编辑"
        );
        assert!(window.try_find("history-detail-preview").is_none());
    })
    .unwrap();

    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\n正文\n").unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_ne!(
            window.find("history-detail-edit").disabled(),
            Some(true),
            "文件回到磁盘后编辑按钮要恢复可用"
        );
        window.find("history-detail-preview");
    })
    .unwrap();

    std::fs::remove_file(&srt).unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("history-detail-edit").disabled(),
            Some(true),
            "文件再次消失后缓存不能还留着旧预览/可编辑状态"
        );
        assert!(window.try_find("history-detail-preview").is_none());
    })
    .unwrap();
    std::fs::remove_dir_all(dir.join("history")).ok();
}
