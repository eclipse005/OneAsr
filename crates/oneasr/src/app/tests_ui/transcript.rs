use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;

#[gpui_kit::test]
fn match_row_missing_source_blocks_without_polluting_peer_and_recheck_heals(
    cx: &mut TestAppContext,
) {
    use crate::app::task::{SourceAvailability, TaskTestDir};
    use gpui_kit::test::TestWindowExt as _;

    let dir = TaskTestDir::new();
    let app = fresh_app(cx);
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.output_srt = true;
                s.language = "zh".into();
                let ctc = oneasr_core::ModelId::OmniAsrCtc300M;
                s.set_model_dir(
                    ctc,
                    oneasr_core::model::testing::install_catalog_dir(ctc, &dir.0),
                );
            });
        });
    });
    let good_id = paired_task_id(
        cx,
        &app,
        &dir.0,
        "m-good.wav",
        "m-good.txt",
        "hello good",
        "zh",
    );
    let bad_id = paired_task_id(
        cx,
        &app,
        &dir.0,
        "m-bad.wav",
        "m-bad.txt",
        "hello bad",
        "zh",
    );
    let bad_media = dir.0.join("m-bad.wav");
    std::fs::remove_file(&bad_media).unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = crate::ui::Screen::Transcript;
            app.recheck_source(&bad_id, cx);
            app.select_match(&good_id, cx);
        });
    });

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let (good_dis, bad_dis, good_recheck, bad_recheck) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window.find(format!("match-run-{good_id}")).disabled(),
                window.find(format!("match-run-{bad_id}")).disabled(),
                window
                    .try_find(format!("source-recheck-match-{good_id}"))
                    .is_some(),
                window
                    .try_find(format!("source-recheck-match-{bad_id}"))
                    .is_some(),
            )
        })
        .expect("render transcript rows");
    assert_ne!(good_dis, Some(true), "同语言可用行不能被缺失行污染");
    assert_eq!(bad_dis, Some(true), "缺失源文件的匹配行启动钮应禁用");
    assert!(!good_recheck, "可用行不显示 Recheck");
    assert!(bad_recheck, "缺失行显示 Recheck");

    std::fs::write(&bad_media, b"media back").unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("source-recheck-match-{bad_id}"), cx);
        window.render_frame(cx);
        assert!(
            window
                .try_find(format!("source-recheck-match-{bad_id}"))
                .is_none()
        );
        assert_ne!(
            window.find(format!("match-run-{bad_id}")).disabled(),
            Some(true)
        );
    })
    .expect("recheck heals transcript row");
    assert_eq!(
        cx.update(|cx| app
            .read(cx)
            .queue
            .find_task(&bad_id)
            .unwrap()
            .source_availability),
        SourceAvailability::Available
    );
}

#[gpui_kit::test]
fn app_start_entries_sync_editor_then_block_missing_without_writing_script(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;

    let (app, handle, id) = fixture(cx, "start-block", "原稿", "zh", 1360.0, 760.0);
    let media = pin_data_root().join("start-block.wav");
    std::fs::remove_file(&media).unwrap();
    let script_path = pin_data_root().join("start-block.txt");
    let mtime = {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        let f = std::fs::OpenOptions::new()
            .write(true)
            .open(&script_path)
            .unwrap();
        f.set_times(std::fs::FileTimes::new().set_modified(t))
            .unwrap();
        t
    };

    for (round, mode) in ["single", "selected", "all"].into_iter().enumerate() {
        let fresh_edit = format!("编辑器未同步的新正文-{round}");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let state = app
                .read(cx)
                .transcript_editor
                .as_ref()
                .expect("editor mounted")
                .state
                .clone();
            state.update(cx, |s, cx| s.set_value(&fresh_edit, window, cx));
            app.update(cx, |app, cx| {
                app.notice = None;
                match mode {
                    "single" => app.start_task(&id, cx),
                    "selected" => {
                        app.start_selected_on_page(crate::app::task::TaskPageKind::Script, cx)
                    }
                    _ => app.start_all(cx),
                }
            });
            window.render_frame(cx);
        })
        .expect("trigger app start entry");

        cx.update(|cx| {
            let a = app.read(cx);
            let task = a.queue.find_task(&id).unwrap();
            assert_eq!(
                task.script().unwrap().text(),
                fresh_edit,
                "{mode} 第一步必须把编辑器未保存改动同步进内存态"
            );
            assert_eq!(task.status, crate::app::task::TaskStatus::Pending);
            assert!(task.source_availability.is_unavailable());
            assert!(a.running_task_id().is_none(), "{mode} 被拦不能启动 worker");
            assert!(a.notice.is_some(), "{mode} 被拦必须有提示");
        });
        assert_eq!(
            std::fs::read_to_string(&script_path).unwrap(),
            "原稿",
            "{mode} 门禁拦截时源文稿内容不变"
        );
        assert_eq!(
            std::fs::metadata(&script_path).unwrap().modified().unwrap(),
            mtime,
            "{mode} 门禁拦截时源文稿 mtime 不变"
        );
    }
}

#[gpui_kit::test]
fn the_side_by_side_ruler_stays_next_to_its_own_label(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
        });
    });

    // 时间轴模型那两条横条上，两个指标并排：刻度必须紧挨自己的标签，
    // 而且离隔壁那个「速度」标签更远——不然归属就被抢走
    // （「这个刻度太远了，感觉是速度的」）。
    let (primary, speed) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                (
                    window
                        .find("models-meter-Qwen3-ForcedAligner-Ultra-primary-label")
                        .bounds(),
                    window
                        .find("models-meter-Qwen3-ForcedAligner-Ultra-primary-gauge")
                        .bounds(),
                    window
                        .find("models-meter-Qwen3-ForcedAligner-Ultra-primary-value")
                        .bounds(),
                ),
                (
                    window
                        .find("models-meter-Qwen3-ForcedAligner-Ultra-speed-label")
                        .bounds(),
                    window
                        .find("models-meter-Qwen3-ForcedAligner-Ultra-speed-gauge")
                        .bounds(),
                ),
            )
        })
        .expect("render aligner meters");
    let (label, gauge, value) = primary;
    let (next_label, next_gauge) = speed;
    let right =
        |b: gpui_kit::Bounds<gpui_kit::Pixels>| f32::from(b.origin.x) + f32::from(b.size.width);
    // 组内：标签↔刻度。
    let inside = f32::from(gauge.origin.x) - right(label);
    // 组间：上一组的数字↔下一组的标签。
    let between = f32::from(next_label.origin.x) - right(value);
    assert!(
        inside <= 16.0,
        "刻度必须紧挨自己的标签，实测中间空了 {inside} 像素"
    );
    assert!(
        between >= inside * 2.0,
        "组间间距 {between} 要至少是组内间距 {inside} 的两倍，否则刻度会被隔壁标签抢走"
    );
    assert!(
        f32::from(next_gauge.origin.x) - right(next_label) <= 16.0,
        "隔壁那组也一样：刻度要挨着自己的标签"
    );
    assert!(
        f32::from(next_gauge.origin.x) - f32::from(gauge.origin.x) > inside,
        "刻度离隔壁标签不能比离自己的标签更近"
    );
}

/// 标题下面不挂解释：分区头和它下面那一摞之间只留一行的空当。
///
/// 用户判定过「标题下面那句」没用：字段就摆在下面，重复一遍是噪音。
/// 用几何量住它——标题行底边到内容顶边的间距超过一行的量，就说明那句话回来了。
#[gpui_kit::test]
fn section_titles_carry_no_subtitle_line(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            cx.notify();
        });
    });

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for id in ["general", "engine", "output", "system"] {
            let head = window.find(format!("settings-block-{id}-title")).bounds();
            let body = window.find(format!("settings-block-{id}-panel")).bounds();
            let gap =
                f32::from(body.origin.y) - (f32::from(head.origin.y) + f32::from(head.size.height));
            assert!(
                gap <= 20.0,
                "{id} 的标题下面又挂了一句解释（间距 {gap} 像素）"
            );
        }
    })
    .expect("渲染设置页");
}

const EN_SAMPLE: &str = "Everybody has problems, even you.\n\
    But you have nice ocean and don't feel now.\n\
    But you will feel it in the future. God bless.";
const ZH_SAMPLE: &str = "你好世界这是一个测试\n第二行继续补充测试内容呀";

fn paired_task_id(
    cx: &mut TestAppContext,
    app: &gpui_kit::Entity<crate::app::OneAsrApp>,
    dir: &std::path::Path,
    media_name: &str,
    script_name: &str,
    text: &str,
    language: &str,
) -> String {
    let media = dir.join(media_name);
    let script = dir.join(script_name);
    std::fs::write(&media, b"stub").unwrap();
    std::fs::write(&script, text).unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| {
        app.read(cx)
            .tasks()
            .iter()
            .find(|t| t.name == media_name)
            .expect("task added")
            .id
            .clone()
    });
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.queue.find_task_mut(&id).expect("row").language = language.to_owned();
            app.attach_transcript(&id, script, cx);
            app.screen = crate::ui::Screen::Transcript;
            app.select_match(&id, cx);
        });
    });
    id
}

fn element_label(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
    id: &str,
) -> Option<String> {
    use gpui_kit::test::TestWindowExt as _;
    let leaked: &'static str = Box::leak(id.to_owned().into_boxed_str());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window
            .try_find(leaked)
            .and_then(|snapshot| snapshot.label().map(str::to_owned))
    })
    .expect("render transcript screen")
}

use crate::app::OneAsrApp;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, Entity, px, size};

fn fixture(
    cx: &mut TestAppContext,
    name: &str,
    text: &str,
    language: &str,
    w: f32,
    h: f32,
) -> (Entity<OneAsrApp>, AnyWindowHandle, String) {
    let app = fresh_app(cx);
    cx.update(crate::bind_app_keys);
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    let id = paired_task_id(
        cx,
        &app,
        &pin_data_root(),
        &format!("{name}.wav"),
        &format!("{name}.txt"),
        text,
        language,
    );
    let handle = open_sized_window(cx, &app, w, h);
    cx.update_window(handle, |_, window, cx| {
        window.resize(size(px(w), px(h)));
        window.render_frame(cx);
    })
    .unwrap();
    (app, handle, id)
}

#[gpui_kit::test]
fn transcript_top_bar_decoupled_and_fits_minimum_window(cx: &mut TestAppContext) {
    let (_app, handle, _) = fixture(
        cx,
        "超长媒体文件名称用于检查最小窗口中的操作按钮是否被挤到窗口之外",
        "这是一段超过标准行长的文稿用来确保超长提示也在窗口内",
        "zh",
        880.,
        560.,
    );
    cx.update_window(handle, |_, window, _| {
        for id in ["tr-back", "tr-next", "tr-prev", "match-attach"] {
            assert!(window.try_find(id).is_none(), "{id}");
        }
        for id in [
            "page-title",
            "match-clear",
            "match-add",
            "match-start-all",
            "match-strip",
            "tr-save",
            "tr-smart",
            "tr-more",
            "tr-len-input",
            "transcript-over-budget",
        ] {
            window.find(id);
        }
        for id in ["context-bar", "transcript-doc-bar", "transcript-diag-bar"] {
            let bar = window.find(id).bounds();
            assert!(bar.right() <= px(880.5));
            for control in window.within(id).elements() {
                assert!(
                    control.bounds().right() <= bar.right() + px(0.5),
                    "{:?}",
                    control.path()
                );
            }
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_wide_two_pane_layout_is_flush_without_inspector(cx: &mut TestAppContext) {
    assert_panes(cx, 1360., 760.);
}
#[gpui_kit::test]
fn transcript_large_window_keeps_one_third_two_thirds_ratio(cx: &mut TestAppContext) {
    assert_panes(cx, 1600., 900.);
    assert_panes(cx, 1920., 1080.);
}
#[gpui_kit::test]
fn transcript_two_pane_breakpoint_uses_narrow_list(cx: &mut TestAppContext) {
    assert_panes(cx, 1080., 680.);
}
fn assert_panes(cx: &mut TestAppContext, w: f32, h: f32) {
    let (_app, handle, _) = fixture(cx, &format!("wide-layout-{w}"), "正文", "zh", w, h);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.viewport_size(), size(px(w), px(h)));
        let canvas = window.find("canvas-wrap").bounds();
        let content = window.find("context-bar").bounds();
        let list = window.find("match-list-panel").bounds();
        let doc = window.find("transcript-document").bounds();
        let workspace = window.find("transcript-workspace").bounds();
        let expected_list = (content.size.width / 3.).max(px(320.));
        assert!((list.size.width - expected_list).abs() <= px(1.));
        assert_eq!(list.left(), content.left());
        assert_eq!(workspace.left(), list.right());
        assert_eq!(workspace, doc);
        assert_eq!(doc.right(), content.right());
        assert!((doc.size.width - (content.size.width - list.size.width)).abs() <= px(1.));
        assert_eq!(list.top(), doc.top());
        assert_eq!(list.bottom(), doc.bottom());
        assert_eq!(doc.bottom(), canvas.bottom());
        assert_eq!(doc.top(), content.bottom());
        assert!(window.try_find("transcript-inspector").is_none());
        let editor = window.find("transcript-editor-wrap").bounds();
        assert_eq!(editor.size.width, doc.size.width);
        if w >= 1360. {
            assert!(editor.size.width >= px(650.));
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_row_has_three_direct_buttons_and_no_ellipsis(cx: &mut TestAppContext) {
    let (app, handle, id) = fixture(cx, "three-buttons", "内容", "zh", 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        for key in ["attach", "run", "delete"] {
            window.find(format!("match-{key}-{id}"));
        }
        assert!(window.try_find(format!("match-more-{id}")).is_none());
        app.update(cx, |app, cx| app.remove_transcript(&id, cx));
        window.render_frame(cx);
        assert_eq!(
            window.find(format!("match-run-{id}")).disabled(),
            Some(true)
        );
        window.find("transcript-unpaired");
        window.find("tr-pick-script");
        assert!(window.try_find("match-unpaired-badge").is_none());
        let panel = window.find("match-list-panel").bounds();
        let row = window.find(format!("match-row-{id}")).bounds();
        assert_eq!(row.origin.y, panel.origin.y);
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_continuous_editor_enter_split_updates_staged_and_dirty(cx: &mut TestAppContext) {
    use gpui_kit::component::input::Position;
    let (app, handle, _) = fixture(cx, "continuous", "abcd", "en", 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        let state = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .clone();
        state.update(cx, |s, cx| {
            s.set_cursor_position(Position::new(0, 2), window, cx)
        });
        window.render_frame(cx);
        window.key_down("enter", false, cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let st = app
            .read(cx)
            .match_selected_task()
            .unwrap()
            .script()
            .unwrap();
        assert_eq!(st.text(), "ab\ncd");
        assert_eq!(st.line_count(), 2);
        assert!(st.dirty());
        window.find("transcript-dirty-badge");
        assert_ne!(window.find("tr-save").disabled(), Some(true));
        window.key_down("backspace", false, cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            app.read(cx)
                .match_selected_task()
                .unwrap()
                .script()
                .unwrap()
                .text(),
            "abcd"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn exiting_over_budget_warning_is_inert(cx: &mut TestAppContext) {
    let (app, h, _) = fixture(
        cx,
        "warning-exit",
        &format!("短\n{}", "春夏秋冬".repeat(5)),
        "zh",
        1360.,
        760.,
    );
    cx.update_window(h, |_, w, cx| {
        cx.set_reduce_motion(true);
        w.render_frame(cx);
        w.click("tr-len-short", cx);
        w.render_frame(cx);
        let id = "transcript-over-budget";
        assert_eq!(w.find(id).role(), Some(gpui_kit::Role::Button));
        cx.set_reduce_motion(false);
        w.click("tr-len-loose", cx);
        w.render_frame(cx);
        assert_ne!(w.find(id).role(), Some(gpui_kit::Role::Button));
        let state = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .clone();
        let before = state.read(cx).cursor_position();
        w.click(id, cx);
        w.key_down("enter", false, cx);
        assert_eq!(state.read(cx).cursor_position(), before);
    })
    .unwrap();
}
#[gpui_kit::test]
fn transcript_over_budget_pill_jumps_cursor_to_next_long_line(cx: &mut TestAppContext) {
    let long = "长".repeat(50);
    let (app, handle, _) = fixture(
        cx,
        "long-lines",
        &format!("短\n{long}\n短\n{long}"),
        "zh",
        1360.,
        760.,
    );
    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        window.render_frame(cx);
        let state = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .clone();
        for row in [1, 3, 1] {
            window.click("transcript-over-budget", cx);
            window.render_frame(cx);
            assert_eq!(state.read(cx).cursor_position().line, row);
        }
    })
    .unwrap();
}

fn check_units(cx: &mut TestAppContext, chars: bool) {
    let (name, sample, lang, lines, units, first, target) = if chars {
        ("zh-under-en", ZH_SAMPLE, "en", 2, 22, 10, 22)
    } else {
        ("en-under-zh", EN_SAMPLE, "zh", 3, 24, 5, 16)
    };
    let (app, handle, _) = fixture(cx, name, sample, lang, 1360., 760.);
    let ui = cx.update(|cx| app.read(cx).ui_lang());
    assert!(
        element_label(cx, handle, "transcript-context-meta")
            .unwrap()
            .contains(&crate::i18n::transcript_size(lines, units, chars, ui))
    );
    assert_eq!(
        element_label(cx, handle, "transcript-budget-badge").unwrap(),
        crate::i18n::transcript_budget_pill(target, chars, ui)
    );
    assert_eq!(
        element_label(cx, handle, "transcript-cursor-status").unwrap(),
        crate::i18n::transcript_cursor_status(1, first, target, chars, ui)
    );
}
#[gpui_kit::test]
fn english_script_under_chinese_task_shows_words(cx: &mut TestAppContext) {
    check_units(cx, false)
}
#[gpui_kit::test]
fn chinese_script_under_english_task_shows_chars(cx: &mut TestAppContext) {
    check_units(cx, true)
}

fn assert_history(
    cx: &mut TestAppContext,
    app: &Entity<OneAsrApp>,
    h: AnyWindowHandle,
    expected: &str,
    undo: bool,
    redo: bool,
) {
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        let app = app.read(cx);
        let ed = app.transcript_editor.as_ref().unwrap();
        assert_eq!(ed.state.read(cx).value().as_ref(), expected);
        assert_eq!(
            app.match_selected_task().unwrap().script().unwrap().text(),
            expected
        );
        for (id, enabled) in [("tr-undo", undo), ("tr-redo", redo)] {
            assert_eq!(
                w.find(id).disabled() == Some(true),
                !enabled,
                "{id} {expected}"
            );
        }
    })
    .unwrap();
}

fn history_roundtrip(
    cx: &mut TestAppContext,
    app: &Entity<OneAsrApp>,
    h: AnyWindowHandle,
    old: &str,
    new: &str,
) {
    assert_ne!(old, new);
    assert_history(cx, app, h, new, true, false);
    for (id, text, undo) in [("tr-undo", old, false), ("tr-redo", new, true)] {
        cx.update_window(h, |_, w, cx| w.click(id, cx)).unwrap();
        assert_history(cx, app, h, text, undo, !undo);
    }
}

#[gpui_kit::test]
fn transcript_history_toolbar_geometry(cx: &mut TestAppContext) {
    for width in [1360., 880.] {
        let (_app, h, _) = fixture(cx, "geometry", "abc", "en", width, 760.);
        cx.update_window(h, |_, w, _| {
            let save = w.find("tr-save").bounds();
            let mut ids = vec!["tr-undo", "tr-redo", "tr-find", "tr-smart"];
            if width > 1000. {
                ids.extend(["tr-polish", "tr-reread"]);
            } else {
                ids.push("tr-more");
            }
            for id in ids {
                let b = w.find(id).bounds();
                assert_eq!(b.size.width, b.size.height, "{id}");
                assert!(b.size.width <= px(32.));
                assert_eq!(
                    (b.origin.y, b.size.height),
                    (save.origin.y, save.size.height),
                    "{id}"
                );
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn transcript_history_typing(cx: &mut TestAppContext) {
    let (app, h, _) = fixture(cx, "typing", "abc", "en", 1360., 760.);
    assert_history(cx, &app, h, "abc", false, false);
    cx.update_window(h, |_, w, cx| {
        let state = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .clone();
        state.update(cx, |s, cx| {
            s.set_cursor_position(gpui_kit::component::input::Position::new(0, 3), w, cx)
        });
        w.render_frame(cx);
        w.key_down(
            if cfg!(target_os = "macos") {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            false,
            cx,
        );
        w.render_frame(cx);
        assert!(
            app.read(cx)
                .transcript_editor
                .as_ref()
                .unwrap()
                .history
                .pending_history
                .is_none()
        );
        w.input("x", cx);
    })
    .unwrap();
    history_roundtrip(cx, &app, h, "abc", "abcx");
}

#[gpui_kit::test]
fn transcript_history_polish(cx: &mut TestAppContext) {
    let (app, h, id) = fixture(cx, "polish", "真的!!", "zh", 1360., 760.);
    cx.update(|cx| app.update(cx, |a, cx| a.polish_now(&id, cx)));
    history_roundtrip(cx, &app, h, "真的!!", "真的！");
}

#[gpui_kit::test]
fn transcript_smart_break_is_undoable_and_redoable(cx: &mut TestAppContext) {
    let (app, handle, id) = fixture(cx, "undo-break", "abcdef", "en", 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.apply(
                crate::app::Msg::TranscriptBroken {
                    id,
                    input: "abcdef".into(),
                    text: "abc\ndef".into(),
                },
                cx,
            )
        });
        window.render_frame(cx);
        let state = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .clone();
        assert_eq!(state.read(cx).value().as_ref(), "abc\ndef");
        state.update(cx, |s, cx| {
            s.set_cursor_position(gpui_kit::component::input::Position::new(0, 0), window, cx)
        });
    })
    .unwrap();
    #[cfg(not(target_os = "macos"))]
    let keys = ["ctrl-z", "ctrl-y", "ctrl-z", "ctrl-shift-z"];
    #[cfg(target_os = "macos")]
    let keys = ["cmd-z", "cmd-shift-z"];
    for (key, expected) in keys
        .into_iter()
        .zip(["abcdef", "abc\ndef"].into_iter().cycle())
    {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.key_down(key, false, cx);
        })
        .unwrap();
        let undone = expected == "abcdef";
        assert_history(cx, &app, handle, expected, !undone, undone);
    }
}

#[gpui_kit::test]
fn match_panel_accepts_media_and_subtitles(cx: &mut TestAppContext) {
    use gpui_kit::{ExternalPaths, FileDropEvent, InputEvent as _};
    let (app, handle, _) = fixture(cx, "panel", "原稿", "zh", 1360., 760.);
    let dir = crate::app::task::TaskTestDir::new();
    for (lang, ext, raw) in [
        (
            "zh",
            "vtt",
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nwords\n",
        ),
        (
            "en",
            "ass",
            "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,words",
        ),
    ] {
        cx.update(|cx| app.update(cx, |app, cx| app.set_ui_language(lang, cx)));
        // 添加会先打开文件框，按钮文案跟双语表走（带省略号）。
        let label = crate::i18n::L::MATCH_ADD_TASK.get(if lang == "zh" {
            oneasr_core::i18n::UiLang::Zh
        } else {
            oneasr_core::i18n::UiLang::En
        });
        assert_eq!(
            element_label(cx, handle, "match-add").as_deref(),
            Some(label)
        );
        let media = dir.0.join(format!("{lang}.wav"));
        let script = media.with_extension(ext);
        std::fs::write(&media, b"stub").unwrap();
        std::fs::write(&script, raw).unwrap();
        cx.update_window(handle, |_, window, cx| {
            let position = window.find("match-list-panel").bounds().center();
            let paths = ExternalPaths(vec![media.clone(), script].into());
            for ev in [
                FileDropEvent::Entered { position, paths },
                FileDropEvent::Pending { position },
                FileDropEvent::Submit { position },
            ] {
                window.dispatch_event(ev.to_platform_input(), cx);
                window.render_frame(cx);
            }
            let task = app.read(cx).match_selected_task().unwrap();
            assert_eq!(task.path, media);
            assert_eq!(task.script().unwrap().text(), "words");
            assert_eq!(window.find("tr-save").disabled(), Some(true));
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn transcript_drop_targets_replace_only_the_selected_script(cx: &mut TestAppContext) {
    use gpui_kit::{ExternalPaths, FileDropEvent, InputEvent as _};
    let (app, handle, id) = fixture(cx, "drop-script", "原稿", "zh", 1360., 760.);
    for (target, body) in [
        (format!("match-row-{id}"), "第一份"),
        ("transcript-editor-wrap".into(), "第二份"),
    ] {
        let path = pin_data_root().join(format!("replacement-{body}.txt"));
        std::fs::write(&path, body).unwrap();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let position = window.find(target).bounds().center();
            let paths = ExternalPaths(vec![path].into());
            for ev in [
                FileDropEvent::Entered { position, paths },
                FileDropEvent::Pending { position },
                FileDropEvent::Submit { position },
            ] {
                window.dispatch_event(ev.to_platform_input(), cx);
                window.render_frame(cx);
            }
        })
        .unwrap();
        cx.update(|cx| {
            let app = app.read(cx);
            assert!(!app.external_drag_over);
            assert_eq!(app.tasks().len(), 1);
            assert_eq!(
                app.match_selected_task().unwrap().script().unwrap().text(),
                body
            );
            assert_eq!(
                app.transcript_editor
                    .as_ref()
                    .unwrap()
                    .state
                    .read(cx)
                    .value()
                    .as_ref(),
                body
            );
        });
    }
}

#[gpui_kit::test]
fn transcript_dirty_drop_waits_for_confirmation(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    let (app, handle, id) = fixture(cx, "dirty-drop", "原稿", "zh", 1360., 760.);
    let path = pin_data_root().join("dirty-replacement.txt");
    std::fs::write(&path, "替换文稿").unwrap();
    cx.update_window(handle, |_, window, cx| {
        let state = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .clone();
        state.update(cx, |s, cx| s.replace_all("未保存的编辑", window, cx));
        app.update(cx, |app, cx| {
            app.attach_dropped_transcript(&id, path, window, cx)
        });
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert_eq!(
            app.read(cx)
                .match_selected_task()
                .unwrap()
                .script()
                .unwrap()
                .text(),
            "未保存的编辑"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_rules_are_independent(cx: &mut TestAppContext) {
    use crate::app::task::StagedTranscript;
    use oneasr_core::transcript::{TranscriptKind, parse_transcript};
    let app = fresh_app(cx);
    let staged = |text, lang| {
        StagedTranscript::from_core_with_language(
            &parse_transcript(TranscriptKind::Plain, text).unwrap(),
            None,
            lang,
        )
    };
    let zh = staged("中文正文", "zh");
    let en = staged("one two three", "en");
    cx.update(|cx| {
        app.update(cx, |a, cx| {
            a.settings
                .mutate(|s| s.subtitle_length_preset = "loose".into());
            assert_eq!(a.transcript_budget_for(&zh).limit, 22);
            a.set_transcript_custom_limit(18, "zh", true, cx);
            assert_eq!(a.transcript_budget_for(&zh).limit, 18);
            assert_eq!(a.transcript_budget_for(&en).limit, 16);
        })
    });
}

#[gpui_kit::test]
fn transcript_length_controls_drive_smart_break(cx: &mut TestAppContext) {
    // 本例检查目标位置和最终挂载状态，跳过弹簧中间帧。
    let body = "春夏秋冬".repeat(5);
    let (app, handle, _) = fixture(cx, "limit-controls", &body, "zh", 1360., 760.);
    cx.update(|cx| {
        app.update(cx, |a, _| {
            a.settings
                .mutate(|s| s.subtitle_length_preset = "loose".into())
        })
    });
    cx.update(|cx| cx.set_reduce_motion(true));
    let mut previous = None;
    for (id, n, count) in [
        ("tr-len-short", 16, 1),
        ("tr-len-loose", 28, 0),
        ("tr-len-input", 10, 1),
    ] {
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(id, cx);
            if n == 10 {
                w.render_frame(cx);
                w.key_down(
                    if cfg!(target_os = "macos") {
                        "cmd-a"
                    } else {
                        "ctrl-a"
                    },
                    false,
                    cx,
                );
                w.input("10", cx);
                w.key_down("enter", false, cx);
            }
        })
        .unwrap();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let a = app.read(cx);
            let ed = a.transcript_editor.as_ref().unwrap();
            assert_eq!(ed.len_input.read(cx).value().as_ref(), n.to_string());
            assert_eq!(ed.over_count(), count);
            assert_eq!(w.try_find("transcript-over-budget").is_some(), count > 0);
            assert_eq!(
                a.match_selected_task().unwrap().script().unwrap().text(),
                body
            );
            let guide = w.find("transcript-guide").bounds().left();
            if let Some((x, last)) = previous {
                assert_eq!(
                    guide - x,
                    px((n - last) as f32 * crate::design::tokens::fs::BODY)
                );
            }
            previous = Some((guide, n));
        })
        .unwrap();
        let lang = cx.update(|cx| app.read(cx).ui_lang());
        assert_eq!(
            element_label(cx, handle, "transcript-cursor-status").unwrap(),
            crate::i18n::transcript_cursor_status(1, 20, n as usize, true, lang)
        );
    }
    cx.update_window(handle, |_, w, cx| w.click("tr-smart", cx))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        app.update(cx, |a, cx| {
            for msg in a.drain() {
                a.apply(msg, cx);
            }
            let text = a.match_selected_task().unwrap().script().unwrap().text();
            assert_eq!(text.replace('\n', ""), body);
            assert!(
                text.lines().all(|line| line.chars().count() <= 10),
                "{text}"
            );
        })
    });
    let new = cx.update(|cx| {
        app.read(cx)
            .match_selected_task()
            .unwrap()
            .script()
            .unwrap()
            .text()
            .to_owned()
    });
    history_roundtrip(cx, &app, handle, &body, &new);
}

#[gpui_kit::test]
fn transcript_guide_drag_updates_budget(cx: &mut TestAppContext) {
    use gpui_kit::MouseButton::Left;
    let (app, handle, _) = fixture(cx, "drag-guide", &"中文".repeat(10), "zh", 1920., 1080.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let mut pos = w.find("transcript-guide").bounds().center();
        w.pointer_down(pos, Left, cx);
        w.render_frame(cx);
        let wrap = w.find("transcript-editor-wrap").bounds();
        assert_eq!(w.find("transcript-guide-drag-shield").bounds(), wrap);
        let initial = w.find("transcript-guide").bounds().left();
        w.pointer_move(gpui_kit::point(pos.x + px(3.), pos.y), Some(Left), cx);
        w.render_frame(cx);
        assert_eq!(w.find("transcript-guide").bounds().left(), initial + px(3.));
        for (delta, n) in [(34., 56), (-38., 18)] {
            pos.x += px(delta * crate::design::tokens::fs::BODY);
            w.pointer_move(pos, Some(Left), cx);
            w.render_frame(cx);
            let pill = w.find("transcript-guide-readout").bounds();
            assert!(pill.left() >= wrap.left() && pill.right() <= wrap.right());
            let a = app.read(cx);
            let ed = a.transcript_editor.as_ref().unwrap();
            assert_eq!(ed.len_input.read(cx).value().as_ref(), n.to_string());
            assert_eq!(ed.over_count(), usize::from(n == 18));
        }
        w.pointer_up(pos, Left, cx);
        w.render_frame(cx);
        assert!(w.try_find("transcript-guide-drag-shield").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_limit_blur_clamps_and_reverts_invalid_input(cx: &mut TestAppContext) {
    let (app, handle, _) = fixture(cx, "limit-blur", "some short words", "en", 1360., 760.);
    // 隐藏测试窗口默认未激活，GPUI 仅为活动窗口派发焦点路径变化。
    cx.update_window(handle, |_, w, _| w.activate_window())
        .unwrap();
    cx.run_until_parked();
    for (input, expected) in [("100", "60"), ("oops", "60"), ("1", "4")] {
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("tr-len-input", cx);
            w.key_down(
                if cfg!(target_os = "macos") {
                    "cmd-a"
                } else {
                    "ctrl-a"
                },
                false,
                cx,
            );
            w.input(input, cx);
        })
        .unwrap();
        // 先完成输入框获得焦点的帧，再把焦点交还正文，触发真实 Blur。
        cx.update_window(handle, |_, w, cx| {
            use gpui_kit::Focusable as _;
            w.render_frame(cx);
            let ed = app.read(cx).transcript_editor.as_ref().unwrap();
            assert!(ed.len_input.read(cx).focus_handle(cx).is_focused(w));
            w.focus(&ed.state.read(cx).focus_handle(cx), cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let ed = app.read(cx).transcript_editor.as_ref().unwrap();
            assert_eq!(ed.len_input.read(cx).value().as_ref(), expected);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn transcript_painted_guide_and_number_geometry(cx: &mut TestAppContext) {
    let (app, handle, _) = fixture(
        cx,
        "guide-origin",
        &"春夏秋冬\n".repeat(533),
        "zh",
        1920.,
        1080.,
    );
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let ed = app.read(cx).transcript_editor.as_ref().unwrap();
        let state = ed.state.read(cx);
        let painted = state.range_to_bounds(&(0..1)).unwrap().left();
        let input = w.find("tr-len-input").bounds();
        let presets = w.find("tr-len-presets").bounds();
        let guide = w.find("transcript-guide").bounds();
        let wrap = w.find("transcript-editor-wrap").bounds();
        // 测试字体与平台字体的数字宽度可以不同，始终对照实际绘制的首字。
        assert!(
            (guide.left() + px(6.) - painted - px(22. * crate::design::tokens::fs::BODY)).abs()
                <= px(0.5)
        );
        assert_eq!(guide.size.width, px(13.));
        assert_eq!(guide.size.height, wrap.size.height);
        let tab = w.find("transcript-guide-tab").bounds();
        assert_eq!(tab.top(), wrap.top());
        assert_eq!(tab.size, size(px(6.), px(8.)));
        let digits = ed.len_input.read(cx).range_to_bounds(&(0..2)).unwrap();
        assert!((digits.center().x - input.center().x).abs() <= px(0.5));
        assert!((digits.center().y - input.center().y).abs() <= px(0.5));
        assert_eq!(input.size.height, px(26.));
        assert_eq!(input.top(), presets.top());
        assert_eq!(input.bottom(), presets.bottom());
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_toolbar_returns_focus_to_editor(cx: &mut TestAppContext) {
    use gpui_kit::Focusable as _;
    let (app, handle, _) = fixture(cx, "toolbar-focus", "春夏秋冬", "zh", 1360., 760.);
    cx.update_window(handle, |_, w, _| w.activate_window())
        .unwrap();
    cx.run_until_parked();
    for id in [
        "tr-smart",
        "tr-len-short",
        "tr-len-standard",
        "tr-len-loose",
    ] {
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("tr-len-input", cx);
            w.render_frame(cx);
            assert!(
                app.read(cx)
                    .transcript_editor
                    .as_ref()
                    .unwrap()
                    .len_input
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(w)
            );
            w.click(id, cx);
            w.render_frame(cx);
            assert!(
                app.read(cx)
                    .transcript_editor
                    .as_ref()
                    .unwrap()
                    .state
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(w),
                "{id}"
            );
        })
        .unwrap();
    }
}

const FIND_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-f"
} else {
    "ctrl-f"
};
const REPLACE_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-shift-f"
} else {
    "ctrl-h"
};

#[gpui_kit::test]
fn transcript_search_card_navigates_and_restores_focus(cx: &mut TestAppContext) {
    use gpui_kit::Focusable as _;
    let (app, h, _) = fixture(cx, "search-card", "Cat cat cat", "en", 1360., 760.);
    cx.update_window(h, |_, w, cx| {
        cx.set_reduce_motion(true);
        app.read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .read(cx)
            .focus_handle(cx)
            .focus(w, cx);
        w.render_frame(cx);
        w.key_down(FIND_KEY, false, cx);
        w.render_frame(cx);
        w.find("transcript-search-bar");
        assert!(w.try_find("search-panel").is_none());
        assert!(w.try_find("tr-search-count").is_none());
        w.input("cat", cx);
    })
    .unwrap();
    for (action, count) in [
        ("", "1 / 3"),
        ("tr-search-next", "2 / 3"),
        ("tr-search-prev", "1 / 3"),
        ("tr-search-prev", "3 / 3"),
        ("tr-search-case", "1 / 2"),
    ] {
        cx.update_window(h, |_, w, cx| {
            w.render_frame(cx);
            if !action.is_empty() {
                w.click(action, cx);
            }
        })
        .unwrap();
        assert_eq!(
            element_label(cx, h, "tr-search-count").as_deref(),
            Some(count)
        );
    }
    cx.update_window(h, |_, w, cx| {
        let state = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .clone();
        assert!(state.read(cx).search_session().is_active());
        w.key_down("escape", false, cx);
        w.render_frame(cx);
        assert!(w.try_find("transcript-search-bar").is_none());
        assert!(!state.read(cx).search_session().is_active());
        assert!(state.read(cx).focus_handle(cx).is_focused(w));
        w.click("tr-find", cx);
        w.render_frame(cx);
        w.find("transcript-search-bar");
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_search_replace_syncs_staged(cx: &mut TestAppContext) {
    use gpui_kit::Focusable as _;
    let (app, h, _) = fixture(cx, "search-replace", "cat cat cat", "en", 960., 660.);
    cx.update_window(h, |_, w, cx| {
        cx.set_reduce_motion(true);
        w.render_frame(cx);
        w.click("tr-len-input", cx);
        w.render_frame(cx);
        w.key_down(REPLACE_KEY, false, cx);
        w.render_frame(cx);
        for id in ["tr-replace-one", "tr-replace-all"] {
            let width = w.find(id).bounds().size.width;
            assert!(width >= px(48.), "{id}: {width:?}");
        }
        w.click("tr-search-replace-toggle", cx);
        w.render_frame(cx);
        assert!(w.try_find("tr-replace-one").is_none());
        w.input("cat", cx);
    })
    .unwrap();
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("tr-search-replace-toggle", cx);
        w.render_frame(cx);
        assert!(
            app.read(cx)
                .transcript_editor
                .as_ref()
                .unwrap()
                .replace_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(w),
            "展开后替换框应获得焦点"
        );
        w.key_down("shift-tab", false, cx);
        w.render_frame(cx);
        assert!(
            app.read(cx)
                .transcript_editor
                .as_ref()
                .unwrap()
                .search_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(w)
        );
        w.key_down("tab", false, cx);
        w.render_frame(cx);
        w.input("dog", cx);
    })
    .unwrap();
    for (id, expected) in [
        ("tr-replace-one", "dog cat cat"),
        ("tr-replace-all", "dog dog dog"),
    ] {
        cx.update_window(h, |_, w, cx| {
            w.render_frame(cx);
            w.click(id, cx);
            w.render_frame(cx);
            let a = app.read(cx);
            let st = a.match_selected_task().unwrap().script().unwrap();
            assert_eq!(st.text(), expected);
            assert!(st.dirty());
            assert_eq!(
                a.transcript_editor
                    .as_ref()
                    .unwrap()
                    .state
                    .read(cx)
                    .value()
                    .as_ref(),
                expected
            );
        })
        .unwrap();
        if id == "tr-replace-one" {
            history_roundtrip(cx, &app, h, "cat cat cat", expected);
        }
    }
}

#[gpui_kit::test]
fn transcript_preset_thumb_hides_for_custom_limit(cx: &mut TestAppContext) {
    let (_, h, _) = fixture(cx, "preset-thumb", "春夏秋冬", "zh", 1360., 760.);
    cx.update_window(h, |_, w, cx| {
        cx.set_reduce_motion(true);
        w.render_frame(cx);
        w.find("tr-len-presets");
        w.click("tr-len-short", cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("tr-len-thumb").bounds(),
            w.find("tr-len-short").bounds()
        );
        cx.set_reduce_motion(false);
        w.click("tr-len-input", cx);
        w.render_frame(cx);
        w.key_down(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            false,
            cx,
        );
        w.input("14", cx);
        w.key_down("enter", false, cx);
    })
    .unwrap();
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.find("tr-len-thumb");
    })
    .unwrap();
    cx.executor().advance_clock(crate::design::motion::DUR_EXIT);
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        cx.set_reduce_motion(true);
        assert!(w.try_find("tr-len-thumb").is_none());
        w.click("tr-len-loose", cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("tr-len-thumb").bounds(),
            w.find("tr-len-loose").bounds()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_search_from_list_uses_selection_and_enter(cx: &mut TestAppContext) {
    let (app, h, _) = fixture(cx, "search-selection", "cat cat cat", "en", 1360., 760.);
    cx.update_window(h, |_, w, cx| {
        cx.set_reduce_motion(true);
        let a = app.read(cx);
        let state = a.transcript_editor.as_ref().unwrap().state.clone();
        a.match_focus.clone().focus(w, cx);
        state.update(cx, |s, cx| s.set_selections(vec![(0..3, false)], cx));
        w.render_frame(cx);
        w.key_down(FIND_KEY, false, cx);
    })
    .unwrap();
    assert_eq!(
        element_label(cx, h, "tr-search-count").as_deref(),
        Some("1 / 3")
    );
    for (key, count) in [("shift-enter", "3 / 3"), ("enter", "1 / 3")] {
        cx.update_window(h, |_, w, cx| w.key_down(key, false, cx))
            .unwrap();
        assert_eq!(
            element_label(cx, h, "tr-search-count").as_deref(),
            Some(count)
        );
    }
}

#[gpui_kit::test]
fn transcript_search_exit_keeps_count_and_clears_decorations(cx: &mut TestAppContext) {
    let (app, h, _) = fixture(cx, "search-fade", "cat cat", "en", 880., 560.);
    cx.update_window(h, |_, w, cx| {
        cx.set_reduce_motion(false);
        w.render_frame(cx);
        w.click("tr-find", cx);
        w.render_frame(cx);
        w.input("cat", cx);
    })
    .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    assert_eq!(
        element_label(cx, h, "tr-search-count").as_deref(),
        Some("1 / 2")
    );
    cx.update_window(h, |_, w, cx| {
        let ed = app.read(cx).transcript_editor.as_ref().unwrap();
        assert_eq!(ed.search_decorations.get_ranges(cx), vec![0..3, 0..3, 4..7]);
        w.click("tr-search-next", cx);
        w.render_frame(cx);
        let ed = app.read(cx).transcript_editor.as_ref().unwrap();
        assert_eq!(ed.search_decorations.get_ranges(cx), vec![0..3, 4..7, 4..7]);
        w.key_down("escape", false, cx);
        w.render_frame(cx);
        let ed = app.read(cx).transcript_editor.as_ref().unwrap();
        assert!(!ed.search_open);
        assert!(ed.search_decorations.get_ranges(cx).is_empty());
        // 模拟退场期间底层匹配被清空，计数必须来自关闭前的快照。
        ed.state.clone().update(cx, |s, cx| {
            s.set_search_query("", true, cx);
            s.close_search(cx);
        });
    })
    .unwrap();
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT / 2);
    assert_eq!(
        element_label(cx, h, "tr-search-count").as_deref(),
        Some("2 / 2")
    );
    cx.update_window(h, |_, w, cx| {
        let expanded = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .search_replace;
        for id in [
            "tr-search-close",
            "tr-search-next",
            "tr-search-replace-toggle",
            "tr-search-prev",
            "tr-search-case",
        ] {
            assert_eq!(w.find(id).disabled(), Some(true), "{id}");
            w.click(id, cx);
            w.render_frame(cx);
            let ed = app.read(cx).transcript_editor.as_ref().unwrap();
            assert!(!ed.search_open && ed.search_replace == expanded);
            assert!(ed.search_decorations.get_ranges(cx).is_empty());
            assert_eq!(w.find("tr-search-count").label(), Some("2 / 2"));
        }
    })
    .unwrap();
    cx.executor().advance_clock(crate::design::motion::DUR_EXIT);
    assert_eq!(element_label(cx, h, "tr-search-count"), None);
}

#[gpui_kit::test]
fn transcript_multi_select_floating_bar_and_editor_ctrl_a_isolation(cx: &mut TestAppContext) {
    use crate::app::task::TaskPageKind;
    use gpui_kit::Focusable as _;
    use gpui_kit::test::TestWindowExt as _;

    let (app, h, id0) = fixture(cx, "ms-script-a", "第一段文稿", "zh", 1360., 760.);
    cx.update(crate::bind_app_keys);
    let dir = pin_data_root();
    let extra: Vec<_> = ["ms-script-b", "ms-script-c"]
        .into_iter()
        .flat_map(|stem| {
            let wav = dir.join(format!("{stem}.wav"));
            let txt = dir.join(format!("{stem}.txt"));
            std::fs::write(&wav, b"stub").ok();
            std::fs::write(&txt, "配套文稿内容").ok();
            [wav, txt]
        })
        .collect();
    cx.update(|cx| {
        app.update(cx, |app, cx| app.add_paths(extra, cx));
    });
    let ids: Vec<String> = cx.update(|cx| {
        app.read(cx)
            .queue_view_indices(TaskPageKind::Script)
            .into_iter()
            .map(|ix| app.read(cx).tasks()[ix].id.clone())
            .collect()
    });
    assert_eq!(ids.len(), 3);
    assert_eq!(ids[0], id0);

    let select_all_key = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        let panel_top = window.find("match-list-panel").bounds().origin.y;
        // add_paths 后默认已选中最后一个挂入的文稿行 ids[2]；再勾 ids[0] 进入 2 项多选。
        window.click(format!("match-check-{}", ids[0]), cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).selected_count_for(TaskPageKind::Script), 2);
        assert!(window.try_find("match-batch-bar").is_some());
        assert_eq!(
            window
                .find(format!("match-row-{}", ids[0]))
                .bounds()
                .origin
                .y,
            panel_top,
            "浮动批量栏不能挤动列表首行位置"
        );

        // 点击全选按钮选中全部 3 行。
        window.click("match-batch-select-all", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).selected_count_for(TaskPageKind::Script), 3);

        // Esc 退出多选，保留文稿编辑区不闪空态。
        window.press("escape", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).selected_count_for(TaskPageKind::Script), 1);
        assert!(window.try_find("match-batch-bar").is_none());
        assert!(window.try_find("transcript-document").is_some());

        // 焦点在文稿编辑器时，Ctrl/Cmd+A 不能抢走变成列表全选。
        let editor_focus = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .read(cx)
            .focus_handle(cx);
        editor_focus.focus(window, cx);
        window.render_frame(cx);
        window.press(select_all_key, cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).selected_count_for(TaskPageKind::Script),
            1,
            "文稿编辑器内的全选不能被列表 SelectAllRows 劫持"
        );
    })
    .unwrap();
}

/// 滚到文稿最后一行时，这一行必须完整落在编辑器视口里，并且停在页脚之上。
/// 页脚是 `transcript-editor-wrap` 的兄弟，不是盖在滚动内容上的条。
#[gpui_kit::test]
fn transcript_last_line_stays_above_the_footer(cx: &mut TestAppContext) {
    use gpui_kit::component::input::Position;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px};

    let lines: Vec<String> = (1..=80)
        .map(|i| format!("第{i}行 文稿末行要完整露在页脚上面"))
        .collect();
    let (app, handle, _) = fixture(cx, "last-line", &lines.join("\n"), "zh", 1360., 760.);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let state = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .expect("editor")
            .state
            .clone();
        let last = state.read(cx).value().lines().count().saturating_sub(1);
        assert!(last >= 70, "文稿行数不够，测不到滚动：{last}");

        macro_rules! measure {
            ($tag:expr) => {{
                let ed = state.read(cx);
                let row = ed.row_bounds(last).unwrap_or_else(|| {
                    panic!(
                        "{}: 最后一行不在视口里 scroll_y={} content_h={}",
                        $tag,
                        ed.scroll_y_f64(),
                        ed.content_height_f64()
                    )
                });
                let input = ed.input_bounds();
                let line_h = ed.line_height().unwrap_or(px(0.));
                let wrap = window.find("transcript-editor-wrap").bounds();
                let footer = window.find("transcript-editor-footer").bounds();
                let gap_input = f32::from(input.bottom() - row.bottom());
                let gap_wrap = f32::from(wrap.bottom() - row.bottom());
                let gap_footer = f32::from(footer.top() - row.bottom());
                let input_past_wrap = f32::from(input.bottom() - wrap.bottom());
                eprintln!(
                    "{}: row_bottom={} input_bottom={} wrap_bottom={} footer_top={} line_h={} gap_input={gap_input} gap_wrap={gap_wrap} gap_footer={gap_footer} input_past_wrap={input_past_wrap} scroll_y={}",
                    $tag,
                    f32::from(row.bottom()),
                    f32::from(input.bottom()),
                    f32::from(wrap.bottom()),
                    f32::from(footer.top()),
                    f32::from(line_h),
                    ed.scroll_y_f64(),
                );
                assert!(
                    input.bottom() <= wrap.bottom() + px(0.5),
                    "{}: 编辑器视口画出了 wrap，会被 overflow 裁掉 input_past_wrap={input_past_wrap}",
                    $tag
                );
                assert!(
                    row.top() >= input.top() - px(0.5),
                    "{}: 最后一行顶出了视口",
                    $tag
                );
                assert!(
                    row.bottom() <= input.bottom() + px(0.5),
                    "{}: 最后一行底被视口裁切 gap_input={gap_input}",
                    $tag
                );
                assert!(
                    gap_input + 0.5 >= f32::from(line_h) * 0.5,
                    "{}: 最后一行贴着视口底，没有呼吸空间 gap_input={gap_input} line_h={}",
                    $tag,
                    f32::from(line_h)
                );
                assert!(
                    footer.top() + px(0.5) >= wrap.bottom(),
                    "{}: 页脚盖住了编辑器",
                    $tag
                );
                assert!(
                    row.bottom() <= footer.top() - px(1.),
                    "{}: 最后一行压到页脚 gap_footer={gap_footer}",
                    $tag
                );
            }};
        }

        state.update(cx, |editor, cx| {
            editor.set_scroll_offset(point(px(0.), px(-1_000_000.)), cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
        measure!("max-scroll");

        state.update(cx, |editor, cx| {
            editor.set_cursor_position(Position::new(last as u32, 0), window, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
        measure!("cursor-end");
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_empty_page_keeps_transcript_key_context(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(crate::bind_app_keys);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.go_screen(crate::ui::Screen::Transcript, window, cx);
        });
        window.render_frame(cx);
        assert!(
            window.try_find("match-empty").is_some(),
            "没有文稿任务时应停在空页"
        );
        assert!(
            app.read(cx).match_focus.is_focused(window),
            "空文稿页应持有文稿列表的焦点"
        );
        assert!(
            window.context_stack().iter().any(|ctx| {
                ctx.primary()
                    .is_some_and(|entry| entry.key.as_ref() == "Transcript")
            }),
            "空页必须挂上 Transcript 快捷键上下文"
        );
        assert!(
            window
                .available_actions(cx)
                .iter()
                .any(|action| action.as_any().is::<crate::AddMedia>()),
            "空页上 Ctrl+O 的添加媒体动作应可分发"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_editor_wrap_fills_the_pane_at_default_window(cx: &mut TestAppContext) {
    let (app, handle, _) = fixture(cx, "editor-fill", EN_SAMPLE, "en", 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let wrap = window.find("transcript-editor-wrap").bounds();
        let doc = window.find("transcript-document").bounds();
        let workspace = window.find("transcript-workspace").bounds();
        assert_eq!(wrap.size.width, doc.size.width, "编辑器外框必须吃满文稿栏");
        assert_eq!(wrap.left(), doc.left());
        assert_eq!(wrap.right(), doc.right());
        assert_eq!(workspace.size.width, doc.size.width);
        assert!(f32::from(wrap.size.width) >= 650.0);
        let guide = window.find("transcript-guide").bounds();
        assert!(
            guide.left() >= wrap.left() && guide.right() <= wrap.right(),
            "字幕长度标尺必须落在编辑器外框内：guide={guide:?} wrap={wrap:?}"
        );
        let ed = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .expect("editor")
            .state
            .read(cx);
        let input = ed.input_bounds();
        let slack = crate::design::tokens::size::SCROLLBAR_GUTTER + 1.0;
        let delta = f32::from(wrap.size.width) - f32::from(input.size.width);
        assert!(
            (-1.0..=slack).contains(&delta),
            "编辑器正文必须吃满外框（允许滚动条槽）：input={:?} wrap={:?} delta={delta}",
            input.size.width,
            wrap.size.width
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_search_card_stays_inside_the_editor_on_enter(cx: &mut TestAppContext) {
    use gpui_kit::Focusable as _;
    use gpui_kit::component::ActiveTheme as _;

    let (app, handle, _) = fixture(cx, "search-clip", EN_SAMPLE, "en", 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(false);
        app.read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        window.render_frame(cx);
        window.key_down(FIND_KEY, false, cx);
        window.render_frame(cx);
    })
    .unwrap();

    let assert_inside = |cx: &mut TestAppContext, tag: &str| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let wrap = window.find("transcript-editor-wrap").bounds();
            let bar = window.find("transcript-search-bar").bounds();
            assert!(
                bar.top() >= wrap.top(),
                "{tag}：搜索卡顶边（含圆角边框）不得越过编辑器：bar={bar:?} wrap={wrap:?}"
            );
            assert!(
                bar.left() >= wrap.left() && bar.right() <= wrap.right(),
                "{tag}：搜索卡必须完整落在编辑器外框内：bar={bar:?} wrap={wrap:?}"
            );
        })
        .unwrap();
    };

    assert_inside(cx, "open");
    let duration = cx.update(|cx| cx.theme().motion_tokens().duration_normal);
    assert!(
        duration > std::time::Duration::from_millis(40),
        "要用 duration_normal 结束前的帧来验进场裁切"
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(40));
    assert_inside(cx, "early");
    cx.executor().advance_clock(duration);
    assert_inside(cx, "rest");
}

#[gpui_kit::test]
fn transcript_blank_drop_does_not_overwrite_dirty_paired_script(cx: &mut TestAppContext) {
    use crate::app::task::TaskStatus;
    use gpui_kit::{ExternalPaths, FileDropEvent, InputEvent as _};

    let (app, handle, id) = fixture(cx, "blank-drop", "原稿", "zh", 1360.0, 760.0);
    let path = pin_data_root().join("blank-replacement.txt");
    std::fs::write(&path, "替换文稿").unwrap();
    cx.update(|cx| {
        app.update(cx, |app, _| {
            let task = app.queue.find_task_mut(&id).unwrap();
            task.status = TaskStatus::Pending;
            task.script_mut().unwrap().set_text("未保存的改动".into());
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let position = window.find("match-list-panel").bounds().center();
        let paths = ExternalPaths(vec![path.clone()].into());
        for ev in [
            FileDropEvent::Entered { position, paths },
            FileDropEvent::Pending { position },
            FileDropEvent::Submit { position },
        ] {
            window.dispatch_event(ev.to_platform_input(), cx);
            window.render_frame(cx);
        }
    })
    .unwrap();
    cx.update(|cx| {
        let app = app.read(cx);
        assert_eq!(
            app.match_selected_task().unwrap().script().unwrap().text(),
            "未保存的改动",
            "空白区拖入不得绕过脏确认静默覆盖已挂文稿的选中行"
        );
        let notice = app.notice.as_ref().expect("空白区拖入应给出原因提示");
        assert!(
            notice.text == crate::i18n::L::SCRIPT_NO_MEDIA.zh
                || notice.text == crate::i18n::L::SCRIPT_NO_MEDIA.en,
            "{}",
            notice.text
        );
    });
}

#[gpui_kit::test]
fn transcript_locked_drop_rejects_before_replace_dialog(cx: &mut TestAppContext) {
    use crate::app::task::TaskStatus;
    use crate::i18n::L;
    use gpui_kit::component::WindowExt as _;

    let (app, handle, id) = fixture(cx, "locked-drop", "原稿", "zh", 1360.0, 760.0);
    let path = pin_data_root().join("locked-replacement.txt");
    std::fs::write(&path, "替换文稿").unwrap();
    cx.update(|cx| {
        app.update(cx, |app, _| {
            let task = app.queue.find_task_mut(&id).unwrap();
            task.script_mut().unwrap().set_text("未保存的编辑".into());
            task.status = TaskStatus::Queued;
        });
    });
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.attach_dropped_transcript(&id, path.clone(), window, cx)
        });
        window.render_frame(cx);
        assert!(
            !window.has_active_dialog(cx),
            "锁定行不应先弹出破坏性的替换确认框"
        );
    })
    .unwrap();
    cx.update(|cx| {
        let app = app.read(cx);
        let notice = app.notice.as_ref().expect("锁定行拖入要提示被锁");
        assert!(
            notice.text == L::TR_EDIT_LOCKED.zh || notice.text == L::TR_EDIT_LOCKED.en,
            "{}",
            notice.text
        );
        assert_eq!(
            app.match_selected_task().unwrap().script().unwrap().text(),
            "未保存的编辑"
        );
    });
}

#[gpui_kit::test]
fn failed_transcript_row_exposes_error_detail_and_copy(cx: &mut TestAppContext) {
    use crate::app::task::TaskStatus;
    use crate::i18n::L;

    let (app, handle, id) = fixture(cx, "failed-transcript", "原稿", "zh", 1360.0, 760.0);
    let message = "解码失败：ffmpeg 退出码 1（D:/tmp/broken.wav）".to_owned();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let task = app.queue.find_task_mut(&id).unwrap();
            task.status = TaskStatus::Error;
            task.error = Some(message.clone());
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let label = window
            .find(format!("match-row-err-{id}"))
            .label()
            .unwrap_or_default()
            .to_owned();
        assert!(
            label.contains(&message),
            "失败行要暴露完整错误详情：{label:?}"
        );
        window.right_click(format!("match-row-{id}"), cx);
        window.render_frame(cx);
        let copy_label = [L::COPY_ERROR.zh, L::COPY_ERROR.en]
            .into_iter()
            .find(|label| {
                window
                    .within("popup-menu")
                    .try_find_by_label(label)
                    .is_some()
            })
            .unwrap_or_else(|| panic!("失败行的右键菜单要有复制错误信息"));
        click_menu_label(window, cx, copy_label);
        window.render_frame(cx);
    })
    .unwrap();
    let (copied, notice) = cx.update(|cx| {
        (
            cx.read_from_clipboard().and_then(|item| item.text()),
            app.read(cx).notice.as_ref().map(|n| n.text.clone()),
        )
    });
    assert_eq!(copied.as_deref(), Some(message.as_str()));
    assert!(
        notice.as_deref() == Some(L::ERROR_COPIED.zh)
            || notice.as_deref() == Some(L::ERROR_COPIED.en),
        "{notice:?}"
    );
}

#[gpui_kit::test]
fn clear_all_syncs_unflushed_transcript_editor_before_undo(cx: &mut TestAppContext) {
    let (app, handle, _) = fixture(cx, "clear-sync", "原稿", "zh", 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let editor = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .clone();
        editor.update(cx, |state, cx| {
            state.set_value("未同步的新正文", window, cx);
        });
        assert_eq!(
            app.read(cx)
                .match_selected_task()
                .unwrap()
                .script()
                .unwrap()
                .text(),
            "原稿",
            "set_value 不发 Change，用来制造尚未同步的编辑"
        );
        app.update(cx, |app, cx| app.clear_all(cx));
        window.render_frame(cx);
        app.update(cx, |app, cx| app.undo_last(cx));
        window.render_frame(cx);
        assert_eq!(
            app.read(cx)
                .match_selected_task()
                .unwrap()
                .script()
                .unwrap()
                .text(),
            "未同步的新正文",
            "清空前的撤销快照必须带上编辑器里最新的未同步正文"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_keyboard_activation_fires_each_control_once(cx: &mut TestAppContext) {
    use crate::app::transcript::TranscriptLengthRule;
    use oneasr_core::sentence_boundary::SubtitleLengthPreset;

    let (app, handle, _) = fixture(cx, "key-preset", &"春夏秋冬".repeat(8), "zh", 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        window.render_frame(cx);
        let mut found = false;
        for _ in 0..120 {
            window.focus_next(cx);
            window.render_frame(cx);
            if window.try_find("tr-len-short").and_then(|el| el.focused()) == Some(true) {
                found = true;
                break;
            }
        }
        assert!(found, "短预设必须能被 Tab 聚焦");
        crate::app::activation_probe::reset();
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| {
        assert_eq!(
            crate::app::activation_probe::get(),
            1,
            "Enter 在预设置上只能触发一次"
        );
        assert_eq!(
            app.read(cx).transcript_rule(true),
            TranscriptLengthRule::Preset(SubtitleLengthPreset::Short)
        );
    });

    let long = "长".repeat(50);
    let (app, handle, _) = fixture(
        cx,
        "key-over-budget",
        &format!("短\n{long}\n短\n{long}"),
        "zh",
        1360.0,
        760.0,
    );
    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        window.render_frame(cx);
        let mut found = false;
        for _ in 0..160 {
            window.focus_next(cx);
            window.render_frame(cx);
            if window
                .try_find("transcript-over-budget")
                .and_then(|el| el.focused())
                == Some(true)
            {
                found = true;
                break;
            }
        }
        assert!(found, "超长提示必须能被 Tab 聚焦");
        crate::app::activation_probe::reset();
        window.press("enter", cx);
        window.render_frame(cx);
        let line = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .read(cx)
            .cursor_position()
            .line;
        assert_eq!(line, 1, "Enter 只能跳到下一处超长行一次");
    })
    .unwrap();
    cx.update(|_cx| {
        assert_eq!(
            crate::app::activation_probe::get(),
            1,
            "Enter 在超长提示上只能触发一次"
        );
    });
}

#[gpui_kit::test]
fn transcript_escape_from_search_keeps_list_focus(cx: &mut TestAppContext) {
    use gpui_kit::Focusable as _;

    let (app, handle, _) = fixture(cx, "search-list-focus", "cat cat", "en", 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        window.render_frame(cx);
        let state = app
            .read(cx)
            .transcript_editor
            .as_ref()
            .unwrap()
            .state
            .clone();
        state.read(cx).focus_handle(cx).focus(window, cx);
        window.render_frame(cx);
        window.key_down(FIND_KEY, false, cx);
        window.render_frame(cx);
        window.find("transcript-search-bar");
        let list_focus = app.read(cx).match_focus.clone();
        list_focus.focus(window, cx);
        window.render_frame(cx);
        window.key_down("escape", false, cx);
        window.render_frame(cx);
        assert!(window.try_find("transcript-search-bar").is_none());
        assert!(
            app.read(cx).match_focus.is_focused(window),
            "Esc 关闭搜索时焦点本来在列表上，就必须留在列表上"
        );
        assert!(
            !state.read(cx).focus_handle(cx).is_focused(window),
            "不能把列表焦点抢回编辑器"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn match_batch_bar_fits_inside_narrow_transcript_panel(cx: &mut TestAppContext) {
    use crate::app::task::TaskPageKind;

    let (app, handle, first_id) = fixture(cx, "fit-bar", "原稿", "zh", 1080.0, 680.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_ui_language("en", cx);
        });
    });
    let dir = pin_data_root();
    for stem in ["fit-b", "fit-c"] {
        let wav = dir.join(format!("{stem}.wav"));
        let txt = dir.join(format!("{stem}.txt"));
        std::fs::write(&wav, b"stub").unwrap();
        std::fs::write(&txt, "script").unwrap();
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.add_paths(vec![wav.clone(), txt.clone()], cx)
            });
        });
    }
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.toggle_select_row(TaskPageKind::Script, &first_id, cx);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        cx.set_reduce_motion(true);
        window.render_frame(cx);
        window.render_frame(cx);
        let panel = window.find("match-list-panel").bounds();
        let bar = window.find("match-batch-bar").bounds();
        assert!(
            f32::from(bar.origin.x) >= f32::from(panel.origin.x) - 0.5
                && f32::from(bar.origin.x) + f32::from(bar.size.width)
                    <= f32::from(panel.origin.x) + f32::from(panel.size.width) + 0.5,
            "批量栏必须收在 304px 左栏内：bar={bar:?} panel={panel:?}"
        );
        for element in window.within("match-batch-bar").elements() {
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
fn transcript_diag_bar_keeps_format_and_srt_mismatch_visible_at_1080(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    cx.update(crate::bind_app_keys);
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_ui_language("en", cx);
        });
    });
    let srt = "1\n00:00:00,000 --> 00:00:01,000\none two\n\n2\n00:00:01,000 --> 00:00:02,000\nthree four\n";
    let id = paired_task_id(
        cx,
        &app,
        &pin_data_root(),
        "diag-1080.wav",
        "diag-1080.srt",
        srt,
        "zh",
    );
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.queue
                .find_task_mut(&id)
                .unwrap()
                .script_mut()
                .unwrap()
                .set_text("只剩一句".into());
        });
    });
    let handle = open_sized_window(cx, &app, 1080.0, 680.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let bar = window.find("transcript-diag-bar").bounds();
        let format = window.find("transcript-format-badge").bounds();
        let mismatch = window.find("transcript-srt-mismatch").bounds();
        assert!(
            f32::from(format.size.width) > 1.0 && f32::from(mismatch.size.width) > 1.0,
            "输出格式与 SRT 不匹配提示都不能被压成 0 宽：format={format:?} mismatch={mismatch:?}"
        );
        let bar_right = f32::from(bar.origin.x) + f32::from(bar.size.width);
        let format_right = f32::from(format.origin.x) + f32::from(format.size.width);
        let mismatch_right = f32::from(mismatch.origin.x) + f32::from(mismatch.size.width);
        assert!(
            format_right <= bar_right + 0.5 && mismatch_right <= bar_right + 0.5,
            "诊断条标签不能溢出右边界：bar={bar:?} format={format:?} mismatch={mismatch:?}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn transcript_context_meta_stays_clear_of_document_actions_at_1080(cx: &mut TestAppContext) {
    let (app, handle, id) = fixture(cx, "meta-1080", EN_SAMPLE, "en", 1080.0, 680.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_ui_language("en", cx);
            app.queue.find_task_mut(&id).unwrap().duration =
                crate::app::task::DurationState::Known(3.0);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let meta = window.find("transcript-context-meta").bounds();
        let action = window.find("tr-undo").bounds();
        let meta_right = f32::from(meta.origin.x) + f32::from(meta.size.width);
        assert!(
            meta_right <= f32::from(action.origin.x) + 0.5,
            "文稿统计不能压到文档操作按钮：meta={meta:?} action={action:?}"
        );
        for element in window.within("transcript-context-meta").elements() {
            let b = element.bounds();
            let right = f32::from(b.origin.x) + f32::from(b.size.width);
            assert!(
                right <= meta_right + 0.5,
                "统计内容溢出到操作区：{:?} at {b:?} meta={meta:?}",
                element.path()
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn done_transcript_row_shares_rematch_semantics_and_retry_resume_labels(cx: &mut TestAppContext) {
    use crate::app::task::TaskStatus;
    use crate::i18n::L;
    use gpui_kit::test::TestWindowExt as _;

    let (app, handle, id) = fixture(cx, "rematch-done", "第一行原稿", "zh", 1360.0, 760.0);
    let lang = cx.update(|cx| app.read(cx).ui_lang());

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.queue.find_task_mut(&id).unwrap().status = TaskStatus::Done;
            cx.notify();
        });
    });
    let button_label = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .find(format!("match-run-{id}"))
                .label()
                .map(str::to_owned)
        })
        .unwrap()
    };

    assert_eq!(
        button_label(cx).as_deref(),
        Some(L::MATCH_REMATCH.get(lang))
    );
    cx.update_window(handle, |_, window, cx| {
        window.right_click(format!("match-row-{id}"), cx);
        window.render_frame(cx);
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(L::MATCH_REMATCH.get(lang))
                .is_some(),
            "文稿页右键菜单要与行内按钮共用「重新匹配」"
        );
        window.within("popup-menu").press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let task = app.queue.find_task_mut(&id).unwrap();
            task.status = TaskStatus::Error;
            task.error = Some("align failed".into());
            task.interrupted = false;
            cx.notify();
        });
    });
    assert_eq!(
        button_label(cx).as_deref(),
        Some(L::QUEUE_ERROR_RETRY.get(lang))
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.queue.find_task_mut(&id).unwrap().interrupted = true;
            cx.notify();
        });
    });
    assert_eq!(
        button_label(cx).as_deref(),
        Some(L::TASK_CONTINUE.get(lang))
    );
}

#[gpui_kit::test]
fn transcript_selection_slot_exposes_one_accessible_checkbox(cx: &mut TestAppContext) {
    use crate::i18n::L;
    use gpui_kit::{Role, test::TestWindowExt as _};

    let (_app, handle, id) = fixture(cx, "x05-match", "第一行原稿", "zh", 1360.0, 760.0);
    gpui_kit::VisualTestContext::from_window(handle, cx).simulate_accessibility_activation();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let slot = window.find(format!("match-check-{id}"));
        assert_eq!(slot.role(), Some(Role::CheckBox));
        assert_eq!(
            slot.label(),
            Some(L::QUEUE_TOGGLE_SELECT.get(oneasr_core::i18n::ui_lang()))
        );
        assert_eq!(window.find(format!("match-checkbox-{id}")).role(), None);
        let b = slot.bounds();
        assert_eq!(f32::from(b.size.width), 36.0);
        assert_eq!(f32::from(b.size.height), 36.0);

        let tree: serde_json::Value =
            serde_json::from_str(&window.debug_a11y_tree_json().unwrap()).unwrap();
        let check_nodes: Vec<&serde_json::Value> = tree["nodes"]
            .as_object()
            .unwrap()
            .values()
            .filter(|n| n["aria"]["role"] == "CheckBox")
            .collect();
        let for_row: Vec<_> = check_nodes
            .iter()
            .filter(|n| n["element_id"].as_str().is_some_and(|s| s.contains(&id)))
            .collect();
        assert_eq!(
            for_row.len(),
            1,
            "文稿行只能有一个可达 CheckBox：{for_row:?}"
        );
        assert!(check_nodes.iter().all(|n| {
            n["element_id"]
                .as_str()
                .is_none_or(|s| !s.contains("match-checkbox-"))
        }));
    })
    .unwrap();
}

#[gpui_kit::test]
fn script_polish_copy_notice_replace_labels_and_empty_drop_hint(cx: &mut TestAppContext) {
    use crate::i18n::L;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::i18n::UiLang;
    use oneasr_core::subtitle::polish::polish_text;

    // 整理规则实测：纯 ASCII 英文行保持原样；混排行触发整理会改动 ASCII 标点。
    let pure_en = "Hello, world. How are you?";
    assert_eq!(polish_text(pure_en), pure_en);
    let mixed = polish_text("你好, world, 欢迎.");
    assert_ne!(mixed, "你好, world, 欢迎.");
    assert!(!mixed.contains(", "), "混排逗号会被整理规则调整：{mixed}");

    let (app, h, id) = fixture(cx, "polish-semantics", "你好, world", "zh", 1360., 760.);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_ui_language("zh", cx);
            app.screen = crate::ui::Screen::Transcript;
            app.select_match(&id, cx);
        });
    });
    cx.update_window(h, |_, w, cx| {
        cx.set_reduce_motion(true);
        w.render_frame(cx);

        let confirm = app.read(cx).queue.request_polish(&id).unwrap();
        assert_eq!(confirm.title, "整理文稿…");
        assert_eq!(confirm.primary, "整理文稿…");
        assert!(
            confirm.body.contains("纯 ASCII 英文行可能保持原样"),
            "{}",
            confirm.body
        );
        assert!(confirm.body.contains("中英文混排"), "{}", confirm.body);
        assert!(confirm.body.contains("保存文稿"), "Batch 1 保存说明保留");
        assert!(confirm.body.contains("开始匹配或启动任务时也会先保存"));
        assert!(confirm.body.contains("行数变化的 SRT 留在内存"));
        assert!(confirm.body.contains("只读格式") && confirm.body.contains("无源路径"));

        assert_ne!(L::TR_POLISH.get(UiLang::Zh), L::S_POLISH.get(UiLang::Zh));
        assert_eq!(L::TR_POLISH.get(UiLang::Zh), "整理文稿…");
        assert_eq!(L::S_POLISH.get(UiLang::Zh), "字幕美化");
        // 宽屏图标按钮的可达名称也是「整理文稿…」。
        assert_eq!(w.find("tr-polish").label(), Some("整理文稿…"));

        app.update(cx, |app, cx| app.polish_now(&id, cx));
        w.render_frame(cx);
        assert_eq!(
            w.find("status-message").label(),
            Some("已整理文稿"),
            "文稿整理结果通知不含省略号，且与按钮文案「整理文稿…」及历史页「已美化」区分"
        );

        // 查找替换按钮语义明确，长文案不溢出卡片。
        w.click("tr-find", cx);
        w.render_frame(cx);
        w.click("tr-search-replace-toggle", cx);
        w.render_frame(cx);
        assert_eq!(w.find("tr-replace-one").label(), Some("替换当前"));
        assert_eq!(w.find("tr-replace-all").label(), Some("全部替换"));
        let bar = w.find("transcript-search-bar").bounds();
        let all_b = w.find("tr-replace-all").bounds();
        assert!(
            all_b.right() <= bar.right() + gpui_kit::px(1.0),
            "全部替换按钮不溢出搜索卡片：{all_b:?} vs {bar:?}"
        );
        assert_eq!(L::TR_REPLACE_ALL.get(UiLang::En), "Replace all");
        assert_eq!(L::TR_REPLACE_ONE.get(UiLang::En), "Replace current");

        // 空态「一起拖入」提示与开始匹配按钮语义。
        assert!(L::MATCH_ADD_TASK_TIP.zh.contains("一起拖入"));
        assert!(!L::MATCH_ADD_TASK_TIP.zh.contains("也可先添加音视频"));
        let task = app.read(cx).queue.find_task(&id).unwrap();
        assert_eq!(
            crate::ui::queue::start_verb(task, crate::app::task::TaskPageKind::Script, UiLang::Zh)
                .label,
            "开始匹配"
        );
        assert_eq!(
            crate::ui::queue::start_verb(task, crate::app::task::TaskPageKind::Script, UiLang::En)
                .label,
            "Start matching"
        );
    })
    .unwrap();

    clear_rows(cx, &app);
    cx.update_window(h, |_, w, cx| {
        app.update(cx, |app, cx| {
            app.screen = crate::ui::Screen::Transcript;
            cx.notify();
        });
        w.render_frame(cx);
        assert!(
            w.try_find("match-empty").is_some(),
            "清空队列后进入文稿空态"
        );
        if let Some(add) = w.try_find("match-add") {
            assert_eq!(
                add.description(),
                Some(L::MATCH_ADD_TASK_TIP.get(UiLang::Zh)),
                "添加按钮 tooltip 与空态副标题同源强调一起拖入"
            );
        }
    })
    .unwrap();
}
