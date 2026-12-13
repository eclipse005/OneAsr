use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;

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
        for part in crate::ui::manual::ManualSection::SETTINGS {
            let head = window
                .find(format!("settings-block-{}-title", part.id()))
                .bounds();
            let body = window
                .find(format!("settings-block-{}-panel", part.id()))
                .bounds();
            let gap =
                f32::from(body.origin.y) - (f32::from(head.origin.y) + f32::from(head.size.height));
            assert!(
                gap <= 20.0,
                "{} 的标题下面又挂了一句解释（间距 {gap} 像素）",
                part.id()
            );
        }
    })
    .expect("渲染设置页");

    // 说明书里也一样：分区名下面直接就是那张表。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.open_manual(crate::ui::manual::ManualTab::Settings, cx);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let head = window.find("manual-block-general-title").bounds();
        let table = window.find("manual-block-general-table").bounds();
        let gap =
            f32::from(table.origin.y) - (f32::from(head.origin.y) + f32::from(head.size.height));
        assert!(
            gap <= 20.0,
            "说明书的分区名下面又挂了一句解释（间距 {gap} 像素）"
        );
    })
    .expect("渲染说明书");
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
        "正文",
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
        ] {
            window.find(id);
        }
        for id in ["context-bar", "transcript-doc-bar"] {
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
fn transcript_large_window_keeps_document_flush(cx: &mut TestAppContext) {
    assert_panes(cx, 1600., 900.);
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
        let list = window.find("match-list-panel").bounds();
        let doc = window.find("transcript-document").bounds();
        assert_eq!(list.size.width, px(if w >= 1280. { 344. } else { 312. }));
        assert_eq!(list.right(), doc.left());
        assert_eq!(list.top(), doc.top());
        assert_eq!(list.bottom(), doc.bottom());
        assert_eq!(doc.bottom(), window.find("canvas-wrap").bounds().bottom());
        assert_eq!(doc.top(), window.find("context-bar").bounds().bottom());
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
        window.find("match-unpaired-badge");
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
        cx.update(|cx| {
            assert_eq!(
                app.read(cx)
                    .match_selected_task()
                    .unwrap()
                    .script()
                    .unwrap()
                    .text(),
                expected,
                "{key}"
            )
        });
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
