use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;

#[gpui_kit::test]
fn external_drag_overlay_never_shifts_root_layout(cx: &mut TestAppContext) {
    use crate::i18n::t;
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{FileDropEvent, InputEvent as _, point, px};

    let app = fresh_app(cx);
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Queue;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);

    let before = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let canvas = app_bounds(window, "canvas-wrap");
            let empty = app_bounds(window, "queue-empty-add");
            (canvas, empty)
        })
        .expect("measure idle layout");
    assert!(cx.update(|cx| !app.read(cx).external_drag_over));

    start_external_file_drag(cx, handle, point(px(300.0), px(240.0)));
    let (dragging, during) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                app.read(cx).external_drag_over,
                (
                    app_bounds(window, "canvas-wrap"),
                    app_bounds(window, "queue-empty-add"),
                ),
            )
        })
        .expect("measure drag layout");
    assert!(dragging, "外部文件进入窗口必须点亮拖放遮罩");
    assert_eq!(before, during, "拖入遮罩只改透明度，根节点与内容区不能位移");
    assert_eq!(
        overlay_label(cx, handle),
        Some(t(crate::i18n::L::DROP_TO_ADD).to_owned()),
    );

    cx.update_window(handle, |_, window, cx| {
        window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
    })
    .expect("leave drag");
    let after = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                app_bounds(window, "canvas-wrap"),
                app_bounds(window, "queue-empty-add"),
            )
        })
        .expect("measure restored layout");
    assert!(!cx.update(|cx| app.read(cx).external_drag_over));
    assert_eq!(before, after, "拖离后布局必须回到原处");
}

#[gpui_kit::test]
fn external_drag_overlay_mounts_only_while_dragging_then_exits(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{FileDropEvent, InputEvent as _, point, px};

    let app = fresh_app(cx);
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);
    let executor = cx.executor();
    let overlay_state = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
        .expect("read drop overlay presence")
    };

    assert!(
        !overlay_state(cx, "drop-overlay"),
        "空闲时拖放遮罩不该挂载（常驻 opacity-0 层会先于退场把状态演完）"
    );

    start_external_file_drag(cx, handle, point(px(300.0), px(240.0)));
    assert!(overlay_state(cx, "drop-overlay"), "拖入窗口必须挂载遮罩");
    assert!(overlay_state(cx, "drop-overlay-scrim"), "遮罩必须有暗幕层");
    assert!(
        overlay_state(cx, "drop-overlay-icon"),
        "遮罩 pill 必须带图标节点"
    );

    // 先让进场播完再离场：官方 Presence 按剩余距离算退场，逻辑关
    // 在进场未可见时判 absent 是合理的（status bar 同款约束）。
    executor.advance_clock(crate::design::motion::DUR_EXIT * 2);
    let icon_y = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.find("drop-overlay-icon").bounds().origin.y
        })
        .unwrap()
    };
    let resting = icon_y(cx);
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
    })
    .expect("leave drag");
    assert!(
        overlay_state(cx, "drop-overlay"),
        "逻辑关后的第一帧遮罩必须还在退场中"
    );

    let exit = crate::design::motion::DUR_EXIT;
    executor.advance_clock(exit / 2);
    assert!(overlay_state(cx, "drop-overlay"));
    let midway = icon_y(cx);
    assert!(midway < resting, "退场时应向上滑动");
    start_external_file_drag(cx, handle, point(px(300.), px(240.)));
    assert!(overlay_state(cx, "drop-overlay"));
    assert_eq!(icon_y(cx), midway, "反向首帧应连续");
    executor.advance_clock(exit * 2);
    assert!(overlay_state(cx, "drop-overlay"));
    assert_eq!(icon_y(cx), resting);
    cx.update_window(handle, |_, w, cx| {
        w.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
    })
    .unwrap();
    assert!(overlay_state(cx, "drop-overlay"));
    executor.advance_clock(crate::design::motion::DUR_EXIT * 2);
    assert!(
        !overlay_state(cx, "drop-overlay"),
        "退场播完后遮罩必须卸载，不留常驻透明层"
    );
    cx.update(|cx| cx.set_reduce_motion(true));
    start_external_file_drag(cx, handle, point(px(300.), px(240.)));
    assert!(overlay_state(cx, "drop-overlay"));
    assert_eq!(icon_y(cx), resting);
    cx.update_window(handle, |_, w, cx| {
        w.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
    })
    .unwrap();
    assert!(!overlay_state(cx, "drop-overlay"));
}

#[gpui_kit::test]
fn missing_source_row_shows_label_recheck_and_isolated_start_gate(cx: &mut TestAppContext) {
    use crate::app::task::{SourceAvailability, TaskTestDir};
    use crate::i18n::L;
    use gpui_kit::test::TestWindowExt as _;

    let dir = TaskTestDir::new();
    let app = fresh_app(cx);
    clear_rows(cx, &app);
    let asr = oneasr_core::ModelId::Qwen3Asr06B;
    let align = {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                app.update_settings(cx, |s| {
                    s.language = "zh".into();
                    s.select_asr_model(asr);
                    s.output_srt = true;
                    s.set_model_dir(
                        asr,
                        oneasr_core::model::testing::install_catalog_dir(asr, &dir.0),
                    );
                    let align = s.timeline_aligner();
                    s.set_model_dir(
                        align,
                        oneasr_core::model::testing::install_catalog_dir(align, &dir.0),
                    );
                });
                let s = app.settings().clone();
                s.timeline_aligner()
            })
        })
    };
    let _ = align;

    let good_path = dir.0.join("ui-good.wav");
    let bad_path = dir.0.join("ui-bad.wav");
    std::fs::write(&good_path, b"12345").unwrap();
    std::fs::write(&bad_path, b"abcdefgh").unwrap();
    let (good_id, bad_id) = cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.add_paths(vec![good_path.clone(), bad_path.clone()], cx);
            let ids: Vec<String> = app.tasks().iter().map(|t| t.id.clone()).collect();
            for t in app.queue.tasks.iter_mut() {
                t.language = "zh".into();
            }
            (ids[0].clone(), ids[1].clone())
        })
    });

    std::fs::remove_file(&bad_path).unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.recheck_source(&bad_id, cx);
            app.select(&bad_id, cx);
        });
    });
    assert_eq!(
        cx.update(|cx| app
            .read(cx)
            .queue
            .find_task(&bad_id)
            .unwrap()
            .source_availability),
        SourceAvailability::Missing
    );

    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let (facts_label, bad_run_disabled, good_run_disabled, recheck_present) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let facts = window
                .find("queue-detail-facts")
                .label()
                .map(str::to_owned)
                .unwrap_or_default();
            (
                facts,
                window.find(format!("run-row-{bad_id}")).disabled(),
                window.find(format!("run-row-{good_id}")).disabled(),
                window
                    .try_find(format!("source-recheck-detail-{bad_id}"))
                    .is_some()
                    && window
                        .try_find(format!("source-recheck-row-{bad_id}"))
                        .is_some(),
            )
        })
        .expect("render missing source detail");
    let lang = cx.update(|cx| app.read(cx).ui_lang());
    assert!(
        facts_label.contains(L::SOURCE_MISSING.get(lang)),
        "详情元信息优先显示源文件缺失：{facts_label}"
    );
    assert!(
        !facts_label.starts_with("0 B"),
        "不能显示误导性 0 B：{facts_label}"
    );
    assert_eq!(bad_run_disabled, Some(true), "缺失源文件的行启动钮应禁用");
    assert_ne!(
        good_run_disabled,
        Some(true),
        "同语言行不能被缺失行污染禁用"
    );
    assert!(recheck_present, "缺失行要有行上与详情 Recheck 入口");

    // 文件已在磁盘重新出现，但不点 Recheck 时 render 不访问文件系统，缓存态不变。
    std::fs::write(&bad_path, b"123456").unwrap();
    let still_missing = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find(format!("source-recheck-row-{bad_id}"))
                .is_some()
        })
        .expect("render before recheck");
    assert!(still_missing, "render 本身不探测磁盘，状态靠缓存");
    assert_eq!(
        cx.update(|cx| app
            .read(cx)
            .queue
            .find_task(&bad_id)
            .unwrap()
            .source_availability),
        SourceAvailability::Missing
    );

    // 点击「重新检查」自愈：可用性、大小、Recheck 隐藏与启动门禁一起恢复。
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("source-recheck-detail-{bad_id}"), cx);
        window.render_frame(cx);
    })
    .expect("click recheck button");
    let row_state = cx.update(|cx| {
        let t = app.read(cx).queue.find_task(&bad_id).unwrap();
        (t.source_availability, t.size_bytes)
    });
    assert_eq!(row_state, (SourceAvailability::Available, 6));
    cx.update_window(handle, |_, window, _cx| {
        assert!(
            window
                .try_find(format!("source-recheck-detail-{bad_id}"))
                .is_none()
        );
        assert!(
            window
                .try_find(format!("source-recheck-row-{bad_id}"))
                .is_none()
        );
        assert_ne!(
            window.find(format!("run-row-{bad_id}")).disabled(),
            Some(true),
            "Recheck 自愈后启动钮恢复可用"
        );
    })
    .expect("verify healed row buttons");
}

#[gpui_kit::test]
fn queue_rows_can_be_removed_and_undone(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();

    let media = dir.join("sample.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);

    cx.update(|cx| {
        app.update(cx, |app, cx| app.add_paths(vec![media.clone()], cx));
    });
    let id = cx.update(|cx| {
        let app = app.read(cx);
        assert_eq!(app.tasks().len(), 1, "拖入一个文件应产生一行");
        app.tasks()[0].id.clone()
    });

    cx.update(|cx| {
        app.update(cx, |app, cx| app.remove_task(&id, cx));
    });
    assert_eq!(
        cx.update(|cx| app.read(cx).tasks().len()),
        0,
        "删除后应为空"
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| app.undo_last(cx));
    });
    let restored = cx.update(|cx| app.read(cx).tasks().len());
    assert_eq!(restored, 1, "撤销应恢复被删的那一行");
}

// 同构记录切换的首帧就要保持底色、边框和内部控件的几何与透明度。
pub(super) fn assert_inspector_steady(
    w: &mut gpui_kit::Window,
    id: &'static str,
    switch: impl FnOnce(&mut gpui_kit::Window),
) {
    use gpui_kit::test::TestWindowExt as _;
    let bounds = w.find(id).bounds();
    let panel = bounds.scale(w.scale_factor());
    let paint = |w: &gpui_kit::Window| {
        w.painted_quads()
            .into_iter()
            .filter(|q| {
                q.bounds.left() >= panel.left()
                    && q.bounds.top() >= panel.top()
                    && q.bounds.right() <= panel.right()
                    && q.bounds.bottom() <= panel.bottom()
            })
            .map(|q| (q.bounds, q.background.as_solid(), q.border_color))
            .collect::<Vec<_>>()
    };
    let settled = paint(w);
    assert!(settled.len() > 1);
    switch(w);
    assert_eq!(w.find(id).bounds(), bounds);
    assert_eq!(paint(w), settled);
}

#[gpui_kit::test]
fn queue_inspector_switch_stays_steady(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    clear_rows(cx, &app);
    let files = ["t1.wav", "t2.wav"].map(|name| {
        let file = dir.join(name);
        std::fs::write(&file, b"stub").unwrap();
        file
    });
    let ids = cx.update(|cx| {
        app.update(cx, |a, cx| {
            a.setup = None;
            a.screen = crate::ui::Screen::Queue;
            a.add_paths(files.to_vec(), cx);
            a.tasks().iter().map(|t| t.id.clone()).collect::<Vec<_>>()
        })
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(format!("row-{}", ids[0]), cx);
        w.render_frame(cx);
    })
    .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.update_window(handle, |_, w, cx| {
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert_inspector_steady(w, "queue-detail", |w| {
            w.click(format!("row-{}", ids[1]), cx);
            w.render_frame(cx);
            assert_eq!(app.read(cx).selected_id(), Some(ids[1].as_str()));
        });
        w.simulate_next_frame(cx);
    })
    .unwrap();
    // 整窗还包含行选中反馈，等它结束并清掉此前排队的回调。
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.update_window(handle, |_, w, cx| {
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert_eq!(w.simulate_next_frame(cx), 0);
        let bounds = w.find("queue-detail").bounds();
        let surface = |w: &gpui_kit::Window| {
            let panel = w
                .painted_quads()
                .into_iter()
                .find(|q| q.bounds == bounds.scale(w.scale_factor()))
                .unwrap();
            (panel.background.as_solid(), panel.border_color)
        };
        let single = surface(w);
        w.click(format!("queue-check-{}", ids[0]), cx);
        w.render_frame(cx);
        w.find("queue-detail-multi");
        assert_eq!(surface(w), single);
    })
    .unwrap();
}

#[gpui_kit::test]
fn queue_wide_layout_pairs_list_with_selected_task_details(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("wide-queue.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| {
        let app = app.read(cx);
        app.tasks()[0].id.clone()
    });
    cx.update(|cx| app.update(cx, |app, cx| app.select(&id, cx)));
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
        window.render_frame(cx);
        let list = window.find("queue-list-wrap").bounds();
        let detail = window.find("queue-detail").bounds();
        assert!(f32::from(list.size.width) >= 520.0);
        assert!(f32::from(detail.size.width) >= 360.0);
        // 详情与列表相邻贴边：只隔详情左边一条 1px 细线，不留沟槽也不重叠。
        let list_right = f32::from(list.origin.x) + f32::from(list.size.width);
        assert!(
            (f32::from(detail.origin.x) - list_right).abs() <= 1.0,
            "详情应贴着列表右缘：detail x={} list_right={list_right}",
            detail.origin.x
        );
    })
    .expect("render wide queue detail");
}

#[gpui_kit::test]
fn queue_detail_position_tracks_display_order_after_deletion(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let paths: Vec<_> = ["pos-a.wav", "pos-b.wav", "pos-c.wav"]
        .iter()
        .map(|name| dir.join(name))
        .collect();
    for path in &paths {
        std::fs::write(path, b"stub").ok();
    }
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(paths, cx);
        });
    });
    let ids = cx.update(|cx| {
        app.read(cx)
            .tasks()
            .iter()
            .map(|task| task.id.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(ids.len(), 3, "测试要三条任务才有前移可验");
    cx.update(|cx| app.update(cx, |app, cx| app.select(&ids[2], cx)));
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    let position = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("queue-detail-position")
                .and_then(|snapshot| snapshot.label().map(str::to_owned))
        })
        .expect("read queue position")
    };
    assert_eq!(
        position(cx).as_deref(),
        Some(crate::i18n::queue_position(3, 3).as_str())
    );

    cx.update(|cx| app.update(cx, |app, cx| app.remove_task(&ids[0], cx)));
    assert_eq!(
        position(cx).as_deref(),
        Some(crate::i18n::queue_position(2, 2).as_str()),
        "删掉前面的任务后，当前任务必须前移且总数减少"
    );
}

#[gpui_kit::test]
fn queue_narrow_layout_opens_a_detail_strip_for_the_selected_row(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("narrow-detail.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    let handle = open_sized_window(cx, &app, 1000.0, 700.0);

    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(px(1000.0), px(700.0)));
        window.render_frame(cx);
        assert!(
            window.try_find("queue-detail-strip").is_none(),
            "没选中行时底部不该留一条空详情带"
        );
    })
    .expect("render narrow queue before selecting");

    cx.update(|cx| app.update(cx, |app, cx| app.select(&id, cx)));

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let strip = window.find("queue-detail-strip").bounds();
        assert!(
            f32::from(strip.size.height) > 0.0,
            "选中行后底部详情带必须出现：{strip:?}"
        );
        assert!(
            f32::from(strip.size.height) <= 210.5,
            "紧凑底部详情带不得超过 210 px：{strip:?}"
        );
        let bottom = f32::from(strip.origin.y) + f32::from(strip.size.height);
        assert!(
            bottom <= 700.0 + 0.5,
            "详情带越出窗口：bottom={bottom} strip={strip:?}"
        );
        assert!(
            window.try_find("queue-detail-strip-body").is_some(),
            "详情带里要有真内容（复用右栏那份）"
        );

        let close = window.find("queue-detail-close").bounds();
        let at = point(
            close.origin.x + close.size.width / 2.0,
            close.origin.y + close.size.height / 2.0,
        );
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
        window.render_frame(cx);
        assert!(
            window.try_find("queue-detail-strip").is_none(),
            "点击关闭按钮后底部详情带必须收起"
        );
    })
    .expect("render narrow queue after selecting and closing");
    assert!(
        cx.update(|cx| app.read(cx).selected_id().is_none()),
        "点击关闭按钮后选中态必须清空"
    );
}

#[gpui_kit::test]
fn the_quit_request_takes_the_window_down_before_the_process_exits(cx: &mut TestAppContext) {
    // 退出时如果窗口还活着，原生窗口的销毁会拖到进程退出那一刻：弹层宿主挂在线程
    // 局部量上，它在析构里销毁弹层又要回调进自己，进程直接 abort（0xc0000409）。
    // 所以退出请求必须先把窗口摘掉，进程退出再由「最后一个窗口关闭」带走。
    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    cx.update(|cx| {
        app.update(cx, |_, cx| {
            crate::app::request_quit(Some(handle), cx);
        });
    });

    let mut still_open = false;
    cx.update(|cx| {
        let _ = handle.update(cx, |_root, _window, _| still_open = true);
    });
    assert!(
        !still_open,
        "退出请求必须先把窗口摘掉：窗口还活着的话，原生窗口的销毁就拖到进程退出那一刻，\
         弹层宿主在析构里回调进自己，进程直接 abort（0xc0000409）"
    );
}

#[gpui_kit::test]
fn queue_wide_workspace_is_flush_between_panels(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("queue-wide.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
        });
    });
    // 全屏（1920）下工作区必须贴边铺满：顶部贴标题壳底边，列表与详情
    // 相邻只隔一条 1px 细线，不留外边距与面板沟槽，两栏同高同底。
    // 标题/工具栏的内缩归外壳，这里只验工作区自身贴边。
    let handle = open_sized_window(cx, &app, 1920.0, 1080.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let card = window.find("queue-list-card").bounds();
        let detail = window.find("queue-detail").bounds();
        let context_bar = window.find("context-bar").bounds();
        let card_right = f32::from(card.origin.x) + f32::from(card.size.width);
        let gap = f32::from(detail.origin.x) - card_right;
        assert!(
            gap.abs() <= 1.0,
            "列表与详情之间不该留沟槽：detail x={} card_right={card_right}",
            detail.origin.x
        );
        let context_bottom = f32::from(context_bar.origin.y) + f32::from(context_bar.size.height);
        let top_gap = f32::from(card.origin.y) - context_bottom;
        assert!(
            top_gap.abs() <= 1.0,
            "工作区顶部应贴标题壳底边：card y={} context底={context_bottom}",
            card.origin.y
        );
        let card_bottom = f32::from(card.origin.y) + f32::from(card.size.height);
        let detail_bottom = f32::from(detail.origin.y) + f32::from(detail.size.height);
        assert!(
            (f32::from(card.origin.y) - f32::from(detail.origin.y)).abs() <= 1.0
                && (card_bottom - detail_bottom).abs() <= 1.0,
            "两栏应同高贴满工作区：card={card:?} detail={detail:?}"
        );
    })
    .expect("measure flush queue workspace at extra wide");
}

pub(super) fn queue_paint_at(w: &gpui_kit::Window, x: f32, y: f32) -> gpui_kit::Rgba {
    let scale = w.scale_factor();
    let (sx, sy) = (x * scale, y * scale);
    let mut out = gpui_kit::Rgba {
        r: 0.,
        g: 0.,
        b: 0.,
        a: 1.,
    };
    for q in w.painted_quads() {
        // 圆角/描边 strip quad 保留外 bounds 而用 content_mask 裁边，浮层 quad 也可能保留全窗口
        // content_mask；实际覆盖点必须同时落在两者之内。
        let l = q
            .bounds
            .left()
            .as_f32()
            .max(q.content_mask.bounds.left().as_f32());
        let r = q
            .bounds
            .right()
            .as_f32()
            .min(q.content_mask.bounds.right().as_f32());
        let t = q
            .bounds
            .top()
            .as_f32()
            .max(q.content_mask.bounds.top().as_f32());
        let bt = q
            .bounds
            .bottom()
            .as_f32()
            .min(q.content_mask.bounds.bottom().as_f32());
        if sx < l || sx >= r || sy < t || sy >= bt {
            continue;
        }
        let Some(src) = q.background.as_solid() else {
            continue;
        };
        let src = gpui_kit::Rgba::from(src);
        out = gpui_kit::Rgba {
            r: src.r * src.a + out.r * (1. - src.a),
            g: src.g * src.a + out.g * (1. - src.a),
            b: src.b * src.a + out.b * (1. - src.a),
            a: 1.,
        };
    }
    out
}

pub(super) fn queue_paint_contrast(a: gpui_kit::Rgba, b: gpui_kit::Rgba) -> f32 {
    fn lum(c: gpui_kit::Rgba) -> f32 {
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

// 按钮内靠下沿取色避开图标字形；行底色取行顶与按钮顶之间的中点（紧邻按钮上方）。
fn queue_more_and_row_colors(
    w: &mut gpui_kit::Window,
    row_id: String,
    btn_id: String,
) -> (gpui_kit::Rgba, gpui_kit::Rgba) {
    use gpui_kit::test::TestWindowExt as _;
    let rb = w.find(row_id).bounds();
    let bb = w.find(btn_id).bounds();
    let x = f32::from(bb.origin.x) + f32::from(bb.size.width) / 2.;
    let btn_y = f32::from(bb.origin.y) + f32::from(bb.size.height) - 4.;
    let row_y = (f32::from(rb.origin.y) + f32::from(bb.origin.y)) / 2.;
    (queue_paint_at(w, x, btn_y), queue_paint_at(w, x, row_y))
}

// 未选中行悬停会铺一层行底色，「…」按钮叠在其上必须仍有自己的可见色块；选中行同理。
#[gpui_kit::test]
fn queue_more_button_hover_stays_visible_on_idle_and_selected_rows(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let files = ["hover-a.wav", "hover-b.wav"].map(|name| {
        let f = dir.join(name);
        std::fs::write(&f, b"stub").unwrap();
        f
    });
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        cx.set_reduce_motion(true);
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(files.to_vec(), cx);
        });
    });
    let ids = cx.update(|cx| {
        app.read(cx)
            .tasks()
            .iter()
            .map(|t| t.id.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(ids.len(), 2);
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(format!("row-{}", ids[0]), cx);
        w.render_frame(cx);
        assert_eq!(
            app.read(cx).selected_id(),
            Some(ids[0].as_str()),
            "点击后第一行应处于选中态"
        );

        let row_idle = format!("row-{}", ids[1]);
        let more_idle = format!("more-{}", ids[1]);
        let (btn_rest, row_rest) =
            queue_more_and_row_colors(w, row_idle.clone(), more_idle.clone());
        w.hover(more_idle.clone(), cx);
        w.render_frame(cx);
        w.render_frame(cx);
        let (btn_hov, row_hov) = queue_more_and_row_colors(w, row_idle, more_idle);
        assert!(
            queue_paint_contrast(row_hov, row_rest) >= 1.03,
            "未选中行悬停底色本身应轻量可见：{row_rest:?} -> {row_hov:?}"
        );
        assert!(
            queue_paint_contrast(btn_hov, row_hov) >= 1.15,
            "未选中行悬停「…」按钮必须与行底色分层：btn={btn_hov:?} row={row_hov:?} ratio={:.3}",
            queue_paint_contrast(btn_hov, row_hov)
        );
        assert!(
            queue_paint_contrast(btn_hov, btn_rest) >= 1.15,
            "未选中行悬停「…」按钮必须与按钮静止态有可感知变化"
        );

        let row_sel = format!("row-{}", ids[0]);
        let more_sel = format!("more-{}", ids[0]);
        w.hover(more_sel.clone(), cx);
        w.render_frame(cx);
        w.render_frame(cx);
        let (btn_sel, row_sel_bg) = queue_more_and_row_colors(w, row_sel, more_sel);
        assert!(
            queue_paint_contrast(btn_sel, row_sel_bg) >= 1.15,
            "选中行悬停「…」按钮必须与选中底分层：btn={btn_sel:?} row={row_sel_bg:?} ratio={:.3}",
            queue_paint_contrast(btn_sel, row_sel_bg)
        );
    })
    .expect("sample queue more-button hover paint");
}

#[gpui_kit::test]
fn queue_row_keeps_only_primary_controls_and_one_more_menu(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("row-controls.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.queue.find_task_mut(&id).expect("row").language = "zh".to_owned();
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
        window.render_frame(cx);

        assert_eq!(
            window.find_all(format!("run-row-{id}")).len(),
            1,
            "开始/停止要常驻"
        );
        assert_eq!(window.find_all(format!("lang-{id}")).len(), 1, "语言要常驻");
        let more = window.find(format!("more-{id}"));
        assert_eq!(more.label(), Some(t(L::TASK_MORE)), "「…」必须有可读的名字");

        window.right_click(format!("row-{id}"), cx);
    })
    .expect("right click the row");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("popup-menu").is_some(), "右键应该打开菜单");
        for label in [
            t(L::TASK_START),
            t(L::QUEUE_HOTWORDS),
            t(L::TASK_OPEN_DIR),
            t(L::TASK_REMOVE),
        ] {
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(label)
                    .is_some(),
                "右键菜单里缺少 {label}"
            );
        }
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::SCRIPT_ATTACH))
                .is_none(),
            "自动页行菜单不该有挂文稿入口，挂载在文稿匹配页"
        );
        window.within("popup-menu").press("escape", cx);
    })
    .expect("inspect the context menu");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_none(),
            "Esc 要能关掉右键菜单"
        );

        window.click(format!("more-{id}"), cx);
    })
    .expect("open the more menu");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for label in [t(L::QUEUE_HOTWORDS), t(L::TASK_OPEN_DIR), t(L::TASK_REMOVE)] {
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(label)
                    .is_some(),
                "「…」菜单里缺少 {label}"
            );
        }
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::TASK_START))
                .is_none(),
            "「…」菜单不该重复已常驻的开始按钮"
        );
        window.within("popup-menu").press("escape", cx);
    })
    .expect("inspect the more menu");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row = window.within(format!("row-{id}"));
        for gone in [
            format!("hw-{id}"),
            format!("tr-{id}"),
            format!("open-{id}"),
            format!("remove-{id}"),
        ] {
            assert!(
                row.try_find(gone.clone()).is_none(),
                "{gone} 不该再常驻在行上"
            );
        }
    })
    .expect("check the row controls");
}

#[gpui_kit::test]
fn failed_row_shows_the_full_error_with_copy_and_retry(cx: &mut TestAppContext) {
    use crate::app::task::TaskStatus;
    use crate::i18n::{L, t};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("failed-row.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    let message = "解码失败：ffmpeg 退出码 1（D:/tmp/broken.wav）".to_owned();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let task = app.queue.find_task_mut(&id).expect("row");
            task.status = TaskStatus::Error;
            task.error = Some(message.clone());
            app.select(&id, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    let read = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
            window.render_frame(cx);
            (
                window
                    .try_find(format!("err-text-{id}"))
                    .and_then(|snapshot| snapshot.label().map(str::to_owned)),
                window.try_find(format!("err-copy-{id}")).is_some(),
                window.try_find(format!("err-retry-{id}")).is_some(),
            )
        })
        .expect("render detail panel")
    };

    let (text, copy, retry) = read(cx);
    assert_eq!(text.as_deref(), Some(message.as_str()), "原文要完整展示");
    assert!(copy, "失败块要有复制按钮");
    assert!(retry, "失败块要有重试按钮");
    cx.update_window(handle, |_, window, _| {
        assert_eq!(
            window.find(format!("err-retry-{id}")).label(),
            Some(t(L::QUEUE_ERROR_RETRY)),
            "失败（非中断）的行的动作叫「重试」，不是「开始」"
        );
        assert_eq!(
            window
                .within(format!("row-{id}"))
                .find(format!("run-row-{id}"))
                .label(),
            Some(t(L::QUEUE_ERROR_RETRY)),
            "行上的按钮与详情面板必须同一个动词"
        );
    })
    .expect("read the retry verbs");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.queue.find_task_mut(&id).expect("row").interrupted = true;
            cx.notify();
        });
    });
    let (text, copy, retry) = read(cx);
    assert_eq!(text, None, "中断的任务不该显示错误块");
    assert!(!copy && !retry);
}

#[gpui_kit::test]
fn right_clicking_a_row_selects_it_before_the_menu_opens(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let first = dir.join("right-click-a.wav");
    let second = dir.join("right-click-b.wav");
    std::fs::write(&first, b"stub").ok();
    std::fs::write(&second, b"stub").ok();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![first, second], cx);
        });
    });
    let ids: Vec<String> = cx.update(|cx| {
        app.read(cx)
            .tasks()
            .iter()
            .map(|task| task.id.clone())
            .collect()
    });
    assert_eq!(ids.len(), 2, "两行才看得出「点哪行选哪行」");
    cx.update(|cx| app.update(cx, |app, cx| app.select(&ids[0], cx)));

    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
        window.render_frame(cx);
    })
    .expect("render the queue");

    cx.update_window(handle, |_, window, cx| {
        window.right_click(format!("row-{}", ids[1]), cx);
    })
    .expect("right click the second row");
    cx.run_until_parked();

    cx.update(|cx| {
        assert_eq!(
            app.read(cx).selected_id(),
            Some(ids[1].as_str()),
            "右键必须先选中被点的那一行，再开菜单"
        );
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_some(),
            "右键仍要能打开菜单（选中不能把事件吞掉）"
        );
        window.within("popup-menu").press("escape", cx);
    })
    .expect("inspect the context menu");
}

#[gpui_kit::test]
fn row_menu_carries_retry_copy_error_and_the_output_folder(cx: &mut TestAppContext) {
    use crate::app::task::TaskStatus;
    use crate::i18n::{L, t};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("menu-items.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    let message = "解码失败：ffmpeg 退出码 1".to_owned();
    let output = dir.join("menu-items.srt");
    std::fs::write(&output, b"1\n").ok();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let task = app.queue.find_task_mut(&id).expect("row");
            task.status = TaskStatus::Error;
            task.error = Some(message.clone());
            cx.notify();
        });
    });

    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let open_menu = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
            window.render_frame(cx);
            window.click(format!("more-{id}"), cx);
        })
        .expect("open the more menu");
    };

    open_menu(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for label in [t(L::COPY_ERROR), t(L::TASK_OPEN_DIR)] {
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(label)
                    .is_some(),
                "失败行菜单里缺少 {label}"
            );
        }
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::QUEUE_ERROR_RETRY))
                .is_none(),
            "失败行的「…」菜单不该重复已常驻的重试按钮"
        );
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::TASK_OPEN_OUTPUT_DIR))
                .is_none(),
            "还没有输出文件，不该出现「打开输出所在文件夹」"
        );
        window.within("popup-menu").press("escape", cx);
    })
    .expect("inspect the failed row menu");
    cx.run_until_parked();

    open_menu(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        click_menu_label(window, cx, t(L::COPY_ERROR));
    })
    .expect("click copy error");
    cx.run_until_parked();
    let (copied, notice) = cx.update(|cx| {
        (
            cx.read_from_clipboard().and_then(|item| item.text()),
            app.read(cx).notice.as_ref().map(|n| n.text.clone()),
        )
    });
    assert_eq!(
        copied.as_deref(),
        Some(message.as_str()),
        "菜单里的复制必须给出错误原文"
    );
    assert_eq!(
        notice.as_deref(),
        Some(t(L::ERROR_COPIED)),
        "复制之后要给一条确认"
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let task = app.queue.find_task_mut(&id).expect("row");
            task.status = TaskStatus::Done;
            task.error = None;
            task.output_file = Some(output);
            cx.notify();
        });
    });
    open_menu(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::TASK_OPEN_OUTPUT_DIR))
                .is_some(),
            "已完成且有输出文件时必须能定位它"
        );
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::COPY_ERROR))
                .is_none(),
            "已完成的行不再有「复制错误信息」"
        );
        window.within("popup-menu").press("escape", cx);
    })
    .expect("inspect the done row menu");
}

#[gpui_kit::test]
fn segmented_controls_use_arrows_and_a_single_tab_stop(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            app.update_settings(cx, |s| s.backend = "auto".to_owned());
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1280.0, 720.0);
    let executor = cx.executor();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("backend-0", cx);
    })
    .expect("click the first backend cell");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("backend-0").focused(),
            Some(true),
            "鼠标点中的那一格要拿到焦点"
        );
    })
    .expect("check focus after click");

    cx.update_window(handle, |_, window, cx| window.press("right", cx))
        .expect("press right");
    cx.update(|cx| {
        assert_eq!(
            app.read(cx).settings().backend,
            "gpu",
            "右方向键必须把选中项移到下一格"
        );
    });
    let duration = cx.update(|cx| {
        use gpui_kit::component::ActiveTheme as _;
        cx.theme().motion_tokens().duration_normal
    });
    executor.advance_clock(duration * 2);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("backend-1").focused(),
            Some(true),
            "焦点跟随选中"
        );
        assert_eq!(window.find("backend-0").focused(), Some(false));
        let cell = window.find("backend-1").bounds();
        let thumb = window.find("seg-thumb-backend").bounds();
        assert!(
            (f32::from(thumb.origin.x) - f32::from(cell.origin.x)).abs() <= 0.5,
            "选中块必须停在第二格上"
        );
    })
    .expect("render after the arrow key");

    cx.update_window(handle, |_, window, cx| window.press("tab", cx))
        .expect("press tab");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for id in ["backend-0", "backend-1", "backend-2"] {
            assert_ne!(
                window.find(id).focused(),
                Some(true),
                "Tab 不该停在组里的 {id} 上：整组只有一个停靠点"
            );
        }
    })
    .expect("check tab stop after leaving the group");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| s.backend = "auto".to_owned());
        });
    });
}

#[gpui_kit::test]
fn queue_blank_area_menu_acts_on_the_whole_queue(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("blank-area.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Queue;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let wrap = window.find("queue-list-wrap").bounds();
        let offset = point(wrap.size.width / 2.0, wrap.size.height - px(12.0));
        right_click_at(window, "queue-list-wrap", offset, cx);
    })
    .expect("right click the blank area");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_some(),
            "列表空白处右键要能打开菜单"
        );
        for label in [
            t(L::QUEUE_ADD_MEDIA),
            t(L::QUEUE_START_ALL),
            t(L::QUEUE_CLEAR),
        ] {
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(label)
                    .is_some(),
                "空白区菜单里缺少 {label}"
            );
        }
        assert_eq!(
            window
                .within("popup-menu")
                .find_by_label(t(L::QUEUE_START_ALL))
                .disabled(),
            window.within("oneasr-root").find("start-all").disabled(),
            "空白区菜单的「全部开始」与工具栏按钮必须同一套禁用条件"
        );
        window.within("popup-menu").press("escape", cx);
    })
    .expect("inspect the blank area menu");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_none(),
            "Esc 要能关掉空白区菜单"
        );
        window.right_click(format!("row-{id}"), cx);
    })
    .expect("right click the row");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::TASK_REMOVE))
                .is_some(),
            "行的右键菜单必须仍然是行命令"
        );
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::SCRIPT_ATTACH))
                .is_none(),
            "自动页行菜单不该有挂文稿入口"
        );
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::QUEUE_ADD_MEDIA))
                .is_none(),
            "行的右键不能落到空白区菜单上（最近的那一层先开）"
        );
        window.within("popup-menu").press("escape", cx);
    })
    .expect("inspect the row menu");
}

#[gpui_kit::test]
fn queue_toolbar_puts_primary_start_rightmost_and_separates_clear(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("toolbar-order.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1000.0, 700.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let clear = window.find("clear-all").bounds();
        let add = window.find("add-media").bounds();
        let start = window.find("start-all").bounds();
        assert!(
            clear.left() < add.left(),
            "清空必须在添加之前：clear={clear:?} add={add:?}"
        );
        assert!(
            add.left() < start.left(),
            "全部开始必须在最右：add={add:?} start={start:?}"
        );
    })
    .expect("measure queue toolbar order");
}

#[gpui_kit::test]
fn page_level_scrollbars_stay_outside_the_content_cards_with_transparent_track(
    cx: &mut TestAppContext,
) {
    use gpui_kit::component::Theme;
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        assert_eq!(
            Theme::global(cx).scrollbar.a,
            0.0,
            "悬浮滚动条轨道必须透明，避免画不透明色带切掉卡片边框与数字"
        );
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            cx.notify();
        });
    });

    let handle = open_sized_window(cx, &app, 880.0, 560.0);
    let gutter = crate::design::tokens::size::SCROLLBAR_GUTTER;
    for (w, h, label) in [(880.0, 560.0, "Compact 880"), (1360.0, 760.0, "Wide 1360")] {
        cx.simulate_window_resize(handle, gpui_kit::size(px(w), px(h)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let scroll = window.find("settings-scroll").bounds();
            let card = window.find("settings-block-system").bounds();
            assert!(
                f32::from(scroll.right()) - f32::from(card.right()) >= gutter - 0.5,
                "{label}：设置页卡片右侧必须给窗口边缘滚动条留出 ≥{gutter}px：scroll={scroll:?}, card={card:?}"
            );
        })
        .expect("measure settings scrollbar clearance");
    }
}

#[gpui_kit::test]
fn progress_components_expose_raw_targets_and_loading(cx: &mut TestAppContext) {
    use crate::app::task::TaskStatus;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    clear_rows(cx, &app);
    let media = pin_data_root().join("progress-motion.wav");
    std::fs::write(&media, b"stub").unwrap();
    let id = cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
            let id = app.tasks()[0].id.clone();
            app.select(&id, cx);
            app.queue.find_task_mut(&id).unwrap().status = TaskStatus::Processing;
            app.runner.set_test_progress(&id, None);
            id
        })
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    gpui_kit::VisualTestContext::from_window(handle, cx).simulate_accessibility_activation();
    cx.run_until_parked();
    // Progress 的无障碍值是传入的目标，加载态没有数值。切换目标时不推进时钟。
    for fraction in [None, Some(0.25), Some(0.75)] {
        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, _| app.runner.set_test_progress(&id, fraction));
            window.render_frame(cx);
            let tree: serde_json::Value =
                serde_json::from_str(&window.debug_a11y_tree_json().unwrap()).unwrap();
            let bars: Vec<_> = tree["nodes"]
                .as_object()
                .unwrap()
                .values()
                .filter(|node| node["aria"]["role"] == "ProgressIndicator")
                .collect();
            assert_eq!(bars.len(), 2, "{bars:?}");
            for key in [
                "status-run-progress".to_owned(),
                format!("queue-detail-progress-{id}"),
            ] {
                let bar = bars
                    .iter()
                    .find(|bar| {
                        bar["element_id"]
                            .as_str()
                            .is_some_and(|name| name.contains(&key))
                    })
                    .unwrap_or_else(|| panic!("缺少进度条 {key}"));
                assert_eq!(
                    bar["aria"]["numeric_value"].as_f64(),
                    fraction.map(|f| f64::from(f) * 100.0),
                    "{bar}"
                );
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn row_progress_tracks_theme_transition(cx: &mut TestAppContext) {
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{Context, Empty, Entity, IntoElement, Render, Window, px, size};

    struct Row(Entity<crate::app::OneAsrApp>, Option<f32>);
    impl Render for Row {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.1 = self
                .0
                .update(cx, |app, cx| app.displayed_fraction(window, cx));
            Empty
        }
    }

    let app = fresh_app(cx);
    let (duration, midpoint) = cx.update(|cx| {
        app.update(cx, |app, _| app.runner.set_test_progress("row", Some(0.0)));
        let motion = cx.theme().motion_tokens();
        (motion.duration_normal, motion.easing_move.sample(0.5))
    });
    let handle = cx.open_window(size(px(100.), px(100.)), |_, _| Row(app.clone(), None));
    cx.run_until_parked();
    cx.update(|cx| app.update(cx, |app, _| app.runner.set_test_progress("row", Some(1.0))));
    let sample = |cx: &mut TestAppContext| {
        handle.update(cx, |_, window, _| window.refresh()).unwrap();
        handle.update(cx, |row, _, _| row.1.unwrap()).unwrap()
    };
    assert_eq!(sample(cx), 0.0);
    cx.executor().advance_clock(duration / 2);
    let mid = sample(cx);
    assert!((mid - midpoint).abs() < 0.001, "{mid} != {midpoint}");
    cx.executor().advance_clock(duration / 2);
    assert_eq!(sample(cx), 1.0);
}

#[gpui_kit::test]
fn queue_multi_select_floating_bar_batch_actions_and_undo(cx: &mut TestAppContext) {
    use crate::app::task::TaskPageKind;
    use crate::i18n::{self, L, t};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(crate::bind_app_keys);
    let dir = pin_data_root();
    let files: Vec<_> = ["ms-a.wav", "ms-b.wav", "ms-c.wav"]
        .into_iter()
        .map(|name| {
            let p = dir.join(name);
            std::fs::write(&p, b"stub").ok();
            p
        })
        .collect();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(files, cx);
        });
    });
    let ids: Vec<String> =
        cx.update(|cx| app.read(cx).tasks().iter().map(|t| t.id.clone()).collect());
    assert_eq!(ids.len(), 3);

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("queue-batch-bar").is_none());
        window.click(format!("queue-check-{}", ids[0]), cx);
        window.click(format!("queue-check-{}", ids[2]), cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).selected_count_for(TaskPageKind::Auto), 2);
        assert!(window.try_find("queue-batch-bar").is_some());
        assert!(window.try_find("queue-detail-multi").is_some());
        assert!(window.try_find("queue-batch-select-all").is_some());

        // 右键已多选行：保留多选并弹出批量菜单。
        window.right_click(format!("row-{}", ids[2]), cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).selected_count_for(TaskPageKind::Auto), 2);
        let lang = app.read(cx).ui_lang();
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(&i18n::start_selected_in(lang, 2))
                .is_some()
        );
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(&i18n::remove_selected_in(lang, 2))
                .is_some()
        );
        window.within("popup-menu").press("escape", cx);
        window.render_frame(cx);
    })
    .unwrap();

    // 先让批量栏进场可见，再切回单选验证 100ms 退场影子和零尾帧。
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.update_window(handle, |_, window, cx| {
        window.simulate_next_frame(cx);
        window.render_frame(cx);

        // 右键未选中行：切换为单选，浮动批量栏立刻退场。
        window.right_click(format!("row-{}", ids[1]), cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).selected_count_for(TaskPageKind::Auto), 1);
        assert_eq!(app.read(cx).selected_id(), Some(ids[1].as_str()));
        window.within("popup-menu").press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("queue-batch-bar").is_none());
        assert!(window.try_find("queue-batch-bar-exiting").is_some());
    })
    .unwrap();

    // 退场结束后卸载且 0 尾帧。
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.update_window(handle, |_, window, cx| {
        window.simulate_next_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("queue-batch-bar-exiting").is_none());
    })
    .unwrap();

    // Ctrl/Cmd+A 全选、浮动栏批量改语言、Delete 批量删 + Ctrl+Z 撤销恢复、Esc 退出多选。
    let select_all_key = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("row-{}", ids[0]), cx);
        window.render_frame(cx);
        window.press(select_all_key, cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).selected_count_for(TaskPageKind::Auto), 3);
        assert!(window.try_find("queue-batch-bar").is_some());
        assert!(window.try_find("queue-batch-select-all").is_none());

        // 批量设置语言为英语。
        window.click("queue-batch-lang", cx);
        window.render_frame(cx);
        let en_label = i18n::source_language_label("en", app.read(cx).ui_lang());
        click_menu_label(window, cx, &en_label);
        window.render_frame(cx);
        assert!(app.read(cx).tasks().iter().all(|t| t.language == "en"));

        // Delete 批量删除并 Ctrl+Z 一次性撤销。
        window.press("delete", cx);
        window.render_frame(cx);
        assert!(app.read(cx).tasks().is_empty());
        window.press("ctrl-z", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).tasks().len(), 3);
        assert_eq!(app.read(cx).selected_count_for(TaskPageKind::Auto), 3);

        // Esc 折叠回单选，浮动栏卸载。
        window.press("escape", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).selected_count_for(TaskPageKind::Auto), 1);
        assert!(window.try_find("queue-batch-bar").is_none());
        let _ = t(L::QUEUE_SELECT_ALL);
    })
    .unwrap();
}

#[gpui_kit::test]
fn queue_left_mouse_drag_swipe_selects_backtracks_and_unchecks(cx: &mut TestAppContext) {
    use crate::app::task::TaskPageKind;
    use gpui_kit::MouseButton;
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let files: Vec<_> = ["sw-a.wav", "sw-b.wav", "sw-c.wav", "sw-d.wav"]
        .into_iter()
        .map(|name| {
            let p = dir.join(name);
            std::fs::write(&p, b"stub").ok();
            p
        })
        .collect();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(files, cx);
        });
    });
    let ids: Vec<String> =
        cx.update(|cx| app.read(cx).tasks().iter().map(|t| t.id.clone()).collect());
    assert_eq!(ids.len(), 4);

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row_pt = |window: &mut gpui_kit::Window, id: &str| {
            let b = window.find(format!("row-{id}")).bounds();
            gpui_kit::point(b.origin.x + gpui_kit::px(120.0), b.center().y)
        };
        let p0 = row_pt(window, &ids[0]);
        let p1 = row_pt(window, &ids[1]);
        let p2 = row_pt(window, &ids[2]);
        let p3 = row_pt(window, &ids[3]);

        // 按住左键从第 0 行滑到第 3 行，再回退到第 2 行后松开。
        window.pointer_move(p0, None, cx);
        window.pointer_down(p0, MouseButton::Left, cx);
        window.pointer_move(p1, Some(MouseButton::Left), cx);
        window.pointer_move(p3, Some(MouseButton::Left), cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).selected_ids_for(TaskPageKind::Auto), ids);

        window.pointer_move(p2, Some(MouseButton::Left), cx);
        window.pointer_up(p2, MouseButton::Left, cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).selected_ids_for(TaskPageKind::Auto),
            vec![ids[0].clone(), ids[1].clone(), ids[2].clone()],
            "松开左键后必须保留滑选范围，不能被单击事件清空或塌缩"
        );
        assert!(window.try_find("queue-batch-bar").is_some());

        // 从已选中的第 2 行复选框向上滑到第 1 行复选框：批量取消这两行，只留第 0 行。
        let c2 = window
            .find(format!("queue-check-{}", ids[2]))
            .bounds()
            .center();
        let c1 = window
            .find(format!("queue-check-{}", ids[1]))
            .bounds()
            .center();
        window.pointer_move(c2, None, cx);
        window.pointer_down(c2, MouseButton::Left, cx);
        window.pointer_move(c1, Some(MouseButton::Left), cx);
        window.pointer_up(c1, MouseButton::Left, cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).selected_ids_for(TaskPageKind::Auto),
            vec![ids[0].clone()],
            "从已选复选框滑动必须批量反选划过的行"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn processing_row_survives_remove_and_delete_without_stopping(cx: &mut TestAppContext) {
    use crate::app::session::JobState;
    use crate::app::task::TaskStatus;
    use crate::i18n::{L, t};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(crate::bind_app_keys);
    let media = pin_data_root().join("locked-run.wav");
    std::fs::write(&media, b"stub").unwrap();
    clear_rows(cx, &app);
    let id = cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
            let id = app.tasks()[0].id.clone();
            app.queue.find_task_mut(&id).unwrap().status = TaskStatus::Processing;
            app.select(&id, cx);
            assert!(
                app.runner.arm_session_for_test(&id),
                "测试要先把会话拨到 Running，否则 StopTask 不会留下 Cancelling"
            );
            id
        })
    });

    let still_running = |cx: &mut TestAppContext, why: &str| {
        cx.update(|cx| {
            let app = app.read(cx);
            assert_eq!(app.tasks().len(), 1, "{why}：行必须还在");
            assert_eq!(app.tasks()[0].id, id);
            assert_eq!(app.tasks()[0].status, TaskStatus::Processing);
            assert!(
                matches!(
                    app.runner.session_state_for_test(),
                    JobState::Running { .. }
                ),
                "{why}：不得发出 StopTask，会话应仍是 Running，实际 {:?}",
                app.runner.session_state_for_test()
            );
            assert_eq!(
                app.notice.as_ref().map(|notice| notice.text.as_str()),
                Some(t(L::WHY_LOCKED)),
                "{why}：拒绝删除时要用和批量删除同一句原因"
            );
        });
    };

    cx.update(|cx| app.update(cx, |app, cx| app.remove_task(&id, cx)));
    still_running(cx, "remove_task");

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.press("delete", cx);
    })
    .expect("press delete");
    still_running(cx, "Delete");
}

#[gpui_kit::test]
fn queue_batch_bar_leaves_the_last_row_clear_when_scrolled_to_the_end(cx: &mut TestAppContext) {
    use crate::app::task::TaskPageKind;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let files: Vec<_> = (0..18)
        .map(|ix| {
            let path = dir.join(format!("tail-{ix}.wav"));
            std::fs::write(&path, b"stub").unwrap();
            path
        })
        .collect();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(files, cx);
        });
    });
    let ids: Vec<String> = cx.update(|cx| {
        app.read(cx)
            .tasks()
            .iter()
            .map(|task| task.id.clone())
            .collect()
    });
    assert!(ids.len() >= 18);

    // 加入文件会把列表滚到最后一条，开头的行不在虚拟列表里，点不到。
    // 直接选中末尾两行，再滚到底，量的就是被批量栏挡住的那一条。
    let last = ids.len() - 1;
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.toggle_select_row(TaskPageKind::Auto, &ids[last - 1], cx);
            app.toggle_select_row(TaskPageKind::Auto, &ids[last], cx);
        });
    });

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("queue-batch-bar").is_some());
        app.update(cx, |app, _| app.queue_scroll.scroll_to_bottom());
        window.render_frame(cx);
        window.render_frame(cx);
        let row = window.find(format!("row-{}", ids[last])).bounds();
        let bar = window.find("queue-batch-bar").bounds();
        let row_bottom = f32::from(row.origin.y) + f32::from(row.size.height);
        let bar_top = f32::from(bar.origin.y);
        assert!(
            row_bottom <= bar_top + 1.0,
            "滚到底后末行必须停在批量栏上方：row_bottom={row_bottom} bar_top={bar_top}"
        );
        assert_eq!(app.read(cx).selected_count_for(TaskPageKind::Auto), 2);
    })
    .expect("scroll queue to the end");
}

#[gpui_kit::test]
fn long_queue_status_truncates_inside_fixed_status_column(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("long-status.wav");
    std::fs::write(&media, b"stub").unwrap();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
            let id = app.tasks()[0].id.clone();
            let task = app.queue.find_task_mut(&id).unwrap();
            task.interrupted = true;
            task.resume_hint = Some("非常长的状态文案".repeat(8));
            app.select(&id, cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        for container in [
            format!("queue-status-{id}"),
            "queue-detail-status".to_owned(),
        ] {
            let outer = window.find(container.clone()).bounds();
            let left = f32::from(outer.origin.x);
            let right = left + f32::from(outer.size.width);
            for element in window.within(container.clone()).elements() {
                let b = element.bounds();
                let l = f32::from(b.origin.x);
                let r = l + f32::from(b.size.width);
                assert!(
                    l >= left - 0.5 && r <= right + 0.5,
                    "{container} 里状态文本溢出固定宽度：{:?} at {b:?} outer={outer:?}",
                    element.path()
                );
            }
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn queue_batch_bar_fits_at_minimum_window_width(cx: &mut TestAppContext) {
    use crate::app::task::TaskPageKind;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let files: Vec<_> = ["qfit-a.wav", "qfit-b.wav", "qfit-c.wav"]
        .into_iter()
        .map(|name| {
            let p = dir.join(name);
            std::fs::write(&p, b"stub").unwrap();
            p
        })
        .collect();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.set_ui_language("en", cx);
            app.add_paths(files, cx);
            let first = app.tasks()[0].id.clone();
            let second = app.tasks()[1].id.clone();
            app.toggle_select_row(TaskPageKind::Auto, &first, cx);
            app.toggle_select_row(TaskPageKind::Auto, &second, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 880.0, 560.0);
    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        window.render_frame(cx);
        window.render_frame(cx);
        let bar = window.find("queue-batch-bar").bounds();
        let wrap = window.find("queue-list-wrap").bounds();
        assert!(
            f32::from(bar.origin.x) >= f32::from(wrap.origin.x) - 0.5
                && f32::from(bar.origin.x) + f32::from(bar.size.width)
                    <= f32::from(wrap.origin.x) + f32::from(wrap.size.width) + 0.5,
            "批量栏必须收在窗口内：bar={bar:?} wrap={wrap:?}"
        );
        for element in window.within("queue-batch-bar").elements() {
            let b = element.bounds();
            assert!(
                f32::from(b.origin.x) >= f32::from(bar.origin.x) - 0.5
                    && f32::from(b.origin.x) + f32::from(b.size.width)
                        <= f32::from(bar.origin.x) + f32::from(bar.size.width) + 0.5,
                "批量栏控件溢出被裁切：{:?} at {b:?} bar={bar:?}",
                element.path()
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn done_row_button_detail_and_menu_share_retranscribe_semantics(cx: &mut TestAppContext) {
    use crate::app::task::{TaskPageKind, TaskStatus};
    use crate::i18n::L;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let mut paths = Vec::new();
    for name in ["done-a.wav", "done-b.wav", "done-c.wav"] {
        let path = dir.join(name);
        std::fs::write(&path, b"stub").unwrap();
        paths.push(path);
    }
    clear_rows(cx, &app);
    let ids: Vec<String> = cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(paths, cx);
            app.notice = None;
            app.tasks().iter().map(|t| t.id.clone()).collect()
        })
    });
    assert_eq!(ids.len(), 3);
    let lang = cx.update(|cx| app.read(cx).ui_lang());

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = crate::ui::Screen::Queue;
            app.select(&ids[0], cx);
            app.queue.find_task_mut(&ids[0]).unwrap().status = TaskStatus::Done;
            let err = app.queue.find_task_mut(&ids[1]).unwrap();
            err.status = TaskStatus::Error;
            err.error = Some("decode failed".into());
            let interrupted = app.queue.find_task_mut(&ids[2]).unwrap();
            interrupted.status = TaskStatus::Pending;
            interrupted.interrupted = true;
            cx.notify();
        });
    });

    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let label_of = |cx: &mut TestAppContext, id: String| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.find(id).label().map(str::to_owned)
        })
        .unwrap()
    };

    let expected_done = L::TASK_RETRANSCRIBE.get(lang);
    assert_eq!(
        label_of(cx, format!("run-row-{}", ids[0])).as_deref(),
        Some(expected_done)
    );
    assert_eq!(
        label_of(cx, format!("run-detail-{}", ids[0])).as_deref(),
        Some(expected_done)
    );

    // 右键菜单与行内按钮共用文案。
    cx.update_window(handle, |_, window, cx| {
        window.right_click(format!("row-{}", ids[0]), cx);
        window.render_frame(cx);
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(expected_done)
                .is_some(),
            "右键菜单也要有重新转写项"
        );
        window.within("popup-menu").press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();

    // 错误重试与中断续跑保留各自文案。
    assert_eq!(
        label_of(cx, format!("run-row-{}", ids[1])).as_deref(),
        Some(L::QUEUE_ERROR_RETRY.get(lang))
    );
    assert_eq!(
        label_of(cx, format!("run-row-{}", ids[2])).as_deref(),
        Some(L::TASK_CONTINUE.get(lang))
    );
    // 确认 Done 任务仍是 Auto 页，不受其他页影响。
    assert_eq!(
        cx.update(|cx| app.read(cx).tasks()[0].page_kind()),
        TaskPageKind::Auto
    );
}

#[gpui_kit::test]
fn queue_detail_without_selection_shows_running_progress_without_stealing_selection(
    cx: &mut TestAppContext,
) {
    use crate::app::task::{TaskPageKind, TaskStatus};
    use crate::i18n::L;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media_a = dir.join("x04-running-a.wav");
    let media_b = dir.join("x04-running-b.wav");
    std::fs::write(&media_a, b"stub").unwrap();
    std::fs::write(&media_b, b"stub").unwrap();

    let (id0, _id1) = cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media_a.clone(), media_b.clone()], cx);
            app.notice = None;
            app.clear_selection(cx);
            let a = app.tasks()[0].id.clone();
            let b = app.tasks()[1].id.clone();
            let task = app.queue.find_task_mut(&a).unwrap();
            task.status = TaskStatus::Processing;
            task.output_file = Some(dir.join("prev-output.srt"));
            app.runner.set_test_progress(&a, Some(0.5));
            app.screen = crate::ui::Screen::Queue;
            cx.notify();
            (a, b)
        })
    });

    let lang = cx.update(|cx| app.read(cx).ui_lang());
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("queue-detail-running").is_some(),
            "无选中且有运行任务时详情栏要展示只读进度"
        );
        assert!(
            window
                .try_find(format!("queue-detail-progress-{id0}"))
                .is_some(),
            "只读进度条要挂载"
        );
        let stage = window
            .find("queue-detail-stage-label")
            .label()
            .map(str::to_owned);
        assert!(
            stage.is_some_and(|s| !s.is_empty()),
            "只读进度要显示阶段文案"
        );
        let output = window
            .find("queue-detail-output-file")
            .label()
            .map(str::to_owned)
            .unwrap_or_default();
        assert!(
            output.contains(L::QUEUE_PREVIOUS_OUTPUT.get(lang))
                && output.contains("prev-output.srt"),
            "重跑时旧输出要标为上次输出：{output}"
        );
        assert!(
            window.try_find(format!("run-detail-{id0}")).is_none(),
            "只读进度详情不放启动/重跑按钮"
        );
        assert!(
            window.try_find(format!("stop-detail-{id0}")).is_none(),
            "只读进度详情不放停止按钮"
        );
    })
    .unwrap();
    assert!(
        cx.update(|cx| app.read(cx).selected_id().is_none()),
        "展示运行进度绝不能偷偷选中该行"
    );
    assert_eq!(
        cx.update(|cx| app.read(cx).selected_count_for(TaskPageKind::Auto)),
        0
    );

    // 用户随后主动选中该行：恢复普通详情；任务完成后旧输出不再标「上次输出」。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.select(&id0, cx);
            cx.notify();
        });
    });
    let during_rerun = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .find("queue-detail-output-file")
                .label()
                .map(str::to_owned)
                .unwrap_or_default()
        })
        .unwrap();
    assert!(
        during_rerun.contains(L::QUEUE_PREVIOUS_OUTPUT.get(lang)),
        "选中态重跑中同样标上次输出：{during_rerun}"
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.queue.find_task_mut(&id0).unwrap().status = TaskStatus::Done;
            cx.notify();
        });
    });
    let after_done = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .find("queue-detail-output-file")
                .label()
                .map(str::to_owned)
                .unwrap_or_default()
        })
        .unwrap();
    assert!(
        after_done.contains(L::QUEUE_OUTPUT_FILE.get(lang)),
        "完成态恢复普通输出文件标签：{after_done}"
    );
    assert!(!after_done.contains(L::QUEUE_PREVIOUS_OUTPUT.get(lang)));
}

#[gpui_kit::test]
fn selection_slot_exposes_single_checkbox_in_accessibility_tree(cx: &mut TestAppContext) {
    use crate::app::task::TaskPageKind;
    use crate::i18n::L;
    use gpui_kit::{Role, test::TestWindowExt as _};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let mut paths = Vec::new();
    for name in ["x05-q0.wav", "x05-q1.wav"] {
        let path = dir.join(name);
        std::fs::write(&path, b"stub").unwrap();
        paths.push(path);
    }
    clear_rows(cx, &app);
    let ids: Vec<String> = cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(paths, cx);
            app.notice = None;
            app.screen = crate::ui::Screen::Queue;
            app.tasks().iter().map(|t| t.id.clone()).collect()
        })
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    gpui_kit::VisualTestContext::from_window(handle, cx).simulate_accessibility_activation();
    cx.run_until_parked();

    let check_a11y = |cx: &mut TestAppContext, expect_multi: bool| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let tree: serde_json::Value =
                serde_json::from_str(&window.debug_a11y_tree_json().unwrap()).unwrap();
            let nodes: Vec<&serde_json::Value> =
                tree["nodes"].as_object().unwrap().values().collect();
            for id in &ids {
                let slot = window.find(format!("queue-check-{id}"));
                assert_eq!(
                    slot.role(),
                    Some(Role::CheckBox),
                    "外层选择槽应是唯一可达 CheckBox"
                );
                assert_eq!(
                    slot.label(),
                    Some(L::QUEUE_TOGGLE_SELECT.get(oneasr_core::i18n::ui_lang()))
                );
                let inner = window.find(format!("queue-checkbox-{id}"));
                assert_eq!(
                    inner.role(),
                    None,
                    "内部视觉 Checkbox 不能再暴露 CheckBox 角色"
                );

                let cb_nodes: Vec<&&serde_json::Value> = nodes
                    .iter()
                    .filter(|n| n["aria"]["role"] == "CheckBox")
                    .filter(|n| {
                        n["element_id"]
                            .as_str()
                            .is_some_and(|s| s.contains(id.as_str()) && s.contains("check"))
                    })
                    .collect();
                assert_eq!(
                    cb_nodes.len(),
                    1,
                    "每行在无障碍树中必须恰好有一个选择 CheckBox：{cb_nodes:?}"
                );
                let el = cb_nodes[0]["element_id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                assert!(
                    el.contains(&format!("queue-check-{id}")) && !el.contains("queue-checkbox-"),
                    "{el}"
                );

                let b = slot.bounds();
                assert_eq!(f32::from(b.size.width), 40.0, "选择槽宽度不能因多选态改变");
                assert_eq!(f32::from(b.size.height), 40.0, "选择槽高度不能因多选态改变");
            }
            let all_inner: Vec<_> = nodes
                .iter()
                .filter(|n| n["aria"]["role"] == "CheckBox")
                .filter(|n| {
                    n["element_id"]
                        .as_str()
                        .is_some_and(|s| s.contains("queue-checkbox-"))
                })
                .collect();
            assert!(
                all_inner.is_empty(),
                "隐藏/内部 checkbox 不应出现在无障碍树：{all_inner:?}"
            );
            if expect_multi {
                assert_eq!(
                    window.find(format!("queue-check-{}", ids[0])).checked(),
                    Some(true)
                );
            } else {
                assert_eq!(
                    window.find(format!("queue-check-{}", ids[0])).checked(),
                    Some(false)
                );
            }
        })
        .expect("check selection a11y");
    };

    check_a11y(cx, false);

    // 进入多选（hover 常驻可见框）：仍然只有一个可达 CheckBox，尺寸不变。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.toggle_select_row(TaskPageKind::Auto, &ids[0], cx);
            app.toggle_select_row(TaskPageKind::Auto, &ids[1], cx);
            cx.notify();
        });
    });
    assert_eq!(
        cx.update(|cx| app.read(cx).selected_count_for(TaskPageKind::Auto)),
        2
    );
    check_a11y(cx, true);
}

#[gpui_kit::test]
fn model_loading_stage_is_indeterminate_and_recovers_determinate(cx: &mut TestAppContext) {
    use crate::app::task::TaskStatus;
    use crate::i18n::{self, L};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    clear_rows(cx, &app);
    let media = pin_data_root().join("loading-indeterminate.wav");
    std::fs::write(&media, b"stub").unwrap();
    cx.update(|cx| cx.set_reduce_motion(true));

    let id = cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.notice = None;
            app.add_paths(vec![media], cx);
            let id = app.tasks()[0].id.clone();
            app.queue.find_task_mut(&id).unwrap().status = TaskStatus::Processing;
            app.select(&id, cx);
            app.runner.start_test_run(&id);
            id
        })
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    gpui_kit::VisualTestContext::from_window(handle, cx).simulate_accessibility_activation();
    cx.run_until_parked();

    // 返回 (numeric_value, 全局 ElementId 路径)；Progress 的 ElementId 与可访问性一一对应。
    let bar_info =
        |cx: &mut TestAppContext, key: &str| -> (Option<f64>, Vec<gpui_kit::ElementId>) {
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.render_frame(cx);
                let tree: serde_json::Value =
                    serde_json::from_str(&window.debug_a11y_tree_json().unwrap()).unwrap();
                let matches: Vec<_> = tree["nodes"]
                    .as_object()
                    .unwrap()
                    .values()
                    .filter(|node| {
                        node["aria"]["role"] == "ProgressIndicator"
                            && node["element_id"]
                                .as_str()
                                .is_some_and(|name| name.contains(key))
                    })
                    .collect();
                assert_eq!(matches.len(), 1, "期望唯一的进度条 {key}：{matches:?}");
                let value = matches[0]["aria"]["numeric_value"].as_f64();
                let path = window.find(key.to_owned()).path().to_vec();
                (value, path)
            })
            .unwrap()
        };
    let detail_key = format!("queue-detail-progress-{id}");
    let lang = cx.update(|cx| app.read(cx).ui_lang());

    // 初始准备阶段（within = None）：详情与底栏进度条都是原生 loading（无数值），
    // 详情给出清晰提示而非假百分比。
    let (initial_detail, _) = bar_info(cx, &detail_key);
    assert_eq!(initial_detail, None, "准备阶段主进度必须为不确定态");
    cx.update_window(handle, |_, window, _| {
        assert!(window.try_find("queue-detail-loading-hint").is_some());
    })
    .unwrap();

    // 转写有明确比例后恢复 determinate，提示消失。
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.runner
                .note_test_stage("transcribing", "转写", Some((2, 4)), None);
        });
    });
    let (det_value, _) = bar_info(cx, &detail_key);
    assert!(
        det_value.is_some_and(|v| v > 0.0),
        "有比例后必须恢复 determinate"
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            use crate::design::tokens::layout;
            assert!(crate::ui::queue::detail_shows_main_progress(
                app,
                layout::Width::Wide
            ));
            assert!(crate::ui::queue::detail_shows_main_progress(
                app,
                layout::Width::Compact
            ));
            // 窄屏未选中不挂详情条，宽屏未选中仍挂 running_detail 主进度；非队列页不挂。
            app.clear_selection(cx);
            assert!(!crate::ui::queue::detail_shows_main_progress(
                app,
                layout::Width::Compact
            ));
            assert!(crate::ui::queue::detail_shows_main_progress(
                app,
                layout::Width::Wide
            ));
            app.screen = crate::ui::Screen::Models;
            assert!(!crate::ui::queue::detail_shows_main_progress(
                app,
                layout::Width::Wide
            ));
            app.screen = crate::ui::Screen::Queue;
            app.select(&id, cx);
        });
    });
    cx.update_window(handle, |_, window, _| {
        assert!(window.try_find("queue-detail-loading-hint").is_none());
    })
    .unwrap();

    // 加载 ASR：within = None，但累计 fraction 曾被推进到基准 → 仍必须 loading。
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.runner
                .note_test_stage("loading_asr", "加载识别模型", None, None);
        });
    });
    assert_eq!(
        bar_info(cx, &detail_key).0,
        None,
        "加载 ASR 详情必须 loading"
    );
    assert_eq!(
        bar_info(cx, "status-run-progress").0,
        None,
        "加载 ASR 底栏同样走 loading 不放假比例"
    );
    let cumulative = cx.update(|cx| app.read(cx).progress_fraction());
    assert!(
        cumulative.is_some_and(|v| v > 0.0),
        "行底累计进度保留真实 fraction：{cumulative:?}"
    );
    cx.update_window(handle, |_, window, _| {
        let hint = window.find("queue-detail-loading-hint");
        assert_eq!(hint.label(), Some(L::MODEL_LOADING_HINT.get(lang)));
        assert_eq!(
            window.find("queue-detail-stage-label").label(),
            Some("加载识别模型"),
            "0/无估计时只显示当前阶段文案，不提前宣布完成"
        );
    })
    .unwrap();

    // 加载时间轴模型同样不确定态；随后 aligning 可测后恢复 determinate。
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.runner
                .note_test_stage("loading_aligner", "加载时间轴模型", None, None);
        });
    });
    assert_eq!(
        bar_info(cx, &detail_key).0,
        None,
        "加载时间轴模型详情必须 loading"
    );
    assert_eq!(
        i18n::indeterminate_hint_in("loading_aligner", lang),
        L::MODEL_LOADING_HINT.get(lang)
    );

    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.runner
                .note_test_stage("aligning", "生成时间轴", Some((2, 10)), None);
        });
    });
    let (align_value, path_job_a) = bar_info(cx, &detail_key);
    let (status_before_job_switch, status_path_job_a) = bar_info(cx, "status-run-progress");
    assert!(align_value.is_some() && status_before_job_switch.is_some());

    // 同一任务重跑（同一 task.id，新 job_id）：动画身份（含作用域路径）必须重置，
    // 且新任务首帧直接落在新比例上；同任务内继续推进时路径保持不变。
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.runner
                .start_test_run(&app.selected_task().unwrap().id.clone());
            app.runner
                .note_test_stage("transcribing", "转写", Some((1, 8)), None);
        });
    });
    let (new_job_value, path_job_b) = bar_info(cx, &detail_key);
    assert!(new_job_value.is_some());
    assert_ne!(path_job_a, path_job_b, "跨 job 必须重置 Progress 动画身份");
    let (_, status_path_job_b) = bar_info(cx, "status-run-progress");
    assert_ne!(
        status_path_job_b, status_path_job_a,
        "底栏跨 job 也要重置动画身份"
    );
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.runner
                .note_test_stage("transcribing", "转写", Some((2, 8)), None);
        });
    });
    let (_, same_job_path) = bar_info(cx, &detail_key);
    assert_eq!(path_job_b, same_job_path, "同任务内动画身份保持稳定");

    cx.update(|cx| cx.set_reduce_motion(false));
}

#[gpui_kit::test]
fn equalizer_stays_in_status_slot_on_row_hover_and_reduce_motion(cx: &mut TestAppContext) {
    use crate::app::task::TaskStatus;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    clear_rows(cx, &app);
    let media = pin_data_root().join("eq-fixed-slot.wav");
    std::fs::write(&media, b"stub").unwrap();
    cx.update(|cx| cx.set_reduce_motion(false));

    let id = cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.notice = None;
            app.add_paths(vec![media], cx);
            let id = app.tasks()[0].id.clone();
            app.queue.find_task_mut(&id).unwrap().status = TaskStatus::Processing;
            app.runner.start_test_run(&id);
            app.runner
                .note_test_stage("transcribing", "转写", Some((2, 4)), None);
            id
        })
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    let bar_bounds = |cx: &mut TestAppContext, ix: usize| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.find(format!("row-eq-row-{id}-{ix}")).bounds()
        })
        .unwrap()
    };

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let eq_slot = window.find(format!("queue-eq-row-{id}")).bounds();
        let check = window.find(format!("queue-check-{id}")).bounds();
        let status_col = window.find(format!("queue-status-{id}")).bounds();
        let num = |v: gpui_kit::Pixels| f32::from(v);
        assert!(
            num(eq_slot.origin.x) >= num(check.origin.x) + num(check.size.width) - 1.0,
            "均衡器不能占行首选择框位置：eq={eq_slot:?} check={check:?}"
        );
        assert!(
            num(eq_slot.origin.x) >= num(status_col.origin.x) - 0.5
                && num(eq_slot.origin.x) + num(eq_slot.size.width)
                    <= num(status_col.origin.x) + num(status_col.size.width) + 0.5,
            "均衡器应在状态列固定槽内：eq={eq_slot:?} status={status_col:?}"
        );
        for ix in 0..3 {
            let b = window.find(format!("row-eq-row-{id}-{ix}")).bounds();
            assert!(num(b.size.height) > 1.0, "均衡柱必须实际绘制：{b:?}");
        }
    })
    .unwrap();

    let slot_before = cx
        .update_window(handle, |_, window, _| {
            window.find(format!("queue-eq-row-{id}")).bounds()
        })
        .unwrap();

    // 鼠标悬停行首选择框位置：均衡器不能被选择框顶掉，位置也不变。
    cx.update_window(handle, |_, window, cx| {
        window.hover(format!("queue-check-{id}"), cx);
        window.render_frame(cx);
        assert!(
            window.try_find(format!("queue-eq-row-{id}")).is_some(),
            "悬停行时状态前均衡器必须保留"
        );
        let after = window.find(format!("queue-eq-row-{id}")).bounds();
        assert_eq!(after, slot_before, "悬停前后均衡器槽位不能移动或缩放");
    })
    .unwrap();

    // reduce_motion：三根柱都是中性静态高度，时钟推进后仍不变。
    cx.update(|cx| cx.set_reduce_motion(true));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.draw(cx).clear(cx);
    })
    .unwrap();
    let heights_before = [
        bar_bounds(cx, 0).size.height,
        bar_bounds(cx, 1).size.height,
        bar_bounds(cx, 2).size.height,
    ];
    for h in heights_before {
        assert!(
            (f32::from(h) - 9.5).abs() < 0.5,
            "静态中性柱高应约 9.5px：{h:?}"
        );
    }
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    for (ix, before) in heights_before.into_iter().enumerate() {
        let after = bar_bounds(cx, ix).size.height;
        assert!(
            (f32::from(after) - f32::from(before)).abs() < 0.01,
            "reduce_motion 下柱高不能随时间变化：{before:?} -> {after:?}"
        );
    }
    cx.update(|cx| cx.set_reduce_motion(false));
}
