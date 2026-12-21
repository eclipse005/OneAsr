use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestEventExt as _;

use super::shared::*;
use crate::app::subtitle_edit::SubtitleOpenRequest;
use crate::ui::Screen;

fn write_srt(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).ok();
    path
}

#[gpui_kit::test]
fn subtitle_keyboard_inspector(cx: &mut TestAppContext) {
    use gpui_kit::{Focusable as _, test::TestWindowExt as _};
    let (app, handle) = super::subtitle_edit::keyboard_editor(cx, "样式焦点.srt");
    cx.update_window(handle, |_, window, cx| {
        window.click("se-style-toggle", cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().inspector_open);
        window.press("space", cx);
        assert!(app.read(cx).style_state().playing);
        window.press("space", cx);
        assert!(!app.read(cx).style_state().playing);
        window.click("se-preset-box", cx);
        window.render_frame(cx);
        window.press("delete", cx);
        assert_eq!(app.read(cx).subtitle_state().unwrap().doc.len(), 2);
        window.press("space", cx);
        assert!(app.read(cx).style_state().playing);
        window.press("space", cx);
        assert!(!app.read(cx).style_state().playing);
        let picker = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .picker(crate::app::subtitle_style::StyleColorKind::Primary)
            .clone();
        picker.update(cx, |picker, cx| picker.set_open(true, cx));
        window.press("space", cx);
        assert!(!app.read(cx).style_state().playing);
        picker.update(cx, |picker, cx| picker.set_open(false, cx));
        let font = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .font_input()
            .clone();
        font.read(cx).focus_handle(cx).focus(window, cx);
        window.press("space", cx);
        assert!(!app.read(cx).style_state().playing);
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_inspector_control_does_not_take_playback_keys(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = super::subtitle_edit::keyboard_editor(cx, "检查器抢键.srt");
    cx.update_window(handle, |_, window, cx| {
        window.click("se-style-toggle", cx);
        window.render_frame(cx);
        // 粗体开关在样式卡下半截，先滚进检查器视口再点。
        let toggle = window.find("se-toggle-bold").bounds();
        let viewport = window.find("se-inspector-scroll").bounds();
        let delta = f32::from(toggle.origin.y) - f32::from(viewport.origin.y);
        app.read(cx)
            .style_state()
            .scroll
            .set_offset(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-delta)));
        window.render_frame(cx);
        window.click("se-toggle-bold", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("se-toggle-bold").focused(),
            Some(true),
            "点中的开关应拿到键盘"
        );
        let position = app.read(cx).style_state().position_ms;
        let playing = app.read(cx).style_state().playing;
        window.press("space", cx);
        window.press("right", cx);
        window.press("left", cx);
        assert_eq!(
            app.read(cx).style_state().playing,
            playing,
            "检查器开关聚焦时空格不能改播放"
        );
        assert_eq!(
            app.read(cx).style_state().position_ms,
            position,
            "检查器开关聚焦时方向键不能快进"
        );
        app.update(cx, |app, cx| {
            app.subtitle_focus.clone().focus(window, cx);
        });
        window.render_frame(cx);
        window.press("space", cx);
        assert!(
            app.read(cx).style_state().playing,
            "焦点回到字幕列表后空格应播放"
        );
        window.press("right", cx);
        assert_ne!(
            app.read(cx).style_state().position_ms,
            position,
            "焦点回到字幕列表后右方向键应快进"
        );
    })
    .unwrap();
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

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("se-preset-box").checked(), Some(true));
    })
    .unwrap();

    // 由控件发事件，覆盖订阅、文档和预览镜像之间的同步。
    use crate::app::subtitle_style::{StyleColorKind, StyleSliderKind, StyleToggleKind, hsla_of};
    use gpui_kit::component::color_picker::ColorPickerEvent;
    use gpui_kit::component::slider::{SliderEvent, SliderValue};
    use oneasr_core::subtitle::styled::AssStyle;
    cx.update(|cx| {
        cx.bind_keys([gpui_kit::KeyBinding::new("ctrl-z", crate::UndoLast, None)]);
        app.update(cx, |app, cx| {
            app.set_style_toggle(StyleToggleKind::Underline, true, cx)
        });
        for (kind, value) in [
            (StyleSliderKind::MarginH, 132.),
            (StyleSliderKind::MarginV, 84.),
        ] {
            let slider = app
                .read(cx)
                .style_state()
                .controls()
                .unwrap()
                .slider(kind)
                .clone();
            slider.update(cx, |_, cx| {
                cx.emit(SliderEvent::Change(SliderValue::Single(value)))
            });
        }
        let picker = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .picker(StyleColorKind::Shadow)
            .clone();
        picker.update(cx, |_, cx| {
            cx.emit(ColorPickerEvent::Change(Some(hsla_of([255, 0, 0, 128]))))
        });
    });
    cx.run_until_parked();
    let custom = cx.update(|cx| app.read(cx).effective_style());
    assert!(custom.underline);
    assert_eq!((custom.margin_h, custom.margin_v), (132., 84.));
    assert_eq!(custom.shadow_color, [255, 0, 0, 128]);
    assert_eq!(
        cx.update(|cx| app.read(cx).style_state().preview_frame_gen()),
        before
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("se-preset-box").checked(), Some(false));
        for id in [
            "se-toggle-underline",
            "se-color-shadow",
            "se-slider-margin-h",
            "se-slider-margin-v",
        ] {
            window.find(id);
        }
        window.click("se-style-reset", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(app.read(cx).effective_style(), AssStyle::default());
        assert_eq!(window.find("se-preset-classic").checked(), Some(true));
        assert_eq!(window.find("se-style-reset").disabled(), Some(true));
        app.read(cx).subtitle_focus.clone().focus(window, cx);
        window.key_down("ctrl-z", false, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| app.read(cx).effective_style()), custom);

    // 按实际布局滚到九宫格，避免依赖检查器内容高度。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let scroll = &app.read(cx).subtitle_style.scroll;
        let top = window.find("se-inspector-scroll").bounds().origin.y;
        let target = window.find("se-align-8").bounds().origin.y;
        let mut offset = scroll.offset();
        offset.y += top + gpui_kit::px(40.) - target;
        scroll.set_offset(offset);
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
fn alignment_cells_accept_keyboard_once(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::subtitle::styled::AssAlignment;

    let (app, handle) = super::subtitle_edit::keyboard_editor(cx, "对齐键盘.srt");
    cx.update_window(handle, |_, window, cx| {
        window.click("se-style-toggle", cx);
        window.render_frame(cx);
        let scroll = &app.read(cx).subtitle_style.scroll;
        let top = window.find("se-inspector-scroll").bounds().origin.y;
        let target = window.find("se-align-7").bounds().origin.y;
        let mut offset = scroll.offset();
        offset.y += top + gpui_kit::px(40.) - target;
        scroll.set_offset(offset);
        window.render_frame(cx);
        assert_eq!(
            window.find("se-align-8").label(),
            Some(crate::i18n::t(crate::i18n::se_align_str(
                AssAlignment::TopCenter
            )))
        );
        assert_eq!(
            window.find("se-align-8").role(),
            Some(gpui_kit::Role::Button)
        );
        window.click("se-align-7", cx);
    })
    .expect("focus the top-left cell");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("se-align-7").focused(),
            Some(true),
            "对齐格必须能拿到键盘焦点"
        );
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("se-align-8").focused(),
            Some(true),
            "Tab 应走到下一格"
        );
        crate::app::activation_probe::reset();
        window.press("enter", cx);
    })
    .expect("enter on the top-center cell");
    cx.update(|cx| {
        assert_eq!(
            crate::app::activation_probe::get(),
            1,
            "Enter 只能改一次对齐"
        );
        assert_eq!(
            app.read(cx).subtitle_style.style.alignment,
            AssAlignment::TopCenter
        );
    });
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
        window.double_click("cue-0", cx)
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

#[gpui_kit::test]
fn frame_step_and_shuttle_shortcuts_end_to_end(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::subtitle::video_stream::{FULLSCREEN_MAX_WIDTH, PREVIEW_MAX_WIDTH};
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "shuttle.srt",
        "1\n00:00:00,000 --> 00:00:06,000\n影院字幕\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("shuttle.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(10.),
                fps: Some(24.),
            });
        })
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.read(cx).subtitle_focus.clone().focus(window, cx);
        for id in ["se-prev-frame", "se-next-frame"] {
            assert!(window.try_find(id).is_none());
        }
        for (key, ms) in [
            (".", 42),
            (",", 0),
            ("right", 1000),
            ("left", 0),
            ("shift-right", 5000),
            ("shift-left", 0),
            ("right", 1000),
        ] {
            window.key_down(key, false, cx);
            assert_eq!(app.read(cx).style_state().position_ms, ms, "{key}");
        }
        window.key_down("space", false, cx);
        assert!(app.read(cx).style_state().playing);
        window.key_down(".", false, cx);
        assert!(!app.read(cx).style_state().playing);
        assert_eq!(app.read(cx).style_state().position_ms, 1042);
        for (key, speed) in [
            ("=", 1.25),
            ("=", 1.5),
            ("=", 2.),
            ("=", 2.),
            ("-", 1.5),
            ("-", 1.25),
            ("-", 1.),
            ("-", 0.75),
            ("-", 0.5),
            ("-", 0.5),
            ("=", 0.75),
            ("=", 1.),
        ] {
            window.key_down(key, false, cx);
            assert_eq!(app.read(cx).style_state().audio.speed(), speed, "{key}");
        }
        for enabled in [true, false] {
            window.key_down("m", false, cx);
            assert_eq!(app.read(cx).style_state().audio.muted(), enabled);
            window.key_down("l", false, cx);
            assert_eq!(app.read(cx).style_state().timeline.loop_cue, enabled);
        }
        window.key_down("right", false, cx);
        let start = app.read(cx).style_state().position_ms;
        assert!(start >= 1000);
        for (key, speed) in [
            ("shift-l", 1.),
            ("shift-l", 1.25),
            ("shift-l", 1.5),
            ("shift-j", 1.25),
            ("shift-j", 1.),
        ] {
            window.key_down(key, false, cx);
            let state = app.read(cx).style_state();
            assert!(state.playing);
            assert_eq!(state.audio.speed(), speed);
            assert_eq!(state.position_ms, start);
            assert!(!state.timeline.loop_cue);
        }
        window.key_down("shift-j", false, cx);
        assert_eq!(app.read(cx).style_state().position_ms, start - 1000);
        window.key_down("shift-k", false, cx);
        assert!(!app.read(cx).style_state().playing);

        window.key_down("f", false, cx);
        window.render_frame(cx);
        assert!(app.read(cx).preview_fullscreen());
        assert_eq!(
            app.read(cx).style_state().preview_max_width,
            FULLSCREEN_MAX_WIDTH
        );
        let pos = app.read(cx).style_state().position_ms;
        for (id, ms) in [("se-next-frame", pos + 42), ("se-prev-frame", pos)] {
            assert!(window.try_find(id).is_some());
            window.click(id, cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).style_state().position_ms, ms);
        }
        let volume = app.read(cx).style_state().audio.volume();
        for (key, expected) in [("down", volume - 0.1), ("up", volume)] {
            window.key_down(key, false, cx);
            assert!((app.read(cx).style_state().audio.volume() - expected).abs() < 1e-5);
        }
        window.key_down("shift-l", false, cx);
        assert!(app.read(cx).style_state().playing);
        window.key_down(".", false, cx);
        assert!(!app.read(cx).style_state().playing);
        assert_eq!(app.read(cx).style_state().position_ms, pos + 42);
        window.render_frame(cx);
        window.click("se-fs-style-toggle", cx);
        window.render_frame(cx);
        window.key_down(".", false, cx);
        assert_eq!(app.read(cx).style_state().position_ms, pos + 84);
        let generation = app.read(cx).style_state().preview_frame_gen();

        assert!(!app.read(cx).effective_style().background.enabled);
        window.click("se-preset-box", cx);
        window.render_frame(cx);
        assert!(app.read(cx).effective_style().background.enabled);
        assert_eq!(app.read(cx).style_state().preview_frame_gen(), generation);
        window.key_down("escape", false, cx);
        window.render_frame(cx);
        assert!(!app.read(cx).preview_fullscreen());
        assert_eq!(
            app.read(cx).style_state().preview_max_width,
            PREVIEW_MAX_WIDTH
        );

        // 退出全屏保留检查器，关闭前后都能使用播放器快捷键。
        window.click("se-style-toggle", cx);
        window.render_frame(cx);
        assert!(!app.read(cx).style_state().inspector_open);
        app.update(cx, |app, _| {
            app.subtitle_style.video.as_mut().unwrap().fps = None
        });
        window.key_down(".", false, cx);
        assert_eq!(app.read(cx).style_state().position_ms, pos + 84 + 33);
    })
    .expect("播放器快捷键联调");
}

#[gpui_kit::test]
fn fullscreen_preview_lifecycle(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::subtitle::video_stream::{FULLSCREEN_MAX_WIDTH, PREVIEW_MAX_WIDTH};
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "fullscreen.srt",
        "1\n00:00:00,000 --> 00:00:06,000\n影院字幕\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("fullscreen.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(6.),
                fps: Some(24.),
            });
        })
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let before = app.read(cx).style_state().preview_frame_gen();
        window.click("se-fullscreen-toggle", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(app.read(cx).preview_fullscreen());
        assert!(window.is_fullscreen());
        let state = app.read(cx).style_state();
        assert_eq!(state.preview_max_width, FULLSCREEN_MAX_WIDTH);
        let generation = state.preview_frame_gen();
        assert!(generation > before);
        for id in [
            "se-fullscreen-view",
            "se-fs-topbar",
            "se-fs-controls",
            "se-subtitle-overlay",
            "se-fs-scrubber",
        ] {
            assert!(window.try_find(id).is_some(), "{id}");
        }
        assert!(window.try_find("canvas-wrap").is_none());
        window.key_down("escape", false, cx);
        window.render_frame(cx);
        assert!(!app.read(cx).preview_fullscreen());
        assert!(!window.is_fullscreen());
        assert_eq!(
            app.read(cx).style_state().preview_max_width,
            PREVIEW_MAX_WIDTH
        );
        assert!(app.read(cx).style_state().preview_frame_gen() > generation);
        assert!(window.try_find("se-fullscreen-view").is_none());

        window.toggle_fullscreen();
        window.key_down("f", false, cx);
        window.render_frame(cx);
        assert!(app.read(cx).preview_fullscreen());
        window.key_down("f", false, cx);
        window.render_frame(cx);
        assert!(!app.read(cx).preview_fullscreen());
        assert!(window.is_fullscreen(), "保留用户原有的系统全屏");
        window.toggle_fullscreen();

        window.key_down("f", false, cx);
        window.render_frame(cx);
        window.click("se-fs-scrubber", cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().position_ms.abs_diff(3000) < 20);
        assert!(app.read(cx).style_state().scrub.is_none());
        let bar = window.find("se-fs-scrubber").bounds();
        let mut end = bar.center();
        end.x += bar.size.width * 0.25;
        window.drag(bar.center(), end, cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().position_ms.abs_diff(4500) < 20);
        assert!(app.read(cx).style_state().scrub.is_none());
        let generation = app.read(cx).style_state().preview_frame_gen();
        window.click("se-fs-style-toggle", cx);
        window.render_frame(cx);
        assert!(window.try_find("se-inspector").is_some());
        assert!(!app.read(cx).effective_style().background.enabled);
        window.click("se-preset-box", cx);
        window.render_frame(cx);
        assert!(app.read(cx).effective_style().background.enabled);
        assert!(window.try_find("se-subtitle-overlay").is_some());
        assert_eq!(app.read(cx).style_state().preview_frame_gen(), generation);
        window.key_down("escape", false, cx);
        window.render_frame(cx);
        assert!(!app.read(cx).preview_fullscreen());
        assert!(app.read(cx).effective_style().background.enabled);

        for with_window in [true, false] {
            app.update(cx, |app, cx| {
                app.go_screen(Screen::SubtitleEdit, window, cx);
                app.enter_preview_fullscreen(window, cx);
                assert!(window.is_fullscreen());
                if with_window {
                    app.go_screen(Screen::Queue, window, cx);
                } else {
                    app.go_to_queue(cx);
                }
                assert!(!app.preview_fullscreen());
                assert_eq!(app.style_state().preview_max_width, PREVIEW_MAX_WIDTH);
            });
            window.render_frame(cx);
            assert!(!window.is_fullscreen());
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn fullscreen_hud_resets_on_activity(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px};
    use std::time::Duration;
    let app = fresh_app(cx);
    let srt = write_srt(
        &pin_data_root(),
        "fullscreen-hud.srt",
        "1\n00:00:00,000 --> 00:00:10,000\n字幕\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        })
    });
    let handle = open_sized_window(cx, &app, 1280., 760.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.double_click("se-preview-frame", cx);
        window.render_frame(cx);
        assert!(app.read(cx).preview_fullscreen());
        assert!(!app.read(cx).style_state().playing);
        assert!(window.try_find("se-fs-controls").is_some());
    })
    .unwrap();
    let executor = cx.executor();
    cx.run_until_parked();
    // 暂停态 2.5s 后同样自动隐藏，便于静帧看纯净字幕效果。
    executor.advance_clock(Duration::from_millis(2501));
    cx.run_until_parked();
    // 先渲染一帧启动退场动效，再让退场播完。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
    executor.advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-fs-controls").is_none());
        // 在画面中央晃动鼠标不打扰、不唤出浮层。
        window.pointer_move(point(px(640.), px(380.)), None, cx);
        assert!(window.try_find("se-fs-controls").is_none());
        // 移入底部热区立刻唤出。
        window.pointer_move(point(px(640.), px(740.)), None, cx);
        assert!(window.try_find("se-fs-controls").is_some());
        assert!(window.try_find("se-fs-topbar").is_some());
    })
    .unwrap();
    // 鼠标停在底部热区超过 2.5s 也不自动隐藏。
    executor.advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-fs-controls").is_some());
        // 移回画面中央后重新计时，2s 仍可见，满 2.5s 后隐藏。
        window.pointer_move(point(px(640.), px(380.)), None, cx);
    })
    .unwrap();
    executor.advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert!(cx.update(|cx| app.read(cx).fullscreen_hud_visible()));
    executor.advance_clock(Duration::from_millis(501));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
    executor.advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-fs-controls").is_none());
        // 单击画面可临时唤出，双击退出全屏。
        window.click("se-preview-frame", cx);
        window.render_frame(cx);
        assert!(window.try_find("se-fs-topbar").is_some());
        window.double_click("se-preview-frame", cx);
        window.render_frame(cx);
        assert!(!app.read(cx).preview_fullscreen());
    })
    .unwrap();
}

#[gpui_kit::test]
fn builtin_templates_and_custom_presets_persist_end_to_end(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::StyleToggleKind;
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::subtitle::{
        presets::UserStylePresetStore,
        styled::{self, AssStyle},
    };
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

    cx.update(|cx| cx.bind_keys([gpui_kit::KeyBinding::new("ctrl-z", crate::UndoLast, None)]));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-style-toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let before = cx.update(|cx| app.read(cx).style_state().preview_frame_gen());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for preset in styled::PRESETS {
            assert!(
                window
                    .try_find(gpui_kit::ElementId::Name(
                        format!("se-preset-{}", preset.id).into()
                    ))
                    .is_some(),
                "{}",
                preset.id
            );
        }
    })
    .unwrap();
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let scroll = &app.read(cx).subtitle_style.scroll;
            let top = window.find("se-inspector-scroll").bounds().origin.y;
            let mut offset = scroll.offset();
            offset.y += top + gpui_kit::px(100.) - window.find(id).bounds().origin.y;
            scroll.set_offset(offset);
            window.render_frame(cx);
            window.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    for (key, id) in [
        ("variety", "se-preset-variety"),
        ("neon", "se-preset-neon"),
        ("vertical", "se-preset-vertical"),
    ] {
        click(cx, id);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                app.read(cx).effective_style(),
                styled::preset_by_id(key).unwrap()
            );
            assert_eq!(window.find(id).checked(), Some(true));
            assert_eq!(app.read(cx).style_state().preview_frame_gen(), before);
        })
        .unwrap();
    }
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.set_style_toggle(StyleToggleKind::Underline, true, cx)
        });
        let input = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .preset_name_input()
            .clone();
        input.update(cx, |s, cx| s.set_value("我的预设", window, cx));
    })
    .unwrap();
    let custom = cx.update(|cx| app.read(cx).effective_style());
    assert!(custom.underline);
    click(cx, "se-user-preset-save");
    let user = "se-user-preset-user-1";
    assert!(dir.join("subtitle_presets.json").is_file());
    assert_eq!(
        UserStylePresetStore::load().0.get("user-1").unwrap().style,
        custom
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(user).checked(), Some(true));
    })
    .unwrap();
    click(cx, "se-style-reset");
    assert_eq!(
        cx.update(|cx| app.read(cx).effective_style()),
        AssStyle::default()
    );
    click(cx, user);
    cx.update_window(handle, |_, window, cx| {
        assert_eq!(app.read(cx).effective_style(), custom);
        assert_eq!(app.read(cx).style_state().preview_frame_gen(), before);
        app.read(cx).subtitle_focus.clone().focus(window, cx);
        window.key_down("ctrl-z", false, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| app.read(cx).effective_style()),
        AssStyle::default()
    );
    click(cx, "se-user-preset-rename-user-1");
    cx.update_window(handle, |_, window, cx| {
        let input = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .preset_rename_input()
            .clone();
        assert_eq!(input.read(cx).value().as_ref(), "我的预设");
        input.update(cx, |s, cx| s.set_value("新名字", window, cx));
    })
    .unwrap();
    click(cx, "se-user-preset-rename-ok");
    assert_eq!(
        UserStylePresetStore::load().0.get("user-1").unwrap().name,
        "新名字"
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(user).label(), Some("新名字"));
    })
    .unwrap();
    // 新建应用实例，确认启动时从同一数据根恢复改名后的预设。
    cx.update(|cx| {
        let reopened = cx.new(|cx| crate::app::OneAsrApp::new(cx, Vec::new()));
        let saved = reopened
            .read(cx)
            .style_state()
            .user_presets
            .get("user-1")
            .unwrap();
        assert_eq!(saved.name, "新名字");
        assert_eq!(saved.style, custom);
    });
    click(cx, "se-user-preset-rename-user-1");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.key_down("escape", false, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| app.read(cx).style_state().renaming_preset_id.is_none()));
    click(cx, "se-user-preset-delete-user-1");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.has_active_dialog(cx),
            "删除自定义预设必须先确认，不能立刻删掉"
        );
        assert!(
            window.try_find(user).is_some(),
            "确认框还开着时预设必须还在"
        );
    })
    .unwrap();
    assert!(
        UserStylePresetStore::load().0.get("user-1").is_some(),
        "确认前不能落盘删除"
    );
    cx.update_window(handle, |_, window, cx| {
        window.close_dialog(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        UserStylePresetStore::load().0.get("user-1").is_some(),
        "取消确认之后预设必须还在"
    );
    click(cx, "se-user-preset-delete-user-1");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(user).is_none());
    })
    .unwrap();
    assert_eq!(
        UserStylePresetStore::load(),
        (UserStylePresetStore::default(), None)
    );
}

fn assert_style_scope_and_animation_gone(window: &gpui_kit::Window) {
    use gpui_kit::test::TestWindowExt as _;
    for id in [
        "se-anim-none",
        "se-anim-fade",
        "se-anim-pop",
        "se-slider-anim-ms",
        "se-scope-global",
        "se-scope-cue",
        "se-cue-style-clear",
        "se-cue-style-clear-all",
    ] {
        assert!(window.try_find(id).is_none(), "样式检查器不应再画出 {id}");
    }
}

#[gpui_kit::test]
fn karaoke_controls_update_style_without_restarting_video(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::{StyleColorKind, hsla_of};
    use gpui_kit::component::color_picker::ColorPickerEvent;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let path = dir.join("karaoke.ass");
    std::fs::write(&path,"[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.00,0:00:01.00,Default,,0,0,0,,{\\k40}甲{\\k60}乙\n").unwrap();
    cx.update(|cx| {
        cx.bind_keys([gpui_kit::KeyBinding::new("ctrl-z", crate::UndoLast, None)]);
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(path), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-style-toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let before = cx.update(|cx| app.read(cx).style_state().preview_frame_gen());
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let scroll = &app.read(cx).subtitle_style.scroll;
            let top = window.find("se-inspector-scroll").bounds().origin.y;
            let mut offset = scroll.offset();
            offset.y += top + gpui_kit::px(100.) - window.find(id).bounds().origin.y;
            scroll.set_offset(offset);
            window.render_frame(cx);
            window.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(app.read(cx).subtitle_has_karaoke_words());
        assert_style_scope_and_animation_gone(window);
        assert!(window.try_find("se-karaoke-hint").is_none());
        assert_eq!(window.find("se-toggle-karaoke").disabled(), None);
    })
    .unwrap();

    click(cx, "se-toggle-karaoke");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!app.read(cx).effective_style().karaoke_enabled);
        assert!(window.try_find("se-color-karaoke").is_none());
        assert!(window.try_find("se-karaoke-hint").is_none());
    })
    .unwrap();
    click(cx, "se-toggle-karaoke");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(app.read(cx).effective_style().karaoke_enabled);
        window.find("se-color-karaoke");
        let picker = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .picker(StyleColorKind::Karaoke)
            .clone();
        picker.update(cx, |_, cx| {
            cx.emit(ColorPickerEvent::Change(Some(hsla_of([255, 0, 0, 255]))))
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let state = app.read(cx);
        let style = state.effective_style();
        assert_eq!(style.karaoke_color, [255, 0, 0, 255]);
        assert_eq!(state.style_state().preview_frame_gen(), before);
        let ass = state.styled_ass_with_karaoke(&state.style_cues_snapshot());
        assert!(
            !ass.contains("OneAsrCueStyles:"),
            "样式导出只写全局样式: {ass}"
        );
        assert!(
            ass.contains(r"\1c&H000000FF&\2c&H00FFFFFF&}{\k40}甲{\k60}乙"),
            "{ass}"
        );
        state.subtitle_focus.clone().focus(window, cx);
        window.key_down("ctrl-z", false, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let state = app.read(cx);
        assert_eq!(
            state.effective_style().karaoke_color,
            [255, 255, 0, 255],
            "撤销应退回高亮色，而不是动效时长"
        );
        assert!(state.effective_style().karaoke_enabled);
        assert_eq!(state.style_state().preview_frame_gen(), before);
    });
}

#[gpui_kit::test]
fn karaoke_toggle_follows_word_timestamps(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::StyleToggleKind;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "外部无逐字.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n没有逐字时间戳\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-style-toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!app.read(cx).subtitle_has_karaoke_words());
        assert_style_scope_and_animation_gone(window);
        assert!(window.try_find("se-karaoke-hint").is_some());
        assert!(window.try_find("se-color-karaoke").is_none());
        assert_eq!(window.find("se-toggle-karaoke").disabled(), Some(true));
        assert_eq!(
            window.find("se-toggle-karaoke").checked(),
            Some(false),
            "无逐字时间戳时禁用的卡拉 OK 开关视觉上应保持关闭态"
        );
        // 关掉永远允许；没有时间戳时再打开必须被忽略。
        app.update(cx, |app, cx| {
            app.set_style_toggle(StyleToggleKind::Karaoke, false, cx);
        });
        assert!(!app.read(cx).effective_style().karaoke_enabled);
        app.update(cx, |app, cx| {
            app.set_style_toggle(StyleToggleKind::Karaoke, true, cx);
        });
        assert!(!app.read(cx).effective_style().karaoke_enabled);
        let scroll = &app.read(cx).subtitle_style.scroll;
        let top = window.find("se-inspector-scroll").bounds().origin.y;
        let mut offset = scroll.offset();
        offset.y += top + gpui_kit::px(100.) - window.find("se-toggle-karaoke").bounds().origin.y;
        scroll.set_offset(offset);
        window.render_frame(cx);
        window.click("se-toggle-karaoke", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!app.read(cx).effective_style().karaoke_enabled);
        assert!(window.try_find("se-karaoke-hint").is_some());
        assert!(window.try_find("se-color-karaoke").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_srt_with_timeline_enables_karaoke_toggle(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let entry_dir = dir.join("history-karaoke");
    std::fs::create_dir_all(&entry_dir).unwrap();
    let timeline = oneasr_core::Timeline::from_words(
        "demo.mp4",
        "zh",
        "standard",
        vec![(0.0, 2.0)],
        false,
        vec![
            oneasr_core::subtitle::segmenter::WordToken {
                word: "你好".into(),
                start: 0.0,
                end: 0.8,
            },
            oneasr_core::subtitle::segmenter::WordToken {
                word: "世界".into(),
                start: 0.8,
                end: 1.6,
            },
        ],
    );
    let rendered = oneasr_core::timeline::render(
        &timeline,
        &oneasr_core::timeline::RenderOptions {
            preset: Some("standard".into()),
            script: oneasr_core::TextScript::Original,
            transcript: None,
            srt: true,
            vtt: false,
            ass: false,
            json: false,
            min_cue_duration_ms: None,
            beautify: false,
        },
    )
    .unwrap();
    let stem = "demo";
    std::fs::write(
        entry_dir.join(format!("{stem}.srt")),
        rendered.srt.as_deref().unwrap(),
    )
    .unwrap();
    std::fs::write(
        entry_dir.join(format!("{stem}.timeline.json")),
        serde_json::to_string(&timeline).unwrap(),
    )
    .unwrap();

    let entry = crate::history::HistoryEntry {
        id: "hist-karaoke".into(),
        created_at: "2026-11-25 10:00:00".into(),
        day: "2026-11-25".into(),
        name: stem.into(),
        stem: stem.into(),
        source: dir.join(format!("{stem}.wav")),
        language: "zh".into(),
        media_sec: 12.0,
        process_sec: 2.0,
        formats: ["srt".to_owned()].into_iter().collect(),
        dir: entry_dir,
        has_timeline: true,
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
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    cx.update(|cx| {
        history.update(cx, |view, cx| view.push_entry(entry, cx));
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::HistoryDone("hist-karaoke".into()), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-style-toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            app.read(cx).subtitle_has_karaoke_words(),
            "带 timeline.json 的本机历史 SRT 必须恢复逐字卡拉 OK 时间戳"
        );
        assert_eq!(window.find("se-toggle-karaoke").disabled(), None);
        assert_eq!(window.find("se-toggle-karaoke").checked(), Some(true));
        assert!(window.try_find("se-karaoke-hint").is_none());
        assert!(window.try_find("se-color-karaoke").is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn builtin_font_chip_sets_ass_family(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let fonts = dir.join("fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    // 文件名对上内置清单即可。用例不读仓库 fonts/，CI 上那个目录不存在。
    std::fs::write(fonts.join("SmileySans-Oblique.ttf"), b"not-a-font").unwrap();
    let srt = write_srt(
        &dir,
        "字体芯片.srt",
        "1\n00:00:00,020 --> 00:00:01,040\n你好。\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-style-toggle", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.find("se-font-chip-smiley-sans");
        window.find("se-open-fonts-dir");
        window.find("se-refresh-fonts");
        window.click("se-font-chip-smiley-sans", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            app.read(cx).effective_style().font_name,
            "Smiley Sans Oblique"
        );
        let input = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .font_input()
            .clone();
        assert_eq!(input.read(cx).value().as_ref(), "Smiley Sans Oblique");
    });
}

#[gpui_kit::test]
fn hud_cannot_auto_hide_while_speed_popover_open(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.subtitle_style.fullscreen_preview = true;
            app.subtitle_style.fullscreen_chrome_visible = false;
            app.subtitle_style.inspector_open = false;
            app.subtitle_style.scrub = None;
            app.subtitle_style.speed_popover_open = true;
            assert!(
                app.fullscreen_hud_visible(),
                "倍速胶囊打开时全屏 HUD 不能自动隐藏"
            );
            app.subtitle_style.speed_popover_open = false;
            assert!(
                !app.fullscreen_hud_visible(),
                "倍速胶囊收起后自动隐藏条件恢复"
            );
        });
    });
}

#[gpui_kit::test]
fn fullscreen_escape_closes_speed_popover_before_leaving_fullscreen(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "fs-escape.srt",
        "1\n00:00:00,000 --> 00:00:06,000\n字幕\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("fs-escape.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(6.),
                fps: Some(24.),
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-fullscreen-toggle", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(app.read(cx).preview_fullscreen());
        window.click("se-speed-toggle", cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().speed_popover_open);
        let popover = window
            .try_find("se-speed-popover")
            .expect("倍速胶囊应展开")
            .bounds();
        let scrubber = window.find("se-fs-scrubber").bounds();
        assert!(
            popover.bottom() <= scrubber.top() + gpui_kit::px(0.5),
            "全屏倍速胶囊不能盖住进度条轨道：popover={popover:?} scrubber={scrubber:?}"
        );
        window.key_down("escape", false, cx);
        window.render_frame(cx);
        assert!(!app.read(cx).style_state().speed_popover_open);
        assert!(
            app.read(cx).preview_fullscreen(),
            "第一下 Esc 只关倍速胶囊，不能直接退出全屏"
        );
        assert!(window.try_find("se-speed-popover").is_none());
        window.key_down("escape", false, cx);
        window.render_frame(cx);
        assert!(!app.read(cx).preview_fullscreen());
        assert!(!app.read(cx).style_state().speed_popover_open);

        // 不经 Esc 直接退出全屏，也必须把倍速浮层状态清掉，不能遗留到普通窗口。
        window.click("se-fullscreen-toggle", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        window.click("se-speed-toggle", cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().speed_popover_open);
        app.update(cx, |app, cx| app.exit_preview_fullscreen(window, cx));
        window.render_frame(cx);
        assert!(!app.read(cx).preview_fullscreen());
        assert!(
            !app.read(cx).style_state().speed_popover_open,
            "退出全屏必须清掉倍速浮层状态"
        );
    })
    .unwrap();
}
