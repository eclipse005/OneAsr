use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;
use crate::app::subtitle_edit::SubtitleOpenRequest;
use crate::ui::Screen;

fn write_srt(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).ok();
    path
}

#[gpui_kit::test]
fn style_inspector_opens_and_preset_applies(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::subtitle::styled::AssAlignment;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "样式字幕.srt",
        "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n\n2\n00:00:01,200 --> 00:00:02,500\n好的。\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt.clone()), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let before = cx.update(|cx| app.read(cx).style_state().preview_frame_gen());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("se-inspector").is_none(),
            "检查器默认收起时不该在场"
        );
    })
    .expect("render without inspector");

    cx.update_window(handle, |_, window, cx| window.click("se-style-toggle", cx))
        .expect("click style toggle");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("se-inspector").is_some(),
            "点开样式开关后检查器应在场"
        );
        assert!(
            window.try_find("se-sample-box").is_some(),
            "样例盒应在检查器里（GPUI 布局量宽）"
        );
        assert!(window.try_find("se-preset-box").is_some(), "预设按钮应在场");
        assert!(
            window.try_find("se-align-grid").is_some(),
            "对齐九宫格应在场"
        );
    })
    .expect("render with inspector");

    // 点「黑底圆角」预设：背景盒真的打开（不是只画了个按钮）。
    cx.update_window(handle, |_, window, cx| window.click("se-preset-box", cx))
        .expect("click box preset");
    cx.run_until_parked();
    let enabled = cx.update(|cx| app.read(cx).subtitle_style.style.background.enabled);
    assert!(enabled, "黑底圆角预设后背景盒应开启");

    // 检查器是滚动列，对齐格在折行以下：先滚到底再点（真实用户路径同样要滚）。
    cx.update(|cx| {
        app.update(cx, |app, _cx| {
            app.subtitle_style
                .scroll
                .set_offset(gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(-1600.0)));
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
    })
    .expect("render scrolled inspector");
    // 对齐点到上中（8 号格）。
    cx.update_window(handle, |_, window, cx| window.click("se-align-8", cx))
        .expect("click alignment top-center");
    cx.run_until_parked();
    let alignment = cx.update(|cx| app.read(cx).subtitle_style.style.alignment);
    assert_eq!(alignment, AssAlignment::TopCenter);

    // 再点开关收起，检查器离场、条目表仍在（收起是真收起不是藏起来）。
    cx.update_window(handle, |_, window, cx| window.click("se-style-toggle", cx))
        .expect("click style toggle again");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("se-inspector").is_none(),
            "收起后检查器应离场"
        );
        assert!(
            window.try_find("cue-0").is_some(),
            "收起后条目表恢复全宽仍在"
        );
    })
    .expect("render collapsed again");
    assert_eq!(
        cx.update(|cx| app.read(cx).style_state().preview_frame_gen()),
        before,
        "样式变更重启了解码"
    );
}

#[gpui_kit::test]
fn burn_pick_commits_pending_edit_and_invalid_edit_blocks_it(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "压制提交.srt",
        "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n\n2\n00:00:01,200 --> 00:00:02,500\n好的。\n",
    );
    // 假视频只为满足「已关联视频」前置（不解码）：pick 的 commit 守卫在
    // 任何 ffmpeg 探测之前，picking 标志就是它有没有往下走的证据。
    let video = dir.join("clip.mp4");
    std::fs::write(&video, b"not a real video").ok();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt.clone()), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: video.clone(),
                dimensions: None,
                fps: None,
                duration_sec: Some(5.0),
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("cue-0", cx)
    })
    .expect("enter first cue edit");
    cx.run_until_parked();

    // 坏时间提交失败：pick_burn_output 必须拦下、不进入文件选择。
    cx.update_window(handle, |_, window, cx| {
        let edit = app.read(cx).subtitle_edit.clone().expect("editing");
        edit.1
            .update(cx, |input, cx| input.set_value("not-a-time", window, cx));
    })
    .expect("break start time");
    cx.update(|cx| {
        app.update(cx, |app, cx| app.pick_burn_output(cx));
    });
    let (picking_invalid, editing_invalid) = cx.update(|cx| {
        let app = app.read(cx);
        (app.picking, app.subtitle_editing_ix())
    });
    assert!(!picking_invalid, "坏时间未提交时不许进入压制选路径");
    assert_eq!(editing_invalid, Some(0), "提交失败应保持编辑态让用户改");

    // 修回时间并改文字（仍未提交）：回调必须先提交再判定，故意不给 ffmpeg
    // —— 提交后应因缺 ffmpeg 停下，且正文已是改后文字、压制没启动。
    cx.update_window(handle, |_, window, cx| {
        let edit = app.read(cx).subtitle_edit.clone().expect("still editing");
        edit.1
            .update(cx, |input, cx| input.set_value("00:00:00,020", window, cx));
        edit.3
            .update(cx, |input, cx| input.set_value("改后文字", window, cx));
    })
    .expect("fix time and text");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.burn_output_picked(Some(dir.join("out-hardsub.mp4")), cx)
        });
    });
    let (text_after, editing_after, burning) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state()
                .and_then(|state| state.doc.get(0).map(|cue| cue.text.clone())),
            app.subtitle_editing_ix(),
            app.subtitle_style.burn.is_some(),
        )
    });
    assert_eq!(
        text_after.as_deref(),
        Some("改后文字"),
        "压制回调必须先提交 pending edit，不能压旧内容"
    );
    assert_eq!(editing_after, None, "有效编辑提交后应退出编辑态");
    assert!(!burning, "无可用 ffmpeg 时压制不许启动");
}

#[gpui_kit::test]
fn style_changes_write_into_doc_and_sync_from_doc_restores_mirror(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::subtitle::styled::AssStyle;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "样式入文档.srt",
        "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n\n2\n00:00:01,200 --> 00:00:02,500\n好的。\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt.clone()), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| window.click("se-style-toggle", cx))
        .expect("open inspector");
    cx.run_until_parked();

    // 点预设：界面镜像与文档样式必须同为预设值（写入 doc 而非只改镜像）。
    cx.update_window(handle, |_, window, cx| window.click("se-preset-box", cx))
        .expect("click box preset");
    cx.run_until_parked();
    let (doc_enabled, mirror_matches_doc, style_dirty) = cx.update(|cx| {
        let app = app.read(cx);
        let doc = app.subtitle_state().expect("doc open");
        (
            doc.doc.style().background.enabled,
            app.subtitle_style.style == *doc.doc.style(),
            doc.doc.style_dirty(),
        )
    });
    assert!(doc_enabled, "点预设应把样式写进文档（不只是界面镜像）");
    assert!(mirror_matches_doc, "改样式后镜像应与文档一致");
    assert!(style_dirty, "改样式后 style_dirty 应为真");

    // 再点同一预设（无真实变化）不许再入栈：一次撤销应直接退回默认样式。
    cx.update_window(handle, |_, window, cx| window.click("se-preset-box", cx))
        .expect("click same preset again");
    cx.run_until_parked();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let undone = app.subtitle.as_mut().expect("doc open").doc.undo();
            assert!(undone, "预设应有一份可撤销记录");
            app.sync_style_from_doc(cx);
        });
    });
    let (after_undo, mirror_after) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().expect("doc open").doc.style().clone(),
            app.subtitle_style.style.clone(),
        )
    });
    assert_eq!(
        after_undo,
        AssStyle::default(),
        "重复点击同一预设不入栈，一次撤销应回默认样式"
    );
    assert_eq!(
        mirror_after, after_undo,
        "sync_style_from_doc 应把撤销后的文档样式同步回镜像"
    );
    assert!(
        cx.update(|cx| app.read(cx).subtitle_style.style_controls_stale),
        "无 Window 的同步应标记控件 stale，等下次开检查器 flush"
    );

    // 检查器保持打开时主泵 tick 的同一 flush 入口应能兑现 stale（不必等重开）：
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.flush_stale_style_controls(window, cx));
    })
    .expect("pump-style flush while inspector stays open");
    let (stale_after_pump_flush, still_open) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_style.style_controls_stale,
            app.subtitle_style.inspector_open,
        )
    });
    assert!(
        !stale_after_pump_flush && still_open,
        "检查器开着时泵 flush 应清 stale 且不关检查器"
    );

    // 关再开检查器：stale 已清（flush 幂等）、界面可继续用。
    cx.update_window(handle, |_, window, cx| window.click("se-style-toggle", cx))
        .expect("close inspector");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.click("se-style-toggle", cx))
        .expect("reopen inspector");
    cx.run_until_parked();
    assert!(
        !cx.update(|cx| app.read(cx).subtitle_style.style_controls_stale),
        "重新打开检查器应把 stale flush 掉"
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("se-sample-box").is_some(),
            "flush 后样例仍渲染"
        );
    })
    .expect("render after flush");
}
