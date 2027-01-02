use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestEventExt as _;
use gpui_kit::{
    InputEvent as _, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point, px,
};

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
        window.click("se-preset-doc", cx);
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
        assert!(window.try_find("se-preset-doc").is_some(), "预设按钮应在场");
        assert!(
            window.try_find("se-align-grid").is_some(),
            "对齐九宫格应在场"
        );
    })
    .expect("render with inspector");

    // 点「纪录片」预设：背景盒真的打开（不是只画了个按钮）。
    cx.update_window(handle, |_, window, cx| window.click("se-preset-doc", cx))
        .expect("click box preset");
    cx.run_until_parked();
    let enabled = cx.update(|cx| app.read(cx).subtitle_style.style.background.enabled);
    assert!(enabled, "纪录片预设后背景盒应开启");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("se-preset-doc").checked(), Some(true));
    })
    .unwrap();

    // 由控件发事件，覆盖订阅、文档和预览镜像之间的同步。
    use crate::app::subtitle_style::{StyleColorKind, StyleSliderKind, StyleToggleKind, hsla_of};
    use gpui_kit::component::color_picker::ColorPickerEvent;
    use gpui_kit::component::slider::{SliderEvent, SliderValue};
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
        assert_eq!(window.find("se-preset-doc").checked(), Some(false));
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
        assert_eq!(
            app.read(cx).effective_style(),
            oneasr_core::subtitle::styled::preset_by_id("classic").unwrap()
        );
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
    cx.update_window(handle, |_, window, cx| window.click("se-preset-doc", cx))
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
    cx.update_window(handle, |_, window, cx| window.click("se-preset-doc", cx))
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
        window.click("se-preset-doc", cx);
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
            "se-fs-controls",
            "se-fs-pin",
            "se-fs-style-toggle",
            "se-subtitle-overlay",
            "se-fs-scrubber",
        ] {
            assert!(window.try_find(id).is_some(), "{id}");
        }
        assert!(window.try_find("se-fs-topbar").is_none());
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
        window.click("se-preset-doc", cx);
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
        // 移入底部热区立刻唤出单底栏。
        window.pointer_move(point(px(640.), px(740.)), None, cx);
        assert!(window.try_find("se-fs-controls").is_some());
        assert!(window.try_find("se-fs-topbar").is_none());
    })
    .unwrap();
    // 暂停态悬停在底部热区超过 2.5s 也不自动隐藏。
    executor.advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-fs-controls").is_some());
        // 移出热区后立即进入退场渐隐，无需再等数秒。
        window.pointer_move(point(px(640.), px(380.)), None, cx);
        assert!(!app.read(cx).fullscreen_hud_visible());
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
        assert!(window.try_find("se-fs-controls").is_some());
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
        styled::{self},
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
        assert!(window.try_find("se-preset-vertical").is_none());
        window.click("se-scenes", cx);
        window.render_frame(cx);
        window.click("se-scenes-all", cx);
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
        ("karaoke", "se-preset-karaoke"),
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
    click(cx, "se-scenes-mine");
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
        oneasr_core::subtitle::styled::preset_by_id("classic").unwrap()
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
        oneasr_core::subtitle::styled::preset_by_id("classic").unwrap()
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
            lrc: false,
            lrc_length_ms: None,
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
fn builtin_font_menu_sets_ass_family(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let fonts = dir.join("fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    // 文件名对上内置清单即可。用例不读仓库 fonts/，CI 上那个目录不存在。
    std::fs::write(fonts.join("SmileySans-Oblique.ttf"), b"not-a-font").unwrap();
    let srt = write_srt(
        &dir,
        "字体菜单.srt",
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
        assert!(window.try_find("se-font-chip-smiley-sans").is_none());
        app.update(cx, |app, cx| {
            app.set_ui_language("zh", cx);
            app.set_style_font("Missing Family".into(), window, cx);
        });
        window.render_frame(cx);
        window.find("se-open-fonts-dir");
        window.find("se-refresh-fonts");
        window.click("se-font-menu", cx);
        window.render_frame(cx);
        let menu = window.within("popup-menu");
        // 所有 5 个内置字体家族常驻列表：未安装的「思源黑体」保留下载槽，已安装的「得意黑」在第二行。
        menu.try_find_by_label("思源黑体")
            .expect("未下载内置字体仍应可见");
        menu.find("font-dl-badge-noto-sans-sc");
        let row = menu.try_find_by_label("得意黑").expect("内置字体");
        assert_eq!(row.description(), Some("简中 · 英语 · 俄语 · 日文假名"));
        menu.find("font-dl-badge-smiley-sans");
        window.press("home", cx);
        window.press("down", cx);
        window.press("enter", cx);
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

// 字体下拉菜单高亮胶囊是不透明 ink.hover，行内下载徽章悬停也必须有自己的可见色块。
#[gpui_kit::test]
fn font_download_badge_hover_stays_visible_on_menu_highlight_row(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    std::fs::create_dir_all(dir.join("fonts")).unwrap();
    let srt = write_srt(
        &dir,
        "字体徽章悬停.srt",
        "1\n00:00:00,020 --> 00:00:01,040\n你好。\n",
    );
    cx.update(|cx| {
        cx.set_reduce_motion(true);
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
        app.update(cx, |app, cx| {
            app.set_style_font("Missing Family".into(), window, cx);
        });
        window.render_frame(cx);
        window.click("se-font-menu", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);

        let badge_id = "font-dl-badge-noto-sans-sc";
        let bb = window.find(badge_id).bounds();
        let bx = f32::from(bb.origin.x) + f32::from(bb.size.width) / 2.;
        // 下载图标高 14px、槽高 22px，顶部留 4px 空白；取顶边下 2px 避开图标字形。
        let sample_badge = |w: &gpui_kit::Window| {
            super::queue::queue_paint_at(
                w,
                bx,
                f32::from(bb.origin.y) + 2.0,
            )
        };
        let badge_rest = sample_badge(window);

        window.hover(badge_id, cx);
        window.render_frame(cx);
        window.render_frame(cx);
        // 菜单高亮胶囊覆盖整行，徽章左侧 30px 处避开徽章本体与文字精灵图。
        let pill_y = f32::from(bb.origin.y) + f32::from(bb.size.height) / 2.;
        let pill_bg = super::queue::queue_paint_at(window, bx - 30.0, pill_y);
        let badge_hov = sample_badge(window);

        assert_ne!(
            pill_bg,
            badge_rest,
            "悬停徽章后所在行高亮胶囊应已点亮：pill={pill_bg:?} badge_rest={badge_rest:?}"
        );
        let ratio = super::queue::queue_paint_contrast(badge_hov, pill_bg);
        assert!(
            ratio >= 1.15,
            "字体下载徽章悬停必须与菜单高亮胶囊分层：badge={badge_hov:?} pill={pill_bg:?} ratio={ratio:.3}"
        );
    })
    .expect("sample font download badge hover paint");
}

#[gpui_kit::test]
fn font_download_state_tracks_progress_completion_cancel_and_manual_override(
    cx: &mut TestAppContext,
) {
    use oneasr_core::subtitle::fonts::FontDownloadOutcome;
    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            // 1. 进入下载中 → 进度更新 → 完成过渡保留起始比例并置待热重载。
            app.subtitle_style.font_downloads.insert(
                "noto-sans-sc",
                crate::app::subtitle_style::FontDownloadEntry {
                    phase: crate::app::subtitle_style::FontDownloadPhase::Downloading {
                        downloaded: 0,
                        total: 0,
                        cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    },
                    last_ratio: 0.0,
                },
            );
            app.subtitle_style.pending_font_apply.push((
                crate::app::subtitle_style::StyleEditTarget::Document,
                "noto-sans-sc",
            ));
            app.on_font_download_progress("noto-sans-sc", 50, 100, cx);
            assert!(matches!(
                app.font_badge_visual("noto-sans-sc", false),
                crate::ui::motion::font_status::FontBadgeVisual::Downloading {
                    ratio,
                    indeterminate: false
                } if (ratio - 0.5).abs() < 1e-4
            ));
            app.on_font_download_done("noto-sans-sc", FontDownloadOutcome::Completed, cx);
            assert!(app.subtitle_style.pending_font_reload);
            assert!(matches!(
                app.font_badge_visual("noto-sans-sc", true),
                crate::ui::motion::font_status::FontBadgeVisual::Completing { start_ratio, .. }
                    if (start_ratio - 0.5).abs() < 1e-4
            ));

            // 2. 取消后忽略迟到的 Failed 回报，并清除 pending_font_apply。
            app.subtitle_style.font_downloads.insert(
                "smiley-sans",
                crate::app::subtitle_style::FontDownloadEntry {
                    phase: crate::app::subtitle_style::FontDownloadPhase::Downloading {
                        downloaded: 10,
                        total: 100,
                        cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    },
                    last_ratio: 0.1,
                },
            );
            app.subtitle_style.pending_font_apply.push((
                crate::app::subtitle_style::StyleEditTarget::Document,
                "smiley-sans",
            ));
            app.cancel_builtin_font_download("smiley-sans", cx);
            assert!(matches!(
                app.font_badge_visual("smiley-sans", false),
                crate::ui::motion::font_status::FontBadgeVisual::Missing
            ));
            app.on_font_download_done(
                "smiley-sans",
                FontDownloadOutcome::Failed("late error".into()),
                cx,
            );
            assert!(matches!(
                app.font_badge_visual("smiley-sans", false),
                crate::ui::motion::font_status::FontBadgeVisual::Missing
            ));
            assert!(
                app.subtitle_style
                    .pending_font_apply
                    .iter()
                    .all(|(_, id)| *id != "smiley-sans")
            );
        });
    });
}

#[gpui_kit::test]
fn font_input_live_search_filters_ranks_and_applies_via_keyboard_and_click(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{Focusable as _, MouseButton, test::TestWindowExt as _};
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "font-search.srt",
        "1\n00:00:00,000 --> 00:00:02,000\nhello\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.set_ui_language("zh", cx);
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

    let mut fake_system: Vec<String> = (0..18).map(|i| format!("AlphaFont{i:02}")).collect();
    fake_system.push("MyYaHei".into());
    fake_system.push("Microsoft YaHei".into());
    fake_system.push("YaHei UI".into());

    // 1. 聚焦输入关键词：自动弹出、不抢焦点、按精确/前缀/词界/子串排序。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.subtitle_style.system_fonts = fake_system.clone();
            app.set_style_font("InitialFont".into(), window, cx);
        });
        window.render_frame(cx);
        let input = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .font_input()
            .clone();
        input.read(cx).focus_handle(cx).focus(window, cx);
        window.render_frame(cx);
        input.update(cx, |s, cx| s.select_all(window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for key in ["y", "a", "h", "e", "i"] {
            window.press(key, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let input = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .font_input()
            .clone();
        window.render_frame(cx);
        assert!(
            input.read(cx).focus_handle(cx).is_focused(window),
            "实时搜索弹层不得抢走输入框焦点"
        );
        assert_eq!(
            input.read(cx).value().as_ref(),
            "yahei",
            "逐字按键应写入 font_input"
        );
        assert!(
            app.read(cx).style_state().font_suggest.open,
            "输入字符后 font_suggest.open 应为 true"
        );
        let popup = window.within("se-font-suggest-popup");
        assert_eq!(
            popup.find_by_label("YaHei UI").role(),
            Some(gpui_kit::Role::MenuItem),
            "字体建议项保留 MenuItem 原生角色（默认箭头光标、输入框方向键+Enter 可达）"
        );
        let y_prefix = popup
            .try_find_by_label("YaHei UI")
            .expect("前缀命中")
            .bounds()
            .origin
            .y;
        let y_boundary = popup
            .try_find_by_label("Microsoft YaHei")
            .expect("词界命中")
            .bounds()
            .origin
            .y;
        let y_sub = popup
            .try_find_by_label("MyYaHei")
            .expect("子串命中")
            .bounds()
            .origin
            .y;
        assert!(
            y_prefix < y_boundary && y_boundary < y_sub,
            "匹配排序应为 前缀 < 词界 < 子串"
        );

        // 2. Escape 收起弹层并恢复原字体名，且保持输入框焦点。
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("se-font-suggest-popup").is_none());
        assert_eq!(input.read(cx).value().as_ref(), "InitialFont");
        assert_eq!(app.read(cx).effective_style().font_name, "InitialFont");
        assert!(input.read(cx).focus_handle(cx).is_focused(window));

        // 3. 无匹配词：展示空态文案，回车仍可原样应用自定义字体名。
        input.update(cx, |s, cx| s.select_all(window, cx));
        for key in ["z", "z", "z", "n", "o", "m"] {
            window.press(key, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let input = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .font_input()
            .clone();
        window.render_frame(cx);
        assert_eq!(input.read(cx).value().as_ref(), "zzznom");
        assert!(app.read(cx).style_state().font_suggest.open);
        window.find("se-font-suggest-empty");
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let input = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .font_input()
            .clone();
        window.render_frame(cx);
        assert!(window.try_find("se-font-suggest-popup").is_none());
        assert_eq!(app.read(cx).effective_style().font_name, "zzznom");
        assert_eq!(input.read(cx).value().as_ref(), "zzznom");

        // 4. 尚未改动当前字体名时按 ↓：展开完整列表，长列表高亮胶囊裁切层覆盖完整内容高度。
        window.press("down", cx);
        window.render_frame(cx);
        let clip_h = f32::from(
            window
                .find("se-font-suggest-pill-clip")
                .bounds()
                .size
                .height,
        );
        assert!(
            clip_h > 320.0,
            "长候选列表高亮胶囊裁切层必须覆盖超出视口的内容高度，当前 {clip_h}"
        );
        for _ in 0..10 {
            window.press("down", cx);
        }
        window.render_frame(cx);
        assert_eq!(app.read(cx).style_state().font_suggest.selected, Some(10));

        // 5. 键入关键词后左键点击候选：在 Blur 重置之前应用选中字体，并收起不重开。
        input.read(cx).focus_handle(cx).focus(window, cx);
        input.update(cx, |s, cx| s.select_all(window, cx));
        for key in ["y", "a", "h", "e", "i"] {
            window.press(key, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row_pos = window
            .within("se-font-suggest-popup")
            .try_find_by_label("Microsoft YaHei")
            .expect("Microsoft YaHei 候选")
            .bounds()
            .center();
        window.pointer_down(row_pos, MouseButton::Left, cx);
        window.pointer_up(row_pos, MouseButton::Left, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let input = app
            .read(cx)
            .style_state()
            .controls()
            .unwrap()
            .font_input()
            .clone();
        window.render_frame(cx);
        assert!(window.try_find("se-font-suggest-popup").is_none());
        assert_eq!(app.read(cx).effective_style().font_name, "Microsoft YaHei");
        assert_eq!(input.read(cx).value().as_ref(), "Microsoft YaHei");

        // 6. 键入草稿后点右侧下拉按钮：实时弹层收起，下拉菜单沿用同一筛选词。
        input.update(cx, |s, cx| s.select_all(window, cx));
        for key in ["y", "a", "h", "e", "i"] {
            window.press(key, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-font-suggest-popup").is_some());
        window.click("se-font-menu", cx);
        window.render_frame(cx);
        assert!(window.try_find("se-font-suggest-popup").is_none());
        let menu = window.within("popup-menu");
        menu.try_find_by_label("Microsoft YaHei")
            .expect("下拉菜单应沿用关键词筛选");
        assert!(
            menu.try_find_by_label("AlphaFont00").is_none(),
            "下拉菜单应过滤不匹配字体"
        );
    })
    .unwrap();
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

fn advance_motion(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle, ms: u64) {
    use gpui_kit::test::TestWindowExt as _;
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(ms));
    cx.update_window(handle, |_, w, cx| {
        w.simulate_next_frame(cx);
        w.render_frame(cx);
    })
    .expect("advance animation frame");
}

#[gpui_kit::test]
fn style_inspector_slide_resets_and_exits_non_interactively(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};

    cx.update(|cx| cx.set_reduce_motion(false));
    let (app, handle) = super::subtitle_edit::keyboard_editor(cx, "检查器滑动与退场.srt");
    for _ in 0..3 {
        advance_motion(cx, handle, 400);
    }
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("se-inspector").is_none());
        assert!(w.try_find("se-inspector-exiting").is_none());
        w.click("se-style-toggle", cx);
        w.render_frame(cx);
    })
    .unwrap();

    // 首帧从关闭偏移滑入：外框宽度固定 300 且不位移，内层相对外框有正向滑移。
    let (initial_slide, outer_w) = cx
        .update_window(handle, |_, w, _| {
            let outer = w.find("se-inspector").bounds();
            let inner = w.find("se-inspector-panel").bounds();
            (
                f32::from(inner.origin.x - outer.origin.x),
                f32::from(outer.size.width),
            )
        })
        .unwrap();
    assert!(
        (outer_w - crate::ui::subtitle_style::PANEL_W).abs() < 0.5,
        "外框宽度应固定为面板宽：{outer_w}"
    );
    assert!(initial_slide > 3.0, "首帧应从右侧偏移滑入：{initial_slide}");

    advance_motion(cx, handle, 40);
    let mid_slide = cx
        .update_window(handle, |_, w, _| {
            f32::from(
                w.find("se-inspector-panel").bounds().origin.x
                    - w.find("se-inspector").bounds().origin.x,
            )
        })
        .unwrap();
    assert!(
        mid_slide < initial_slide && mid_slide > -2.0,
        "40ms 后应向 0 滑近而非硬跳：initial={initial_slide} mid={mid_slide}"
    );

    for _ in 0..4 {
        advance_motion(cx, handle, 400);
    }
    cx.update_window(handle, |_, w, cx| {
        let outer = w.find("se-inspector").bounds();
        let inner = w.find("se-inspector-panel").bounds();
        let settled = f32::from(inner.origin.x - outer.origin.x);
        assert!(settled.abs() < 0.5, "落位后滑移应归零：{settled}");
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert_eq!(w.simulate_next_frame(cx), 0, "检查器打开静止后必须零帧请求");
    })
    .unwrap();

    // 逻辑关闭：立即从 se-inspector 卸下，只剩无焦点、无交互控件 ID 的退场层。
    cx.update_window(handle, |_, w, cx| {
        w.click("se-style-toggle", cx);
        w.render_frame(cx);
        assert!(!app.read(cx).style_state().inspector_open);
        assert!(w.try_find("se-inspector").is_none());
        assert!(w.try_find("se-inspector-exiting").is_some());
        assert!(w.try_find("se-inspector-close").is_none());
        assert!(w.try_find("se-toggle-bold").is_none());
        let exiting = w.find("se-inspector-exiting");
        assert_ne!(exiting.focused(), Some(true));
        assert_eq!(exiting.role(), None);

        let b = exiting.bounds();
        let pos = gpui_kit::point(b.left() + gpui_kit::px(40.), b.top() + gpui_kit::px(90.));
        w.pointer_down(pos, gpui_kit::MouseButton::Left, cx);
        w.pointer_up(pos, gpui_kit::MouseButton::Left, cx);
        w.render_frame(cx);
        assert!(
            !app.read(cx).style_state().inspector_open,
            "点击退场层不应触发内部关闭/开关按钮"
        );
        assert!(!app.read(cx).effective_style().bold, "退场层不应改样式");
    })
    .unwrap();

    // 退场播完彻底卸载且零帧；卸载后重开，滑入弹簧已归位到关闭偏移再滑入。
    for _ in 0..4 {
        advance_motion(cx, handle, 400);
    }
    cx.update_window(handle, |_, w, cx| {
        assert!(w.try_find("se-inspector-exiting").is_none());
        assert!(w.try_find("se-inspector").is_none());
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert_eq!(w.simulate_next_frame(cx), 0, "检查器退场静止后必须零帧请求");
    })
    .unwrap();
    advance_motion(cx, handle, 400);
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(w.simulate_next_frame(cx), 0);
        w.click("se-style-toggle", cx);
        w.render_frame(cx);
        let reopen_slide = f32::from(
            w.find("se-inspector-panel").bounds().origin.x
                - w.find("se-inspector").bounds().origin.x,
        );
        assert!(
            reopen_slide > 3.0 && reopen_slide < 14.0,
            "卸载后重开弹簧必须已归位到关闭偏移再滑入：{reopen_slide}"
        );
    })
    .unwrap();

    // 减少动态效果：开合立即完成，无退场层、无位移、零帧。
    cx.update(|cx| cx.set_reduce_motion(true));
    for _ in 0..2 {
        advance_motion(cx, handle, 300);
    }
    cx.update_window(handle, |_, w, cx| {
        w.click("se-style-toggle", cx);
        w.render_frame(cx);
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert!(w.try_find("se-inspector").is_none());
        assert!(w.try_find("se-inspector-exiting").is_none());
        assert_eq!(w.simulate_next_frame(cx), 0);

        w.click("se-style-toggle", cx);
        w.render_frame(cx);
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert!(w.try_find("se-inspector").is_some());
        let offset = f32::from(
            w.find("se-inspector-panel").bounds().origin.x
                - w.find("se-inspector").bounds().origin.x,
        );
        assert!(
            offset.abs() < 0.01,
            "reduce-motion 下不应有滑入位移：{offset}"
        );
        assert_eq!(w.simulate_next_frame(cx), 0);
    })
    .unwrap();
    cx.update(|cx| cx.set_reduce_motion(false));
}

#[gpui_kit::test]
fn style_inspector_disclosure_settles_and_snaps_under_reduce_motion(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::StyleToggleKind;
    use gpui_kit::test::TestWindowExt as _;

    cx.update(|cx| cx.set_reduce_motion(false));
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let path = dir.join("bg-karaoke-disclosure.ass");
    std::fs::write(
        &path,
        "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.00,0:00:02.00,Default,,0,0,0,,{\\k40}甲{\\k60}乙\n",
    )
    .unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(path), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("se-style-toggle", cx);
        w.render_frame(cx);
    })
    .unwrap();
    for kind in [StyleToggleKind::Background, StyleToggleKind::Karaoke] {
        cx.update(|cx| {
            app.update(cx, |app, cx| app.set_style_toggle(kind, false, cx));
        });
    }
    for _ in 0..4 {
        advance_motion(cx, handle, 300);
    }

    let cases = [
        (
            StyleToggleKind::Background,
            "se-bg-disclosure",
            "se-color-background",
        ),
        (
            StyleToggleKind::Karaoke,
            "se-karaoke-disclosure",
            "se-color-karaoke",
        ),
    ];
    let mut bg_full_h = 0.0_f32;
    for (kind, container_id, inner_id) in cases {
        cx.update_window(handle, |_, w, _| {
            assert!(w.try_find(container_id).is_none());
            assert!(w.try_find(inner_id).is_none());
        })
        .unwrap();

        cx.update(|cx| {
            app.update(cx, |app, cx| app.set_style_toggle(kind, true, cx));
        });
        // 先画一帧让量测写入内容自然高度，再推进时钟采样弹簧中途位置。
        cx.update_window(handle, |_, w, cx| w.render_frame(cx))
            .unwrap();
        advance_motion(cx, handle, 15);
        let mid_h = cx
            .update_window(handle, |_, w, _| {
                assert!(
                    w.try_find(container_id).is_some(),
                    "{container_id} 展开中应挂载"
                );
                assert!(w.try_find(inner_id).is_some(), "{inner_id} 展开中应在场");
                f32::from(w.find(container_id).bounds().size.height)
            })
            .unwrap();

        for _ in 0..4 {
            advance_motion(cx, handle, 400);
        }
        let full_h = cx
            .update_window(handle, |_, w, cx| {
                let h = f32::from(w.find(container_id).bounds().size.height);
                // 滚进检查器视口再断 .visible()（ElementSnapshot 的 visible 看裁切后面积）。
                let scroll = &app.read(cx).subtitle_style.scroll;
                let top = w.find("se-inspector-scroll").bounds().origin.y;
                let target = w.find(container_id).bounds().origin.y;
                let mut offset = scroll.offset();
                offset.y += top + gpui_kit::px(30.) - target;
                scroll.set_offset(offset);
                w.render_frame(cx);

                assert!(w.find(inner_id).visible(), "{inner_id} 开启后必须真实可见");
                if kind == StyleToggleKind::Background {
                    for id in [
                        "se-slider-opacity",
                        "se-slider-pad-x",
                        "se-slider-pad-y",
                        "se-slider-radius",
                    ] {
                        assert!(w.find(id).visible(), "{id} 开启后必须可见");
                    }
                }
                w.simulate_next_frame(cx);
                w.render_frame(cx);
                assert_eq!(
                    w.simulate_next_frame(cx),
                    0,
                    "{container_id} 展开静止后零帧"
                );
                h
            })
            .unwrap();
        if kind == StyleToggleKind::Background {
            bg_full_h = full_h;
        }
        assert!(full_h > 16.0, "完整高度异常：{full_h}");
        assert!(
            mid_h > 0.5 && mid_h < full_h - 3.0,
            "展开应平滑长高而非首帧跳满：mid={mid_h} full={full_h}"
        );

        cx.update_window(handle, |_, w, cx| {
            app.update(cx, |app, cx| app.set_style_toggle(kind, false, cx));
            w.render_frame(cx);
            assert!(
                w.try_find(inner_id).is_none(),
                "收起期 {inner_id} 必须立即不可查找（非交互退场）"
            );
            let h0 = f32::from(w.find(container_id).bounds().size.height);
            assert!(h0 > full_h * 0.8, "关闭首帧高度不应硬跳：{h0} vs {full_h}");
        })
        .unwrap();
        advance_motion(cx, handle, 55);
        let collapse_mid = cx
            .update_window(handle, |_, w, _| {
                f32::from(w.find(container_id).bounds().size.height)
            })
            .unwrap();
        assert!(
            collapse_mid > 1.0 && collapse_mid < full_h - 2.0,
            "收起期高度应平滑缩小：mid={collapse_mid} full={full_h}"
        );
        for _ in 0..4 {
            advance_motion(cx, handle, 400);
        }
        cx.update_window(handle, |_, w, cx| {
            assert!(
                w.try_find(container_id).is_none(),
                "{container_id} 收起后应卸载"
            );
            assert!(w.try_find(inner_id).is_none());
            w.simulate_next_frame(cx);
            w.render_frame(cx);
            assert_eq!(
                w.simulate_next_frame(cx),
                0,
                "{container_id} 收起静止后零帧"
            );
        })
        .unwrap();
    }

    // 减少动态效果：两个子区同时开/关都在首帧落位或卸载，且零帧请求。
    cx.update(|cx| cx.set_reduce_motion(true));
    cx.update_window(handle, |_, w, cx| {
        for kind in [StyleToggleKind::Background, StyleToggleKind::Karaoke] {
            app.update(cx, |app, cx| app.set_style_toggle(kind, true, cx));
        }
        w.render_frame(cx);
        let snap_bg_h = f32::from(w.find("se-bg-disclosure").bounds().size.height);
        assert!(
            (snap_bg_h - bg_full_h).abs() < 1.0,
            "reduce-motion 首帧即应到自然全高：{snap_bg_h} vs {bg_full_h}"
        );
        let scroll = app.read(cx).subtitle_style.scroll.clone();
        let top = w.find("se-inspector-scroll").bounds().origin.y;
        let target = w.find("se-bg-disclosure").bounds().origin.y;
        let mut offset = scroll.offset();
        offset.y += top + gpui_kit::px(30.) - target;
        scroll.set_offset(offset);
        w.render_frame(cx);
        assert!(w.find("se-color-background").visible());

        let target_k = w.find("se-color-karaoke").bounds().origin.y;
        let mut offset_k = scroll.offset();
        offset_k.y += top + gpui_kit::px(30.) - target_k;
        scroll.set_offset(offset_k);
        w.render_frame(cx);
        assert!(w.find("se-color-karaoke").visible());

        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert_eq!(w.simulate_next_frame(cx), 0, "reduce-motion 展开零帧");

        for kind in [StyleToggleKind::Background, StyleToggleKind::Karaoke] {
            app.update(cx, |app, cx| app.set_style_toggle(kind, false, cx));
        }
        w.render_frame(cx);
        assert!(w.try_find("se-bg-disclosure").is_none());
        assert!(w.try_find("se-karaoke-disclosure").is_none());
        assert!(w.try_find("se-color-background").is_none());
        assert!(w.try_find("se-color-karaoke").is_none());
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert_eq!(w.simulate_next_frame(cx), 0, "reduce-motion 收起零帧");
    })
    .unwrap();
    cx.update(|cx| cx.set_reduce_motion(false));
}

#[gpui_kit::test]
fn alignment_cells_arrow_navigation_moves_focus_and_updates_style(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::subtitle::styled::AssAlignment;

    cx.update(|cx| cx.set_reduce_motion(false));
    let (app, handle) = super::subtitle_edit::keyboard_editor(cx, "对齐九宫格方向键.srt");
    cx.update_window(handle, |_, w, cx| {
        w.click("se-style-toggle", cx);
        w.render_frame(cx);
        let scroll = &app.read(cx).subtitle_style.scroll;
        let top = w.find("se-inspector-scroll").bounds().origin.y;
        let target = w.find("se-align-5").bounds().origin.y;
        let mut offset = scroll.offset();
        offset.y += top + gpui_kit::px(60.) - target;
        scroll.set_offset(offset);
        w.render_frame(cx);
        w.click("se-align-5", cx);
    })
    .unwrap();
    cx.run_until_parked();

    let position_before = cx.update(|cx| app.read(cx).style_state().position_ms);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("se-align-5").focused(), Some(true));

        for (key, code, expected) in [
            ("right", "6", AssAlignment::MiddleRight),
            ("down", "3", AssAlignment::BottomRight),
            ("left", "2", AssAlignment::BottomCenter),
            ("up", "5", AssAlignment::Center),
        ] {
            w.press(key, cx);
            w.render_frame(cx);
            assert_eq!(
                w.find(format!("se-align-{code}")).focused(),
                Some(true),
                "{key} 后焦点应到 se-align-{code}"
            );
            assert_eq!(
                app.read(cx).subtitle_style.style.alignment,
                expected,
                "{key} 后对齐值应同步"
            );
        }

        // 网格边界钳制：到顶后不再上移，且方向键绝不穿透去快进/快退视频。
        w.press("up", cx);
        w.render_frame(cx);
        assert_eq!(w.find("se-align-8").focused(), Some(true));
        w.press("up", cx);
        w.render_frame(cx);
        assert_eq!(w.find("se-align-8").focused(), Some(true));
        assert_eq!(
            app.read(cx).subtitle_style.style.alignment,
            AssAlignment::TopCenter
        );

        // 带修饰键的方向键不拦截：焦点与对齐保持不变。
        w.press("shift-right", cx);
        w.render_frame(cx);
        assert_eq!(w.find("se-align-8").focused(), Some(true));
        assert_eq!(
            app.read(cx).subtitle_style.style.alignment,
            AssAlignment::TopCenter
        );

        assert_eq!(
            app.read(cx).style_state().position_ms,
            position_before,
            "方向键必须 stop_propagation，不能触发播放器快进/快退"
        );

        // 九宫格滑动高亮框在选中格落位（无弹簧抖动尾差）。
        crate::app::activation_probe::reset();
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for _ in 0..4 {
        advance_motion(cx, handle, 300);
    }
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(
            crate::app::activation_probe::get(),
            1,
            "加了方向键处理后 Enter 仍只能激活一次"
        );
        let hl = w.find("se-align-highlight").bounds();
        let cell = w.find("se-align-8").bounds();
        assert!(
            (f32::from(hl.origin.x - cell.origin.x)).abs() < 1.0
                && (f32::from(hl.origin.y - cell.origin.y)).abs() < 1.0,
            "九宫格高亮框应落在当前选中格上：{hl:?} vs {cell:?}"
        );
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert_eq!(w.simulate_next_frame(cx), 0, "高亮框静止后零帧请求");
    })
    .unwrap();
}

#[gpui_kit::test]
fn style_inspector_burn_demotes_when_document_dirty(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::{CapsState, LinkedVideo, StyleToggleKind};
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use oneasr_core::subtitle::burn::BurnCaps;

    fn quad_bg(w: &gpui_kit::Window, id: &'static str) -> gpui_kit::Hsla {
        use gpui_kit::test::TestWindowExt as _;
        let bounds = w.find(id).bounds().scale(w.scale_factor());
        w.painted_quads()
            .into_iter()
            .find(|q| q.bounds == bounds)
            .unwrap_or_else(|| panic!("找不到 {id} 的绘制面块：{bounds:?}"))
            .background
            .as_solid()
            .expect("按钮底色应为纯色")
    }

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "压制主按钮层级.srt",
        "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((1920, 1080)),
                duration_sec: Some(10.),
                fps: Some(24.),
            });
            app.subtitle_style.caps = CapsState::Ready(BurnCaps {
                has_ass_filter: true,
                has_libx264: true,
                ..BurnCaps::NONE
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("se-style-toggle", cx);
        w.render_frame(cx);
        let scroll = &app.read(cx).subtitle_style.scroll;
        let top = w.find("se-inspector-scroll").bounds().origin.y;
        let target = w.find("se-burn").bounds().origin.y;
        let mut offset = scroll.offset();
        offset.y += top + gpui_kit::px(80.) - target;
        scroll.set_offset(offset);
        w.render_frame(cx);
        w.pointer_move(
            gpui_kit::point(gpui_kit::px(5.), gpui_kit::px(200.)),
            None,
            cx,
        );
        w.render_frame(cx);
        assert!(!app.read(cx).subtitle_dirty());
        assert_eq!(app.read(cx).burn_block_reason(), None, "前置应允许压制");
    })
    .unwrap();
    for _ in 0..3 {
        advance_motion(cx, handle, 300);
    }

    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let primary: gpui_kit::Hsla = cx.theme().tokens.button_primary.into();
        let raised = crate::design::ink(cx).raised;
        assert_eq!(
            quad_bg(w, "se-burn"),
            primary,
            "干净文档时 se-burn 应为主按钮"
        );

        app.update(cx, |app, cx| {
            app.set_style_toggle(StyleToggleKind::Bold, true, cx)
        });
        w.render_frame(cx);
        assert!(app.read(cx).subtitle_dirty(), "改样式后文档应为未保存脏态");
        assert_eq!(
            quad_bg(w, "se-burn"),
            crate::design::ink(cx).accent_soft,
            "有未保存改动时 se-burn 降为次按钮并使用强调浅底，不再像禁用"
        );
        assert_ne!(quad_bg(w, "se-burn"), raised);
        assert_ne!(
            w.find("se-burn").disabled(),
            Some(true),
            "脏文档下 se-burn 仍可点击（未禁用）"
        );
        let lang = app.read(cx).ui_lang();
        assert_eq!(
            w.find("se-burn").description(),
            Some(crate::i18n::L::SE_BURN_DIRTY_TIP.get(lang)),
            "脏文档下 se-burn tooltip 说明用当前字幕和样式导出且不保存字幕文件"
        );
        assert_eq!(
            quad_bg(w, "se-save"),
            primary,
            "未保存时主按钮唯一归属 se-save"
        );

        app.update(cx, |app, cx| {
            app.set_style_toggle(StyleToggleKind::Bold, false, cx)
        });
        w.render_frame(cx);
        assert!(!app.read(cx).subtitle_dirty(), "还原样式后文档应恢复干净");
        assert_eq!(
            quad_bg(w, "se-burn"),
            primary,
            "恢复干净后 se-burn 升回主按钮"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn burn_progress_and_hw_ready_copy_avoid_jargon_and_ignore_stale_jobs(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::{CapsState, LinkedVideo};
    use crate::i18n::L;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::i18n::UiLang;
    use oneasr_core::subtitle::burn::{
        BurnCaps, BurnEncoder, BurnOutcome, BurnPhase, BurnProgress,
    };
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    let jargon = [
        "libass",
        "libx264",
        "ffmpeg",
        "h264_nvenc",
        "h264_qsv",
        "h264_amf",
        "videotoolbox",
        "path",
        "crf",
        "ass 滤镜",
        "h.264",
        "burn-in",
    ];
    for entry in [
        L::SE_STYLE_TOGGLE,
        L::SE_FFMPEG_CHECKING,
        L::SE_FFMPEG_MISSING,
        L::SE_FFMPEG_NO_ASS,
        L::SE_FFMPEG_NO_X264,
        L::SE_FFMPEG_READY,
        L::SE_BURN,
        L::SE_BURN_RUNNING,
        L::SE_BURN_RETRYING_CPU,
        L::SE_BURN_SAVING,
        L::SE_BURN_MODE_HW,
        L::SE_BURN_MODE_CPU,
        L::SE_BURN_CANCEL,
        L::SE_BURN_DONE,
        L::SE_BURN_CANCELLED,
        L::SE_BURN_FAILED,
        L::S_BURN_UNAVAILABLE,
    ] {
        for lang in [UiLang::Zh, UiLang::En] {
            let text = entry.get(lang).to_ascii_lowercase();
            for term in jargon {
                assert!(
                    !text.contains(term),
                    "面向用户的压制文案不应暴露技术词 `{term}`: {text}"
                );
            }
        }
    }

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "硬件导出.srt",
        "1\n00:00:00,000 --> 00:00:02,000\n你好\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((1920, 1080)),
                duration_sec: Some(10.),
                fps: Some(24.),
            });
            app.subtitle_style.ffmpeg_path = Some(dir.join("ffmpeg"));
            app.subtitle_style.caps = CapsState::Ready(BurnCaps {
                has_ass_filter: true,
                has_nvenc: !cfg!(target_os = "macos"),
                has_videotoolbox: cfg!(target_os = "macos"),
                has_libx264: false,
                ..BurnCaps::NONE
            });
            assert_eq!(
                app.burn_block_reason(),
                None,
                "只有硬件 H.264 编码器时也必须允许导出"
            );
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("se-style-toggle", cx);
        w.render_frame(cx);
        assert!(w.try_find("se-ffmpeg-status").is_some());

        app.update(cx, |app, cx| {
            let cancel = Arc::new(AtomicBool::new(false));
            app.install_burn_run(7, dir.join("out.mp4"), cancel);
            // 过期任务消息必须被忽略，不能改写当前任务进度或误收尾。
            app.on_burn_progress(
                6,
                BurnProgress {
                    out_sec: 9.0,
                    duration_sec: Some(10.0),
                    fraction: Some(0.9),
                    speed: None,
                    encoder: BurnEncoder::Libx264,
                    phase: BurnPhase::Encoding,
                },
                cx,
            );
            assert_eq!(app.subtitle_style.burn.as_ref().unwrap().progress, None);
            app.on_burn_done(
                6,
                dir.join("old.mp4"),
                Ok(BurnOutcome {
                    output_path: dir.join("old.mp4"),
                    encoder: BurnEncoder::Libx264,
                    fell_back_to_cpu: false,
                    transcoded_audio: false,
                }),
                cx,
            );
            assert!(app.subtitle_style.burn.is_some());

            app.on_burn_progress(
                7,
                BurnProgress {
                    out_sec: 4.2,
                    duration_sec: Some(10.0),
                    fraction: Some(0.42),
                    speed: Some(3.1),
                    encoder: BurnEncoder::Nvenc,
                    phase: BurnPhase::Encoding,
                },
                cx,
            );
        });
        w.render_frame(cx);
        assert!(w.try_find("se-burn-panel").is_some());
        assert!(w.try_find("se-burn-status").is_some());
        assert!(w.try_find("se-burn-progress").is_some());
        assert!(w.try_find("se-burn-cancel").is_some());
        let viewport = w.find("se-inspector-scroll").bounds();
        let cancel_bounds = w.find("se-burn-cancel").bounds();
        assert!(
            cancel_bounds.top() >= viewport.top() && cancel_bounds.bottom() <= viewport.bottom(),
            "默认 1360x760 开始导出后取消按钮须落在可视区域内: cancel={cancel_bounds:?}, viewport={viewport:?}"
        );
        assert_eq!(
            app.read(cx).subtitle_style.burn.as_ref().unwrap().progress,
            Some(0.42)
        );

        app.update(cx, |app, cx| {
            app.on_burn_progress(
                7,
                BurnProgress {
                    out_sec: 0.0,
                    duration_sec: Some(10.0),
                    fraction: None,
                    speed: None,
                    encoder: BurnEncoder::Libx264,
                    phase: BurnPhase::RetryingCpu,
                },
                cx,
            );
            assert_eq!(app.subtitle_style.burn.as_ref().unwrap().progress, None);
            app.on_burn_progress(
                7,
                BurnProgress {
                    out_sec: 10.0,
                    duration_sec: Some(10.0),
                    fraction: Some(1.0),
                    speed: None,
                    encoder: BurnEncoder::Libx264,
                    phase: BurnPhase::Saving,
                },
                cx,
            );
            assert_eq!(
                app.subtitle_style.burn.as_ref().unwrap().progress,
                Some(0.99),
                "保存完成退出前进度必须封顶 99%"
            );
        });
        w.render_frame(cx);
        assert!(w.try_find("se-burn-progress").is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn fullscreen_hud_exiting_passes_clicks_and_drops_focus(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};

    cx.update(|cx| cx.set_reduce_motion(false));
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "fullscreen-exit-passthrough.srt",
        "1\n00:00:00,000 --> 00:00:06,000\n字幕\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("fs.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(6.),
                fps: Some(24.),
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1280., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("se-fullscreen-toggle", cx);
        w.render_frame(cx);
        w.render_frame(cx);
        assert!(app.read(cx).fullscreen_hud_visible());
        assert!(w.try_find("se-fs-controls").is_some());
        assert!(w.try_find("se-fs-scrubber").is_some());

        // 悬停进度条让拇指弹簧进入放大态并落位，随后移出热区立即触发隐藏。
        let scrub_center = w.find("se-fs-scrubber").bounds().center();
        w.pointer_move(scrub_center, None, cx);
        w.render_frame(cx);
    })
    .unwrap();
    for _ in 0..3 {
        advance_motion(cx, handle, 300);
    }
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.pointer_move(
            gpui_kit::point(gpui_kit::px(640.), gpui_kit::px(380.)),
            None,
            cx,
        );
        assert!(
            !app.read(cx).fullscreen_hud_visible(),
            "移出热区应立即逻辑隐藏"
        );
        w.render_frame(cx);

        assert!(w.try_find("se-fs-controls").is_none());
        assert!(
            w.try_find("se-fs-controls-exiting").is_some(),
            "100ms 退场期应绘制 se-fs-controls-exiting"
        );
        for id in [
            "se-fs-scrubber",
            "se-play-toggle",
            "se-prev-cue",
            "se-next-cue",
            "se-fs-pin",
            "se-fullscreen-toggle",
        ] {
            assert!(
                w.try_find(id).is_none(),
                "退场底栏内不应残留可交互控件 {id}"
            );
        }
        let exiting = w.find("se-fs-controls-exiting");
        assert_ne!(exiting.focused(), Some(true));
        assert_eq!(exiting.role(), None);

        // Tab 不会落进退场底栏。
        w.focus_next(cx);
        w.render_frame(cx);
        assert_ne!(w.find("se-fs-controls-exiting").focused(), Some(true));

        // 在退场底栏位置直接按下/抬起（不移动指针，避免热区重新唤出）：
        // 点击必须穿透到视频舞台并重新唤出 HUD，且不能触发隐藏播放按钮。
        let eb = w.find("se-fs-controls-exiting").bounds();
        let pos = gpui_kit::point(eb.left() + gpui_kit::px(90.), eb.center().y);
        assert!(w.find("se-preview-frame").bounds().contains(&pos));
        let playing_before = app.read(cx).style_state().playing;
        w.pointer_down(pos, gpui_kit::MouseButton::Left, cx);
        w.pointer_up(pos, gpui_kit::MouseButton::Left, cx);
        w.render_frame(cx);

        assert_eq!(
            app.read(cx).style_state().playing,
            playing_before,
            "退场底栏不得吞掉或转发成隐藏播放按钮点击"
        );
        assert!(
            app.read(cx).fullscreen_hud_visible(),
            "点击应穿透到视频舞台并唤出 HUD（证明没有被退场层拦截）"
        );
        assert!(
            app.read(cx).subtitle_focus.is_focused(w),
            "焦点应归字幕/舞台"
        );
    })
    .unwrap();

    // 播放结束后退场层彻底卸载，静止零帧。
    cx.update_window(handle, |_, w, cx| {
        app.update(cx, |app, cx| {
            app.subtitle_style.fullscreen_chrome_visible = false;
            cx.notify();
        });
        w.render_frame(cx);
    })
    .unwrap();
    for _ in 0..3 {
        advance_motion(cx, handle, 300);
    }
    cx.update_window(handle, |_, w, cx| {
        assert!(w.try_find("se-fs-controls-exiting").is_none());
        assert!(w.try_find("se-fs-controls").is_none());
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert_eq!(w.simulate_next_frame(cx), 0, "HUD 退场静止后必须零帧");
        app.update(cx, |app, cx| app.exit_preview_fullscreen(w, cx));
        w.render_frame(cx);
        assert!(!app.read(cx).preview_fullscreen());
    })
    .unwrap();
}

#[gpui_kit::test]
fn inline_preview_scrubber_sits_between_stage_and_transport_and_seeks_globally(
    cx: &mut TestAppContext,
) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "inline_scrub.srt",
        "1\n00:00:00,000 --> 00:00:04,000\n第一句\n\n2\n00:01:00,000 --> 00:01:05,000\n第二句\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(120.),
                fps: Some(24.),
            });
            app.subtitle_style.timeline.view_start_ms = 0;
            app.subtitle_style.timeline.view_len_ms = Some(10_000);
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let stage = w.find("se-preview-frame").bounds();
        let bar = w.find("se-preview-scrubber").bounds();
        let clock = w.find("se-transport-clock").bounds();
        assert!(
            bar.top() >= stage.bottom() - px(0.5),
            "进度条必须在视频舞台下方: bar={bar:?} stage={stage:?}"
        );
        assert!(
            bar.bottom() <= clock.top() + px(0.5),
            "进度条必须在播控栏上方: bar={bar:?} clock={clock:?}"
        );
        for (frac, expected) in [(0.25_f32, 30_000_u64), (0.5, 60_000), (0.999, 120_000)] {
            let p = point(bar.left() + bar.size.width * frac, bar.center().y);
            w.dispatch_event(
                MouseDownEvent {
                    button: MouseButton::Left,
                    position: p,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            w.dispatch_event(
                MouseUpEvent {
                    button: MouseButton::Left,
                    position: p,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            w.render_frame(cx);
            assert!(
                app.read(cx).style_state().position_ms.abs_diff(expected) < 500,
                "frac={frac} 应按全片 120s 定位到 {expected}ms，实际 {}ms",
                app.read(cx).style_state().position_ms
            );
            assert!(app.read(cx).style_state().scrub.is_none());
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn preview_scrub_drag_over_timeline_keeps_global_mapping(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "scrub_source.srt",
        "1\n00:00:00,000 --> 00:00:04,000\n第一句\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(120.),
                fps: Some(24.),
            });
            app.subtitle_style.timeline.view_start_ms = 0;
            app.subtitle_style.timeline.view_len_ms = Some(10_000);
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let bar = w.find("se-preview-scrubber").bounds();
        let timeline = w.find("se-timeline").bounds();
        let start = point(bar.left() + bar.size.width * 0.25, bar.center().y);
        let drag_over_timeline = point(bar.left() + bar.size.width * 0.75, timeline.center().y);
        w.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: start,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(app.read(cx).style_state().is_preview_scrubbing());
        w.dispatch_event(
            MouseMoveEvent {
                position: drag_over_timeline,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        let mid_pos = app.read(cx).style_state().position_ms;
        assert!(
            mid_pos.abs_diff(90_000) < 1_000,
            "拖到底部局部时间轴上方时仍必须按全片 120s 映射到 ~90s，实际 {mid_pos}ms"
        );
        w.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: drag_over_timeline,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(app.read(cx).style_state().scrub.is_none());
        assert!(app.read(cx).style_state().position_ms.abs_diff(90_000) < 1_000);
    })
    .unwrap();
}

#[gpui_kit::test]
fn inline_preview_scrub_to_end_stops_instead_of_wrapping(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "scrub_end.srt",
        "1\n00:00:00,000 --> 00:00:06,000\n结尾\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(6.),
                fps: Some(24.),
            });
            app.subtitle_style.playing = true;
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let bar = w.find("se-preview-scrubber").bounds();
        let start = point(bar.left() + bar.size.width * 0.25, bar.center().y);
        let end = point(bar.right() + px(12.), bar.center().y);
        w.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: start,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        w.dispatch_event(
            MouseMoveEvent {
                position: end,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        w.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: end,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        w.render_frame(cx);
        assert_eq!(app.read(cx).style_state().position_ms, 6_000);
        assert!(
            !app.read(cx).style_state().playing,
            "播放中拖到 100% 应停在结尾，不得绕回 0:00 重播"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn inline_preview_scrubber_disabled_when_empty_and_enabled_for_srt_only(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            cx.notify();
        });
        w.render_frame(cx);
        let bar = w.find("se-preview-scrubber").bounds();
        w.click("se-preview-scrubber", cx);
        w.render_frame(cx);
        assert_eq!(app.read(cx).style_state().position_ms, 0);
        assert!(app.read(cx).style_state().scrub.is_none());
        assert!(bar.size.height >= px(19.));

        let dir = pin_data_root();
        let srt = write_srt(
            &dir,
            "srt_only.srt",
            "1\n00:00:00,000 --> 00:00:10,000\n纯字幕\n",
        );
        app.update(cx, |app, cx| {
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
        w.render_frame(cx);
        let bar = w.find("se-preview-scrubber").bounds();
        let mid = point(bar.left() + bar.size.width * 0.5, bar.center().y);
        w.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: mid,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        w.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: mid,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        w.render_frame(cx);
        assert!(
            app.read(cx).style_state().position_ms.abs_diff(5_000) < 200,
            "纯 SRT 有字幕时也应允许拖到 50%"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn inline_speed_popover_does_not_overlap_scrubber(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "speed_pop.srt",
        "1\n00:00:00,000 --> 00:00:10,000\n倍速\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(10.),
                fps: Some(24.),
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("se-speed-toggle", cx);
        w.render_frame(cx);
        let bar = w.find("se-preview-scrubber").bounds();
        let pop = w.find("se-speed-popover").bounds();
        assert!(
            pop.bottom() <= bar.top() + px(0.5),
            "普通模式倍速弹层不得压住进度条: pop={pop:?} bar={bar:?}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn timeline_scrub_drag_over_preview_keeps_local_mapping(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "timeline_over_preview.srt",
        "1\n00:00:00,000 --> 00:00:04,000\n局部\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(120.),
                fps: Some(24.),
            });
            app.subtitle_style.timeline.view_start_ms = 0;
            app.subtitle_style.timeline.view_len_ms = Some(10_000);
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let timeline = w.find("se-timeline").bounds();
        let bar = w.find("se-preview-scrubber").bounds();
        let start = point(
            timeline.left() + timeline.size.width * 0.2,
            timeline.bottom() - px(24.),
        );
        let drag_to_preview = point(timeline.left() + timeline.size.width * 0.8, bar.center().y);
        w.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: start,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(app.read(cx).style_state().is_timeline_scrubbing());
        w.dispatch_event(
            MouseMoveEvent {
                position: drag_to_preview,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        let pos = app.read(cx).style_state().position_ms;
        assert!(
            pos <= 10_000 && pos.abs_diff(8_000) < 1_000,
            "底部波形拖到预览条上方时必须保持局部 10s 映射，不得被 Preview 捕获抢走，实际 {pos}ms"
        );
        w.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: drag_to_preview,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(app.read(cx).style_state().scrub.is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn inline_preview_scrub_resumes_when_released_before_end_and_clears_hover(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "scrub_resume.srt",
        "1\n00:00:00,000 --> 00:00:10,000\n继续\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(10.),
                fps: Some(24.),
            });
            app.subtitle_style.playing = true;
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let bar = w.find("se-preview-scrubber").bounds();
        let start = point(bar.left() + bar.size.width * 0.2, bar.center().y);
        let mid = point(bar.left() + bar.size.width * 0.5, bar.center().y);
        // 先悬停 20%，再拖到 50% 松手，松手后不得回跳到 20% 气泡
        w.dispatch_event(
            MouseMoveEvent {
                position: start,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        w.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: start,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        w.dispatch_event(
            MouseMoveEvent {
                position: mid,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        w.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: mid,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(app.read(cx).style_state().position_ms.abs_diff(5_000) < 300);
        assert!(
            app.read(cx).style_state().playing,
            "未拖到终点松手时应恢复播放"
        );
        assert!(
            app.read(cx)
                .style_state()
                .preview_scrub_hover_x
                .get()
                .is_none(),
            "松手后应清掉 hover 坐标，避免气泡回跳到拖动起点"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn entering_fullscreen_while_scrubbing_finishes_active_scrub(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::{LinkedVideo, ScrubSession, ScrubSource};
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "scrub_fs.srt",
        "1\n00:00:00,000 --> 00:00:10,000\n全屏\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(10.),
                fps: Some(24.),
            });
            app.subtitle_style.scrub = Some(ScrubSession {
                source: ScrubSource::Timeline,
                resume: false,
            });
            app.subtitle_style.position_ms = 3_000;
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        let focus = app.read(cx).subtitle_focus.clone();
        focus.focus(w, cx);
        w.render_frame(cx);
        w.key_down("f", false, cx);
        w.render_frame(cx);
        assert!(app.read(cx).preview_fullscreen());
        assert!(
            app.read(cx).style_state().scrub.is_none(),
            "切换全屏前必须结束进行中的 scrub 会话，防止遗留 Timeline 拖动态"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn default_style_preset_syncs_with_settings_and_burn_toggle(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let _dir = pin_data_root();
    let srt = write_srt(
        &_dir,
        "burn_sync.srt",
        "1\n00:00:00,000 --> 00:00:05,000\n同步测试\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        // 字幕编辑器切换预设只作用于当前字幕，不再静默改写设置页任务列表压制默认样式。
        app.update(cx, |app, cx| {
            app.toggle_style_inspector(w, cx);
            app.apply_style_preset("doc", w, cx);
        });
        assert_eq!(
            app.read(cx).settings().default_style_preset,
            oneasr_core::subtitle::presets::DEFAULT_STYLE_PRESET_ID
        );
        app.update(cx, |app, cx| {
            app.apply_style_preset("cinema", w, cx);
        });
        assert_eq!(
            app.read(cx).settings().default_style_preset,
            oneasr_core::subtitle::presets::DEFAULT_STYLE_PRESET_ID
        );

        // 切到设置页：下拉直接可选内置预设与自定义预设，独立控制任务列表压制样式；编辑钮留在设置页打开专属弹窗。
        app.update(cx, |app, cx| {
            let mut store = app.style_state().user_presets.clone();
            store
                .add(
                    "临测预设",
                    oneasr_core::subtitle::styled::AssStyle::default(),
                )
                .unwrap();
            store.save().unwrap();
            app.subtitle_style.user_presets = store;
            app.go_screen(Screen::Settings, w, cx);
        });
        w.render_frame(cx);
        w.find("settings-default-style-value");
        w.find("sw-burn-mp4");
        w.find("settings-edit-style");
        w.click("settings-default-style-value", cx);
        w.render_frame(cx);
        let news_label = crate::i18n::se_preset_label("news");
        assert!(
            w.within("popup-menu")
                .try_find_by_label(news_label)
                .is_some(),
            "设置页下拉应列出内置预设 {news_label}"
        );
        assert!(
            w.within("popup-menu")
                .try_find_by_label("临测预设")
                .is_some(),
            "设置页下拉应列出自定义预设"
        );
        // 菜单项顺序：0 自定义标题，1 临测预设，2 分隔线，3 内置标题，4..=15 内置预设。
        w.click(("menu-row", 1usize), cx);
        w.render_frame(cx);
        assert_eq!(
            app.read(cx).settings().default_style_preset,
            "user:user-1",
            "设置页下拉选中自定义预设应写入 settings 草稿"
        );
        assert!(app.read(cx).settings_dirty());
        w.click("sw-burn-mp4", cx);
        assert!(app.read(cx).settings().output_burn_mp4);
        cx.set_reduce_motion(true);
        w.click("settings-edit-style", cx);
        w.render_frame(cx);
        assert_eq!(
            app.read(cx).screen,
            Screen::Settings,
            "编辑默认样式不得跳去字幕页"
        );
        assert!(app.read(cx).default_style_modal_open());
        w.find("default-style-modal");
        w.click("ds-cancel", cx);
        w.render_frame(cx);
        assert!(!app.read(cx).default_style_modal_open());
        assert_eq!(
            app.read(cx).settings().default_style_preset,
            "user:user-1",
            "关闭弹窗不改设置页已选引用"
        );

        // 文档编辑器内切预设不改写设置页选中的值；只有该自定义预设被删除时才回退。
        app.update(cx, |app, cx| {
            app.go_screen(Screen::SubtitleEdit, w, cx);
            app.apply_style_preset("doc", w, cx);
            assert_eq!(app.settings().default_style_preset, "user:user-1");
            app.apply_user_style_preset("user-1", w, cx);
            assert_eq!(app.settings().default_style_preset, "user:user-1");
            let (_, effects) = app.settings.save_default_style_preset("user:user-1".into());
            app.apply_effects(effects, cx);
            assert_eq!(app.settings().default_style_preset, "user:user-1");
            app.delete_user_style_preset("user-1", cx);
            assert_eq!(
                app.settings().default_style_preset,
                oneasr_core::subtitle::presets::DEFAULT_STYLE_PRESET_ID
            );
        });
    })
    .unwrap();
}

struct RemoveTempRoot(std::path::PathBuf);
impl Drop for RemoveTempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn render_win(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle) {
    use gpui_kit::test::TestWindowExt as _;
    cx.update_window(handle, |_, w, cx| w.render_frame(cx))
        .unwrap();
}

fn click_win(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle, id: &'static str) {
    use gpui_kit::test::TestWindowExt as _;
    cx.update_window(handle, |_, w, cx| w.click(id, cx))
        .unwrap();
    cx.run_until_parked();
}

fn press_win(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle, key: &str) {
    use gpui_kit::test::TestWindowExt as _;
    cx.update_window(handle, |_, w, cx| w.press(key, cx))
        .unwrap();
    cx.run_until_parked();
}

fn set_modal_name(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
    app: &gpui_kit::Entity<crate::app::OneAsrApp>,
    name: &str,
) {
    cx.update_window(handle, |_, w, cx| {
        let input = app
            .read(cx)
            .default_style_draft()
            .expect("默认样式草稿在场")
            .controls
            .preset_name_input()
            .clone();
        input.update(cx, |state, cx| state.set_value(name.to_owned(), w, cx));
    })
    .unwrap();
    cx.run_until_parked();
}

fn emit_modal_font_size(
    cx: &mut TestAppContext,
    app: &gpui_kit::Entity<crate::app::OneAsrApp>,
    value: f32,
) {
    use gpui_kit::component::slider::{SliderEvent, SliderValue};
    cx.update(|cx| {
        let slider = app
            .read(cx)
            .default_style_draft()
            .expect("默认样式草稿在场")
            .controls
            .slider(crate::app::subtitle_style::StyleSliderKind::FontSize)
            .clone();
        slider.update(cx, |_, cx| {
            cx.emit(SliderEvent::Change(SliderValue::Single(value)))
        });
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn default_style_modal_without_doc_isolates_settings_draft(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::{StyleToggleKind, preset_name_taken};
    use gpui_kit::test::TestWindowExt as _;

    cx.update(|cx| cx.set_reduce_motion(true));
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let _guard = RemoveTempRoot(dir.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Settings;
            app.update_settings(cx, |s| {
                s.default_style_preset = "builtin:cinema".to_owned();
                s.sound = false;
            });
            app.settings_save(cx);
            app.update_settings(cx, |s| s.sound = true);
        });
    });
    let settings_file = dir.join("settings.json");
    let settings_bytes_before = std::fs::read(&settings_file).unwrap();
    let cinema_style = oneasr_core::subtitle::styled::preset_by_id("cinema").unwrap();

    let handle = open_sized_window(cx, &app, 1360., 760.);
    render_win(cx, handle);
    click_win(cx, handle, "settings-edit-style");
    render_win(cx, handle);

    cx.update(|cx| {
        let a = app.read(cx);
        assert_eq!(a.screen, Screen::Settings);
        assert!(a.default_style_modal_open());
        assert_eq!(a.settings().default_style_preset, "builtin:cinema");
        let draft = a.default_style_draft().unwrap();
        assert_eq!(draft.style, cinema_style);
        let default_name = draft
            .controls
            .preset_name_input()
            .read(cx)
            .value()
            .to_string();
        assert!(!default_name.is_empty());
        assert!(!preset_name_taken(
            &a.style_state().user_presets,
            &default_name
        ));
    });
    cx.update_window(handle, |_, w, _cx| {
        w.find("default-style-modal");
        w.find("ds-sample-box");
    })
    .unwrap();

    emit_modal_font_size(cx, &app, 48.);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_default_style_toggle(StyleToggleKind::Bold, true, cx);
        });
    });
    set_modal_name(cx, handle, &app, "默认压制新预设");
    render_win(cx, handle);
    click_win(cx, handle, "ds-confirm");
    render_win(cx, handle);

    cx.update_window(handle, |_, w, cx| {
        let a = app.read(cx);
        assert!(!a.default_style_modal_open());
        assert!(
            w.try_find("default-style-modal").is_none(),
            "确认后弹窗卸载"
        );
        assert_eq!(a.screen, Screen::Settings);
        assert_eq!(a.style_state().user_presets.presets().len(), 1);
        let saved = &a.style_state().user_presets.presets()[0];
        assert_eq!(saved.name, "默认压制新预设");
        assert_eq!(saved.style.font_size, 48.);
        assert!(saved.style.bold);
        assert_eq!(
            a.settings().default_style_preset,
            format!("user:{}", saved.id)
        );
        assert!(a.settings_dirty(), "选用新预设只把设置页草稿标脏");
        assert_eq!(
            a.settings_snapshot().default_style_preset,
            "builtin:cinema",
            "设置快照不得在弹窗确认时提前提交"
        );
        assert!(!a.settings_snapshot().sound, "其它设置草稿未提前提交");
        assert!(a.settings().sound, "其它已改设置草稿保持未提交状态");
        assert_eq!(w.find("settings-edit-style").focused(), Some(true));
    })
    .unwrap();

    let on_disk = oneasr_core::subtitle::presets::UserStylePresetStore::load_from(
        &dir.join("subtitle_presets.json"),
    );
    assert_eq!(on_disk.0.presets().len(), 1, "预设库原子落盘到临时数据根");
    assert_eq!(
        std::fs::read(&settings_file).unwrap(),
        settings_bytes_before
    );
}

#[gpui_kit::test]
fn preview_backdrop_switcher_updates_stage_and_aria(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::PreviewBackdrop;
    use gpui_kit::test::TestWindowExt as _;

    cx.update(|cx| cx.set_reduce_motion(true));
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let _guard = RemoveTempRoot(dir.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Settings;
            app.set_ui_language("zh", cx);
        });
    });

    let handle = open_sized_window(cx, &app, 1360., 760.);
    render_win(cx, handle);
    click_win(cx, handle, "settings-edit-style");
    render_win(cx, handle);

    cx.update_window(handle, |_, w, cx| {
        assert_eq!(
            app.read(cx).style_state().preview_backdrop,
            PreviewBackdrop::Outdoor
        );
        w.find("ds-sample-bg-img");
        assert_eq!(w.find("ds-bg-outdoor").checked(), Some(true));
        assert_eq!(w.find("ds-bg-bright").checked(), Some(false));
        assert_eq!(w.find("ds-bg-dark").checked(), Some(false));
    })
    .unwrap();

    click_win(cx, handle, "ds-bg-bright");
    render_win(cx, handle);
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(
            app.read(cx).style_state().preview_backdrop,
            PreviewBackdrop::Bright
        );
        assert_eq!(w.find("ds-bg-bright").checked(), Some(true));
        assert_eq!(w.find("ds-bg-outdoor").checked(), Some(false));
    })
    .unwrap();

    click_win(cx, handle, "ds-bg-dark");
    render_win(cx, handle);
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(
            app.read(cx).style_state().preview_backdrop,
            PreviewBackdrop::Dark
        );
        assert_eq!(w.find("ds-bg-dark").checked(), Some(true));
        assert_eq!(w.find("ds-bg-bright").checked(), Some(false));
    })
    .unwrap();
}

#[gpui_kit::test]
fn default_style_modal_with_dirty_doc_never_touches_doc_or_undo(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    cx.update(|cx| cx.set_reduce_motion(true));
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let _guard = RemoveTempRoot(dir.clone());
    let srt = write_srt(
        &dir,
        "dirty_doc.srt",
        "1\n00:00:00,000 --> 00:00:04,000\n原始第一句\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    let (
        s0_style,
        before_style,
        before_cues,
        before_mirror,
        inspector_open_before,
        position_before,
    ) = cx
        .update_window(handle, |_, w, cx| {
            let s0 = app.read(cx).subtitle.as_ref().unwrap().doc.style().clone();
            app.update(cx, |app, cx| {
                app.toggle_style_inspector(w, cx);
                app.apply_style_preset("doc", w, cx);
                app.go_screen(Screen::Settings, w, cx);
            });
            w.render_frame(cx);
            let a = app.read(cx);
            let doc = &a.subtitle.as_ref().unwrap().doc;
            (
                s0,
                doc.style().clone(),
                doc.cues().to_vec(),
                a.style_state().style.clone(),
                a.style_state().inspector_open,
                a.style_state().position_ms,
            )
        })
        .unwrap();
    assert_ne!(before_style, s0_style, "测试前置：文档样式已被改成另一预设");
    assert!(
        cx.update(|cx| app.read(cx).subtitle_dirty()),
        "文档预先处于脏态"
    );
    assert!(cx.update(|cx| { app.read(cx).subtitle.as_ref().unwrap().doc.can_undo() }));

    click_win(cx, handle, "settings-edit-style");
    render_win(cx, handle);
    emit_modal_font_size(cx, &app, 77.);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_default_style_alignment(
                oneasr_core::subtitle::styled::AssAlignment::TopCenter,
                cx,
            );
        });
    });
    render_win(cx, handle);

    cx.update(|cx| {
        let a = app.read(cx);
        assert_eq!(a.screen, Screen::Settings);
        assert!(a.default_style_modal_open());
        let doc = &a.subtitle.as_ref().unwrap().doc;
        assert_eq!(doc.style(), &before_style, "弹窗调样式不得写文档样式");
        assert_eq!(doc.cues(), before_cues.as_slice(), "弹窗调样式不得改条目");
        assert_eq!(
            a.style_state().style,
            before_mirror,
            "检查器镜像不被弹窗改动"
        );
        assert_eq!(a.style_state().inspector_open, inspector_open_before);
        assert_eq!(a.style_state().position_ms, position_before);
        assert!(a.subtitle_dirty());
    });

    click_win(cx, handle, "ds-cancel");
    render_win(cx, handle);
    cx.update(|cx| {
        app.update(cx, |app, cx| app.subtitle_undo(cx));
    });
    let after_undo = cx.update(|cx| {
        assert!(!app.read(cx).default_style_modal_open());
        app.read(cx).subtitle.as_ref().unwrap().doc.style().clone()
    });
    assert_eq!(
        after_undo, s0_style,
        "只撤一次即回到开弹窗前基线，撤销栈未混入弹窗草稿步骤"
    );
}

#[gpui_kit::test]
fn default_style_modal_cancel_and_escape_restore_focus_without_side_effects(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;

    cx.update(|cx| cx.set_reduce_motion(true));
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let _guard = RemoveTempRoot(dir.clone());
    let srt = write_srt(
        &dir,
        "esc_doc.srt",
        "1\n00:00:00,000 --> 00:00:04,000\n别动我\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            let mut store = app.style_state().user_presets.clone();
            store
                .add("既有", oneasr_core::subtitle::styled::AssStyle::default())
                .unwrap();
            store.save().unwrap();
            app.subtitle_style.user_presets = store;
            app.update_settings(cx, |s| s.sound = !s.sound);
        });
    });
    let preset_file = dir.join("subtitle_presets.json");
    let preset_bytes_before = std::fs::read(&preset_file).unwrap();
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        app.update(cx, |app, cx| app.go_screen(Screen::Settings, w, cx));
        w.render_frame(cx);
    })
    .unwrap();
    let settings_before = cx.update(|cx| app.read(cx).settings().clone());
    let snapshot_before = cx.update(|cx| app.read(cx).settings_snapshot().clone());
    let store_before = cx.update(|cx| app.read(cx).style_state().user_presets.clone());
    let doc_style_before =
        cx.update(|cx| app.read(cx).subtitle.as_ref().unwrap().doc.style().clone());
    let settings_dirty_before = cx.update(|cx| app.read(cx).settings_dirty());

    click_win(cx, handle, "settings-edit-style");
    emit_modal_font_size(cx, &app, 91.);
    set_modal_name(cx, handle, &app, "被取消的名字");
    render_win(cx, handle);
    click_win(cx, handle, "ds-cancel");
    render_win(cx, handle);

    cx.update_window(handle, |_, w, cx| {
        let a = app.read(cx);
        assert!(!a.default_style_modal_open());
        assert!(w.try_find("default-style-modal").is_none());
        assert_eq!(
            w.find("settings-edit-style").focused(),
            Some(true),
            "取消归还焦点"
        );
        assert_eq!(a.style_state().user_presets, store_before);
        assert_eq!(a.settings(), &settings_before);
        assert_eq!(a.settings_snapshot(), &snapshot_before);
        assert_eq!(a.settings_dirty(), settings_dirty_before);
        assert_eq!(a.subtitle.as_ref().unwrap().doc.style(), &doc_style_before);
    })
    .unwrap();
    assert_eq!(std::fs::read(&preset_file).unwrap(), preset_bytes_before);

    // Esc 取消同样不提交，且下次打开是全新草稿而非取消前的残留值。
    click_win(cx, handle, "settings-edit-style");
    render_win(cx, handle);
    cx.update(|cx| {
        let a = app.read(cx);
        let draft = a.default_style_draft().unwrap();
        assert_ne!(draft.style.font_size, 91.);
        assert_ne!(
            draft.controls.preset_name_input().read(cx).value().as_ref(),
            "被取消的名字"
        );
    });
    emit_modal_font_size(cx, &app, 93.);
    cx.update_window(handle, |_, w, cx| {
        use gpui_kit::Focusable as _;
        let input = app
            .read(cx)
            .default_style_draft()
            .unwrap()
            .controls
            .preset_name_input()
            .clone();
        input.read(cx).focus_handle(cx).focus(w, cx);
    })
    .unwrap();
    press_win(cx, handle, "escape");
    render_win(cx, handle);

    cx.update_window(handle, |_, w, cx| {
        let a = app.read(cx);
        assert!(!a.default_style_modal_open());
        assert!(w.try_find("default-style-modal").is_none());
        assert_eq!(
            w.find("settings-edit-style").focused(),
            Some(true),
            "Esc 归还焦点"
        );
        assert_eq!(a.style_state().user_presets, store_before);
        assert_eq!(a.settings(), &settings_before);
        assert_eq!(a.settings_snapshot(), &snapshot_before);
        assert_eq!(a.subtitle.as_ref().unwrap().doc.style(), &doc_style_before);
    })
    .unwrap();
    assert_eq!(std::fs::read(&preset_file).unwrap(), preset_bytes_before);
}

#[gpui_kit::test]
fn default_style_modal_validates_names_and_keeps_draft_on_write_failure(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    cx.update(|cx| cx.set_reduce_motion(true));
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let _guard = RemoveTempRoot(dir.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            let mut store = app.style_state().user_presets.clone();
            store
                .add(
                    "已有名字",
                    oneasr_core::subtitle::styled::AssStyle::default(),
                )
                .unwrap();
            store.save().unwrap();
            app.subtitle_style.user_presets = store;
            app.screen = Screen::Settings;
            app.settings_save(cx);
        });
    });
    let store_before = cx.update(|cx| app.read(cx).style_state().user_presets.clone());
    let preset_path = oneasr_core::paths::subtitle_presets_path();
    assert_eq!(preset_path, dir.join("subtitle_presets.json"));

    let handle = open_sized_window(cx, &app, 1360., 760.);
    render_win(cx, handle);
    click_win(cx, handle, "settings-edit-style");
    let lang = cx.update(|cx| app.read(cx).ui_lang());

    for (input_name, expected) in [
        (
            "   ".to_owned(),
            crate::i18n::L::SE_PRESET_NAME_EMPTY.get(lang).to_owned(),
        ),
        (
            " 已有名字 ".to_owned(),
            crate::i18n::L::DS_ERROR_NAME_DUPLICATE.get(lang).to_owned(),
        ),
        (
            "字".repeat(41),
            crate::i18n::ds_preset_name_too_long_in(lang, 40),
        ),
    ] {
        set_modal_name(cx, handle, &app, &input_name);
        render_win(cx, handle);
        click_win(cx, handle, "ds-confirm");
        render_win(cx, handle);
        cx.update_window(handle, |_, w, cx| {
            assert!(app.read(cx).default_style_modal_open());
            assert_eq!(w.find("ds-error").label(), Some(expected.as_str()));
        })
        .unwrap();
        assert_eq!(
            cx.update(|cx| app.read(cx).style_state().user_presets.clone()),
            store_before
        );
    }

    // 目标路径被同名目录占住 -> write_atomic 原子替换必失败（跨平台稳定复现，不靠 chmod）。
    set_modal_name(cx, handle, &app, "写入会失败");
    emit_modal_font_size(cx, &app, 44.);
    std::fs::remove_file(&preset_path).unwrap();
    std::fs::create_dir(&preset_path).unwrap();
    let settings_before = cx.update(|cx| app.read(cx).settings().clone());
    let snapshot_before = cx.update(|cx| app.read(cx).settings_snapshot().clone());
    let dirty_before = cx.update(|cx| app.read(cx).settings_dirty());
    render_win(cx, handle);
    click_win(cx, handle, "ds-confirm");
    render_win(cx, handle);

    cx.update_window(handle, |_, w, cx| {
        let a = app.read(cx);
        assert!(a.default_style_modal_open(), "写入失败保留弹窗");
        assert!(w.try_find("default-style-modal").is_some());
        let draft = a.default_style_draft().unwrap();
        assert_eq!(
            draft.controls.preset_name_input().read(cx).value(),
            "写入会失败"
        );
        assert_eq!(draft.style.font_size, 44., "已调样式保留供重试");
        assert_eq!(a.style_state().user_presets, store_before);
        assert_eq!(a.settings(), &settings_before);
        assert_eq!(a.settings_snapshot(), &snapshot_before);
        assert_eq!(a.settings_dirty(), dirty_before);
        let err_snap = w.find("ds-error");
        let label = err_snap.label().unwrap_or("");
        assert!(
            label.starts_with(crate::i18n::L::SE_PRESET_SAVE_FAILED.get(lang)),
            "展示写入失败原因：{label}"
        );
    })
    .unwrap();

    // 冲突解除后直接重试同一草稿成功。
    std::fs::remove_dir_all(&preset_path).unwrap();
    click_win(cx, handle, "ds-confirm");
    render_win(cx, handle);
    cx.update(|cx| {
        let a = app.read(cx);
        assert!(!a.default_style_modal_open());
        assert_eq!(a.style_state().user_presets.presets().len(), 2);
        assert!(
            a.style_state()
                .user_presets
                .presets()
                .iter()
                .any(|p| p.name == "写入会失败" && p.style.font_size == 44.)
        );
    });
}

#[gpui_kit::test]
fn default_style_modal_pick_discard_and_deleted_preset_fallback(cx: &mut TestAppContext) {
    use oneasr_core::subtitle::presets::DEFAULT_STYLE_PRESET_ID;

    cx.update(|cx| cx.set_reduce_motion(true));
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let _guard = RemoveTempRoot(dir.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Settings;
            app.settings_save(cx);
        });
    });
    assert_eq!(
        cx.update(|cx| app.read(cx).settings().default_style_preset.clone()),
        DEFAULT_STYLE_PRESET_ID
    );

    let handle = open_sized_window(cx, &app, 1360., 760.);
    render_win(cx, handle);
    click_win(cx, handle, "settings-edit-style");
    set_modal_name(cx, handle, &app, "设置页选用我");
    render_win(cx, handle);
    click_win(cx, handle, "ds-confirm");
    render_win(cx, handle);

    let user_ref = cx.update(|cx| app.read(cx).settings().default_style_preset.clone());
    assert!(user_ref.starts_with("user:"));
    assert_eq!(
        cx.update(|cx| app.read(cx).default_style_preset_resolved().1),
        "设置页选用我"
    );
    assert!(cx.update(|cx| app.read(cx).settings_dirty()));

    click_win(cx, handle, "settings-discard");
    render_win(cx, handle);
    assert_eq!(
        cx.update(|cx| app.read(cx).settings().default_style_preset.clone()),
        DEFAULT_STYLE_PRESET_ID,
        "设置页放弃还原 default_style_preset"
    );
    assert!(!cx.update(|cx| app.read(cx).settings_dirty()));
    assert_eq!(
        cx.update(|cx| app.read(cx).style_state().user_presets.presets().len()),
        1
    );

    // 再选该自定义预设并保存为设置基线后，打开弹窗应从其样式复制；删除它回退 classic。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| s.default_style_preset = user_ref.clone());
            app.settings_save(cx);
        });
    });
    render_win(cx, handle);
    click_win(cx, handle, "settings-edit-style");
    render_win(cx, handle);
    let new_id = user_ref.trim_start_matches("user:").to_owned();
    cx.update(|cx| {
        let draft = app.read(cx).default_style_draft().unwrap();
        assert_eq!(draft.source_name, "设置页选用我");
        assert_eq!(
            &draft.style,
            &app.read(cx)
                .style_state()
                .user_presets
                .get(&new_id)
                .unwrap()
                .style
        );
    });
    click_win(cx, handle, "ds-cancel");
    cx.update(|cx| {
        app.update(cx, |app, cx| app.delete_user_style_preset(&new_id, cx));
        assert_eq!(
            app.read(cx).settings().default_style_preset,
            DEFAULT_STYLE_PRESET_ID
        );
        assert_eq!(
            app.read(cx).settings_snapshot().default_style_preset,
            DEFAULT_STYLE_PRESET_ID
        );
    });
}

#[gpui_kit::test]
fn default_style_modal_ctrl_s_and_close_guard_do_not_save_background(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    cx.update(|cx| cx.set_reduce_motion(true));
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let _guard = RemoveTempRoot(dir.clone());
    let srt = write_srt(
        &dir,
        "ctrl_s_doc.srt",
        "1\n00:00:00,000 --> 00:00:04,000\n别保存我\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt.clone()), cx);
            app.settings_save(cx);
            app.screen = Screen::Settings;
        });
    });

    let handle = open_sized_window(cx, &app, 1360., 760.);
    render_win(cx, handle);
    // 前半：背景全干净时，弹窗草稿本身不算后台未保存项，close_guard 仍为 None。
    click_win(cx, handle, "settings-edit-style");
    emit_modal_font_size(cx, &app, 66.);
    set_modal_name(cx, handle, &app, "草稿不触发退出保护");
    render_win(cx, handle);
    assert!(cx.update(|cx| app.read(cx).close_guard().is_none()));
    press_win(cx, handle, "escape");
    render_win(cx, handle);
    assert!(!cx.update(|cx| app.read(cx).default_style_modal_open()));
    assert!(!cx.update(|cx| app.read(cx).settings_dirty()));
    assert!(!cx.update(|cx| app.read(cx).subtitle_dirty()));

    // 后半：把设置草稿和字幕文档都弄脏，Modal 打开时 Ctrl+S 不准保存任何一边。
    cx.update_window(handle, |_, w, cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| s.sound = !s.sound);
            app.apply_style_preset("doc", w, cx);
        });
    })
    .unwrap();
    render_win(cx, handle);
    assert!(cx.update(|cx| app.read(cx).settings_dirty() && app.read(cx).subtitle_dirty()));
    let guard_before = cx.update(|cx| {
        app.read(cx)
            .close_guard()
            .map(|c| (c.title, c.body, c.primary))
            .expect("有后台脏项时 close_guard 给确认框")
    });
    let settings_file = dir.join("settings.json");
    let settings_bytes_before = std::fs::read(&settings_file).unwrap();
    let srt_bytes_before = std::fs::read(&srt).unwrap();
    let snapshot_before = cx.update(|cx| app.read(cx).settings_snapshot().clone());
    let doc_style_before =
        cx.update(|cx| app.read(cx).subtitle.as_ref().unwrap().doc.style().clone());

    click_win(cx, handle, "settings-edit-style");
    emit_modal_font_size(cx, &app, 52.);
    set_modal_name(cx, handle, &app, "不该保存的名字");
    render_win(cx, handle);

    let chord = if cfg!(target_os = "macos") {
        "cmd-s"
    } else {
        "ctrl-s"
    };
    press_win(cx, handle, chord);
    cx.update(|cx| app.update(cx, |app, cx| app.save_shortcut(cx)));
    render_win(cx, handle);

    cx.update_window(handle, |_, w, cx| {
        let a = app.read(cx);
        assert!(a.default_style_modal_open(), "Ctrl+S 后弹窗仍在");
        assert_eq!(
            w.find("ds-error").label(),
            Some(crate::i18n::L::DS_CTRL_S_HINT.get(a.ui_lang()))
        );
        assert_eq!(
            a.style_state().user_presets.presets().len(),
            0,
            "预设库未写入"
        );
        assert!(a.settings_dirty() && a.subtitle_dirty(), "后台脏态未被清掉");
        assert_eq!(a.settings_snapshot(), &snapshot_before);
        assert_eq!(a.subtitle.as_ref().unwrap().doc.style(), &doc_style_before);
        assert_eq!(
            a.close_guard().map(|c| (c.title, c.body, c.primary)),
            Some(guard_before),
            "close_guard 只看后台未保存项，不受弹窗草稿干扰"
        );
    })
    .unwrap();
    assert_eq!(
        std::fs::read(&settings_file).unwrap(),
        settings_bytes_before
    );
    assert_eq!(std::fs::read(&srt).unwrap(), srt_bytes_before);
}

#[gpui_kit::test]
fn preview_long_filename_and_compact_clock_hover_tooltips(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use std::time::Duration;

    cx.update(|cx| {
        gpui_kit::component::tooltip::TooltipDefaults::new()
            .with_show_delay(Duration::from_millis(20))
            .install(cx);
    });
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "tooltip-media.srt",
        "1\n00:00:00,000 --> 00:00:02,000\n第一句\n\n2\n00:00:02,000 --> 00:00:05,000\n第二句\n",
    );
    let long_name = format!("{}{}.mp4", "超长文件名-video-".repeat(6), "x".repeat(50));
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: dir.join(&long_name),
                duration_sec: Some(422.5),
                dimensions: Some((1920, 1080)),
                fps: Some(30.0),
            });
            app.subtitle_style.position_ms = 61_234;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let (clock_short, clock_full) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("se-style-toggle", cx);
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(app.read(cx).style_state().inspector_open);
            let clock = window
                .find("se-transport-clock")
                .label()
                .unwrap_or("")
                .to_owned();
            assert!(
                !clock.contains('.'),
                "紧凑无毫秒时钟标签应为短格式：{clock}"
            );
            let dur = app.read(cx).transport_duration();
            let pos = app.read(cx).style_state().position_ms;
            let full = crate::app::subtitle_style::format_transport_clock(pos, dur, true);
            assert!(full.contains('.'));
            // 悬停文件名前先把文件名滚/排好确认元素在场。
            assert!(window.try_find("se-preview-name").is_some());
            (clock, full)
        })
        .unwrap();
    assert!(!clock_short.contains('.'));

    // 1) 长文件名悬停出完整文件名 tooltip。
    cx.update_window(handle, |_, window, cx| {
        window.hover("se-preview-name", cx);
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let found_name = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("se-preview-name-tooltip")
                .map(|t| (t.label().unwrap_or("").to_owned(), t.bounds(), t.visible()))
        })
        .unwrap();
    let (name_text, name_b, name_vis) = found_name.expect("长文件名 tooltip 元素应挂载");
    assert!(
        name_vis && f32::from(name_b.size.width) > 10.0 && f32::from(name_b.size.height) > 10.0
    );
    assert_eq!(name_text, long_name, "文件名 tooltip 必须给完整文件名");

    // 2) 紧凑无毫秒时钟悬停出含毫秒的完整时间 tooltip。
    cx.update_window(handle, |_, window, cx| {
        window.hover("se-transport-clock", cx);
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let found_ms = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("se-clock-ms-tooltip")
                .map(|t| (t.label().unwrap_or("").to_owned(), t.bounds()))
        })
        .unwrap();
    let (ms_text, ms_b) = found_ms.expect("时钟毫秒 tooltip 元素应挂载");
    assert!(f32::from(ms_b.size.width) > 10.0 && f32::from(ms_b.size.height) > 0.0);
    assert_eq!(ms_text, clock_full, "时钟 tooltip 必须给含毫秒完整时间");
}

#[gpui_kit::test]
fn dirty_burn_button_stays_clickable_and_ass_exports_share_copy_semantics(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::{CapsState, LinkedVideo};
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::subtitle::burn::BurnCaps;
    use oneasr_core::subtitle::finished::FinishedFormat;

    let app = fresh_app(cx);
    let dir = crate::app::task::TaskTestDir::new();
    let srt_path = dir.0.join("副本语义.srt");
    let srt_body = "1\n00:00:00,020 --> 00:00:01,040\n原始第一行\n";
    std::fs::write(&srt_path, srt_body).unwrap();

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_ui_language("zh", cx);
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt_path.clone()), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.0.join("clip.mp4"),
                dimensions: Some((1920, 1080)),
                duration_sec: Some(10.),
                fps: Some(24.),
            });
            app.subtitle_style.caps = CapsState::Ready(BurnCaps {
                has_ass_filter: true,
                has_libx264: true,
                ..BurnCaps::NONE
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("se-style-toggle", cx);
        w.render_frame(cx);
        let scroll = &app.read(cx).subtitle_style.scroll;
        let top = w.find("se-inspector-scroll").bounds().origin.y;
        let target = w.find("se-export-styled").bounds().origin.y;
        let mut offset = scroll.offset();
        offset.y += top + gpui_kit::px(80.) - target;
        scroll.set_offset(offset);
        w.render_frame(cx);

        // 修改样式使文档变脏。
        app.update(cx, |app, cx| {
            app.set_style_toggle(crate::app::subtitle_style::StyleToggleKind::Bold, true, cx);
            assert!(app.subtitle_dirty(), "改样式后应为脏文档");
            assert_eq!(app.burn_block_reason(), None, "环境满足压制条件");

            // 两个 ASS 入口导出到不同副本文件，均不写回源 SRT、不清脏标记。
            let copy1 = dir.0.join("styled-panel.ass");
            let copy2 = dir.0.join("menu-export.ass");
            app.styled_ass_export_picked(Some(copy1.clone()), cx);
            assert!(copy1.exists(), "样式面板 ASS 副本应写出");
            assert!(app.subtitle_dirty(), "样式面板导出副本后文档仍未保存");

            app.subtitle_export_picked(Some(copy2.clone()), FinishedFormat::Ass, false, cx);
            assert!(copy2.exists(), "菜单 ASS 入口应写出副本");
            assert!(app.subtitle_dirty(), "菜单 ASS 导出副本后文档仍未保存");
            assert_eq!(
                std::fs::read_to_string(&srt_path).unwrap(),
                srt_body,
                "导出 ASS 副本绝不能回写源字幕文件"
            );
        });
        w.render_frame(cx);

        assert_ne!(
            w.find("se-burn").disabled(),
            Some(true),
            "脏文档下 se-burn 未禁用"
        );
        assert_eq!(
            w.find("se-burn").description(),
            Some(crate::i18n::L::SE_BURN_DIRTY_TIP.get(oneasr_core::i18n::UiLang::Zh))
        );
        assert_eq!(
            crate::i18n::L::SE_EXPORT_ASS.get(oneasr_core::i18n::UiLang::Zh),
            crate::i18n::L::SE_EXPORT_STYLED.get(oneasr_core::i18n::UiLang::Zh)
        );
        assert_eq!(
            w.find("se-export-styled").label(),
            Some(crate::i18n::L::SE_EXPORT_ASS.get(oneasr_core::i18n::UiLang::Zh)),
            "样式面板 ASS 按钮文案与菜单 ASS 入口统一"
        );
        assert_eq!(
            w.find("se-export-styled").description(),
            Some(crate::i18n::L::SE_EXPORT_ASS_TIP.get(oneasr_core::i18n::UiLang::Zh)),
            "样式面板 ASS tooltip 明确副本与不保存当前文档"
        );
        assert!(
            crate::i18n::L::SE_EXPORT_ASS_TIP
                .get(oneasr_core::i18n::UiLang::Zh)
                .contains("不保存当前文档")
        );
        // 导出菜单里的「导出 ASS 样式副本…」也挂上同一说明 tooltip / 可达描述。
        w.click("se-export", cx);
        w.render_frame(cx);
        assert_eq!(
            w.find(("menu-row", 2usize)).description(),
            Some(crate::i18n::L::SE_EXPORT_ASS_TIP.get(oneasr_core::i18n::UiLang::Zh)),
            "导出菜单 ASS 项也应带有与样式面板一致的副本说明"
        );
        w.press("escape", cx);
        w.render_frame(cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn burn_done_notice_opens_actual_folder_only_for_current_success(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use crate::app::{Notice, NoticeKind};
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::subtitle::burn::{BurnEncoder, BurnOutcome};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "burn-done-folder.srt",
        "1\n00:00:00,000 --> 00:00:02,000\n你好\n",
    );
    cx.update(|cx| cx.set_reduce_motion(false));
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((1280, 720)),
                duration_sec: Some(10.0),
                fps: Some(24.0),
            });
            app.notice = None;
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    let outcome = |path: &std::path::Path| BurnOutcome {
        output_path: path.to_path_buf(),
        encoder: BurnEncoder::Libx264,
        fell_back_to_cpu: false,
        transcoded_audio: false,
    };

    // 1. 本次成功：通知携带实际输出路径与动作（当请求路径与实际产出路径不同时取实际路径），
    // 字幕底栏可点击打开所在文件夹。
    let requested_out = dir.join("requested-burn-path.mp4");
    let actual_out = dir.join("actual-burn-result.mp4");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.install_burn_run(42, requested_out.clone(), Arc::new(AtomicBool::new(false)));
            app.on_burn_done(42, requested_out.clone(), Ok(outcome(&actual_out)), cx);
        });
    });
    let (kind, folder) = cx.update(|cx| {
        let notice = app.read(cx).notice.as_ref().expect("成功后有通知");
        (notice.kind, notice.open_folder_path())
    });
    assert_eq!(kind, NoticeKind::Ok);
    assert_eq!(
        folder,
        Some(actual_out.clone()),
        "成功通知必须绑定本次实际输出路径"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("status-notice-open-folder").is_some());
        window.click("status-notice-open-folder", cx);
    })
    .unwrap();
    assert_eq!(
        cx.update(|cx| app.read(cx).last_revealed_path.clone()),
        Some(actual_out.clone()),
        "点击打开所在文件夹必须定位本次输出路径"
    );

    // 普通底栏（切到队列页）同样展示该动作按钮且可点。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.last_revealed_path = None;
            app.go_screen(Screen::Queue, window, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("status-notice-open-folder").is_some());
        window.click("status-notice-open-folder", cx);
    })
    .unwrap();
    assert_eq!(
        cx.update(|cx| app.read(cx).last_revealed_path.clone()),
        Some(actual_out.clone())
    );

    // 通知进入退场后不再保留动作按钮。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, _| {
            app.notice = None;
        });
        window.render_frame(cx);
        assert!(
            window.try_find("status-message").is_some(),
            "通知仍在退场过渡中"
        );
        assert!(
            window.try_find("status-notice-open-folder").is_none(),
            "退场中的通知不能保留可点打开目录动作"
        );
    })
    .unwrap();

    // 2. 取消（Err cancelled、已请求取消标志后收到 Ok）均无打开目录入口。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.go_screen(Screen::SubtitleEdit, window, cx);
            let out = dir.join("cancelled-out.mp4");
            app.install_burn_run(43, out.clone(), Arc::new(AtomicBool::new(false)));
            app.on_burn_done(43, out.clone(), Err("cancelled".to_owned()), cx);
            assert_eq!(app.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Info));
            assert!(
                app.notice
                    .as_ref()
                    .and_then(|n| n.open_folder_path())
                    .is_none()
            );

            // 用户已点取消（cancel flag = true），即使回调送来 Ok 也不当作成功弹入口。
            let flag = Arc::new(AtomicBool::new(true));
            app.install_burn_run(44, out.clone(), flag);
            app.on_burn_done(44, out.clone(), Ok(outcome(&out)), cx);
            assert_eq!(app.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Info));
            assert!(
                app.notice
                    .as_ref()
                    .and_then(|n| n.open_folder_path())
                    .is_none()
            );
        });
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("status-notice-open-folder").is_none());
    })
    .unwrap();

    // 3. 失败无打开目录入口，并覆盖掉前一条成功动作。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let ok_out = dir.join("another-ok.mp4");
            app.install_burn_run(45, ok_out.clone(), Arc::new(AtomicBool::new(false)));
            app.on_burn_done(45, ok_out.clone(), Ok(outcome(&ok_out)), cx);
            assert!(
                app.notice
                    .as_ref()
                    .and_then(|n| n.open_folder_path())
                    .is_some()
            );

            let bad_out = dir.join("failed-out.mp4");
            app.install_burn_run(46, bad_out.clone(), Arc::new(AtomicBool::new(false)));
            app.on_burn_done(46, bad_out, Err("output-dir-missing".to_owned()), cx);
            assert_eq!(app.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Error));
            assert!(
                app.notice
                    .as_ref()
                    .and_then(|n| n.open_folder_path())
                    .is_none()
            );
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("status-notice-open-folder").is_none());
    })
    .unwrap();

    // 4. 迟到/旧 job 回调绝不改写通知或清掉当前 burn，也绝不产生打开目录入口。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let live_out = dir.join("live-job-output.mp4");
            app.install_burn_run(50, live_out.clone(), Arc::new(AtomicBool::new(false)));
            app.notice = Some(Notice::info("baseline notice"));
            let stale_out = dir.join("stale-job-output.mp4");
            app.on_burn_done(49, stale_out.clone(), Ok(outcome(&stale_out)), cx);
            assert_eq!(
                app.subtitle_style.burn.as_ref().map(|r| r.job_id),
                Some(50),
                "旧 job 回调不能清掉当前运行中的压制"
            );
            assert_eq!(
                app.notice.as_ref().map(|n| n.text.as_str()),
                Some("baseline notice")
            );
            assert!(
                app.notice
                    .as_ref()
                    .and_then(|n| n.open_folder_path())
                    .is_none()
            );

            // 当前 job 50 真正成功后，再来一次同 job 的迟到重复回调也不改绑到别的路径。
            app.on_burn_done(50, live_out.clone(), Ok(outcome(&live_out)), cx);
            assert!(app.subtitle_style.burn.is_none());
            app.on_burn_done(
                50,
                dir.join("other-late.mp4"),
                Ok(outcome(&dir.join("other-late.mp4"))),
                cx,
            );
            assert_eq!(
                app.notice.as_ref().and_then(|n| n.open_folder_path()),
                Some(live_out.clone()),
                "迟到回调不能把打开目录改绑到旧路径"
            );
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("status-notice-open-folder").is_some());
        window.click("status-notice-open-folder", cx);
    })
    .unwrap();
    assert_eq!(
        cx.update(|cx| app.read(cx).last_revealed_path.clone()),
        Some(dir.join("live-job-output.mp4"))
    );
}

#[gpui_kit::test]
fn speed_popover_exit_unmounts_role_and_occlude_and_passes_click_through(cx: &mut TestAppContext) {
    use crate::app::subtitle_style::LinkedVideo;
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use std::time::Duration;

    cx.update(|cx| cx.set_reduce_motion(false));
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "speed_exit_passthrough.srt",
        "1\n00:00:00,000 --> 00:00:10,000\n倍速退场\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("speed-exit.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(10.),
                fps: Some(24.),
            });
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-speed-toggle", cx);
        for _ in 0..3 {
            window.render_frame(cx);
        }
        assert!(app.read(cx).style_state().speed_popover_open);
        assert_eq!(
            window.find("se-speed-popover").role(),
            Some(gpui_kit::Role::Group)
        );
        assert_eq!(
            window.find("se-speed-opt-2").role(),
            Some(gpui_kit::Role::Button)
        );
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_millis(500));

    // 先把窗口焦点放到非字幕编辑句柄上，便于点击穿透后观察焦点归属。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.focus.focus(window, cx);
        });
        app.update(cx, |app, cx| app.close_speed_popover(false, window, cx));
        window.render_frame(cx);

        assert!(
            window.try_find("se-speed-popover").is_none(),
            "打开态胶囊 id 立即卸载"
        );
        assert!(
            !app.read(cx).style_state().speed_popover_open,
            "逻辑状态已关闭"
        );
        let exiting = window.find("se-speed-popover-exiting");
        assert_eq!(exiting.role(), None, "退场胶囊 Role::Group 已卸载");
        assert_eq!(
            window.find("se-speed-opt-2").role(),
            None,
            "退场档位 Role::Button 已卸载"
        );
        assert_eq!(window.find("se-speed-opt-2").disabled(), Some(true));
        assert!(
            !app.read(cx).subtitle_focus.is_focused(window),
            "close_speed_popover(false) 不应自行改焦点"
        );
    })
    .unwrap();

    // 退场中段：纯绘制胶囊仍在场且位置随退出偏移采样变化，但点击必须直达底层预览。
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT / 3);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let exiting_bounds = window.find("se-speed-popover-exiting").bounds();
        let pt = exiting_bounds.center();
        let stage = window.find("se-preview-frame").bounds();
        assert!(
            stage.contains(&pt),
            "退场胶囊中心应压在预览区上：pop={exiting_bounds:?} stage={stage:?}"
        );

        window.pointer_down(pt, gpui_kit::MouseButton::Left, cx);
        window.pointer_up(pt, gpui_kit::MouseButton::Left, cx);
        window.render_frame(cx);
        assert!(
            app.read(cx).subtitle_focus.is_focused(window),
            "退场期真实点击必须穿透命中底层 se-preview-frame（触发其点击回调聚焦字幕），位置={pt:?}"
        );
    })
    .unwrap();

    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT * 3);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("se-speed-popover-exiting").is_none(),
            "退场结束后倍速胶囊应完全卸载"
        );
    })
    .unwrap();
}
