use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;
use crate::app::subtitle_edit::SubtitleOpenRequest;
use crate::app::subtitle_waveform::WaveformBuilder;
use crate::ui::Screen;

/// 三格式导入用例：(文件名, 合成内容, 期望的 (开始, 结束, 正文) x2)。
type ImportCase = (&'static str, &'static str, [(u64, u64, &'static str); 2]);

fn write_srt(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).ok();
    path
}

#[gpui_kit::test]
fn subtitle_editor_empty_state_without_document(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    pin_data_root();
    cx.update(|cx| {
        app.update(cx, |app, _cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("se-empty-open").is_some(),
            "空态应只留一个导入字幕主按钮"
        );
        assert!(
            window.try_find("se-format-hint").is_some(),
            "导入前要能看见支持的格式"
        );
        assert!(
            window.try_find("se-empty-title").is_none(),
            "空态大白卡标题应已去掉"
        );
        assert!(
            window.try_find("se-empty-task").is_none()
                && window.try_find("se-empty-history").is_none(),
            "空态不应再有从任务/从历史两个入口"
        );
        assert!(
            window.try_find("se-recent-0").is_none(),
            "没有完成记录时空态只留按钮、不留最近行"
        );
        assert!(
            window.try_find("subtitle-toolbar").is_none(),
            "没文档时不该画条目工具栏"
        );
    })
    .expect("render subtitle empty state");
}

fn history_entry_with_srt(
    dir: &std::path::Path,
    id: &str,
    stem: &str,
    line: &str,
) -> crate::history::HistoryEntry {
    let entry_dir = dir.join("history").join(id);
    std::fs::create_dir_all(&entry_dir).ok();
    std::fs::write(
        entry_dir.join(format!("{stem}.srt")),
        format!("1\n00:00:00,000 --> 00:00:01,000\n{line}\n"),
    )
    .ok();
    crate::history::HistoryEntry {
        id: id.into(),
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
fn subtitle_editor_recent_rows_cap_at_three_and_open_on_click(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    // 依次 push：内部前插，最终新→旧为 [txt-only(不合格), 第四集, 第三集, 第二集, 第一集]。
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            view.push_entry(
                history_entry_with_srt(&dir, "ep1", "第一集", "第一集台词"),
                cx,
            );
            view.push_entry(
                history_entry_with_srt(&dir, "ep2", "第二集", "第二集台词"),
                cx,
            );
            view.push_entry(
                history_entry_with_srt(&dir, "ep3", "第三集", "第三集台词"),
                cx,
            );
            view.push_entry(
                history_entry_with_srt(&dir, "ep4", "第四集", "第四集台词"),
                cx,
            );
            let mut txt_only = history_entry_with_srt(&dir, "ep5", "纯文稿", "纯文稿台词");
            txt_only.formats = vec!["txt".to_owned()];
            view.push_entry(txt_only, cx);
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-empty-open").is_some(), "导入主按钮应在");
        assert!(window.try_find("se-recent-0").is_some(), "最近第 1 条应在");
        assert!(window.try_find("se-recent-1").is_some(), "最近第 2 条应在");
        assert!(window.try_find("se-recent-2").is_some(), "最近第 3 条应在");
        assert!(
            window.try_find("se-recent-3").is_none(),
            "最近列表至多 3 条，且纯 txt 记录不占位"
        );
    })
    .expect("render recent rows");

    cx.update_window(handle, |_, window, cx| window.click("se-recent-0", cx))
        .expect("click first recent row");
    cx.run_until_parked();
    let (title, first_line) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().map(|state| state.title.clone()),
            app.subtitle_state()
                .and_then(|state| state.doc.get(0).map(|cue| cue.text.clone())),
        )
    });
    assert_eq!(
        title.as_deref(),
        Some("第四集"),
        "最近行应直接打开最新一条合格记录"
    );
    assert_eq!(
        first_line.as_deref(),
        Some("第四集台词"),
        "打开的应是该条字幕正文"
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("se-import-subtitles").is_some(),
            "打开文档后工具栏仍保留导入"
        );
        assert!(
            window.try_find("se-open-task").is_none()
                && window.try_find("se-open-history").is_none(),
            "打开文档的工具栏不应再有从任务/从历史入口"
        );
    })
    .expect("render opened doc chrome");
}

#[gpui_kit::test]
fn subtitle_editor_recent_same_source_rows_open_by_exact_history_id(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let media = dir.join("同源.wav");
    std::fs::write(&media, b"stub").ok();
    // 同一媒体转过两次：两条历史同源、不同 id；队列里再放一个同源的完成任务。
    // 若按路径+alignment 反查 TaskDone，两行都会命中同一任务并打开最新版。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.add_paths(vec![media.clone()], cx);
            let task_id = app.tasks()[0].id.clone();
            let task = app.queue.find_task_mut(&task_id).expect("queued task");
            task.status = crate::app::task::TaskStatus::Done;
            app.screen = Screen::SubtitleEdit;
        });
        history.update(cx, |view, cx| {
            let mut older = history_entry_with_srt(&dir, "same-old", "同源旧版", "旧版台词");
            older.source = media.clone();
            view.push_entry(older, cx);
            let mut newer = history_entry_with_srt(&dir, "same-new", "同源新版", "新版台词");
            newer.source = media.clone();
            view.push_entry(newer, cx);
        });
        app.update(cx, |_app, cx| cx.notify());
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-recent-0").is_some(), "最新一条应在");
        assert!(
            window.try_find("se-recent-1").is_some(),
            "第二条（旧版）应在"
        );
        assert!(
            window.try_find("se-recent-2").is_none(),
            "已有同源历史时完成任务不应再补一行"
        );
    })
    .expect("render same-source recent rows");

    cx.update_window(handle, |_, window, cx| window.click("se-recent-1", cx))
        .expect("click older same-source row");
    cx.run_until_parked();
    let (title, first_line) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().map(|state| state.title.clone()),
            app.subtitle_state()
                .and_then(|state| state.doc.get(0).map(|cue| cue.text.clone())),
        )
    });
    assert_eq!(
        title.as_deref(),
        Some("同源旧版"),
        "点第二行应按其确切历史 id 打开旧版，而不是同源最新版"
    );
    assert_eq!(
        first_line.as_deref(),
        Some("旧版台词"),
        "打开的应是旧版历史记录的字幕正文"
    );
}

#[gpui_kit::test]
fn subtitle_editor_opens_external_srt_edits_and_undoes(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "成品字幕.srt",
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

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("subtitle-toolbar").is_some(),
            "打开后工具栏应在"
        );
        assert!(window.try_find("cue-0").is_some(), "第一条应渲染");
        assert!(window.try_find("cue-1").is_some(), "第二条应渲染");
    })
    .expect("render opened subtitles");

    // 双击第一条进编辑态，改文字后 Enter 提交。
    cx.update_window(handle, |_, window, cx| window.double_click("cue-0", cx))
        .expect("click first cue");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| app.read(cx).subtitle_editing_ix()),
        Some(0),
        "双击条目应直接进入编辑态"
    );
    // 把编辑中的正文输入改掉并回车提交（输入实体从应用状态里取）。
    cx.update_window(handle, |_, window, cx| {
        let edit = app.read(cx).subtitle_edit.clone().expect("editing");
        edit.3
            .update(cx, |input, cx| input.set_value("嗯，改好了。", window, cx));
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .expect("commit cue edit");
    cx.run_until_parked();
    let (text_after_edit, editing_after) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state()
                .and_then(|state| state.doc.get(0).map(|cue| cue.text.clone())),
            app.subtitle_editing_ix(),
        )
    });
    assert_eq!(
        text_after_edit.as_deref(),
        Some("嗯，改好了。"),
        "提交后正文应更新"
    );
    assert_eq!(editing_after, None, "提交后应退出编辑态");
    assert!(
        cx.update(|cx| app.read(cx).subtitle_dirty()),
        "编辑后文档应未保存"
    );

    // 删除当前条目（工具栏），计数减一；撤销后恢复。
    cx.update_window(handle, |_, window, cx| window.click("se-delete-cue", cx))
        .expect("delete cue");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| { app.read(cx).subtitle_state().map(|state| state.doc.len()) }),
        Some(1),
        "删除后只剩一条"
    );
    cx.update_window(handle, |_, window, cx| window.click("se-undo", cx))
        .expect("undo delete");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| { app.read(cx).subtitle_state().map(|state| state.doc.len()) }),
        Some(2),
        "撤销删除应恢复条目数"
    );
    assert!(
        cx.update(|cx| app
            .read(cx)
            .notice
            .as_ref()
            .is_none_or(|n| n.text != crate::i18n::t(crate::i18n::L::SE_CUE_DELETED))),
        "撤销后不能继续显示删除成功"
    );
    assert_eq!(
        cx.update(|cx| {
            app.read(cx)
                .subtitle_state()
                .and_then(|state| state.doc.get(0).map(|cue| cue.text.clone()))
        })
        .as_deref(),
        Some("嗯，改好了。"),
        "撤销的是删除动作，不该吞掉先前的文字编辑"
    );
}

#[gpui_kit::test]
fn subtitle_block_click_seeks_and_selects_without_style_panel(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "块点击.srt",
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

    // 样式面板默认关闭时，预览与底部时间轴仍应存在，字幕块可被点到。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            !app.read(cx).style_state().inspector_open,
            "样式面板应处于关闭态"
        );
        assert!(
            window.try_find("se-preview-frame").is_some(),
            "不开样式面板也应有预览画面"
        );
        assert!(
            window.try_find("se-timeline").is_some(),
            "不开样式面板也应有下方时间轴"
        );
        assert!(
            window.try_find("se-block-1").is_some(),
            "第二条字幕块应渲染在时间轴上"
        );
    })
    .expect("render tracks without inspector");

    // 真点击第二条字幕块：选中它并把播放头定位到它的开始时间。
    cx.update_window(handle, |_, window, cx| window.click("se-block-1", cx))
        .expect("click second subtitle block");
    cx.run_until_parked();
    let (selected, position_ms) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().and_then(|state| state.selected),
            app.style_state().position_ms,
        )
    });
    assert_eq!(selected, Some(1), "点击字幕块应选中该条");
    assert_eq!(position_ms, 1_200, "点击字幕块应定位到该条开始时间");
}

pub(super) fn keyboard_editor(
    cx: &mut TestAppContext,
    name: &str,
) -> (
    gpui_kit::Entity<crate::app::OneAsrApp>,
    gpui_kit::AnyWindowHandle,
) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        name,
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
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .expect("render rows");

    (app, handle)
}

#[gpui_kit::test]
fn subtitle_keyboard_row_space(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = keyboard_editor(cx, "行点击.srt");
    // 无媒体时点未选中行：选中并定位到该行开始，不进编辑（跟随不被抢焦点）。
    cx.update_window(handle, |_, window, cx| window.click("cue-1", cx))
        .expect("click unselected row");
    cx.run_until_parked();
    let (selected, position_ms, editing) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().and_then(|state| state.selected),
            app.style_state().position_ms,
            app.subtitle_editing_ix(),
        )
    });
    assert_eq!(selected, Some(1), "第一次点击应选中该行");
    assert_eq!(position_ms, 1_200, "无媒体也应定位到该行开始时间");
    assert_eq!(editing, None, "第一次点击不该进编辑态");

    cx.update_window(handle, |_, window, cx| {
        for playing in [true, false] {
            window.press("space", cx);
            assert_eq!(app.read(cx).style_state().playing, playing);
            assert_eq!(app.read(cx).subtitle_editing_ix(), None);
        }
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .unwrap()
                .doc
                .get(1)
                .unwrap()
                .text,
            "好的。"
        );
        window.press("right", cx);
        assert_ne!(app.read(cx).style_state().position_ms, 1200);
        window.render_frame(cx);
        window.click("cue-1", cx);
        assert_eq!(app.read(cx).subtitle_editing_ix(), None);
        assert_eq!(app.read(cx).style_state().position_ms, 1200);
        for (key, ix) in [("up", 0), ("down", 1)] {
            window.press(key, cx);
            assert_eq!(app.read(cx).subtitle_state().unwrap().selected, Some(ix));
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn cue_tab_stops_rove_with_selection_and_arrows_still_move(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "漫游焦点.srt",
        "1\n00:00:00,020 --> 00:00:01,040\n一。\n\n2\n00:00:01,200 --> 00:00:02,500\n二。\n\n3\n00:00:02,600 --> 00:00:03,500\n三。\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let tab_stops = |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..80 {
            window.focus_next(cx);
            window.render_frame(cx);
            for id in ["cue-0", "cue-1", "cue-2"] {
                if window.try_find(id).and_then(|el| el.focused()) == Some(true) {
                    seen.insert(id.to_owned());
                }
            }
        }
        seen
    };
    let seen = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            tab_stops(window, cx)
        })
        .expect("walk the initial tab order");
    assert_eq!(
        seen,
        std::collections::BTreeSet::from(["cue-0".to_owned()]),
        "未改选中时只有第一条进 Tab 序：{seen:?}"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let mut on_row = false;
        for _ in 0..80 {
            window.focus_next(cx);
            window.render_frame(cx);
            if window.try_find("cue-0").and_then(|el| el.focused()) == Some(true) {
                on_row = true;
                break;
            }
        }
        assert!(on_row, "应能把焦点放回第一条");
        window.press("down", cx);
        assert_eq!(app.read(cx).subtitle_state().unwrap().selected, Some(1));
        assert!(
            app.read(cx).subtitle_focus.is_focused(window),
            "下键之后焦点回到列表，下一记方向键走列表自己的处理"
        );
        window.press("down", cx);
        assert_eq!(app.read(cx).subtitle_state().unwrap().selected, Some(2));
    })
    .expect("move selection from the focused row");

    let seen = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            tab_stops(window, cx)
        })
        .expect("walk the tab order after the selection moves");
    assert_eq!(
        seen,
        std::collections::BTreeSet::from(["cue-2".to_owned()]),
        "选中第三条后只有它进 Tab 序：{seen:?}"
    );
}

#[gpui_kit::test]
fn subtitle_polish_tab_cycle(cx: &mut TestAppContext) {
    use gpui_kit::{Focusable as _, test::TestWindowExt as _};
    let (app, handle) = keyboard_editor(cx, "字段循环.srt");
    cx.update_window(handle, |_, w, cx| {
        w.double_click("cue-0", cx);
        w.render_frame(cx);
        let (_, start, end, text) = app.read(cx).subtitle_edit.clone().unwrap();
        let fields = [
            start.read(cx).focus_handle(cx),
            end.read(cx).focus_handle(cx),
            text.read(cx).focus_handle(cx),
        ];
        assert!(fields[2].is_focused(w));
        for (key, order) in [("tab", [0, 1, 2]), ("shift-tab", [1, 0, 2])] {
            for index in order {
                w.press(key, cx);
                w.render_frame(cx);
                assert!(fields[index].is_focused(w), "{key} 应聚焦字段 {index}");
            }
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_polish_edit_hint(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (_app, handle) = keyboard_editor(cx, "编辑提示.srt");
    for exit in ["enter", "escape"] {
        cx.update_window(handle, |_, w, cx| {
            assert!(w.try_find("subtitle-edit-hint").is_none());
            w.double_click("cue-0", cx);
            w.render_frame(cx);
            assert!(w.try_find("subtitle-edit-hint").is_some());
            w.press(exit, cx);
        })
        .unwrap();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("subtitle-edit-hint").is_none(), "{exit}");
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn subtitle_polish_row_backgrounds(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    cx.update(|cx| cx.set_reduce_motion(true));
    let (app, handle) = keyboard_editor(cx, "选中与播放.srt");
    cx.update_window(handle, |_, w, cx| {
        app.update(cx, |app, cx| {
            app.select_subtitle_cue(1, cx);
            app.subtitle_style.position_ms = 0;
        });
        w.render_frame(cx);
        let background = |w: &gpui_kit::Window, id: &'static str| {
            let bounds = w.find(id).bounds().scale(w.scale_factor());
            w.painted_quads()
                .into_iter()
                .find(|q| q.bounds == bounds)
                .unwrap()
                .background
                .as_solid()
                .unwrap()
        };
        let idle = background(w, "cue-0");
        let selected = background(w, "cue-1");
        assert_ne!(selected, idle, "选中行与普通行底色相同");
        app.update(cx, |app, cx| {
            app.subtitle_style.position_ms = 500;
            cx.notify();
        });
        w.render_frame(cx);
        let active = background(w, "cue-0");
        assert_ne!(active, idle);
        assert_ne!(active, selected);
        assert_eq!(background(w, "cue-1"), selected);
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_keyboard_edit_return(cx: &mut TestAppContext) {
    use gpui_kit::{Focusable as _, test::TestWindowExt as _};
    let (app, handle) = keyboard_editor(cx, "编辑焦点.srt");
    cx.update_window(handle, |_, window, cx| {
        window.click("cue-1", cx);
    })
    .unwrap();
    for (key, field, exit) in [
        ("enter", 0, "escape"),
        ("f2", 1, "escape"),
        ("enter", 2, "escape"),
        ("f2", 0, "enter"),
        ("enter", 1, "enter"),
        ("enter", 2, "enter"),
    ] {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).subtitle_editing_ix(), Some(1));
            let (_, start, end, text) = app.read(cx).subtitle_edit.clone().unwrap();
            if field == 0 {
                window.press("space", cx);
                assert!(!app.read(cx).style_state().playing);
                assert!(text.read(cx).value().contains(' '));
            } else {
                let input = if field == 1 { start } else { end };
                input.read(cx).focus_handle(cx).focus(window, cx);
            }
            window.press(exit, cx);
        })
        .unwrap();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(app.read(cx).subtitle_editing_ix(), None, "{field} {exit}");
            assert!(app.read(cx).subtitle_focus.is_focused(window));
            window.press("space", cx);
            assert!(app.read(cx).style_state().playing);
            window.press("space", cx);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn subtitle_keyboard_transport_and_canvas(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = keyboard_editor(cx, "播放焦点.srt");
    cx.update_window(handle, |_, window, cx| {
        window.click("se-play-toggle", cx);
        assert!(app.read(cx).style_state().playing);
        assert!(app.read(cx).subtitle_focus.is_focused(window));
        window.press("space", cx);
        assert!(!app.read(cx).style_state().playing);
        for id in [
            "se-preview-frame",
            "se-timeline",
            "se-block-0",
            "se-timeline-pan",
            "se-play-toggle",
        ] {
            window.render_frame(cx);
            window.double_click("cue-0", cx);
            window.render_frame(cx);
            let edit = app.read(cx).subtitle_edit.clone().unwrap();
            edit.3
                .update(cx, |input, cx| input.set_value(id, window, cx));
            window.click(id, cx);
            assert_eq!(app.read(cx).subtitle_editing_ix(), None, "{id}");
            assert_eq!(
                app.read(cx)
                    .subtitle_state()
                    .unwrap()
                    .doc
                    .get(0)
                    .unwrap()
                    .text,
                id
            );
            assert!(app.read(cx).subtitle_focus.is_focused(window), "{id}");
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_editor_imports_external_srt_vtt_and_ass(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    // (文件名, 合成文件内容, 期望的 (开始, 结束, 正文) 列表)
    // 三份的期望值互不相同：某格式加载失败时上一份文档必须露馅，不能冒充通过。
    let cases: [ImportCase; 3] = [
        (
            "导入.srt",
            "1\n00:00:01,000 --> 00:00:02,500\nSRT 第一句。\n\n2\n00:00:03,000 --> 00:00:04,250\nSRT 第二句。\n",
            [
                (1_000, 2_500, "SRT 第一句。"),
                (3_000, 4_250, "SRT 第二句。"),
            ],
        ),
        (
            "导入.vtt",
            "WEBVTT\n\n00:00:05.000 --> 00:00:06.500\nVTT 第一句。\n\n00:00:07.000 --> 00:00:08.250\nVTT 第二句。\n",
            [
                (5_000, 6_500, "VTT 第一句。"),
                (7_000, 8_250, "VTT 第二句。"),
            ],
        ),
        (
            "导入.ass",
            "[Script Info]\nTitle: synthetic\nScriptType: v4.00+\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,20,&Hffffff,&Hffffff,&H0,&H0,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:09.00,0:00:10.50,Default,,0,0,0,,ASS 第一句。\nDialogue: 0,0:00:11.00,0:00:12.25,Default,,0,0,0,,ASS 第二句。\n",
            [
                (9_000, 10_500, "ASS 第一句。"),
                (11_000, 12_250, "ASS 第二句。"),
            ],
        ),
    ];
    for (name, body, expected) in cases {
        let path = write_srt(&dir, name, body);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = Screen::SubtitleEdit;
                app.load_subtitle(SubtitleOpenRequest::External(path), cx);
            });
        });
        let (title, cues) = cx.update(|cx| {
            app.read(cx)
                .subtitle_state()
                .map(|state| {
                    (
                        state.title.clone(),
                        state
                            .doc
                            .cues()
                            .iter()
                            .map(|cue| (cue.start_ms, cue.end_ms, cue.text.clone()))
                            .collect::<Vec<_>>(),
                    )
                })
                .expect("external subtitle should load")
        });
        assert_eq!(title, name, "{name} 应 loaded 成当前文档而非上一份残留");
        assert_eq!(cues.len(), expected.len(), "{name} 条数");
        for (cue, want) in cues.iter().zip(expected.iter()) {
            assert_eq!(
                (cue.0, cue.1, cue.2.as_str()),
                (want.0, want.1, want.2),
                "{name} 起止时间与正文"
            );
        }
    }
}

#[gpui_kit::test]
fn subtitle_open_is_blocked_by_unsaved_edits(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let first = write_srt(&dir, "第一份.srt", "1\n00:00:00,000 --> 00:00:01,000\n一\n");
    let second = write_srt(&dir, "第二份.srt", "1\n00:00:00,000 --> 00:00:01,000\n二\n");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(first.clone()), cx);
            app.subtitle
                .as_mut()
                .expect("doc")
                .doc
                .set_text(0, "改过还没保存");
            assert!(app.subtitle_dirty());
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    // 有未保存修改时请求打开另一份：必须先弹确认，文档保持原样。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.request_open_subtitle(SubtitleOpenRequest::External(second.clone()), window, cx);
        });
        window.render_frame(cx);
        assert!(
            window.has_active_dialog(cx),
            "未保存时打开另一份字幕必须先确认"
        );
    })
    .expect("request open while dirty");
    assert_eq!(
        cx.update(|cx| {
            app.read(cx)
                .subtitle_state()
                .map(|state| state.title.clone())
        })
        .as_deref(),
        Some("第一份.srt"),
        "确认前不该换文档"
    );

    // 确认放弃后才切换。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.apply_confirm(
                window,
                cx,
                crate::app::confirm::ConfirmKind::DiscardSubtitle {
                    open: SubtitleOpenRequest::External(second.clone()),
                },
            );
        });
        window.render_frame(cx);
    })
    .expect("confirm discard and open");
    assert_eq!(
        cx.update(|cx| {
            app.read(cx)
                .subtitle_state()
                .map(|state| state.title.clone())
        })
        .as_deref(),
        Some("第二份.srt"),
        "确认后应打开第二份"
    );
    assert!(
        !cx.update(|cx| app.read(cx).subtitle_dirty()),
        "新打开的文档应是干净的"
    );
}

#[gpui_kit::test]
fn paired_add_stays_on_match_page_and_pages_show_disjoint_tasks(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let paired_media = dir.join("paired.wav");
    let paired_script = dir.join("paired.txt");
    let solo_media = dir.join("solo.wav");
    std::fs::write(&paired_media, b"stub").ok();
    std::fs::write(&paired_script, "第一句台词\n第二句台词\n").ok();
    std::fs::write(&solo_media, b"stub").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Queue;
            app.add_paths(vec![solo_media], cx);
            app.screen = Screen::Transcript;
            app.add_paths(vec![paired_media, paired_script], cx);
        });
    });
    let (matched_id, solo_id) = cx.update(|cx| {
        let app = app.read(cx);
        let matched = app
            .tasks()
            .iter()
            .find(|task| task.name == "paired.wav")
            .expect("paired task")
            .id
            .clone();
        let solo = app
            .tasks()
            .iter()
            .find(|task| task.name == "solo.wav")
            .expect("solo task")
            .id
            .clone();
        (matched, solo)
    });
    assert_eq!(
        cx.update(|cx| app.read(cx).screen),
        Screen::Transcript,
        "同名成对加入应留在文稿匹配页"
    );
    assert_eq!(
        cx.update(|cx| app.read(cx).match_selected_id().map(str::to_owned)),
        Some(matched_id.clone()),
        "匹配页选中应停在刚配对的任务上"
    );

    let matched_match_row: &'static str =
        Box::leak(format!("match-row-{matched_id}").into_boxed_str());
    let solo_match_row: &'static str = Box::leak(format!("match-row-{solo_id}").into_boxed_str());
    let solo_queue_row: &'static str = Box::leak(format!("row-{solo_id}").into_boxed_str());
    let matched_queue_row: &'static str = Box::leak(format!("row-{matched_id}").into_boxed_str());
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
        window.render_frame(cx);
        assert!(
            window.try_find(matched_match_row).is_some(),
            "匹配页左侧应有配对任务行"
        );
        assert!(
            window.try_find(solo_match_row).is_none(),
            "自动页任务不该出现在匹配页列表"
        );
        assert!(
            window.try_find("transcript-editor-wrap").is_some(),
            "右侧应是配对任务的原稿编辑行"
        );
    })
    .expect("render match page");

    cx.update(|cx| {
        app.update(cx, |app, _cx| {
            app.screen = Screen::Queue;
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(solo_queue_row).is_some(),
            "自动页应有自动任务行"
        );
        assert!(
            window.try_find(matched_queue_row).is_none(),
            "已挂文稿的任务不该出现在自动页列表"
        );
    })
    .expect("render auto page");
}

#[gpui_kit::test]
fn subtitle_picked_while_dirty_waits_for_confirm(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let first = write_srt(&dir, "第一份.srt", "1\n00:00:00,000 --> 00:00:01,000\n一\n");
    let second = write_srt(&dir, "第二份.srt", "1\n00:00:00,000 --> 00:00:01,000\n二\n");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(first.clone()), cx);
            app.subtitle
                .as_mut()
                .expect("doc")
                .doc
                .set_text(0, "改过还没保存");
            assert!(app.subtitle_dirty());
            // 实际文件选择回调到达时也必须先问过未保存修改，不能径直换文档。
            app.subtitle_picked(Some(second.clone()), cx);
        });
    });
    assert_eq!(
        cx.update(|cx| {
            app.read(cx)
                .subtitle_state()
                .map(|state| state.title.clone())
        })
        .as_deref(),
        Some("第一份.srt"),
        "有未保存修改时文件选择回调不该径直换文档"
    );
    // 请求被暂存：泵循环拿到窗口后会经 request_open_subtitle 弹放弃确认。
    assert_eq!(
        cx.update(|cx| app.read(cx).subtitle_pending_open.clone()),
        Some(SubtitleOpenRequest::External(second.clone())),
        "脏文档时拾取请求应暂存待确认，而不是径直加载"
    );
}

#[gpui_kit::test]
fn subtitle_uncommitted_input_counts_dirty_and_blocks_open(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let first = write_srt(
        &dir,
        "第一份.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n一\n\n2\n00:00:02,000 --> 00:00:03,000\n二\n",
    );
    let second = write_srt(&dir, "第二份.srt", "1\n00:00:00,000 --> 00:00:01,000\n二\n");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(first.clone()), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| window.double_click("cue-0", cx))
        .expect("click first cue");
    cx.run_until_parked();
    // 只改输入框、还没回车：活动编辑输入须计入未保存，关闭与打开都要拦。
    // 逐字按键走真实输入路径（set_value 不发 Change 事件，不足以模拟打字）。
    cx.update_window(handle, |_, window, cx| {
        for key in ["x", "y"] {
            window.press(key, cx);
        }
    })
    .expect("type without enter");
    cx.run_until_parked();
    let (dirty, unsaved, guard) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_dirty(),
            app.has_unsaved(),
            app.close_guard().is_some(),
        )
    });
    assert!(dirty, "未回车的输入应计入 dirty");
    assert!(unsaved, "未回车的输入应计入 has_unsaved");
    assert!(guard, "只有未回车输入未保存时关闭也应受保护");
    // 请求打开另一份：先提交校验，合法则进入放弃确认，确认前不换文档。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.request_open_subtitle(SubtitleOpenRequest::External(second.clone()), window, cx);
        });
        window.render_frame(cx);
        assert!(
            window.has_active_dialog(cx),
            "未回车输入合法时应先弹放弃确认"
        );
    })
    .expect("request open with uncommitted edit");
    assert_eq!(
        cx.update(|cx| {
            app.read(cx)
                .subtitle_state()
                .map(|state| state.title.clone())
        })
        .as_deref(),
        Some("第一份.srt"),
        "确认前不该换文档"
    );
}

#[gpui_kit::test]
fn subtitle_multiline_text_survives_time_only_edit_and_shift_enter(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "多行.srt",
        "1\n00:00:00,000 --> 00:00:02,000\n第一行\n第二行\n\n2\n00:00:03,000 --> 00:00:04,000\n另一条\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt.clone()), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| window.double_click("cue-0", cx))
        .expect("click first cue");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let edit = app.read(cx).subtitle_edit.clone().expect("editing");
        assert_eq!(
            edit.3.read(cx).value().to_string(),
            "第一行\n第二行",
            "多行正文进编辑框应原样保留，不该被压成空格"
        );
        assert!(
            edit.3.read(cx).is_multi_line(),
            "正文输入应支持多行（Shift+Enter 换行）"
        );
        // 只调开始时间：提交不该顺带改正文。
        edit.1
            .update(cx, |input, cx| input.set_value("00:00:00,500", window, cx));
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .expect("commit time-only edit");
    cx.run_until_parked();
    let (text, start_ms) = cx.update(|cx| {
        let cue = app
            .read(cx)
            .subtitle_state()
            .and_then(|state| state.doc.get(0).cloned())
            .expect("cue");
        (cue.text, cue.start_ms)
    });
    assert_eq!(text, "第一行\n第二行", "只调时间不该改正文");
    assert_eq!(start_ms, 500, "开始时间应已更新");
    // Shift+Enter 在正文里换行而不是提交。
    cx.update_window(handle, |_, window, cx| window.double_click("cue-0", cx))
        .expect("re-enter edit");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.press("shift-enter", cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).subtitle_editing_ix(),
            Some(0),
            "Shift+Enter 应换行而非提交"
        );
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .expect("shift-enter then commit");
    cx.run_until_parked();
    let text = cx.update(|cx| {
        app.read(cx)
            .subtitle_state()
            .and_then(|state| state.doc.get(0).map(|cue| cue.text.clone()))
            .expect("cue")
    });
    assert!(text.contains('\n'), "提交后应保留换行: {text:?}");
}

#[gpui_kit::test]
fn subtitle_invalid_edit_survives_delete_and_undo(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "坏时间.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n一\n\n2\n00:00:02,000 --> 00:00:03,000\n二\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt.clone()), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| window.double_click("cue-0", cx))
        .expect("click first cue");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let edit = app.read(cx).subtitle_edit.clone().expect("editing");
        edit.1
            .update(cx, |input, cx| input.set_value("坏时间", window, cx));
        edit.3
            .update(cx, |input, cx| input.set_value("新字", window, cx));
        window.render_frame(cx);
    })
    .expect("type invalid time");
    cx.run_until_parked();
    // 校验失败时删除/撤销必须保留正在编辑的输入，不能静默丢弃。
    cx.update(|cx| {
        app.update(cx, |app, cx| app.subtitle_delete_cue(cx));
    });
    let (editing, len, start_value) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_editing_ix(),
            app.subtitle_state().map(|state| state.doc.len()),
            app.subtitle_edit
                .as_ref()
                .map(|edit| edit.1.read(cx).value().to_string()),
        )
    });
    assert_eq!(editing, Some(0), "校验失败时删除不该吞掉编辑输入");
    assert_eq!(len, Some(2), "校验失败时不该删除条目");
    assert_eq!(
        start_value.as_deref(),
        Some("坏时间"),
        "校验失败时输入应原样保留"
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| app.subtitle_undo(cx));
    });
    assert_eq!(
        cx.update(|cx| app.read(cx).subtitle_editing_ix()),
        Some(0),
        "校验失败时撤销不该吞掉编辑输入"
    );
}

#[gpui_kit::test]
fn subtitle_and_style_edits_update_live_overlay_without_restarting_video_decode(
    cx: &mut TestAppContext,
) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "结构.srt",
        "1\n00:00:00,000 --> 00:00:02,000\n第一句很长很长\n\n2\n00:00:03,000 --> 00:00:04,000\n第二句\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt.clone()), cx);
        });
    });
    use crate::app::subtitle_style::{CapsState, LinkedVideo};
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::subtitle::{
        burn::BurnCaps,
        styled::{AssAlignment, PRESETS},
        video_stream::RawVideoFrame,
    };
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        let before = app.update(cx, |app, _| {
            let state = &mut app.subtitle_style;
            state.video = Some(LinkedVideo {
                path: dir.join("preview.mp4"),
                dimensions: Some((16, 9)),
                duration_sec: Some(6.),
                fps: Some(24.),
            });
            state.caps = CapsState::Ready(BurnCaps {
                has_video_frame: true,
                ..BurnCaps::NONE
            });
            state.frame_image =
                crate::app::subtitle_player::raw_frame_to_render_image(RawVideoFrame {
                    width: 16,
                    height: 9,
                    pts_ms: 0,
                    bgra: vec![255; 16 * 9 * 4],
                });
            state.preview_frame_gen()
        });
        let id = "se-subtitle-overlay-text";
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("se-subtitle-overlay").is_some());
        assert!(window.try_find("se-preview-plain-note").is_none());
        assert_eq!(window.find(id).label(), Some("第一句很长很长"));
        app.update(cx, |app, cx| app.subtitle_split_cue(cx));
        window.render_frame(cx);
        let split = window.find(id).label().unwrap().to_owned();
        assert!(!split.is_empty() && split.len() < "第一句很长很长".len());
        app.update(cx, |app, cx| app.subtitle_merge_cue(cx));
        window.render_frame(cx);
        assert_eq!(window.find(id).label(), Some("第一句很长很长"));
        app.update(cx, |app, cx| {
            app.subtitle_add_cue(window, cx);
            assert_eq!(app.subtitle_state().unwrap().doc.len(), 3);
            app.apply_style_preset(PRESETS[1].id, window, cx);
            app.set_style_alignment(AssAlignment::BottomCenter, cx);
        });
        window.render_frame(cx);
        let bottom = window.find(id).bounds().origin.y;
        app.update(cx, |app, cx| {
            app.set_style_alignment(AssAlignment::TopCenter, cx)
        });
        window.render_frame(cx);
        let top = window.find(id).bounds().origin.y;
        assert!(
            top + gpui_kit::px(40.) < bottom,
            "top={top:?}, bottom={bottom:?}"
        );
        assert_eq!(
            app.read(cx).style_state().preview_frame_gen(),
            before,
            "编辑重启了解码"
        );
        app.update(cx, |app, cx| app.seek_to_ms(5000, window, cx));
        window.render_frame(cx);
        assert!(app.read(cx).style_state().preview_frame_gen() > before);
        assert!(window.try_find(id).is_none());
    })
    .expect("预览叠层");
}

#[gpui_kit::test]
fn subtitle_save_shortcut_without_source_routes_to_save_as(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            view.push_entry(
                history_entry_with_srt(&dir, "ep1", "第一集", "第一集台词"),
                cx,
            );
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::HistoryDone("ep1".into()), cx);
            // 历史来源无回写文件：Ctrl+S 不能只报「没来源」，须走另存为。
            app.subtitle
                .as_mut()
                .expect("doc")
                .doc
                .set_text(0, "改过还没保存");
            assert!(app.subtitle_state().expect("doc").source_path.is_none());
            app.save_shortcut(cx);
        });
    });
    cx.run_until_parked();
    let (picker_name, source) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_picker_name.clone(),
            app.subtitle_state()
                .and_then(|state| state.source_path.clone()),
        )
    });
    assert_eq!(
        picker_name.as_deref(),
        Some("第一集.srt"),
        "无来源字幕 Ctrl+S 应走另存为并以标题派生默认名"
    );
    assert_eq!(source, None, "另存未完成（测试中取消）时来源不应被伪造");
}

// ---- 样式生命周期回归（尾部追加，不动上文既有用例） ----

fn style_lifecycle_style() -> oneasr_core::subtitle::styled::AssStyle {
    use oneasr_core::subtitle::styled::AssStyle;
    AssStyle {
        font_size: 88.0,
        bold: true,
        ..AssStyle::default()
    }
    .clamped()
}

fn style_lifecycle_load(
    app: &gpui_kit::Entity<crate::app::OneAsrApp>,
    cx: &mut TestAppContext,
    path: std::path::PathBuf,
) {
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(path), cx);
        });
    });
}

#[gpui_kit::test]
fn style_lifecycle_ass_import_restores_marker_and_protects_original(cx: &mut TestAppContext) {
    use oneasr_core::subtitle::styled::{AssStyle, render_styled_ass};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let custom = style_lifecycle_style();
    // 无标记的外部 ASS：不从 Style 行猜样式，文档样式应是默认，且原件不可回写。
    let plain_ass = write_srt(
        &dir,
        "外部原件.ass",
        "[Script Info]\nTitle: other\n\n[V4+ Styles]\nStyle: Default,Arial,72,&H00FFFFFF,&H00FFFFFF,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,4,2,9,10,10,20,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,外部行\n",
    );
    style_lifecycle_load(&app, cx, plain_ass.clone());
    let (style, source) = cx.update(|cx| {
        let app = app.read(cx);
        let state = app.subtitle_state().expect("doc");
        (state.doc.style().clone(), state.source_path.clone())
    });
    assert_eq!(
        style,
        AssStyle::default(),
        "外部 ASS 无本应用标记不应猜样式"
    );
    assert_eq!(source, None, "外部 ASS 原件仍不可原地回写");

    // 本应用渲染的 ASS（带 OneAsrStyle 注释）：载入应恢复完整样式并同步镜像。
    let body = render_styled_ass(
        &[oneasr_core::Cue {
            index: 1,
            start_ms: 0,
            end_ms: 1_000,
            text: "样式行".into(),
        }],
        &custom,
    );
    assert!(
        body.contains("; OneAsrStyle:"),
        "前提：渲染应带专有标记: {body}"
    );
    let stamped = write_srt(&dir, "本应用样式.ass", &body);
    style_lifecycle_load(&app, cx, stamped);
    let (doc_style, mirror, source, dirty) = cx.update(|cx| {
        let app = app.read(cx);
        let state = app.subtitle_state().expect("doc");
        (
            state.doc.style().clone(),
            app.subtitle_style.style.clone(),
            state.source_path.clone(),
            app.subtitle_dirty(),
        )
    });
    assert_eq!(doc_style, custom, "ASS 专有元数据应恢复为文档样式");
    assert_eq!(mirror, custom, "载入成功后镜像应同步到新文档样式");
    assert_eq!(source, None, "恢复样式不等于可覆写外部 ASS 原件");
    assert!(!dirty, "刚载入的文档应干净（样式是基线的一部分）");
}

#[gpui_kit::test]
fn style_lifecycle_second_load_syncs_mirror(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let custom = style_lifecycle_style();
    let first = write_srt(
        &dir,
        "第一份样式.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n一\n",
    );
    let second = write_srt(
        &dir,
        "第二份样式.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n二\n",
    );
    style_lifecycle_load(&app, cx, first);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.subtitle
                .as_mut()
                .expect("doc")
                .doc
                .set_style(custom.clone());
            app.sync_style_from_doc(cx);
        });
    });
    assert_eq!(
        cx.update(|cx| app.read(cx).subtitle_style.style.clone()),
        custom,
        "前提：镜像已跟到第一份文档的样式"
    );
    // 换文档（直接载入走成功路径）：镜像必须跟到新文档，而不是残留旧样式。
    style_lifecycle_load(&app, cx, second);
    let (doc_style, mirror) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().expect("doc").doc.style().clone(),
            app.subtitle_style.style.clone(),
        )
    });
    assert_eq!(mirror, doc_style, "换文档后镜像应同步到新文档样式");
    assert_eq!(
        doc_style,
        oneasr_core::subtitle::styled::AssStyle::default(),
        "普通 SRT 新文档应是默认样式"
    );
}

#[gpui_kit::test]
fn style_lifecycle_undo_redo_sync_mirror_and_dirty(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let custom = style_lifecycle_style();
    let srt = write_srt(
        &dir,
        "撤销样式.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n一\n",
    );
    style_lifecycle_load(&app, cx, srt);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.subtitle
                .as_mut()
                .expect("doc")
                .doc
                .set_style(custom.clone());
            app.sync_style_from_doc(cx);
        });
    });
    let (dirty, unsaved, guard) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_dirty(),
            app.has_unsaved(),
            app.close_guard().is_some(),
        )
    });
    assert!(
        dirty && unsaved && guard,
        "仅样式变更应计入未保存并受关闭保护"
    );

    cx.update(|cx| app.update(cx, |app, cx| app.subtitle_undo(cx)));
    let (after_undo, mirror_undo, dirty_undo) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().expect("doc").doc.style().clone(),
            app.subtitle_style.style.clone(),
            app.subtitle_dirty(),
        )
    });
    assert_eq!(
        after_undo,
        oneasr_core::subtitle::styled::AssStyle::default(),
        "撤销应回退文档样式"
    );
    assert_eq!(mirror_undo, after_undo, "撤销后镜像应同步回文档样式");
    assert!(!dirty_undo, "撤销回基线后应干净");

    cx.update(|cx| app.update(cx, |app, cx| app.subtitle_redo(cx)));
    let (after_redo, mirror_redo, style_dirty) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().expect("doc").doc.style().clone(),
            app.subtitle_style.style.clone(),
            app.subtitle_state().expect("doc").doc.style_dirty(),
        )
    });
    assert_eq!(after_redo, custom, "重做应恢复文档样式");
    assert_eq!(mirror_redo, after_redo, "重做后镜像应同步到文档样式");
    assert!(style_dirty, "重做后样式应重新计为未保存");
}

#[gpui_kit::test]
fn style_lifecycle_save_now_refuses_to_drop_style_on_srt(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt_body = "1\n00:00:00,000 --> 00:00:01,000\n普通行\n";
    let srt = write_srt(&dir, "可回写.srt", srt_body);
    style_lifecycle_load(&app, cx, srt.clone());
    assert_eq!(
        cx.update(|cx| app
            .read(cx)
            .subtitle_state()
            .expect("doc")
            .source_path
            .clone()),
        Some(srt.clone()),
        "前提：规范 SRT 可原地回写"
    );
    let result = cx.update(|cx| {
        app.update(cx, |app, _cx| {
            app.subtitle
                .as_mut()
                .expect("doc")
                .doc
                .set_style(style_lifecycle_style());
            app.save_subtitle_now()
        })
    });
    let err = result.expect_err("样式未存时原地保存不得静默成功");
    assert!(err.contains("ASS"), "错误应提示另存 ASS: {err}");
    assert_eq!(
        std::fs::read_to_string(&srt).expect("read back"),
        srt_body,
        "拒绝时不得把样式悄悄丢在 SRT 里"
    );
    let (style_dirty, dirty) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().expect("doc").doc.style_dirty(),
            app.subtitle_dirty(),
        )
    });
    assert!(style_dirty && dirty, "拒绝保存后样式脏必须保留");
    // 退出保存（无自动另存路由）同样须失败停留，不能假装已保存后退出。
    let quit_result = cx.update(|cx| app.update(cx, |app, cx| app.save_all_dirty(cx)));
    assert!(
        quit_result.is_err(),
        "退出保存无 ASS 来源时应失败并保持打开"
    );
    assert!(
        cx.update(|cx| app
            .read(cx)
            .subtitle_state()
            .expect("doc")
            .doc
            .style_dirty()),
        "退出保存失败后样式仍应为未保存"
    );
}

#[gpui_kit::test]
fn style_lifecycle_save_as_non_ass_keeps_style_dirty(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "另存源.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n普通行\n",
    );
    style_lifecycle_load(&app, cx, srt);
    let target = dir.join("另存为行.srt");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.subtitle
                .as_mut()
                .expect("doc")
                .doc
                .set_style(style_lifecycle_style());
            app.subtitle_save_as_picked(Some(target.clone()), cx);
        })
    });
    cx.run_until_parked();
    assert!(target.is_file(), "非 ASS 另存文件应写出");
    let (style_dirty, dirty, source_format) = cx.update(|cx| {
        let app = app.read(cx);
        let state = app.subtitle_state().expect("doc");
        (
            state.doc.style_dirty(),
            app.subtitle_dirty(),
            state.source_format,
        )
    });
    assert!(style_dirty, "另存非 ASS 后样式维度仍应未保存");
    assert!(dirty, "另存非 ASS 后文档整体仍未保存（只欠样式）");
    assert_eq!(
        source_format,
        oneasr_core::subtitle::finished::FinishedFormat::Srt,
        "另存目标格式应记为 SRT"
    );
    let notice = cx
        .update(|cx| app.read(cx).notice.clone())
        .expect("应有提示");
    assert_eq!(
        notice.kind,
        crate::app::NoticeKind::Warn,
        "非 ASS 另存应明确警告样式未存"
    );
    assert!(
        notice.text.contains("ASS"),
        "警告应提示样式需另存 ASS: {}",
        notice.text
    );
}

#[gpui_kit::test]
fn style_lifecycle_save_as_ass_no_extension_and_overwrite(cx: &mut TestAppContext) {
    use oneasr_core::subtitle::styled::parse_oneasr_style;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let custom = style_lifecycle_style();
    let srt = write_srt(
        &dir,
        "样式另存源.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n普通行\n",
    );
    style_lifecycle_load(&app, cx, srt);
    // 无扩展名 + 样式未存：应默认落 ASS（才装得下样式），并标记全保存。
    let no_ext = dir.join("样式版");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.subtitle
                .as_mut()
                .expect("doc")
                .doc
                .set_style(custom.clone());
            app.subtitle_save_as_picked(Some(no_ext.clone()), cx);
        })
    });
    cx.run_until_parked();
    let ass_path = dir.join("样式版.ass");
    assert!(ass_path.is_file(), "无扩展名且样式未存时应默认另存为 ASS");
    let written = std::fs::read_to_string(&ass_path).expect("read ass");
    assert_eq!(
        parse_oneasr_style(&written),
        Some(custom.clone()),
        "ASS 应写回完整样式元数据"
    );
    let (dirty, source, format) = cx.update(|cx| {
        let app = app.read(cx);
        let state = app.subtitle_state().expect("doc");
        (
            app.subtitle_dirty(),
            state.source_path.clone(),
            state.source_format,
        )
    });
    assert!(!dirty, "ASS 另存成功才应标记全保存");
    assert_eq!(source, Some(ass_path.clone()));
    assert_eq!(format, oneasr_core::subtitle::finished::FinishedFormat::Ass);
    // 此后它就是可覆盖 ASS：再改样式可原地保存并清脏。
    let mut next = custom.clone();
    next.font_size = 99.0;
    let result = cx.update(|cx| {
        app.update(cx, |app, _cx| {
            app.subtitle
                .as_mut()
                .expect("doc")
                .doc
                .set_style(next.clone());
            app.save_subtitle_now()
        })
    });
    assert!(result.is_ok(), "可覆盖 ASS 原地保存应成功: {result:?}");
    let rewritten = std::fs::read_to_string(&ass_path).expect("read ass again");
    assert_eq!(parse_oneasr_style(&rewritten), Some(next.clamped()));
    assert!(
        !cx.update(|cx| app.read(cx).subtitle_dirty()),
        "ASS 原地保存后应干净"
    );
}

#[gpui_kit::test]
fn style_lifecycle_ctrl_s_with_style_routes_to_ass_save_as(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            view.push_entry(
                history_entry_with_srt(&dir, "ep1", "第一集", "第一集台词"),
                cx,
            );
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::HistoryDone("ep1".into()), cx);
            assert!(app.subtitle_state().expect("doc").source_path.is_none());
            app.subtitle
                .as_mut()
                .expect("doc")
                .doc
                .set_style(style_lifecycle_style());
            app.save_shortcut(cx);
        });
    });
    cx.run_until_parked();
    let picker_name = cx.update(|cx| app.read(cx).subtitle_picker_name.clone());
    assert_eq!(
        picker_name.as_deref(),
        Some("第一集.ass"),
        "Ctrl+S 时样式未存应走另存 ASS 并给 .ass 默认名"
    );
}

#[gpui_kit::test]
fn style_lifecycle_export_does_not_change_doc_state(cx: &mut TestAppContext) {
    use oneasr_core::subtitle::styled::parse_oneasr_style;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let custom = style_lifecycle_style();
    let srt = write_srt(
        &dir,
        "导出源.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n普通行\n",
    );
    style_lifecycle_load(&app, cx, srt.clone());
    let out = dir.join("导出.ass");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().expect("doc");
            state.doc.set_text(0, "改过未存");
            state.doc.set_style(custom.clone());
            app.subtitle_export_picked(
                Some(out.clone()),
                oneasr_core::subtitle::finished::FinishedFormat::Ass,
                false,
                cx,
            );
        })
    });
    cx.run_until_parked();
    let written = std::fs::read_to_string(&out).expect("exported ass");
    assert_eq!(
        parse_oneasr_style(&written),
        Some(custom.clone()),
        "导出应使用文档样式（不是未同步的镜像）"
    );
    let (dirty, style_dirty, source, format) = cx.update(|cx| {
        let app = app.read(cx);
        let state = app.subtitle_state().expect("doc");
        (
            app.subtitle_dirty(),
            state.doc.style_dirty(),
            state.source_path.clone(),
            state.source_format,
        )
    });
    assert!(dirty && style_dirty, "导出不应清掉当前文档的未保存状态");
    assert_eq!(source, Some(srt), "导出不应改变当前文档来源");
    assert_eq!(format, oneasr_core::subtitle::finished::FinishedFormat::Srt);
}

#[gpui_kit::test]
fn subtitle_save_shortcut_with_style_dirty_srt_routes_to_save_as_ass(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "样式字幕.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n一\n",
    );
    let original = std::fs::read_to_string(&srt).expect("srt");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt.clone()), cx);
            // 只改样式（条目不动）：已关联 SRT 时样式原地保存会丢，须走另存 ASS。
            let mut style = app.subtitle_state().expect("doc").doc.style().clone();
            style.font_size = 72.0;
            app.subtitle.as_mut().expect("doc").doc.set_style(style);
            let state = app.subtitle_state().expect("doc");
            assert!(state.doc.style_dirty(), "样式应未保存");
            assert!(state.source_path.is_some(), "应已关联原 SRT");
            app.save_shortcut(cx);
        });
    });
    cx.run_until_parked();
    let picker_name = cx.update(|cx| app.read(cx).subtitle_picker_name.clone());
    assert_eq!(
        picker_name.as_deref(),
        Some("样式字幕.ass"),
        "Ctrl+S 与工具栏保存应同口径：样式未存的 SRT 直接建议另存 ASS"
    );
    assert_eq!(
        std::fs::read_to_string(&srt).expect("srt"),
        original,
        "另存完成前不该覆写原 SRT"
    );
    // 退出保存仍受保护：样式存不下时不谎称已保存、不动原件。
    let res = cx.update(|cx| app.update(cx, |app, cx| app.save_all_dirty(cx)));
    assert!(res.is_err(), "退出路径样式存不下时不应放行: {res:?}");
    assert_eq!(std::fs::read_to_string(&srt).expect("srt"), original);
}

fn subtitle_element_label(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
    id: &str,
) -> Option<String> {
    use gpui_kit::test::TestWindowExt as _;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window
            .try_find(gpui_kit::ElementId::Name(id.to_owned().into()))
            .and_then(|snapshot| snapshot.label().map(str::to_owned))
    })
    .expect("render subtitle editor")
}

#[gpui_kit::test]
fn subtitle_editor_english_srt_shows_word_header_per_cue_words_and_total(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "english-units.srt",
        "\
1
00:00:00,000 --> 00:00:02,000
Everybody has problems, even you.

2
00:00:02,000 --> 00:00:04,000
But you have nice ocean and don't feel now.

3
00:00:04,000 --> 00:00:06,000
But you will feel it in the future.
God bless.
",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let lang = oneasr_core::i18n::ui_lang();

    assert_eq!(
        subtitle_element_label(cx, handle, "subtitle-col-units").as_deref(),
        Some(t(L::TR_COL_WORDS)),
        "英文字幕右列表头应显示词数/Words"
    );
    for (ix, want) in [(0, "5"), (1, "9"), (2, "10")] {
        let cell = format!("cue-units-{ix}");
        assert_eq!(
            subtitle_element_label(cx, handle, &cell).as_deref(),
            Some(want),
            "第 {} 条应按词计为 {want}",
            ix + 1
        );
    }
    let want_summary = crate::i18n::se_cue_summary_in(lang, 3, 24, false);
    let meta = subtitle_element_label(cx, handle, "subtitle-doc-meta").expect("toolbar doc meta");
    assert!(
        meta.contains(&want_summary),
        "工具栏摘要应含 {want_summary:?}，实际 {meta:?}"
    );
    let col_w = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            f32::from(window.find("subtitle-col-units").bounds().size.width)
        })
        .expect("measure unit col");
    assert!(
        col_w >= 44.0,
        "计数列宽应足以容纳英文 Words/Chars 表头（实际 {col_w}px）"
    );
}

#[gpui_kit::test]
fn subtitle_editor_chinese_srt_shows_char_header_and_units(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "chinese-units.srt",
        "\
1
00:00:00,000 --> 00:00:02,000
你好世界，这是一个测试。

2
00:00:02,000 --> 00:00:04,000
第二行继续补充测试内容呀。
",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let lang = oneasr_core::i18n::ui_lang();

    assert_eq!(
        subtitle_element_label(cx, handle, "subtitle-col-units").as_deref(),
        Some(t(L::TR_COL_CHARS)),
        "中文字幕右列表头应显示字数/Chars"
    );
    assert_eq!(
        subtitle_element_label(cx, handle, "cue-units-0").as_deref(),
        Some("10"),
        "中文条目标点不计，与文稿匹配页同口径"
    );
    assert_eq!(
        subtitle_element_label(cx, handle, "cue-units-1").as_deref(),
        Some("12")
    );
    let want_summary = crate::i18n::se_cue_summary_in(lang, 2, 22, true);
    let meta = subtitle_element_label(cx, handle, "subtitle-doc-meta").expect("toolbar doc meta");
    assert!(
        meta.contains(&want_summary),
        "工具栏摘要应含 {want_summary:?}，实际 {meta:?}"
    );
}

#[gpui_kit::test]
fn subtitle_editor_edit_and_undo_flip_unit_display_between_chars_and_words(
    cx: &mut TestAppContext,
) {
    use crate::i18n::{L, t};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "flip-units.srt",
        "1\n00:00:00,000 --> 00:00:02,000\n你好世界\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let lang = oneasr_core::i18n::ui_lang();

    assert_eq!(
        subtitle_element_label(cx, handle, "subtitle-col-units").as_deref(),
        Some(t(L::TR_COL_CHARS))
    );
    assert_eq!(
        subtitle_element_label(cx, handle, "cue-units-0").as_deref(),
        Some("4")
    );

    // 进编辑态改写为英文并回车提交：表头翻成词数，条目计数与工具栏汇总同步按词计。
    cx.update_window(handle, |_, window, cx| window.double_click("cue-0", cx))
        .expect("enter edit");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let edit = app.read(cx).subtitle_edit.clone().expect("editing");
        edit.3.update(cx, |input, cx| {
            input.set_value("Hello world today.", window, cx)
        });
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .expect("commit english text");
    cx.run_until_parked();

    assert_eq!(
        subtitle_element_label(cx, handle, "subtitle-col-units").as_deref(),
        Some(t(L::TR_COL_WORDS)),
        "改为英文后表头应切换为词数/Words"
    );
    assert_eq!(
        subtitle_element_label(cx, handle, "cue-units-0").as_deref(),
        Some("3")
    );
    let en_summary = crate::i18n::se_cue_summary_in(lang, 1, 3, false);
    assert!(
        subtitle_element_label(cx, handle, "subtitle-doc-meta")
            .expect("meta")
            .contains(&en_summary),
        "改写为英文后工具栏应按词汇总"
    );

    // 撤销后恢复中文：表头切回字数，条目计数与工具栏汇总还原。
    cx.update_window(handle, |_, window, cx| window.click("se-undo", cx))
        .expect("undo edit");
    cx.run_until_parked();

    assert_eq!(
        subtitle_element_label(cx, handle, "subtitle-col-units").as_deref(),
        Some(t(L::TR_COL_CHARS)),
        "撤销回中文后表头应切回字数/Chars"
    );
    assert_eq!(
        subtitle_element_label(cx, handle, "cue-units-0").as_deref(),
        Some("4")
    );
    let zh_summary = crate::i18n::se_cue_summary_in(lang, 1, 4, true);
    assert!(
        subtitle_element_label(cx, handle, "subtitle-doc-meta")
            .expect("meta")
            .contains(&zh_summary),
        "撤销回中文后工具栏应按字汇总"
    );
}

#[gpui_kit::test]
fn timeline_pan_and_follow_toggle_cull_offscreen_cues(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "视口裁剪.srt",
        "1\n00:00:00,000 --> 00:00:00,900\n首条\n\n\
         2\n00:00:01,000 --> 00:00:01,800\n第二条\n\n\
         3\n00:00:01,900 --> 00:00:02,700\n第三条\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            // 无媒体时把时长钉到 3s，便于精确控制可见窗口。
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: None,
                fps: None,
                duration_sec: Some(3.),
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-playhead").is_some());
        assert!(window.try_find("se-block-0").is_some());
        assert!(window.try_find("se-timeline-pan").is_some());
    })
    .expect("render initial timeline");

    // 放大到 750ms 后把视口平移到末尾：播放头为 0，首条在 100~900ms，都应移出 DOM。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.timeline_zoom_step(true, cx);
            app.timeline_zoom_step(true, cx);
            app.timeline_pan_by_ms(3_000, cx);
            assert_eq!(
                app.style_state()
                    .timeline
                    .resolved_span(app.transport_duration())
                    .from,
                2_250
            );
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-block-0").is_none(), "首条应被裁剪");
        assert!(window.try_find("se-block-1").is_none(), "第二条应被裁剪");
        assert!(window.try_find("se-block-2").is_some(), "第三条应可见");
        assert!(
            window.try_find("se-playhead").is_none(),
            "播放头在视口外不应渲染"
        );
    })
    .expect("render panned timeline");

    // 关闭再打开跟随：重新打开时应立即把播放头摆回中央，两条元素都回来。
    cx.update_window(handle, |_, window, cx| {
        assert!(window.find("se-follow").label().is_some());
        window.click("se-follow", cx);
        window.click("se-follow", cx);
    })
    .expect("toggle follow off then on");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("se-block-0").is_some(),
            "回中后首条应重新挂载"
        );
        assert!(
            window.try_find("se-playhead").is_some(),
            "回中后播放头应回来"
        );
    })
    .expect("render recentered timeline");
    assert!(cx.update(|cx| app.read(cx).style_state().timeline.follow_playhead));
}

#[gpui_kit::test]
fn wheel_zoom_is_anchored_and_does_not_move_playhead(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{InputEvent as _, Modifiers, ScrollDelta, point, px};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "滚轮缩放.srt",
        "1\n00:00:00,100 --> 00:00:00,900\n首条\n\n\
         2\n00:00:01,000 --> 00:00:01,800\n第二条\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: None,
                fps: None,
                duration_sec: Some(12.),
            });
            app.subtitle_style.position_ms = 4_000;
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let before = app.read(cx).style_state().timeline.resolved_span(12_000);
        assert_eq!(before.from, 0);
        assert_eq!(before.len, 12_000);

        // Ctrl+滚轮向上：以时间轴中点为锚点缩放，验证 bounds 测量与锚点钉住。
        window.change_modifiers(Modifiers::control(), cx);
        let bounds = window.find("se-timeline").bounds();
        let center = point(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + px(16.),
        );
        window.dispatch_event(
            gpui_kit::ScrollEvent {
                position: center,
                delta: ScrollDelta::Pixels(point(px(0.), px(24.))),
                modifiers: Modifiers::control(),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        window.change_modifiers(Modifiers::default(), cx);
        window.render_frame(cx);
        let after = app.read(cx).style_state().timeline.resolved_span(12_000);
        assert_eq!(after.len, 9_600, "Ctrl+滚轮应把视口缩到 80%");
        assert_eq!(after.from, 1_200, "锚点在中点 6000ms 时应左右各收 1200ms");
        assert_eq!(
            app.read(cx).style_state().position_ms,
            4_000,
            "缩放不应移动播放头"
        );

        // 普通滚轮（带轻微横向抖动）按主轴纵向平移视口，且不动播放头。
        window.dispatch_event(
            gpui_kit::ScrollEvent {
                position: center,
                delta: ScrollDelta::Pixels(point(px(0.5), px(-120.))),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
        let panned = app.read(cx).style_state().timeline.resolved_span(12_000);
        assert!(panned.from > after.from, "向下滚轮应向时间后方平移");
        assert_eq!(panned.len, after.len, "平移不应改变缩放比例");
        assert_eq!(
            app.read(cx).style_state().position_ms,
            4_000,
            "滚轮平移不应移动播放头"
        );
    })
    .expect("wheel zoom timeline");
}

#[gpui_kit::test]
fn pan_bar_drag_and_track_click_pan_linearly_without_scrubbing_playhead(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        InputEvent as _, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point,
    };

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "概览条拖拽.srt",
        "1\n00:00:00,100 --> 00:00:01,000\n首条\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: None,
                fps: None,
                duration_sec: Some(100.),
            });
            app.subtitle_style.position_ms = 5_000;
            // 视口固定到 20s，从 0ms 开始：滑块占 [0%, 20%]。
            app.timeline_zoom_at(0.0, 20_000.0 / 30_000.0, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // 左侧工具栏三枚按钮不得越界盖到右侧轨道。
        let follow_bounds = window.find("se-follow").bounds();
        let timeline_bounds = window.find("se-timeline").bounds();
        assert!(
            follow_bounds.right() <= timeline_bounds.left(),
            "跟随按钮应完整落在左侧 100px 栏内"
        );

        let bar = window.find("se-timeline-pan").bounds();
        let y = bar.origin.y + bar.size.height * 0.5;
        let start_x = bar.origin.x + bar.size.width * 0.1;
        // 在滑块内部按下：不应跳变起点，也不应触发时间轴 scrub。
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: point(start_x, y),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
        assert_eq!(
            app.read(cx)
                .style_state()
                .timeline
                .resolved_span(100_000)
                .from,
            0,
            "点中滑块内部不应把起点跳到点击处"
        );
        assert_eq!(app.read(cx).style_state().position_ms, 5_000);

        // 分 5 步共右拖 10% 轨宽：10% / 80% * 80_000ms = 10_000ms（线性不累加漂移）。
        for step in 1..=5 {
            let x = start_x + bar.size.width * (0.02 * step as f32);
            window.dispatch_event(
                MouseMoveEvent {
                    position: point(x, y),
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            window.render_frame(cx);
        }
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: point(start_x + bar.size.width * 0.1, y),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
        let after_drag = app.read(cx).style_state().timeline.resolved_span(100_000);
        assert!(
            after_drag.from.abs_diff(10_000) <= 500,
            "多步拖拽应线性落到 ~10_000ms，实际 {}ms",
            after_drag.from
        );
        assert_eq!(
            app.read(cx).style_state().position_ms,
            5_000,
            "拖拽概览条不应移动播放头"
        );
        assert!(app.read(cx).style_state().timeline.pan_drag.is_none());

        // 点击滑块外空白轨道 70% 处：滑块居中到 [60%, 80%] -> 起点约 60_000ms。
        let click_x = bar.origin.x + bar.size.width * 0.7;
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: point(click_x, y),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: point(click_x, y),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
        let after_click = app.read(cx).style_state().timeline.resolved_span(100_000);
        assert!(
            after_click.from.abs_diff(60_000) <= 500,
            "点击空白轨道应把滑块居中到 ~60_000ms，实际 {}ms",
            after_click.from
        );
        assert_eq!(
            app.read(cx).style_state().position_ms,
            5_000,
            "点击概览条空白轨道不应触发 scrub"
        );
    })
    .expect("pan bar drag and track click");
}

#[gpui_kit::test]
fn pan_bar_drag_stays_responsive_outside_bounds_and_under_rapid_whip_moves(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        InputEvent as _, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point, px,
    };

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "概览条甩动.srt",
        "1\n00:00:00,100 --> 00:00:01,000\n首条\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: None,
                fps: None,
                duration_sec: Some(100.),
            });
            app.subtitle_style.position_ms = 5_000;
            app.timeline_zoom_at(0.0, 20_000.0 / 30_000.0, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let bar = window.find("se-timeline-pan").bounds();
        let width = f32::from(bar.size.width);
        let y = bar.origin.y + bar.size.height * 0.5;
        let start_x = bar.origin.x + bar.size.width * 0.1;
        let above = y - px(150.);
        let playhead = |cx: &gpui_kit::App| app.read(cx).style_state().position_ms;
        let view_from = |cx: &gpui_kit::App| {
            app.read(cx)
                .style_state()
                .timeline
                .resolved_span(100_000)
                .from
        };

        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: point(start_x, y),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(
            app.read(cx).style_state().timeline.pan_drag.is_some(),
            "按下滑块应立刻进入拖拽"
        );
        assert_eq!(view_from(cx), 0, "点中滑块内部不应跳变起点");
        assert_eq!(playhead(cx), 5_000);

        // 不插入 render_frame：连发的移动必须用上一帧已经登记的窗口捕获，
        // 并且每一下都写进最新视口，不能停在第一次移动。
        let move_to = |window: &mut gpui_kit::Window, x, cx: &mut gpui_kit::App| {
            window.dispatch_event(
                MouseMoveEvent {
                    position: point(x, above),
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        };
        move_to(window, bar.right() + px(200.), cx);
        assert_eq!(view_from(cx), 80_000, "冲出右缘应把视口夹到 max_start");
        assert!(
            app.read(cx).style_state().timeline.pan_drag.is_some(),
            "指针离开概览条后拖拽不能中断"
        );
        let mid_x = start_x + bar.size.width * 0.4;
        move_to(window, mid_x, cx);
        let mid = view_from(cx);
        let travel = width * 0.8;
        let expected_mid = ((0.4 * width) as f64 / travel as f64 * 80_000.).round() as u64;
        assert!(
            mid.abs_diff(expected_mid) <= 2,
            "回到轨道中段应线性落到 ~{expected_mid}ms，实际 {mid}ms"
        );
        move_to(window, bar.left() - px(200.), cx);
        assert_eq!(view_from(cx), 0, "冲出左缘应把视口夹到 0，而不是停在半路");
        assert_eq!(playhead(cx), 5_000, "甩动概览条不应移动播放头");

        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: point(bar.left() - px(200.), above),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert_eq!(view_from(cx), 0, "在条外松开应落到左端，而不是丢掉最后位置");
        assert!(
            app.read(cx).style_state().timeline.pan_drag.is_none(),
            "在离概览条 200px 处松开应清掉 pan_drag"
        );
        assert_eq!(playhead(cx), 5_000);

        // 失焦：左键已经不按着，哪怕指针在条外也要取消，不能把视口继续粘住。
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: point(start_x, y),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseMoveEvent {
                position: point(start_x + bar.size.width * 0.2, above),
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(app.read(cx).style_state().timeline.pan_drag.is_some());
        assert!(view_from(cx) > 0, "恢复拖拽后视口应跟着走");
        window.dispatch_event(
            MouseMoveEvent {
                position: point(bar.right() + px(200.), above),
                pressed_button: None,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(
            app.read(cx).style_state().timeline.pan_drag.is_none(),
            "条外收到未按键的移动应取消 pan_drag"
        );

        assert!(app.read(cx).style_state().timeline.snap_enabled);
        window.click("se-snap", cx);
        assert!(
            !app.read(cx).style_state().timeline.snap_enabled,
            "拖拽结束后其它按钮仍要能点"
        );
    })
    .expect("pan bar whip drag");
}

#[gpui_kit::test]
fn cue_drag_and_scrub_continue_outside_timeline_bounds(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        InputEvent as _, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point, px,
    };

    let (app, handle) = drag_scene(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.subtitle_style.timeline.snap_enabled = false;
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let timeline = window.find("se-timeline").bounds();
        let block = window.find("se-block-1").bounds();
        let start = point(block.origin.x + px(8.), block.origin.y + px(16.));
        let above = timeline.origin.y - px(120.);
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: start,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(app.read(cx).style_state().timeline.cue_drag.is_some());
        let mut previews = Vec::new();
        for dx in [20., 50., 90.] {
            window.dispatch_event(
                MouseMoveEvent {
                    position: point(start.x + px(dx), above),
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            let drag = app
                .read(cx)
                .style_state()
                .timeline
                .cue_drag
                .expect("指针在时间轴上方时拖拽预览要继续更新");
            previews.push(drag.preview_start_ms);
        }
        assert!(
            previews[0] > 2_000 && previews[1] > previews[0] && previews[2] > previews[1],
            "连续移动要跟上最新指针，实际预览 {previews:?}"
        );
        assert_eq!(
            app.read(cx).subtitle_state().expect("doc").doc.cues()[1].start_ms,
            2_000,
            "松手前文档时间必须原样"
        );
        let commit_at = point(start.x + px(90.), above);
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: commit_at,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(app.read(cx).style_state().timeline.cue_drag.is_none());
        assert_eq!(
            app.read(cx).subtitle_state().expect("doc").doc.cues()[1].start_ms,
            previews[2],
            "在时间轴外松开应提交最后一次预览"
        );

        window.render_frame(cx);
        let y_wave = timeline.bottom() - px(24.);
        let x_of = |fraction: f32| timeline.origin.x + timeline.size.width * fraction;
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: point(x_of(0.2), y_wave),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(
            app.read(cx).style_state().scrub.is_some(),
            "按下波形应开始 scrub"
        );
        let mut positions = Vec::new();
        for fraction in [0.45, 0.8] {
            window.dispatch_event(
                MouseMoveEvent {
                    position: point(x_of(fraction), above),
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            positions.push(app.read(cx).style_state().position_ms);
        }
        assert!(
            positions[1] > positions[0] && positions[0] > 1_000,
            "时间轴上方的 scrub 要连续跟上指针，实际 {positions:?}"
        );
        assert!(
            positions[1].abs_diff(9_600) < positions[1].abs_diff(2_400),
            "最后一下落点应靠近 80% 而不是停在按下处，实际 {}ms",
            positions[1]
        );
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: point(x_of(0.8), above),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        assert!(
            app.read(cx).style_state().scrub.is_none(),
            "在时间轴外松开应结束 scrub"
        );
        assert_eq!(
            app.read(cx).style_state().position_ms,
            positions[1],
            "结束 scrub 应留在最后指针对应的时刻"
        );
    })
    .expect("cue drag and scrub outside timeline");
    cx.run_until_parked();
}

#[gpui_kit::test]
fn subtitle_waveform_renders_at_multiple_zoom_levels(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "波形缩放.srt",
        "1\n00:00:00,100 --> 00:00:01,000\n第一句\n",
    );
    let mut builder = WaveformBuilder::new();
    for i in 0..12_000 * 16 {
        builder.push(0.5 * ((i % 32) as f32 / 32.0));
    }
    let waveform = std::sync::Arc::new(builder.finish());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: None,
                fps: None,
                duration_sec: Some(12.),
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    // 波形尚未就绪时应显示缺波形占位。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("se-wave-empty").is_some(),
            "有视频但无波形时应显示占位提示"
        );
    })
    .expect("render empty waveform placeholder");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.subtitle_style.audio.set_test_waveform(12_000, waveform);
            cx.notify();
        });
    });

    // 从 12s 全览逐步放大到 500ms：每档都应画波形，不得退回缺波形占位。
    for view_len in [12_000_u64, 1_500, 500] {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.subtitle_style.timeline.view_len_ms = Some(view_len);
                app.subtitle_style.timeline.view_start_ms = 0;
                cx.notify();
            });
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("se-timeline").is_some(),
                "视口 {view_len}ms 应渲染时间轴"
            );
            assert!(
                window.try_find("se-wave-empty").is_none(),
                "视口 {view_len}ms 已注入波形，不应显示缺波形占位"
            );
        })
        .expect("render waveform at zoom level");
        assert_eq!(
            cx.update(|cx| app
                .read(cx)
                .style_state()
                .timeline
                .resolved_span(12_000)
                .len),
            view_len
                .min(12_000)
                .max(crate::app::subtitle_timeline::TimelineViewport::min_len_ms(
                    12_000
                )),
            "视口 {view_len}ms 应生效"
        );
    }
}

/// 供拖拽用例共用的编辑页场景：12s 媒体 + 3 条字幕 + 固定 12s 视口。
fn drag_scene(
    cx: &mut TestAppContext,
) -> (
    gpui_kit::Entity<crate::app::OneAsrApp>,
    gpui_kit::AnyWindowHandle,
) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "拖拽.srt",
        "1\n00:00:00,200 --> 00:00:01,200\n第一句\n\n\
         2\n00:00:02,000 --> 00:00:03,000\n第二句\n\n\
         3\n00:00:04,000 --> 00:00:05,000\n第三句\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: None,
                fps: None,
                duration_sec: Some(12.),
            });
            app.subtitle_style.position_ms = 0;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        // 测试窗口 focus=false：显式聚焦字幕页，键事件才能进 on_key_down。
        app.update(cx, |app, cx| {
            app.subtitle_focus.clone().focus(window, cx);
        });
        window.render_frame(cx);
    })
    .expect("render drag scene");
    (app, handle)
}

fn cue_times(
    app: &gpui_kit::Entity<crate::app::OneAsrApp>,
    cx: &TestAppContext,
) -> Vec<(u64, u64)> {
    cx.read(|cx| {
        app.read(cx)
            .subtitle_state()
            .expect("doc")
            .doc
            .cues()
            .iter()
            .map(|cue| (cue.start_ms, cue.end_ms))
            .collect()
    })
}

#[gpui_kit::test]
fn cue_drag_move_snaps_commits_once_and_undoes_in_one_step(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{Modifiers, MouseButton, point, px};

    let (app, handle) = drag_scene(cx);
    let original = cue_times(&app, cx);
    assert_eq!(original[1], (2_000, 3_000));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let snap = window.find("se-snap").bounds();
        let timeline = window.find("se-timeline").bounds();
        assert!(
            snap.right() <= timeline.left(),
            "se-snap 应完整落在左侧工具栏内（120px）：{snap:?} / {timeline:?}"
        );
        assert!(
            app.read(cx).style_state().timeline.snap_enabled,
            "磁吸默认开启"
        );

        // 把播放头放到第二块左边缘附近（2300ms）作为磁吸目标。注意必须在
        // pointer_down 之前：按下起手会走短点击分支预提交。
        app.update(cx, |app, cx| {
            app.subtitle_style.position_ms = 2_300;
            cx.notify();
        });
        window.render_frame(cx);
        let block = window.find("se-block-1").bounds();
        let start = point(block.origin.x + px(8.), block.origin.y + px(16.));
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Left, cx);
        // 8px / ~1240px 轨宽 ≈ 77ms 磁吸半径；逐步拖近播放头，命中即验参考线。
        let mut hit_with_guide = None;
        for dx in [20., 24., 28., 32., 36., 40.] {
            let at = point(start.x + px(dx), start.y);
            window.pointer_move(at, Some(MouseButton::Left), cx);
            window.render_frame(cx);
            let drag = app
                .read(cx)
                .style_state()
                .timeline
                .cue_drag
                .expect("dragging");
            if drag.snap.is_some() {
                hit_with_guide = Some((dx, drag.preview_start_ms, drag.snap));
                assert!(
                    window.try_find("se-snap-guide").is_some(),
                    "磁吸命中且参考时刻在视口内时要画 se-snap-guide（dx={dx}）"
                );
                break;
            }
        }
        let (dx, preview_start, snap) = hit_with_guide.expect("拖过多个步长后应至少命中一次磁吸");
        let drag = app
            .read(cx)
            .style_state()
            .timeline
            .cue_drag
            .expect("dragging");
        assert!(drag.moved, "超过 3px 死区必须进入拖拽态");
        assert_eq!(drag.orig_start_ms, 2_000, "预览不污染文档原始时间");
        assert_eq!(
            app.read(cx).subtitle_state().expect("doc").doc.cues()[1].start_ms,
            2_000,
            "松手前文档时间必须原样"
        );
        assert_eq!(
            snap,
            Some(crate::app::subtitle_timeline::SnapHit {
                ms: 2_300,
                source: crate::app::subtitle_timeline::SnapSource::Playhead,
            }),
            "dx={dx} 时左边缘应磁吸到播放头 2300ms（预览起点 {preview_start}）"
        );
        let end = point(start.x + px(dx), start.y);
        window.pointer_up(end, MouseButton::Left, cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().timeline.cue_drag.is_none());
        assert_eq!(
            app.read(cx).style_state().position_ms,
            2_300,
            "拖拽字幕块不应移动播放头（短点击才 seek）"
        );
    })
    .expect("drag cue block");
    cx.run_until_parked();
    let moved = cue_times(&app, cx);
    let moved_len = moved[1].1 - moved[1].0;
    assert_eq!(moved_len, 1_000, "整块平移保持原时长");
    assert_eq!(moved[1].0, 2_300, "落点应为磁吸时刻");

    cx.update(|cx| app.update(cx, |app, cx| app.subtitle_undo(cx)));
    assert_eq!(
        cue_times(&app, cx),
        original,
        "一次 Ctrl+Z 必须还原整次拖拽"
    );

    // 短点击（不超死区）仍选中并 seek，不走拖拽提交。
    cx.update_window(handle, |_, window, cx| {
        window.change_modifiers(Modifiers::default(), cx);
        window.click("se-block-2", cx);
    })
    .expect("short click block");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| app.read(cx).style_state().position_ms),
        4_000,
        "短点击应保留既有 seek 行为"
    );
    assert_eq!(
        cx.update(|cx| app.read(cx).subtitle_state().and_then(|s| s.selected)),
        Some(2),
        "短点击应保留既有选中行为"
    );
}

#[gpui_kit::test]
fn cue_trim_alt_bypass_and_escape_cancel(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{Modifiers, MouseButton, point, px};

    let (app, handle) = drag_scene(cx);
    let original = cue_times(&app, cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let grip = window.find("se-block-0-trim-end").bounds();
        let y = grip.origin.y + grip.size.height * 0.5;
        let x = grip.origin.x + grip.size.width * 0.5;
        let start = point(x, y);
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Left, cx);
        let end = point(x + px(48.), y);
        window.pointer_move(end, Some(MouseButton::Left), cx);
        window.render_frame(cx);
        let drag = app
            .read(cx)
            .style_state()
            .timeline
            .cue_drag
            .expect("trimming");
        assert_eq!(drag.orig_start_ms, 200, "修右边时左端固定");
        assert!(drag.preview_end_ms > 1_200, "右拖应延长结束时间");
        window.pointer_up(end, MouseButton::Left, cx);
        window.render_frame(cx);
    })
    .expect("trim cue end");
    cx.run_until_parked();
    let trimmed = cue_times(&app, cx);
    assert_ne!(trimmed, original, "右手柄拖拽应改结束时间");
    assert_eq!(trimmed[0].0, original[0].0, "修右边不动开始时间");

    // Alt 绕过磁吸：先把播放头放在左手柄附近的 500ms（无 Alt 时本会吸附），
    // 再按住 Alt 拖，检查无吸附参考线、落点精确。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.subtitle_style.position_ms = 500;
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.change_modifiers(Modifiers::alt(), cx);
        window.render_frame(cx);
        let grip = window.find("se-block-0-trim-start").bounds();
        let y = grip.origin.y + grip.size.height * 0.5;
        let x = grip.origin.x + grip.size.width * 0.5;
        let start = point(x, y);
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Left, cx);
        let end = point(x + px(32.), y);
        window.pointer_move(end, Some(MouseButton::Left), cx);
        window.render_frame(cx);
        let drag = app
            .read(cx)
            .style_state()
            .timeline
            .cue_drag
            .expect("alt trimming");
        assert_eq!(drag.snap, None, "Alt 按住时不允许任何磁吸命中");
        assert!(
            drag.preview_start_ms.abs_diff(500) > 8,
            "Alt 绕磁吸后落点不该精确贴到播放头 500ms：{}",
            drag.preview_start_ms
        );
        assert!(
            window.try_find("se-snap-guide").is_none(),
            "Alt 绕磁吸时不画参考线"
        );
        // Esc 取消：预览丢掉，文档与撤销栈丝毫不动。
        window.key_down("escape", false, cx);
        window.render_frame(cx);
        assert!(
            app.read(cx).style_state().timeline.cue_drag.is_none(),
            "Esc 应立刻清掉拖拽预览"
        );
        window.pointer_up(end, MouseButton::Left, cx);
        window.change_modifiers(Modifiers::default(), cx);
        window.render_frame(cx);
    })
    .expect("alt trim and escape");
    cx.run_until_parked();
    assert_eq!(cue_times(&app, cx), trimmed, "Esc 取消后文档时间不能变");
    // 拖拽中按 Esc 后，之前那次成功修边仍只需一步撤销。
    cx.update(|cx| app.update(cx, |app, cx| app.subtitle_undo(cx)));
    assert_eq!(cue_times(&app, cx), original, "Esc 不该在撤销栈里留一步");
}

#[gpui_kit::test]
fn precise_playhead_shortcuts(cx: &mut TestAppContext) {
    use gpui_kit::test::TestEventExt as _;
    let (app, handle) = drag_scene(cx);
    let original = cue_times(&app, cx);
    let press = |cx: &mut TestAppContext, key: &str, ms: u64| {
        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.select_subtitle_cue(1, cx);
                app.subtitle_style.position_ms = ms;
            });
            window.key_down(key, false, cx);
        })
        .unwrap();
    };
    press(cx, "ctrl-s", 2350);
    assert_eq!(cue_times(&app, cx), original);
    press(cx, "s", 2000);
    assert_eq!(cue_times(&app, cx), original);
    press(cx, "s", 2350);
    assert_eq!(&cue_times(&app, cx)[1..3], &[(2000, 2350), (2350, 3000)]);
    cx.update(|cx| app.update(cx, |app, cx| app.subtitle_undo(cx)));
    assert_eq!(cue_times(&app, cx), original);
    for (key, ms, expected) in [
        ("[", 2250, (2250, 3000)),
        ("]", 2750, (2000, 2750)),
        ("[", 50, (1200, 3000)),
        ("]", 5000, (2000, 4000)),
    ] {
        press(cx, key, ms);
        assert_eq!(cue_times(&app, cx)[1], expected);
        cx.update(|cx| app.update(cx, |app, cx| app.subtitle_undo(cx)));
        assert_eq!(cue_times(&app, cx), original);
    }
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.subtitle_style.position_ms = 2500;
            app.begin_subtitle_edit(1, window, cx);
            app.subtitle_focus.clone().focus(window, cx);
        });
        for key in ["[", "]", "s", "l"] {
            window.key_down(key, false, cx);
        }
        assert!(app.read(cx).subtitle_edit.is_some());
        assert!(!app.read(cx).subtitle_style.timeline.loop_cue);
    })
    .unwrap();
    assert_eq!(cue_times(&app, cx), original);
}

#[gpui_kit::test]
fn playback_controls_menu_and_reset(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = drag_scene(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // 固定宽度 + 菜单直选倍速：既能完整放下 0.75x / 1.25x + 箭头，切换也不抖动播控栏。
        let normal_width = window.find("se-speed-toggle").bounds().size.width;
        assert!(
            f32::from(normal_width) >= 70.0,
            "倍速按钮宽度应足以完整显示 0.75x 与下拉箭头，实际 {:?}",
            normal_width
        );
        for (opt_ix, speed, label) in [
            (1, 0.75, "0.75x"),
            (4, 1.5, "1.5x"),
            (5, 2., "2x"),
            (0, 0.5, "0.5x"),
            (2, 1., "1x"),
            (3, 1.25, "1.25x"),
        ] {
            window.click("se-speed-toggle", cx);
            window.render_frame(cx);
            let popover = window
                .try_find("se-speed-popover")
                .expect("点击倍速按钮应展开横向倍速胶囊");
            assert!(
                f32::from(popover.bounds().size.height) <= 40.0,
                "横向倍速胶囊应紧凑不遮挡视频，实际高度 {:?}",
                popover.bounds().size.height
            );
            for opt in ["0.5x", "0.75x", "1x", "1.25x", "1.5x", "2x"] {
                assert!(
                    window
                        .within("se-speed-popover")
                        .try_find_by_label(opt)
                        .is_some(),
                    "倍速胶囊缺少档位 {opt}"
                );
            }
            window.click(format!("se-speed-opt-{opt_ix}"), cx);
            window.render_frame(cx);
            assert!(
                window.try_find("se-speed-popover").is_none(),
                "选定倍速 {label} 后胶囊应收起"
            );
            assert_eq!(app.read(cx).subtitle_style.audio.speed(), speed);
            assert_eq!(
                crate::app::subtitle_audio::format_playback_speed(
                    app.read(cx).subtitle_style.audio.speed()
                ),
                label
            );
            let node = window.find("se-speed-toggle");
            assert!(
                node.label().is_some_and(|text| text.contains(label)),
                "倍速按钮标签应包含 {label}，实际 {:?}",
                node.label()
            );
            assert_eq!(
                node.bounds().size.width,
                normal_width,
                "切换倍速不应抖动播控栏宽度：{label}"
            );
        }
        // Esc 关闭已展开的倍速胶囊，不改动当前倍速。
        window.click("se-speed-toggle", cx);
        window.render_frame(cx);
        assert!(window.try_find("se-speed-popover").is_some());
        app.update(cx, |app, cx| app.subtitle_focus.clone().focus(window, cx));
        gpui_kit::test::TestEventExt::key_down(window, "escape", false, cx);
        window.render_frame(cx);
        assert!(window.try_find("se-speed-popover").is_none());
        window.scroll(
            "se-mute-toggle",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-192.))),
            cx,
        );
        assert_eq!(app.read(cx).subtitle_style.audio.volume(), 0.6);
        for muted in [true, false, true] {
            window.click("se-mute-toggle", cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).subtitle_style.audio.muted(), muted);
        }
        app.update(cx, |app, cx| {
            app.reset_preview(None, cx);
        });
        let audio = &app.read(cx).subtitle_style.audio;
        assert_eq!(
            (audio.speed(), audio.volume(), audio.muted()),
            (1.25, 0.6, true)
        );
    })
    .unwrap();
}

/// 检查器打开后，1360 仍留着条目表；播控在预览列里不重叠。
/// 断言不依赖界面语言：中英都该藏起 ±5 秒、时钟不带毫秒。
#[gpui_kit::test]
fn inspector_open_keeps_the_cue_list_and_an_unclipped_transport(cx: &mut TestAppContext) {
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;

    fn open_at(
        cx: &mut TestAppContext,
        name: &str,
        w: f32,
        h: f32,
    ) -> (
        gpui_kit::Entity<crate::app::OneAsrApp>,
        gpui_kit::AnyWindowHandle,
    ) {
        let app = fresh_app(cx);
        let dir = pin_data_root();
        let srt = write_srt(
            &dir,
            name,
            "1\n00:00:00,020 --> 00:00:01,040\n嗯。\n\n2\n00:00:01,200 --> 00:00:02,500\n好的。\n",
        );
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = Screen::SubtitleEdit;
                app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            });
        });
        let handle = open_sized_window(cx, &app, w, h);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("se-style-toggle", cx);
            window.render_frame(cx);
            assert!(app.read(cx).style_state().inspector_open);
        })
        .expect("open inspector");
        (app, handle)
    }

    fn overlaps(
        a: gpui_kit::Bounds<gpui_kit::Pixels>,
        b: gpui_kit::Bounds<gpui_kit::Pixels>,
    ) -> bool {
        let x = f32::from(a.right().min(b.right()) - a.left().max(b.left()));
        let y = f32::from(a.bottom().min(b.bottom()) - a.top().max(b.top()));
        x > 0.5 && y > 0.5
    }

    let (app1360, handle) = open_at(cx, "三栏1360.srt", 1360.0, 760.0);
    cx.update_window(handle, |_, window, _| {
        window.find("subtitle-header");
        window.find("se-inspector");
        assert!(window.try_find("se-seek-back").is_none());
        assert!(window.try_find("se-seek-fwd").is_none());
        let card = window.find("se-preview-card").bounds();
        let ids = [
            "se-prev-cue",
            "se-play-toggle",
            "se-next-cue",
            "se-speed-toggle",
            "se-transport-clock",
            "se-transport-more",
            "se-fullscreen-toggle",
        ];
        let mut boxes = Vec::new();
        for id in ids {
            let node = window.find(id);
            let bounds = node.bounds();
            let slop = px(1.0);
            assert!(
                bounds.left() >= card.left() - slop && bounds.right() <= card.right() + slop,
                "{id} 横向溢出预览列 {:?} vs {:?}",
                bounds,
                card
            );
            assert!(
                bounds.top() >= card.top() - slop && bounds.bottom() <= card.bottom() + slop,
                "{id} 纵向溢出预览列"
            );
            boxes.push((id, bounds));
        }
        let clock = window.find("se-transport-clock");
        let clock = clock.label().unwrap_or("");
        assert!(!clock.contains('.'), "紧凑时钟不该带毫秒：{clock}");
        for (i, (id_a, a)) in boxes.iter().enumerate() {
            for (id_b, b) in boxes.iter().skip(i + 1) {
                assert!(!overlaps(*a, *b), "{id_a} 与 {id_b} 重叠");
            }
        }
    })
    .expect("1360 transport");
    // 紧凑播控把低频项收进「更多」菜单：菜单项真实可点（如静音）。
    cx.update_window(handle, |_, window, cx| {
        window.click("se-transport-more", cx);
        window.render_frame(cx);
        for label in [
            crate::i18n::t(crate::i18n::L::SE_SEEK_BACK),
            crate::i18n::t(crate::i18n::L::SE_SEEK_FWD),
            crate::i18n::t(crate::i18n::L::SE_LOOP_CUE),
        ] {
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(label)
                    .is_some(),
                "更多播控菜单缺少 {label}"
            );
        }
        click_menu_label(window, cx, crate::i18n::t(crate::i18n::L::SE_MUTE));
        window.render_frame(cx);
        assert!(
            app1360.read(cx).style_state().audio.muted(),
            "菜单里的静音应生效"
        );
    })
    .expect("compact transport more menu");

    let (_, handle) = open_at(cx, "三栏1600.srt", 1600.0, 900.0);
    cx.update_window(handle, |_, window, _| {
        window.find("se-seek-back");
        window.find("se-seek-fwd");
        window.find("subtitle-col-units");
        window.find("subtitle-header");
        let clock = window.find("se-transport-clock");
        let clock = clock.label().unwrap_or("");
        assert!(clock.contains('.'), "宽预览应保留毫秒：{clock}");
    })
    .expect("1600 transport");

    // 装入 5 款内置字体芯片与长视频文件名，还原真机上检查器内容宽于 542px 的情况：
    // 历史上 `.flex_1().flex_shrink_0()` 会让检查器按内容撑开溢出 1024 窗。
    let (app, handle) = open_at(cx, "两栏1024.srt", 1024.0, 700.0);
    cx.update_window(handle, |_, window, cx| {
        let builtins = oneasr_core::subtitle::fonts::BUILTIN_FONTS
            .iter()
            .map(|spec| oneasr_core::subtitle::fonts::DiscoveredFont {
                path: std::path::PathBuf::from(spec.file_name),
                file_name: spec.file_name.to_owned(),
                builtin_id: Some(spec.id),
                ass_family: spec.ass_family.to_owned(),
                preview_candidates: vec![spec.typographic_family.to_owned()],
            })
            .collect();
        app.update(cx, |app, cx| {
            app.subtitle_style.loaded_fonts = builtins;
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: std::path::PathBuf::from(format!("{}.mp4", "W".repeat(120))),
                duration_sec: Some(422.0),
                dimensions: Some((1920, 1080)),
                fps: Some(30.0),
            });
            cx.notify();
        });
        window.render_frame(cx);
    })
    .expect("load builtin font chips");
    cx.update_window(handle, |_, window, _| {
        // 新契约：窄窗（内容 < 1010）保留字幕列表，检查器改为预览侧非模态抽屉。
        let list = window.find("subtitle-header").bounds();
        assert!(
            f32::from(list.size.width) >= 360.0,
            "1024 列表宽不足 360：{list:?}"
        );
        let inspector = window.find("se-inspector").bounds();
        let preview = window.find("se-preview-card").bounds();
        let close = window.find("se-inspector-close").bounds();
        let slop = px(1.0);
        assert!(
            inspector.right() <= px(1024.0) + slop,
            "1024 检查器溢出窗口右边：{inspector:?}"
        );
        assert!(
            inspector.right() <= list.left() + slop,
            "预览侧抽屉绝不盖住字幕列表：drawer={inspector:?} list={list:?}"
        );
        assert!(
            inspector.left() >= preview.left() - slop,
            "抽屉应附着在预览侧：drawer={inspector:?} preview={preview:?}"
        );
        assert!(
            close.right() <= px(1024.0) + slop,
            "1024 检查器关闭按钮溢出窗口右边：{close:?}"
        );
        window.find("se-inspector-drawer-collapse");
    })
    .expect("1024 preview-side drawer");
}

#[gpui_kit::test]
fn subtitle_close_clears_doc_and_media_with_confirm(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "关闭字幕.srt",
        "1\n00:00:00,000 --> 00:00:02,000\n一\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt.clone()), cx);
            app.subtitle.as_mut().expect("doc").doc.set_text(0, "改过");
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: dir.join("clip.mp4"),
                duration_sec: Some(5.),
                dimensions: Some((16, 9)),
                fps: None,
            });
            app.subtitle_style.playing = true;
            app.subtitle_style.scrub = Some(crate::app::subtitle_style::ScrubSession {
                source: crate::app::subtitle_style::ScrubSource::Timeline,
                resume: false,
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-close-subtitle", cx);
        window.render_frame(cx);
        assert!(
            window.has_active_dialog(cx),
            "有未保存修改时关闭字幕要先确认"
        );
    })
    .unwrap();
    assert!(
        cx.update(|cx| app.read(cx).subtitle_state().is_some()),
        "确认前文档不能消失"
    );
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.apply_confirm(window, cx, crate::app::confirm::ConfirmKind::CloseSubtitle)
        });
        if window.has_active_dialog(cx) {
            window.close_dialog(cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
    let (doc_none, video_none, playing, scrub_none, dirty) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().is_none(),
            app.style_state().video.is_none(),
            app.style_state().playing,
            app.style_state().scrub.is_none(),
            app.subtitle_dirty(),
        )
    });
    assert!(doc_none, "确认后应清空文档回到空态");
    assert!(video_none, "关闭字幕应同步清掉关联媒体");
    assert!(!playing && scrub_none, "播放与拖动状态必须停干净");
    assert!(!dirty, "关闭后不应遗留未保存标记");
    assert_eq!(cx.update(|cx| app.read(cx).tasks().len()), 0);

    // 干净文档点关闭不弹确认。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-close-subtitle", cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx), "干净文档关闭不弹确认");
        assert!(
            app.read(cx).subtitle_state().is_none(),
            "干净文档点关闭直接回空态"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn unlink_video_buttons_clear_preview_media(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "取消关联.srt",
        "1\n00:00:00,000 --> 00:00:02,000\n一\n",
    );
    let media = dir.join("取消关联.mp4");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: media.clone(),
                duration_sec: Some(4.),
                dimensions: Some((16, 9)),
                fps: Some(24.),
            });
            app.subtitle_style.playing = true;
            app.subtitle_style.scrub = Some(crate::app::subtitle_style::ScrubSession {
                source: crate::app::subtitle_style::ScrubSource::Timeline,
                resume: false,
            });
            app.subtitle_style.position_ms = 900;
            app.subtitle_style.frame_error = true;
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-preview-unlink-video").is_some());
        window.click("se-preview-unlink-video", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let cleared = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let state = app.read(cx).style_state();
            (
                state.video.is_none(),
                state.playing,
                state.scrub.is_none(),
                state.position_ms,
                state.frame_error,
            )
        })
    };
    let (video_none, playing, scrub_none, position, frame_error) = cleared(cx);
    assert!(video_none && !playing && scrub_none);
    assert_eq!(position, 0);
    assert!(!frame_error);

    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: media,
                duration_sec: Some(4.),
                dimensions: Some((16, 9)),
                fps: Some(24.),
            });
            app.subtitle_style.playing = true;
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-style-toggle", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("se-video-card").is_none());
        assert!(window.try_find("se-preview-unlink-video").is_some());
        window.click("se-preview-unlink-video", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let (video_none, playing, ..) = cleared(cx);
    assert!(video_none && !playing, "预览头部的取消关联按钮也要清媒体");
}

#[gpui_kit::test]
fn external_subtitle_open_keeps_linked_media(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let first = write_srt(
        &dir,
        "保留媒体一.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n一\n",
    );
    let second = write_srt(
        &dir,
        "保留媒体二.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n二\n",
    );
    let media = dir.join("已关联.mp4");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(first), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: media.clone(),
                duration_sec: Some(3.),
                dimensions: Some((16, 9)),
                fps: None,
            });
            app.load_subtitle(SubtitleOpenRequest::External(second), cx);
        });
    });
    let (title, video) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().map(|state| state.title.clone()),
            app.style_state()
                .video
                .as_ref()
                .map(|video| video.path.clone()),
        )
    });
    assert_eq!(title.as_deref(), Some("保留媒体二.srt"));
    assert_eq!(
        video,
        Some(media),
        "已关联的预览媒体不能被第二份外部字幕静默清掉"
    );
}

#[gpui_kit::test]
fn subtitle_editor_drop_routes_without_touching_queue(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    clear_rows(cx, &app);
    let sub1 = write_srt(&dir, "拖入一.srt", "1\n00:00:00,000 --> 00:00:01,000\n一\n");
    let sub2 = write_srt(&dir, "拖入二.srt", "1\n00:00:00,000 --> 00:00:01,000\n二\n");
    let media = dir.join("拖入.mp4");
    std::fs::write(&media, b"stub").ok();
    let txt = dir.join("拖入.txt");
    std::fs::write(&txt, "words").ok();
    let nested = dir.join("拖入目录");
    std::fs::create_dir_all(&nested).ok();
    std::fs::write(
        nested.join("内部.srt"),
        "1\n00:00:00,000 --> 00:00:01,000\n目录\n",
    )
    .ok();
    std::fs::write(nested.join("忽略.pdf"), b"pdf").ok();
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    let drop = |cx: &mut TestAppContext, paths: Vec<std::path::PathBuf>| {
        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, cx| app.handle_dropped_paths(paths, window, cx));
        })
        .unwrap();
    };

    drop(cx, vec![sub1.clone()]);
    let (title, screen, tasks) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().map(|state| state.title.clone()),
            app.screen,
            app.tasks().len(),
        )
    });
    assert_eq!(title.as_deref(), Some("拖入一.srt"));
    assert_eq!(screen, Screen::SubtitleEdit);
    assert_eq!(tasks, 0, "字幕编辑页拖入字幕不能进转写队列");

    drop(cx, vec![media.clone()]);
    let (video, screen, tasks) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.style_state()
                .video
                .as_ref()
                .map(|video| video.path.clone()),
            app.screen,
            app.tasks().len(),
        )
    });
    assert_eq!(video, Some(media.clone()));
    assert_eq!(screen, Screen::SubtitleEdit);
    assert_eq!(tasks, 0, "字幕编辑页拖入音视频只关联预览，不进队列");

    drop(cx, vec![sub2.clone(), media.clone()]);
    let (title, video, tasks) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().map(|state| state.title.clone()),
            app.style_state()
                .video
                .as_ref()
                .map(|video| video.path.clone()),
            app.tasks().len(),
        )
    });
    assert_eq!(title.as_deref(), Some("拖入二.srt"));
    assert_eq!(video, Some(media));
    assert_eq!(tasks, 0, "字幕+媒体混合拖入也不能进队列");

    drop(cx, vec![sub1.clone(), sub2]);
    let (title, notice) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_state().map(|state| state.title.clone()),
            app.notice.clone(),
        )
    });
    assert_eq!(title.as_deref(), Some("拖入一.srt"), "多份字幕只打开第一份");
    let notice = notice.expect("忽略多余字幕应有提示");
    assert_eq!(notice.kind, crate::app::NoticeKind::Warn);
    assert_eq!(notice.text, crate::i18n::se_drop_extra_subtitles(1));

    drop(cx, vec![txt]);
    let (notice, tasks, screen) = cx.update(|cx| {
        let app = app.read(cx);
        (app.notice.clone(), app.tasks().len(), app.screen)
    });
    let notice = notice.expect("不支持文件应提示");
    assert_eq!(notice.kind, crate::app::NoticeKind::Warn);
    assert_eq!(notice.text, t(L::SE_DROP_UNSUPPORTED));
    assert_ne!(notice.text, t(L::QUEUE_MEDIA_ONLY_NOTICE));
    assert_eq!(tasks, 0);
    assert_eq!(screen, Screen::SubtitleEdit);

    drop(cx, vec![nested]);
    let title = cx.update(|cx| {
        app.read(cx)
            .subtitle_state()
            .map(|state| state.title.clone())
    });
    assert_eq!(
        title.as_deref(),
        Some("内部.srt"),
        "目录拖入应展开到支持的字幕文件"
    );

    // 初始引导期间拖放只警告，不吞文件也不跳出引导。
    cx.update(|cx| {
        app.update(cx, |app, _| app.enter_setup_for_test());
    });
    drop(cx, vec![sub1]);
    let (setup, notice) = cx.update(|cx| {
        let app = app.read(cx);
        (app.in_setup(), app.notice.clone())
    });
    assert!(setup, "引导期间拖放不能跳出引导");
    let notice = notice.expect("引导期间拖放应有提示");
    assert_eq!(notice.kind, crate::app::NoticeKind::Warn);
    assert_eq!(notice.text, t(L::SETUP_DROP_BLOCKED));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("setup-notice").is_some(),
            "引导页自身也要把拖放警告画出来，不能只写进不可见的 notice"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_save_as_updates_title_and_appends_unknown_extension(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "另存标题.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n一\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle.as_mut().expect("doc").doc.set_text(0, "改过");
        });
    });
    let typed = dir.join("my.subtitles.v1");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.subtitle_save_as_picked(Some(typed), cx);
        });
    });
    cx.run_until_parked();
    let expected = dir.join("my.subtitles.v1.srt");
    assert!(
        expected.is_file(),
        "未知扩展名要追加 .srt，而不是把 SRT 写进 .v1"
    );
    assert!(!dir.join("my.subtitles.v1").is_file());
    let (title, source, format) = cx.update(|cx| {
        let app = app.read(cx);
        let state = app.subtitle_state().expect("doc");
        (
            state.title.clone(),
            state.source_path.clone(),
            state.source_format,
        )
    });
    assert_eq!(title, "my.subtitles.v1.srt", "另存后标题应跟新文件名");
    assert_eq!(source, Some(expected));
    assert_eq!(format, oneasr_core::subtitle::finished::FinishedFormat::Srt);

    let out = dir.join("导出.vtt");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.subtitle_export_picked(
                Some(out),
                oneasr_core::subtitle::finished::FinishedFormat::Srt,
                false,
                cx,
            );
        });
    });
    cx.run_until_parked();
    assert!(
        dir.join("导出.vtt.srt").is_file(),
        "导出扩展名不匹配时应追加正确扩展名"
    );
}

#[gpui_kit::test]
fn close_guard_catches_active_burn_and_cancel_burn_signals(cx: &mut TestAppContext) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            let cancel = Arc::new(AtomicBool::new(false));
            app.subtitle_style.burn = Some(crate::app::subtitle_style::BurnRun::new(
                1,
                dir.join("out.mp4"),
                cancel.clone(),
            ));
            let confirm = app.close_guard().expect("压制中关闭必须弹确认");
            assert_eq!(
                confirm.kind,
                crate::app::confirm::ConfirmKind::Quit { running: true }
            );
            assert_eq!(
                confirm.title,
                crate::i18n::t(crate::i18n::L::QUIT_RUNNING_TITLE)
            );
            app.cancel_burn(cx);
            assert!(cancel.load(Ordering::Relaxed), "取消压制要置取消标志");
        });
    });
}

#[gpui_kit::test]
fn subtitle_delete_shrinks_playhead_when_no_media_linked(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "删条收时长.srt",
        "1\n00:00:00,000 --> 00:00:02,000\n一\n\n2\n00:00:02,000 --> 00:00:05,000\n二\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.select_subtitle_cue(1, cx);
            app.subtitle_style.position_ms = 5_000;
            app.subtitle_delete_cue(cx);
        });
    });
    let (position, duration) = cx.update(|cx| {
        let app = app.read(cx);
        (app.style_state().position_ms, app.transport_duration())
    });
    assert_eq!(duration, 2_000);
    assert_eq!(position, 2_000, "删掉最长条后播放头要夹回总时长");
}

#[gpui_kit::test]
fn dismiss_overlays_cancels_inline_subtitle_edit(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "浮层取消编辑.srt",
        "1\n00:00:00,000 --> 00:00:01,000\n原文\n",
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
        window.double_click("cue-0", cx);
        window.render_frame(cx);
        window.press("x", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| app.read(cx).subtitle_edit.is_some()));
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.dismiss_overlays(window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    let (editing, text, dirty) = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.subtitle_edit.is_some(),
            app.subtitle_state()
                .and_then(|state| state.doc.get(0).map(|cue| cue.text.clone())),
            app.subtitle_dirty(),
        )
    });
    assert!(!editing, "Esc 路径应取消活动编辑而不是提交");
    assert_eq!(text.as_deref(), Some("原文"), "取消后正文保持原样");
    assert!(!dirty);
}

#[gpui_kit::test]
fn inspector_control_up_down_does_not_change_cue_selection(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let (app, handle) = keyboard_editor(cx, "检查器方向键.srt");
    cx.update(|cx| {
        cx.bind_keys([
            gpui_kit::KeyBinding::new("up", crate::SelectPrevRow, Some("SubtitleEdit")),
            gpui_kit::KeyBinding::new("down", crate::SelectNextRow, Some("SubtitleEdit")),
        ]);
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // 打开检查器后焦点落在检查器容器上，而不是字幕列表。
        window.click("se-style-toggle", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| app.update(cx, |app, cx| app.select_subtitle_cue(0, cx)));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_state().unwrap().selected, Some(0));
        window.press("down", cx);
        assert_eq!(
            app.read(cx).subtitle_state().unwrap().selected,
            Some(0),
            "检查器容器聚焦时下键不能穿透改选中条"
        );
        window.press("up", cx);
        assert_eq!(
            app.read(cx).subtitle_state().unwrap().selected,
            Some(0),
            "检查器容器聚焦时上键不能穿透改选中条"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn precise_loop_controls(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    let (app, handle) = drag_scene(cx);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.select_subtitle_cue(1, cx));
        window.render_frame(cx);
        assert!(window.try_find("se-loop-region").is_none());
        window.click("se-loop-cue", cx);
        window.render_frame(cx);
        assert!(app.read(cx).subtitle_style.timeline.loop_cue);
        assert!(window.try_find("se-loop-region").is_some());
        app.update(cx, |app, cx| app.subtitle_focus.clone().focus(window, cx));
        window.key_down("l", false, cx);
        assert!(!app.read(cx).subtitle_style.timeline.loop_cue);
        assert!(window.try_find("se-loop-region").is_none());
        window.key_down("l", false, cx);
        app.update(cx, |app, cx| {
            app.subtitle_style.position_ms = 5000;
            app.toggle_play(cx);
            assert_eq!(app.subtitle_style.position_ms, 2000);
            app.subtitle_style.position_ms = 2750;
            assert!(app.subtitle_align_cue_edge_to_playhead(false, cx));
            assert!(!app.wrap_preview_tick(2749, 12000, cx));
            assert!(app.wrap_preview_tick(2750, 12000, cx));
            assert_eq!(app.subtitle_style.position_ms, 2000);
            assert!(app.subtitle_style.playing);
            app.reset_preview(None, cx);
            assert!(!app.subtitle_style.timeline.loop_cue);
        });
    })
    .unwrap();
}

fn open_editor_with(
    cx: &mut TestAppContext,
    name: &str,
    body: &str,
) -> (
    gpui_kit::Entity<crate::app::OneAsrApp>,
    gpui_kit::AnyWindowHandle,
) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(&dir, name, body);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.subtitle_focus.clone().focus(window, cx);
        });
        window.render_frame(cx);
    })
    .expect("render editor");
    (app, handle)
}

const FOUR_CUES: &str = "\
1
00:00:00,100 --> 00:00:01,000
一

2
00:00:01,100 --> 00:00:02,000
二

3
00:00:02,100 --> 00:00:03,000
三

4
00:00:03,100 --> 00:00:04,000
四
";

#[gpui_kit::test]
fn subtitle_multiselect_matches_task_list_and_modifiers_never_seek(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    let (app, handle) = open_editor_with(cx, "多选.srt", FOUR_CUES);
    let selection = |cx: &mut gpui_kit::App| -> (Vec<usize>, Option<usize>) {
        let state = app.read(cx).subtitle_state().unwrap();
        (state.selected_indices(), state.selected)
    };
    let position = |cx: &mut gpui_kit::App| app.read(cx).style_state().position_ms;

    cx.update_window(handle, |_, window, cx| {
        window.click("cue-0", cx);
        assert_eq!(position(cx), 100);
        window.click_with_modifiers("cue-2", gpui_kit::Modifiers::control(), cx);
        assert_eq!(selection(cx), (vec![0, 2], Some(2)));
        assert_eq!(position(cx), 100, "Ctrl/Cmd 点击不 seek");
        window.click("cue-0", cx);
        window.click_with_modifiers("cue-2", gpui_kit::Modifiers::shift(), cx);
        assert_eq!(selection(cx), (vec![0, 1, 2], Some(2)));
        assert_eq!(position(cx), 100, "Shift 点击不 seek");
        window.click("cue-0", cx);
        window.click_with_modifiers("cue-2", gpui_kit::Modifiers::shift(), cx);
        window.click_with_modifiers("cue-3", gpui_kit::Modifiers::control(), cx);
        assert_eq!(selection(cx), (vec![0, 1, 2, 3], Some(3)));
        // 组合追加：Ctrl/Cmd+Shift 把锚点到目标的区间追加进现有选区。
        window.click("cue-1", cx);
        assert_eq!(position(cx), 1100);
        window.click_with_modifiers("cue-3", gpui_kit::Modifiers::control(), cx);
        assert_eq!(selection(cx), (vec![1, 3], Some(3)));
        window.click_with_modifiers(
            "cue-2",
            gpui_kit::Modifiers::control() | gpui_kit::Modifiers::shift(),
            cx,
        );
        assert_eq!(selection(cx), (vec![1, 2, 3], Some(2)));
        assert_eq!(position(cx), 1100);
        // 全选与 Esc 退出多选。
        app.update(cx, |app, cx| app.subtitle_select_all(cx));
        assert_eq!(selection(cx), (vec![0, 1, 2, 3], Some(2)));
        window.render_frame(cx);
        window.key_down("escape", false, cx);
        assert_eq!(selection(cx), (vec![2], Some(2)));
        // Shift+↓ 扩选不 seek；列表与时间轴共享同一份选区。
        window.key_down("shift-down", false, cx);
        assert_eq!(selection(cx), (vec![2, 3], Some(3)));
        assert_eq!(position(cx), 1100);
        window.render_frame(cx);
        window.click_with_modifiers("se-block-0", gpui_kit::Modifiers::control(), cx);
        assert_eq!(selection(cx), (vec![0, 2, 3], Some(0)));
        assert_eq!(position(cx), 1100, "时间轴修饰键点击同样不 seek");
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_batch_delete_merge_copy_are_one_undo_and_keep_styles(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = open_editor_with(cx, "批操作.srt", FOUR_CUES);
    let custom = oneasr_core::subtitle::styled::AssStyle {
        bold: true,
        ..Default::default()
    };
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.doc.set_cue_styles(&[0], Some(custom.clone()));
            state.doc.set_texts(&[(1, "二改".into())]);
            app.subtitle_select_all(cx);
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| app.subtitle_copy_text(cx));
    })
    .unwrap();
    let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("一\n二改\n三\n四"));

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            // 非连续选区不做连续合并，也不偷偷合并主选中与邻居。
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.toggle_select(2);
            app.subtitle_merge_cue(cx);
            assert_eq!(app.subtitle_state().unwrap().doc.len(), 4);
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(1);
            state.range_select(2, false);
            app.subtitle_merge_cue(cx);
            assert_eq!(app.subtitle_state().unwrap().doc.len(), 3);
            assert_eq!(
                app.subtitle_state().unwrap().doc.get(1).unwrap().text,
                "二改三"
            );
            app.subtitle_undo(cx);
            assert_eq!(app.subtitle_state().unwrap().doc.len(), 4);
            assert_eq!(
                app.subtitle_state().unwrap().doc.get(1).unwrap().text,
                "二改"
            );
            // 批量删除两条（含带样式的第一条与第三条）：一步撤销并保留未删样式。
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.toggle_select(2);
            app.subtitle_delete_cue(cx);
            assert_eq!(app.subtitle_state().unwrap().doc.len(), 2);
            assert_eq!(
                app.subtitle_state().unwrap().doc.get(0).unwrap().text,
                "二改"
            );
            app.subtitle_undo(cx);
            assert_eq!(app.subtitle_state().unwrap().doc.len(), 4);
            assert_eq!(
                app.subtitle_state().unwrap().doc.cue_style(0),
                Some(&custom)
            );
            app.subtitle_redo(cx);
            assert_eq!(app.subtitle_state().unwrap().doc.len(), 2);
            app.subtitle_undo(cx);
        });
    });
}

#[gpui_kit::test]
fn subtitle_find_replace_counts_selection_only_and_input_keeps_shortcuts(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    let body = "\
1
00:00:00,100 --> 00:00:01,000
alpha beta

2
00:00:01,100 --> 00:00:02,000
beta gamma alpha

3
00:00:02,100 --> 00:00:03,000
alpha only
";
    let (app, handle) = open_editor_with(cx, "查找替换.srt", body);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.doc.set_cue_styles(
                &[1],
                Some(oneasr_core::subtitle::styled::AssStyle {
                    italic: true,
                    ..Default::default()
                }),
            );
            app.open_subtitle_find(false, window, cx);
        });
        window.render_frame(cx);
        let query = app.read(cx).subtitle_find.as_ref().unwrap().query.clone();
        query.update(cx, |state, cx| state.set_value("alpha", window, cx));
        window.render_frame(cx);
        assert_eq!(window.find("se-find-count").label(), Some("1 / 3"));
        let card = window.find("se-find-card").bounds();
        let first_cue = window.find("cue-0").bounds();
        assert!(
            card.bottom() <= first_cue.top() + gpui_kit::px(1.0),
            "查找卡片必须停靠在列表上方，不能盖住第一条命中：card={card:?} cue={first_cue:?}"
        );
        assert_eq!(
            app.read(cx)
                .subtitle_find_current_match(cx)
                .map(|m| m.cue_ix),
            Some(0),
            "输入查询后应定位到第一处匹配"
        );
        // 输入框聚焦时快捷键不穿透改选区/播放头。
        let before = app.read(cx).subtitle_state().unwrap().selected;
        let pos = app.read(cx).style_state().position_ms;
        window.key_down("down", false, cx);
        assert_eq!(app.read(cx).subtitle_state().unwrap().selected, before);
        assert_eq!(app.read(cx).style_state().position_ms, pos);
        assert!(app.update(cx, |app, cx| app.subtitle_text_input_focused(window, cx)));

        // 仅选区：只选中第 3 条（无 beta）时应无匹配。
        app.update(cx, |app, cx| {
            app.close_subtitle_find(window, cx);
            app.select_subtitle_cue(2, cx);
            app.open_subtitle_find(false, window, cx);
        });
        window.render_frame(cx);
        let query = app.read(cx).subtitle_find.as_ref().unwrap().query.clone();
        query.update(cx, |state, cx| state.set_value("beta", window, cx));
        app.update(cx, |app, cx| {
            if let Some(find) = app.subtitle_find.as_mut() {
                find.selection_only = true;
                find.current = 0;
            }
            cx.notify();
        });
        window.render_frame(cx);
        assert_eq!(
            window.find("se-find-count").label(),
            Some(crate::i18n::t(crate::i18n::L::SE_FIND_NO_MATCH))
        );
        // 取消仅选区后替换全部，保持样式与一步撤销。
        app.update(cx, |app, cx| {
            if let Some(find) = app.subtitle_find.as_mut() {
                find.selection_only = false;
                find.replace = true;
            }
            cx.notify();
        });
        window.render_frame(cx);
        let replacement = app
            .read(cx)
            .subtitle_find
            .as_ref()
            .unwrap()
            .replacement
            .clone();
        replacement.update(cx, |state, cx| state.set_value("BETA", window, cx));
        app.update(cx, |app, cx| {
            app.replace_subtitle_matches(true, window, cx);
            let texts: Vec<String> = app
                .subtitle_state()
                .unwrap()
                .doc
                .cues()
                .iter()
                .map(|c| c.text.clone())
                .collect();
            assert_eq!(texts, ["alpha BETA", "BETA gamma alpha", "alpha only"]);
            assert!(app.subtitle_state().unwrap().doc.cue_style(1).is_some());
            app.subtitle_undo(cx);
            let restored = &app.subtitle_state().unwrap().doc.cues()[0].text;
            assert_eq!(restored, "alpha beta", "全部替换一次撤销回原样");
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_offset_and_group_drag_clamp_and_undo_once(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = drag_scene(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.range_select(1, false);
            assert!(app.subtitle_shift_selected_times(-100_000, cx));
            let state = app.subtitle.as_ref().unwrap();
            assert_eq!(state.doc.get(0).unwrap().start_ms, 0);
            assert_eq!(state.doc.get(1).unwrap().start_ms, 1800);
            app.subtitle_undo(cx);
            assert!(app.subtitle_shift_selected_times(100_000, cx));
            let state = app.subtitle.as_ref().unwrap();
            assert_eq!(state.doc.get(1).unwrap().end_ms, 4000);
            assert_eq!(state.doc.get(2).unwrap().start_ms, 4000);
            app.subtitle_undo(cx);
            // 时间轴整组拖动：两条一起移动、撞到未选邻条被钳制、松手一次撤销。
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.range_select(1, false);
            app.begin_cue_drag(0, crate::app::subtitle_timeline::CueDragKind::Move, 0.0, cx);
            assert!(app.update_cue_drag(100.0, 1000.0, false));
            assert_eq!(app.style_state().drag_group, vec![0, 1]);
            app.finish_cue_drag(window, cx);
            let times: Vec<(u64, u64)> = app
                .subtitle_state()
                .unwrap()
                .doc
                .cues()
                .iter()
                .map(|c| (c.start_ms, c.end_ms))
                .collect();
            assert_eq!(times[0], (1200, 2200));
            assert_eq!(times[1], (3000, 4000));
            assert_eq!(times[2], (4000, 5000));
            app.subtitle_undo(cx);
            let times: Vec<(u64, u64)> = app
                .subtitle_state()
                .unwrap()
                .doc
                .cues()
                .iter()
                .map(|c| (c.start_ms, c.end_ms))
                .collect();
            assert_eq!(times[0], (200, 1200));
            assert_eq!(times[1], (2000, 3000));
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_local_preview_confirm_stale_and_missing_media(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = open_editor_with(cx, "局部.srt", FOUR_CUES);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(1);
            state.range_select(2, false);
            app.subtitle_local_start(
                crate::app::subtitle_edit::SubtitleLocalKind::Retranscribe,
                cx,
            );
            assert!(app.subtitle_local_job.is_none());
            assert!(
                app.notice
                    .as_ref()
                    .is_some_and(|n| n.kind == crate::app::NoticeKind::Warn)
            );
            app.subtitle_local_start(
                crate::app::subtitle_edit::SubtitleLocalKind::RegenerateTimeline,
                cx,
            );
            assert!(app.subtitle_local_job.is_none());
        });

        app.update(cx, |app, cx| {
            let state = app.subtitle.as_ref().unwrap();
            let original = state.doc.cues()[1..=2].to_vec();
            let doc_id = state.doc_id;
            let job_id = 99;
            app.subtitle_local_job = Some(crate::app::subtitle_edit::SubtitleLocalJob {
                job_id,
                kind: crate::app::subtitle_edit::SubtitleLocalKind::SmartSegment,
                doc_id,
                range: (1, 2),
                original: original.clone(),
                media_path: None,
            });
            let new_cues = vec![
                oneasr_core::Cue {
                    index: 1,
                    start_ms: 1100,
                    end_ms: 2000,
                    text: "二".into(),
                },
                oneasr_core::Cue {
                    index: 2,
                    start_ms: 2100,
                    end_ms: 3000,
                    text: "三合".into(),
                },
            ];
            app.on_subtitle_local_done(
                job_id,
                crate::app::subtitle_edit::SubtitleLocalKind::SmartSegment,
                doc_id,
                (1, 2),
                original,
                Ok(new_cues.into_iter().map(|c| (c, Vec::new())).collect()),
                cx,
            );
            assert!(app.subtitle_local_preview.is_some());
            assert_eq!(
                app.subtitle.as_ref().unwrap().doc.get(2).unwrap().text,
                "三"
            );
        });
        window.render_frame(cx);
        assert!(window.try_find("se-local-preview").is_some());
        assert!(
            window.try_find("subtitle-header").is_none(),
            "审阅应替换表格，不能浮在原字幕上"
        );
        assert!(window.try_find("se-review-before").is_some());
        assert!(window.try_find("se-review-after").is_some());

        // X18：审阅 seek 条目是内部命令 Button，Tab 聚焦后 Enter 可 seek 到该句起点。
        assert_eq!(
            window.find("se-review-after-0").role(),
            Some(gpui_kit::Role::Button)
        );
        app.update(cx, |app, _| app.subtitle_style.position_ms = 0);
        let expected_ms = {
            let p = app.read(cx).subtitle_local_preview.as_ref().unwrap();
            let b_range = p.changes[p.current].1.clone();
            p.new_cues[b_range.start].start_ms
        };
        let mut tab_r = false;
        for _ in 0..200 {
            if window.find("se-review-after-0").focused() == Some(true) {
                tab_r = true;
                break;
            }
            window.press("tab", cx);
        }
        assert!(tab_r, "Tab 必须能聚焦审阅 seek 条目");
        window.press("enter", cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).style_state().position_ms,
            expected_ms,
            "键盘 Enter 激活审阅条目应 seek 到该句 start_ms={expected_ms}"
        );
        // 文档在预览期间被改动：确认时判为过期并丢弃。
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.doc.set_text(1, "被改过".to_owned());
            app.confirm_subtitle_local(cx);
            assert!(app.subtitle_local_preview.is_none());
            assert_eq!(
                app.subtitle.as_ref().unwrap().doc.get(2).unwrap().text,
                "三"
            );
        });

        // 正常确认：只改选区、整段一步撤销。
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.doc.set_text(1, "二".to_owned());
            let original = state.doc.cues()[1..=2].to_vec();
            let doc_id = state.doc_id;
            let job_id = 100;
            app.subtitle_local_job = Some(crate::app::subtitle_edit::SubtitleLocalJob {
                job_id,
                kind: crate::app::subtitle_edit::SubtitleLocalKind::SmartSegment,
                doc_id,
                range: (1, 2),
                original: original.clone(),
                media_path: None,
            });
            let new_cues = vec![
                oneasr_core::Cue {
                    index: 1,
                    start_ms: 1100,
                    end_ms: 2000,
                    text: "二".into(),
                },
                oneasr_core::Cue {
                    index: 2,
                    start_ms: 2100,
                    end_ms: 3000,
                    text: "三合".into(),
                },
            ];
            app.on_subtitle_local_done(
                job_id,
                crate::app::subtitle_edit::SubtitleLocalKind::SmartSegment,
                doc_id,
                (1, 2),
                original,
                Ok(new_cues.into_iter().map(|c| (c, Vec::new())).collect()),
                cx,
            );
            app.confirm_subtitle_local(cx);
            let state = app.subtitle.as_ref().unwrap();
            assert_eq!(state.doc.len(), 4);
            assert_eq!(state.doc.get(0).unwrap().text, "一");
            assert_eq!(state.doc.get(2).unwrap().text, "三合");
            assert_eq!(state.doc.get(3).unwrap().text, "四");
            assert_eq!(state.selection_count(), 2);
            app.subtitle_undo(cx);
            assert_eq!(
                app.subtitle.as_ref().unwrap().doc.get(2).unwrap().text,
                "三"
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_quality_export_selected_and_local_style_roundtrip(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let body = "\
1
00:00:00,100 --> 00:00:01,000
短

2
00:00:00,500 --> 00:00:02,000
这一句特别特别特别特别特别特别特别特别特别长

3
00:00:02,100 --> 00:00:03,000
第三句
";
    let (app, handle) = open_editor_with(cx, "质量样式.srt", body);
    let dir = pin_data_root();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            app.toggle_subtitle_quality(cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("se-quality-panel").is_some());
        let issues = app.read(cx).subtitle_quality_issues();
        assert!(issues.iter().any(|i| i.cue_ix == 1), "{issues:?}");
        let panel = window.find("se-quality-panel").bounds();
        assert!(
            panel.bottom() <= window.find("subtitle-header").bounds().top(),
            "检查工具栏不应遮挡表头"
        );
        assert!(window.try_find("se-quality-issue-1").is_some());
        let first = issues[0].cue_ix;
        app.update(cx, |app, cx| app.jump_to_subtitle_issue(first, window, cx));
        assert_eq!(app.read(cx).subtitle_state().unwrap().selected, Some(first));

        // X18：质检跳转条是内部命令 Button（默认箭头光标），Tab 聚焦后 Enter 可触发。
        assert_eq!(
            window.find("se-quality-issue-1").role(),
            Some(gpui_kit::Role::Button)
        );
        app.update(cx, |app, cx| app.select_subtitle_cue(0, cx));
        window.render_frame(cx);
        let mut tab_q = false;
        for _ in 0..300 {
            if window.find("se-quality-issue-1").focused() == Some(true) {
                tab_q = true;
                break;
            }
            window.press("tab", cx);
        }
        assert!(tab_q, "Tab 必须能聚焦质检问题跳转条目");
        window.press("enter", cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).subtitle_state().unwrap().selected,
            Some(1),
            "键盘 Enter 激活质检条目应跳到问题句 1"
        );

        app.update(cx, |app, cx| {
            app.select_subtitle_cue(1, cx);
            app.toggle_local_style_scope(cx);
            app.apply_style_preset("box", window, cx);
        });
        {
            let app_ref = app.read(cx);
            let state = app_ref.subtitle_state().unwrap();
            assert!(state.doc.cue_style(1).is_some(), "局部覆盖落在所选条目");
            assert!(state.doc.cue_style(0).is_none(), "未选条目不动");
            assert!(state.doc.cue_style(1).unwrap().background.enabled);
            assert!(
                app_ref.effective_style().background.enabled,
                "局部样式预览取所选覆盖"
            );
            assert!(!state.doc.style().background.enabled, "全局样式未被改动");
        }
        let ass = dir.join("局部样式.ass");
        app.update(cx, |app, cx| {
            app.select_subtitle_cue(1, cx);
            app.subtitle_export_picked(
                Some(ass.clone()),
                oneasr_core::subtitle::finished::FinishedFormat::Ass,
                false,
                cx,
            );
        });
        let selected_ass = dir.join("所选.ass");
        let selected_srt = dir.join("所选.srt");
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(1);
            state.range_select(2, false);
            app.subtitle_export_picked(
                Some(selected_ass.clone()),
                oneasr_core::subtitle::finished::FinishedFormat::Ass,
                true,
                cx,
            );
            app.subtitle_export_picked(
                Some(selected_srt.clone()),
                oneasr_core::subtitle::finished::FinishedFormat::Srt,
                true,
                cx,
            );
            assert!(
                app.notice
                    .as_ref()
                    .is_some_and(|n| n.kind == crate::app::NoticeKind::Warn),
                "SRT 不保存样式时应如实提示"
            );
        });
        app.update(cx, |app, cx| {
            app.select_subtitle_cue(1, cx);
            app.subtitle_clear_selected_style(cx);
            assert!(app.subtitle_state().unwrap().doc.cue_style(1).is_none());
            app.subtitle_undo(cx);
            assert!(app.subtitle_state().unwrap().doc.cue_style(1).is_some());
        });
    })
    .unwrap();
    let ass_text = std::fs::read_to_string(dir.join("局部样式.ass")).expect("ass written");
    assert!(ass_text.contains("OneAsrCueStyles:"), "{ass_text}");
    let selected_text = std::fs::read_to_string(dir.join("所选.ass")).expect("selected ass");
    assert!(!selected_text.contains("短"), "导出所选不含未选条目");
    assert!(selected_text.contains("第三句"));
    assert!(selected_text.contains("OneAsrCueStyles:"));
    let selected_srt_text = std::fs::read_to_string(dir.join("所选.srt")).expect("selected srt");
    assert!(selected_srt_text.contains("第三句"));
    assert!(!selected_srt_text.contains("短"));
}

#[gpui_kit::test]
fn subtitle_status_bar_shows_selection_info_and_split_at_cursor(cx: &mut TestAppContext) {
    use gpui_kit::component::input::Position;
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = open_editor_with(cx, "底栏拆分.srt", FOUR_CUES);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-status-info").is_some());
        let snap = window.find("se-status-selection");
        let label = snap.label().map(str::to_owned).unwrap_or_default();
        assert!(label.contains('1'), "{label}");
        app.update(cx, |app, _cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.range_select(1, false);
        });
        window.render_frame(cx);
        let snap = window.find("se-status-selection");
        let label = snap.label().map(str::to_owned).unwrap_or_default();
        assert!(label.contains('2'), "底栏计数跟随选区：{label}");
        assert!(window.try_find("se-status-range").is_some());

        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.doc.set_cue_styles(
                &[0],
                Some(oneasr_core::subtitle::styled::AssStyle {
                    underline: true,
                    ..Default::default()
                }),
            );
            state.doc.set_text(0, "甲乙丙丁".to_owned());
            cx.notify();
        });
        app.update(cx, |app, cx| app.begin_subtitle_edit(0, window, cx));
        let (_, _, _, text_state) = app.read(cx).subtitle_edit.clone().unwrap();
        text_state.update(cx, |state, cx| {
            state.set_cursor_position(Position::new(0, 2), window, cx);
        });
        app.update(cx, |app, cx| {
            assert!(app.subtitle_split_edit_at_cursor(window, cx));
            let state = app.subtitle.as_ref().unwrap();
            assert_eq!(state.doc.len(), 5);
            assert_eq!(state.doc.get(0).unwrap().text, "甲乙");
            assert_eq!(state.doc.get(1).unwrap().text, "丙丁");
            assert!(state.doc.cue_style(0).is_some() && state.doc.cue_style(1).is_some());
            app.subtitle_undo(cx);
            let state = app.subtitle.as_ref().unwrap();
            assert_eq!(state.doc.len(), 4);
            assert_eq!(state.doc.get(0).unwrap().text, "甲乙丙丁");
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_selection_playback_loop_edges_and_context_prepare(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = open_editor_with(cx, "选区播放.srt", FOUR_CUES);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.range_select(1, false);
            // 选至末尾 / 选至开头：从锚点铺到首尾。
            app.select_subtitle_to_edge(true, cx);
            assert_eq!(
                app.subtitle_state().unwrap().selected_indices(),
                vec![0, 1, 2, 3]
            );
            app.select_subtitle_to_edge(false, cx);
            assert_eq!(app.subtitle_state().unwrap().selected_indices(), vec![0]);
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.range_select(1, false);
            app.subtitle_style.timeline.loop_cue = false;
            assert_eq!(app.active_loop_bounds(), None);
            app.play_subtitle_selection(window, cx);
            assert_eq!(app.style_state().position_ms, 100);
            assert!(app.style_state().playing);
            assert!(app.wrap_preview_tick(2000, 12_000, cx));
            assert!(!app.style_state().playing, "未循环时到选区末尾停下");
            assert_eq!(app.style_state().position_ms, 2000);
            app.subtitle_style.timeline.loop_cue = true;
            assert_eq!(app.active_loop_bounds(), Some((100, 2000)));
            app.play_subtitle_selection(window, cx);
            assert!(app.wrap_preview_tick(2000, 12_000, cx));
            assert!(app.style_state().playing, "循环时回到选区开头继续");
            assert_eq!(app.style_state().position_ms, 100);
            app.reset_preview(None, cx);
            // 右键准备选区：已在多选里保留多选，否则单选目标行。
            app.prepare_subtitle_context_selection(1, cx);
            assert_eq!(app.subtitle_state().unwrap().selection_count(), 2);
            app.prepare_subtitle_context_selection(3, cx);
            assert_eq!(app.subtitle_state().unwrap().selected_indices(), vec![3]);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_batch_split_refused_and_find_next_keeps_first_match_and_bounds(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    let body = "\
1
00:00:00,100 --> 00:00:01,000
alpha beta

2
00:00:01,100 --> 00:00:02,000
beta gamma alpha

3
00:00:02,100 --> 00:00:03,000
alpha only
";
    let (app, handle) = open_editor_with(cx, "批量拆分与查找.srt", body);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.toggle_select(2);
            app.subtitle_split_cue(cx);
            assert!(!app.subtitle_split_at_playhead(cx));
            assert_eq!(
                app.subtitle_state().unwrap().doc.len(),
                3,
                "多选时所有拆分入口都必须拒绝"
            );
            assert!(
                app.notice
                    .as_ref()
                    .is_some_and(|n| n.kind == crate::app::NoticeKind::Warn)
            );
            app.open_subtitle_find(false, window, cx);
        });
        window.render_frame(cx);
        let query = app.read(cx).subtitle_find.as_ref().unwrap().query.clone();
        query.update(cx, |state, cx| state.set_value("alpha", window, cx));
        window.render_frame(cx);
        let first = app
            .read(cx)
            .subtitle_find_current_match(cx)
            .expect("first match located on query change");
        assert_eq!(first.cue_ix, 0);
        let selection_before = app.read(cx).subtitle_state().unwrap().selected_indices();
        app.update(cx, |app, cx| {
            app.navigate_subtitle_find(false, window, cx);
        });
        let second = app
            .read(cx)
            .subtitle_find_current_match(cx)
            .expect("next match");
        assert_eq!(second.cue_ix, 1, "下一处不能跳过首个匹配后的顺序");
        assert_eq!(
            app.read(cx).subtitle_state().unwrap().selected_indices(),
            selection_before,
            "查找跳转不能改选区范围"
        );
        // 仅选区且选区里没有匹配，以及选区集合里混入越界下标：都不许越界/恐慌。
        query.update(cx, |state, cx| state.set_value("beta", window, cx));
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(2);
            state.selection.insert(99);
            if let Some(find) = app.subtitle_find.as_mut() {
                find.selection_only = true;
                find.current = 0;
            }
            app.locate_subtitle_find_first(window, cx);
            assert!(app.subtitle_find_current_match(cx).is_none());
            app.navigate_subtitle_find(false, window, cx);
            app.navigate_subtitle_find(true, window, cx);
            assert!(app.subtitle_find_current_match(cx).is_none());
            assert_eq!(app.subtitle_state().unwrap().selection_count(), 1);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_local_relink_and_uncommitted_edit_are_not_overwritten(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = open_editor_with(cx, "局部保护.srt", FOUR_CUES);
    let media = pin_data_root().join("局部保护.mp4");
    let make_preview = |app: &mut crate::app::OneAsrApp, media_path: Option<std::path::PathBuf>| {
        let state = app.subtitle.as_ref().unwrap();
        let original = state.doc.cues()[1..=2].to_vec();
        let new_cues = vec![
            oneasr_core::Cue {
                index: 1,
                start_ms: 1100,
                end_ms: 2000,
                text: "预览二".into(),
            },
            oneasr_core::Cue {
                index: 2,
                start_ms: 2100,
                end_ms: 3000,
                text: "三".into(),
            },
        ];
        app.subtitle_local_preview = Some(crate::app::subtitle_edit::SubtitleLocalPreview {
            timing_at_risk: false,
            changes: crate::app::subtitle_edit::review_changes(&original, &new_cues),
            current: 0,
            kind: crate::app::subtitle_edit::SubtitleLocalKind::SmartSegment,
            doc_id: state.doc_id,
            range: (1, 2),
            original,
            new_cues,
            karaoke: Vec::new(),
            media_path,
        });
    };
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: media.clone(),
                duration_sec: Some(4.),
                dimensions: Some((16, 9)),
                fps: Some(24.),
            });
            make_preview(app, Some(media.clone()));
            app.unlink_video(cx);
            assert!(
                app.subtitle_local_preview.is_none(),
                "媒体变化必须丢弃局部预览"
            );
            assert!(
                app.notice
                    .as_ref()
                    .is_some_and(|n| n.kind == crate::app::NoticeKind::Warn)
            );
        });

        // 非法未提交输入：确认局部结果必须中止，不能覆盖输入。
        app.update(cx, |app, _cx| make_preview(app, None));
        app.update(cx, |app, cx| {
            app.begin_subtitle_edit(1, window, cx);
        });
        let edit = app.read(cx).subtitle_edit.clone().expect("editing");
        edit.1
            .update(cx, |input, cx| input.set_value("坏时间", window, cx));
        edit.3
            .update(cx, |input, cx| input.set_value("用户正在改", window, cx));
        app.update(cx, |app, cx| {
            app.confirm_subtitle_local(cx);
            assert!(
                app.subtitle_local_preview.is_some(),
                "非法输入时不能应用预览"
            );
            assert!(app.subtitle_edit.is_some(), "未提交输入必须保留");
            assert_eq!(app.subtitle_state().unwrap().doc.get(1).unwrap().text, "二");
        });
        let edit = app.read(cx).subtitle_edit.clone().expect("editing");
        assert_eq!(edit.3.read(cx).value(), "用户正在改");
        app.update(cx, |app, cx| {
            app.cancel_subtitle_edit(cx);
            make_preview(app, None);
            app.begin_subtitle_edit(1, window, cx);
        });
        let edit = app.read(cx).subtitle_edit.clone().expect("editing");
        edit.3
            .update(cx, |input, cx| input.set_value("用户新输入", window, cx));
        app.update(cx, |app, cx| {
            app.confirm_subtitle_local(cx);
            let state = app.subtitle.as_ref().unwrap();
            assert!(app.subtitle_local_preview.is_none());
            assert_eq!(state.doc.get(1).unwrap().text, "用户新输入");
            assert!(
                app.notice
                    .as_ref()
                    .is_some_and(|n| n.kind == crate::app::NoticeKind::Warn),
                "提交用户编辑后旧预览必须判为过期"
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_karaoke_survives_shift_undo_and_noncontiguous_play_is_independent(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = open_editor_with(cx, "逐字平移.srt", FOUR_CUES);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            {
                let state = app.subtitle.as_mut().unwrap();
                let cue = state.doc.get(0).unwrap().clone();
                let mut map = (*state.karaoke).clone();
                map.insert(
                    (cue.start_ms, cue.end_ms, cue.text.clone()),
                    std::sync::Arc::from(vec![oneasr_core::subtitle::finished::KaraokeSegment {
                        duration_ms: 900,
                        text: "一".into(),
                    }]),
                );
                state.karaoke = std::sync::Arc::new(map);
                state.select_single(0);
            }
            app.subtitle_shift_selected_times(100, cx);
            {
                let state = app.subtitle.as_ref().unwrap();
                let cue = state.doc.get(0).unwrap().clone();
                assert_eq!((cue.start_ms, cue.end_ms), (200, 1100));
                assert_eq!(
                    state.highlight_range(&cue, 250),
                    Some(0..3),
                    "平移后逐字计时必须跟随新时间键"
                );
            }
            app.subtitle_undo(cx);
            {
                let state = app.subtitle.as_ref().unwrap();
                let cue = state.doc.get(0).unwrap().clone();
                assert_eq!((cue.start_ms, cue.end_ms), (100, 1000));
                assert_eq!(
                    state.highlight_range(&cue, 150),
                    Some(0..3),
                    "撤销回原时间后旧键的逐字计时仍命中"
                );
            }
            // 非连续选区：范围播放/循环禁用，普通播放不受影响。
            {
                let state = app.subtitle.as_mut().unwrap();
                state.select_single(0);
                state.toggle_select(2);
                app.subtitle_style.timeline.loop_cue = true;
                assert_eq!(app.active_loop_bounds(), None);
                assert!(!app.play_subtitle_selection(window, cx));
                assert!(!app.style_state().playing);
            }
            app.toggle_play(cx);
            assert!(app.style_state().playing, "普通播放不依赖选区连续性");
            app.stop_preview();
        });
    })
    .unwrap();
}

/// 真实带逐字计时的 ASS：两段各 500ms，起点与中途可区分。
const KARAOKE_ASS: &str = "\
[Script Info]\nTitle: karaoke\nScriptType: v4.00+\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,20,&Hffffff,&Hffffff,&H0,&H0,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,{\\k50}你好{\\k50}世界\nDialogue: 0,0:00:04.00,0:00:06.00,Default,,0,0,0,,{\\k50}再{\\k50}见\n";

fn karaoke_editor(
    cx: &mut TestAppContext,
    name: &str,
) -> (
    gpui_kit::Entity<crate::app::OneAsrApp>,
    gpui_kit::AnyWindowHandle,
) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let ass = write_srt(&dir, name, KARAOKE_ASS);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(ass), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.subtitle_focus.clone().focus(window, cx));
        window.render_frame(cx);
    })
    .expect("render karaoke editor");
    (app, handle)
}

#[gpui_kit::test]
fn cue_selection_suppresses_word_highlight_until_real_movement(cx: &mut TestAppContext) {
    use gpui_kit::AppContext as _;
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = karaoke_editor(cx, "逐字选行.ass");
    let hl = |cx: &mut gpui_kit::App| -> Option<std::ops::Range<usize>> {
        app.read(cx).karaoke_highlight_range(
            app.read(cx).subtitle_state().unwrap().doc.get(0).unwrap(),
            1_000,
        )
    };
    // 真实逐字计时存在（起点染第一个词，中途染更多），否则整条用例是假绿。
    cx.update(|cx| {
        let state = app.read(cx).subtitle_state().unwrap();
        assert_eq!(
            state.highlight_range(state.doc.get(0).unwrap(), 1_000),
            Some(0..6)
        );
        assert_eq!(
            state.highlight_range(state.doc.get(0).unwrap(), 1_700),
            Some(0..12)
        );
    });

    // 单击行：精确 seek 到 1000ms，但不染第一个词。
    cx.update_window(handle, |_, window, cx| {
        window.click("cue-0", cx);
        assert_eq!(app.read(cx).style_state().position_ms, 1_000);
        assert_eq!(app.read(cx).subtitle_state().unwrap().selected, Some(0));
        assert!(
            app.read(cx).style_state().suppress_karaoke,
            "单击选行应抑制逐字高亮"
        );
        assert_eq!(
            app.read(cx).karaoke_highlight_range(
                app.read(cx).subtitle_state().unwrap().doc.get(0).unwrap(),
                1_000,
            ),
            None,
            "单击选行应抑制逐字高亮"
        );
    })
    .expect("click row");
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(hl(cx), None, "后台任务不应恢复逐字高亮"));
    // 暂停保留抑制。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, _cx| app.stop_preview());
        window.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| assert_eq!(hl(cx), None, "暂停不应恢复逐字高亮"));

    // 双击选行（进入编辑再取消）仍精确 seek 到起点且不染色。
    cx.update_window(handle, |_, window, cx| {
        window.double_click("cue-0", cx);
        app.update(cx, |app, cx| app.cancel_subtitle_edit(cx));
        window.render_frame(cx);
        assert_eq!(app.read(cx).style_state().position_ms, 1_000);
        assert_eq!(
            app.read(cx).karaoke_highlight_range(
                app.read(cx).subtitle_state().unwrap().doc.get(0).unwrap(),
                1_000,
            ),
            None,
            "双击选行应抑制逐字高亮"
        );
    })
    .unwrap();

    // 上下键选行、上一条/下一条按钮都走选行定位。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.move_subtitle_selection(1, cx);
            let ms = app
                .subtitle_state()
                .unwrap()
                .selected
                .and_then(|ix| app.subtitle_state().unwrap().doc.get(ix))
                .map(|cue| cue.start_ms)
                .unwrap();
            app.seek_to_cue_selection(ms as i64, window, cx);
        });
        assert_eq!(app.read(cx).style_state().position_ms, 4_000);
        assert!(app.read(cx).style_state().suppress_karaoke);
        window.click("se-prev-cue", cx);
        assert_eq!(app.read(cx).style_state().position_ms, 1_000);
        assert!(app.read(cx).style_state().suppress_karaoke);
        app.update(cx, |app, cx| {
            app.move_subtitle_selection(-1, cx);
            let ms = app
                .subtitle_state()
                .unwrap()
                .selected
                .and_then(|ix| app.subtitle_state().unwrap().doc.get(ix))
                .map(|cue| cue.start_ms)
                .unwrap();
            app.seek_to_cue_selection(ms as i64, window, cx);
        });
        assert_eq!(app.read(cx).style_state().position_ms, 1_000);
        assert!(app.read(cx).style_state().suppress_karaoke);
        window.press("down", cx);
        assert_eq!(app.read(cx).style_state().position_ms, 4_000);
        assert!(app.read(cx).style_state().suppress_karaoke);
    })
    .unwrap();

    // Ctrl/Shift 扩选既不 seek 也不改变高亮。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.seek_to_cue_selection(1_000, window, cx);
        });
        assert_eq!(app.read(cx).style_state().position_ms, 1_000);
        assert_eq!(hl(cx), None);
        app.update(cx, |app, cx| app.seek_to_ms(1_700, window, cx));
        assert_eq!(hl(cx), Some(0..6), "ASS 首段 500ms，1700ms 仍唱第一词");
        app.update(cx, |app, _cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.toggle_select(1);
        });
        assert_eq!(app.read(cx).style_state().position_ms, 1_700);
        assert_eq!(hl(cx), Some(0..6), "扩选不改变高亮");
    })
    .unwrap();

    // 手动 seek 回同一毫秒也不残留抑制。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.seek_to_cue_selection(1_000, window, cx));
        assert_eq!(hl(cx), None);
        app.update(cx, |app, cx| app.seek_to_ms(1_000, window, cx));
        assert_eq!(hl(cx), Some(0..6), "手动 seek 回起点应恢复正常高亮");
    })
    .unwrap();

    // 播放头真正推进后恢复正常时间驱动高亮；暂停保留、不依赖 playing 状态。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.seek_to_cue_selection(1_000, window, cx));
        assert_eq!(hl(cx), None);
        app.update(cx, |app, _cx| {
            app.subtitle_style.playing = true;
            // 播放 tick 位置推进：清除抑制，按新时间 1700ms 点亮第一个词。
            app.subtitle_style.position_ms = 1_700;
            app.subtitle_style.suppress_karaoke = false;
        });
        assert_eq!(hl(cx), Some(0..6), "播放推进应恢复时间驱动高亮");
        app.update(cx, |app, _cx| app.stop_preview());
        assert_eq!(hl(cx), Some(0..6), "暂停保留已恢复的高亮");
        app.update(cx, |app, cx| app.seek_to_cue_selection(1_000, window, cx));
        assert_eq!(hl(cx), None, "暂停中再选行仍应抑制");
        app.update(cx, |app, _cx| app.stop_preview());
        assert_eq!(hl(cx), None, "暂停保留选行抑制");
    })
    .unwrap();

    // 切文档/媒体清理抑制态。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.seek_to_cue_selection(1_000, window, cx));
        assert!(app.read(cx).style_state().suppress_karaoke);
        app.update(cx, |app, cx| app.reset_preview(None, cx));
        assert!(!app.read(cx).style_state().suppress_karaoke);
    })
    .unwrap();

    // 单击时间轴字幕块也抑制高亮；开始播放立刻清除（不必等首帧 tick），暂停保留。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-block-0", cx);
        assert_eq!(app.read(cx).style_state().position_ms, 1_000);
        assert!(
            app.read(cx).style_state().suppress_karaoke,
            "单击时间轴块选行应抑制逐字高亮"
        );
        app.update(cx, |app, cx| app.toggle_play(cx));
        assert!(
            !app.read(cx).style_state().suppress_karaoke,
            "开始播放应立即恢复逐字高亮"
        );
        app.update(cx, |app, _cx| app.stop_preview());
        assert!(!app.read(cx).style_state().suppress_karaoke);
    })
    .unwrap();

    // 拖动波形/标尺 scrub 期间立即清除抑制（不必等松手）。
    cx.update_window(handle, |_, window, cx| {
        use gpui_kit::test::TestEventExt as _;
        app.update(cx, |app, cx| app.seek_to_cue_selection(1_000, window, cx));
        assert!(app.read(cx).style_state().suppress_karaoke);
        let bounds = window.find("se-timeline").bounds();
        let at = gpui_kit::point(
            bounds.origin.x + bounds.size.width * 0.25,
            bounds.origin.y + gpui_kit::px(60.0),
        );
        window.pointer_move(at, None, cx);
        window.pointer_down(at, gpui_kit::MouseButton::Left, cx);
        assert!(
            !app.read(cx).style_state().suppress_karaoke,
            "按下波形 scrub 应立即恢复时间驱动高亮"
        );
        let dragged = gpui_kit::point(
            bounds.origin.x + bounds.size.width * 0.3,
            bounds.origin.y + gpui_kit::px(60.0),
        );
        window.pointer_move(dragged, Some(gpui_kit::MouseButton::Left), cx);
        assert!(!app.read(cx).style_state().suppress_karaoke);
        window.pointer_up(dragged, gpui_kit::MouseButton::Left, cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn waveform_resize_drag_clamps_and_double_click_resets(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};
    let (app, handle) = karaoke_editor(cx, "波形调高.ass");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            app.read(cx)
                .style_state()
                .timeline
                .resolved_waveform_height(760.0),
            74.0
        );
        let bounds = window.find("se-wave-resize-handle").bounds();
        let start = point(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + bounds.size.height * 0.5,
        );
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Left, cx);
        let up = point(start.x, start.y - px(80.0));
        window.pointer_move(up, Some(MouseButton::Left), cx);
        window.pointer_up(up, MouseButton::Left, cx);
        window.render_frame(cx);
        let grown = app.read(cx).style_state().timeline.waveform_height_px;
        assert_eq!(grown, Some(154.0), "向上拖 80px 波形应从 74px 增到 154px");

        // 拖得过高时应被动态上限夹住，保证上方列表至少留出空间。
        let bounds = window.find("se-wave-resize-handle").bounds();
        let start = point(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + bounds.size.height * 0.5,
        );
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Left, cx);
        let far_up = point(start.x, px(10.0));
        window.pointer_move(far_up, Some(MouseButton::Left), cx);
        window.pointer_up(far_up, MouseButton::Left, cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).style_state().timeline.waveform_height_px,
            Some(crate::app::subtitle_timeline::WAVEFORM_HEIGHT_HARD_MAX_PX)
        );

        // 双击分隔线恢复默认高度。
        window.double_click("se-wave-resize-handle", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).style_state().timeline.waveform_height_px, None);
        assert_eq!(
            app.read(cx)
                .style_state()
                .timeline
                .resolved_waveform_height(760.0),
            74.0
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn timeline_block_double_click_edits_and_right_click_preserves_selection(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px};
    let (app, handle) = karaoke_editor(cx, "时间轴块交互.ass");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // 右键未选中的第 2 条：切到单选 [1] 并弹出菜单。
        right_click_at(window, "se-block-1", point(px(12.0), px(12.0)), cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).subtitle_state().unwrap().selected_indices(),
            vec![1]
        );
        let _ = window
            .within("popup-menu")
            .find_by_label(crate::i18n::t(crate::i18n::L::TR_EDIT_LINE));
        window.press("escape", cx);
        window.render_frame(cx);

        // 多选 [0, 1] 后右键已选中的第 1 条：必须保留多选。
        app.update(cx, |app, _cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.toggle_select(1);
        });
        window.render_frame(cx);
        right_click_at(window, "se-block-0", point(px(12.0), px(12.0)), cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).subtitle_state().unwrap().selected_indices(),
            vec![0, 1],
            "右键已选中的字幕块必须保留多选"
        );
        let _ = window
            .within("popup-menu")
            .find_by_label(crate::i18n::t(crate::i18n::L::SE_MERGE_SELECTED));
        window.press("escape", cx);
        window.render_frame(cx);

        // 双击字幕块：打开右侧对应条目编辑并抑制选行首词高亮。
        window.double_click("se-block-1", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_editing_ix(), Some(1));
        assert_eq!(app.read(cx).style_state().position_ms, 4_000);
        assert!(app.read(cx).style_state().suppress_karaoke);
    })
    .unwrap();
}

#[gpui_kit::test]
fn waveform_middle_drag_pans_and_zooms_with_axis_lock(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "中键拖动.srt",
        "1\n00:00:00,000 --> 00:00:02,000\nalpha\n\n2\n00:01:50,000 --> 00:02:00,000\nbeta\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.timeline.view_start_ms = 20_000;
            app.subtitle_style.timeline.view_len_ms = Some(20_000);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let bounds = window.find("se-timeline").bounds();
        let start = point(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + px(80.0),
        );
        // 水平拖拽并混入纵向微抖：锁水平平移，视口长度不变。
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Middle, cx);
        let panned = point(start.x + px(120.0), start.y + px(24.0));
        window.pointer_move(panned, Some(MouseButton::Middle), cx);
        assert!(app.read(cx).style_state().timeline.view_start_ms < 20_000);
        assert_eq!(
            app.read(cx).style_state().timeline.view_len_ms,
            Some(20_000)
        );
        window.pointer_up(panned, MouseButton::Middle, cx);
        assert_eq!(app.read(cx).style_state().timeline.middle_drag, None);

        // 纵向拖拽并混入横向抖动：锁纵向缩放，上拖放大缩短视口长度。
        let before_len = app
            .read(cx)
            .style_state()
            .timeline
            .resolved_span(120_000)
            .len;
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Middle, cx);
        let zoomed = point(start.x + px(30.0), start.y - px(120.0));
        window.pointer_move(zoomed, Some(MouseButton::Middle), cx);
        let after_len = app
            .read(cx)
            .style_state()
            .timeline
            .resolved_span(120_000)
            .len;
        assert!(
            after_len < before_len,
            "中键上拖应放大：{before_len} -> {after_len}"
        );
        window.pointer_up(zoomed, MouseButton::Middle, cx);
        assert_eq!(app.read(cx).style_state().timeline.middle_drag, None);
    })
    .unwrap();
}

#[gpui_kit::test]
fn fullscreen_hud_does_not_shift_subtitles_and_uses_tight_autohide(cx: &mut TestAppContext) {
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = karaoke_editor(cx, "全屏浮层独立.ass");
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.subtitle_style.position_ms = 1_500;
            app.enter_preview_fullscreen(window, cx);
            app.subtitle_style.fullscreen_chrome_visible = true;
        });
        // 首帧更新 fullscreen canvas 的 preview_stage_size，第二帧才按全屏尺寸排版。
        window.render_frame(cx);
        window.render_frame(cx);
        let overlay_visible = window.find("se-subtitle-overlay-text").bounds();
        // 时间码紧邻静音按钮，不再在宽屏上甩到最右端。
        let mute_right = window.find("se-mute-toggle").bounds().right();
        let clock_left = window.find("se-transport-clock").bounds().left();
        assert!(
            clock_left - mute_right < px(32.0),
            "全屏时间码应紧跟播放控制：{mute_right:?} -> {clock_left:?}"
        );

        // 隐藏上下悬浮栏后，字幕纵向位置必须完全一致（不能上下跳动）。
        app.update(cx, |app, cx| {
            app.subtitle_style.fullscreen_chrome_visible = false;
            cx.notify();
        });
        window.render_frame(cx);
        let overlay_hidden = window.find("se-subtitle-overlay-text").bounds();
        assert_eq!(
            overlay_visible.origin.y, overlay_hidden.origin.y,
            "全屏上下栏显隐不应顶动字幕：{overlay_visible:?} vs {overlay_hidden:?}"
        );

        // 原先会误锁底栏的 y=H-90 现在已在窄热区外；播放中停在底栏内仍允许超时自动隐藏。
        app.update(cx, |app, cx| {
            app.subtitle_style.playing = true;
            app.on_fullscreen_pointer_move(760.0 - 90.0, 760.0, cx);
            assert!(!app.fullscreen_hud_visible(), "H-90 不应再误触底部热区");

            app.on_fullscreen_pointer_move(760.0 - 40.0, 760.0, cx);
            assert!(app.fullscreen_hud_visible(), "进入真实底栏应唤出浮层");
            assert!(
                !app.subtitle_style.playing || app.fullscreen_hud_visible(),
                "播放中进入底栏先保持可见"
            );
            // 播放中把 chrome_visible 置 false 时，即使悬停底栏也不得再永久锁死。
            app.subtitle_style.fullscreen_chrome_visible = false;
            assert!(
                !app.fullscreen_hud_visible(),
                "播放中停在底栏内仍必须允许自动隐藏"
            );
            // 暂停时停在真实底栏内才保留可见，方便点按钮/读时间码。
            app.subtitle_style.playing = false;
            assert!(app.fullscreen_hud_visible(), "暂停且悬停在底栏内应保持可见");
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn fullscreen_hud_pin_keeps_controls_visible(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{point, px};
    use std::time::Duration;
    let (app, handle) = karaoke_editor(cx, "全屏固定控制栏.ass");
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.enter_preview_fullscreen(window, cx);
            app.subtitle_style.playing = true;
        });
        window.render_frame(cx);
        window.click("se-fs-pin", cx);
        assert!(app.read(cx).style_state().fullscreen_hud_pinned);
        // 移出热区并超过自动隐藏延时后，上下栏仍应驻留可见。
        window.pointer_move(point(px(640.), px(380.)), None, cx);
        assert!(app.read(cx).fullscreen_hud_visible());
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("se-fs-topbar").is_none());
        assert!(window.try_find("se-fs-controls").is_some());
        assert!(window.try_find("se-fs-pin").is_some());
        // 取消固定后，移出热区立刻开始退场隐藏。
        window.click("se-fs-pin", cx);
        assert!(!app.read(cx).style_state().fullscreen_hud_pinned);
        window.pointer_move(point(px(640.), px(380.)), None, cx);
        assert!(!app.read(cx).fullscreen_hud_visible());
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_multiselect_toolbar_fits_narrow_with_inspector(cx: &mut TestAppContext) {
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(&dir, "英文窄窗.srt", FOUR_CUES);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1024.0, 700.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-style-toggle", cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().inspector_open);
    })
    .unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.toggle_select(1);
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let toolbar = window.find("subtitle-toolbar").bounds();
        let slop = px(1.0);
        for id in [
            "se-merge-selected",
            "se-delete-selected",
            "se-copy-selected",
            "se-offset-selected",
            "se-tools-menu",
            "se-style-toggle",
            "se-close-subtitle",
        ] {
            let bounds = window.find(id).bounds();
            assert!(
                bounds.left() >= toolbar.left() - slop && bounds.right() <= toolbar.right() + slop,
                "{id} 在 1024 多选 + 检查器下溢出工具栏：{bounds:?} vs {toolbar:?}"
            );
        }
        let title = window.find("subtitle-doc-title").bounds();
        assert!(
            f32::from(title.size.width) >= 96.0,
            "文件名必须保留可读宽度：{title:?}"
        );
        // 旧底栏的重复操作不再渲染，操作只在主工具栏。
        assert!(window.try_find("se-selection-delete").is_none());
        assert!(window.try_find("se-selection-merge").is_none());
        assert!(window.try_find("se-delete-cue").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_cue_right_click_opens_menu_at_pointer_and_keeps_selection(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px};
    let (app, handle) = open_editor_with(cx, "右键菜单.srt", FOUR_CUES);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.toggle_select(2);
            cx.notify();
        });
        window.render_frame(cx);
        right_click_at(window, "cue-2", point(px(24.0), px(12.0)), cx);
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_some(),
            "右键应打开上下文菜单"
        );
        let menu = window.find("popup-menu").bounds();
        let cue = window.find("cue-2").bounds();
        let click = cue.origin + point(px(24.0), px(12.0));
        assert!(
            (menu.origin.x - click.x).abs() <= px(4.0),
            "右键菜单横向应贴住指针：menu={menu:?} click={click:?} cue={cue:?}"
        );
        assert!(
            click.y >= menu.top() && click.y <= menu.bottom(),
            "菜单为避开窗口下缘可上翻，但指针仍应落在菜单范围内：menu={menu:?} click={click:?}"
        );
        assert!(
            menu.bottom() <= px(760.0) + px(1.0),
            "右键菜单不能溢出窗口：{menu:?}"
        );
        assert_eq!(
            app.read(cx).subtitle_state().unwrap().selected_indices(),
            vec![0, 2],
            "右键已选中的多选行应保留多选"
        );
        assert_eq!(app.read(cx).style_state().position_ms, 0, "右键不 seek");
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_context_menu_dispatches_item_shortcut_and_closes(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{point, px};
    let (app, handle) = open_editor_with(cx, "右键快捷键.srt", FOUR_CUES);
    let mod_key = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    let copy_key = format!("{mod_key}-c");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        right_click_at(window, "cue-0", point(px(24.0), px(12.0)), cx);
        window.render_frame(cx);
        assert!(window.try_find("popup-menu").is_some());
        window.key_down(&copy_key, false, cx);
        window.render_frame(cx);
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("一".to_owned()),
            "菜单打开时按 Ctrl/Cmd+C 应复制所选字幕"
        );
    })
    .unwrap();
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_none(),
            "按快捷键执行后右键菜单必须关闭"
        );
        // Shift+End 不得被菜单普通 End 导航吞掉，而应直接触发「选至末尾」。
        right_click_at(window, "cue-1", point(px(24.0), px(12.0)), cx);
        window.render_frame(cx);
        assert!(window.try_find("popup-menu").is_some());
        window.key_down("shift-end", false, cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).subtitle_state().unwrap().selected_indices(),
            vec![1, 2, 3],
            "菜单打开时按 Shift+End 应执行选至末尾"
        );
    })
    .unwrap();
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.run_until_parked();
    cx.update_window(handle, |_, window, _| {
        assert!(window.try_find("popup-menu").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_offset_panel_steps_input_applies_once_and_resets(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = open_editor_with(cx, "偏移面板.srt", FOUR_CUES);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            app.subtitle.as_mut().unwrap().select_single(0);
            app.pick_offset_panel(true, window, cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("se-offset-card").is_some());
        // 微调按钮只改输入框，不碰文档。
        window.click("se-offset-minus", cx);
        window.render_frame(cx);
        window.click("se-offset-minus", cx);
        window.render_frame(cx);
        let input = app
            .read(cx)
            .subtitle_offset_input
            .clone()
            .expect("offset input");
        assert_eq!(input.read(cx).value(), "-200");
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .unwrap()
                .doc
                .get(0)
                .unwrap()
                .start_ms,
            100
        );
        // 取消不应用；下次打开输入重置为空。
        window.click("se-offset-cancel", cx);
        window.render_frame(cx);
        assert!(window.try_find("se-offset-card").is_none());
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .unwrap()
                .doc
                .get(0)
                .unwrap()
                .start_ms,
            100
        );
        app.update(cx, |app, cx| app.pick_offset_panel(true, window, cx));
        window.render_frame(cx);
        assert_eq!(input.read(cx).value(), "", "重新打开偏移面板必须清空旧输入");
        // Esc 同样不改数据。
        window.click("se-offset-plus", cx);
        window.render_frame(cx);
        assert_eq!(input.read(cx).value(), "100");
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("se-offset-card").is_none());
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .unwrap()
                .doc
                .get(0)
                .unwrap()
                .start_ms,
            100
        );
        // 应用一次偏移 = 一次撤销。
        app.update(cx, |app, cx| app.pick_offset_panel(true, window, cx));
        window.render_frame(cx);
        window.click("se-offset-plus", cx);
        window.render_frame(cx);
        window.click("se-offset-apply", cx);
        window.render_frame(cx);
        {
            let state = app.read(cx).subtitle_state().unwrap();
            let cue = state.doc.get(0).unwrap();
            assert_eq!((cue.start_ms, cue.end_ms), (200, 1100));
        }
        app.update(cx, |app, cx| app.subtitle_undo(cx));
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .unwrap()
                .doc
                .get(0)
                .unwrap()
                .start_ms,
            100
        );
        // 回车也只在确认时应用，且一次撤销回原样。
        // subscribe_in 需要外层事件循环才能送达，故开卡与发键分属不同 update_window。
        app.update(cx, |app, cx| {
            app.subtitle.as_mut().unwrap().select_single(3);
            app.pick_offset_panel(true, window, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let input = app
            .read(cx)
            .subtitle_offset_input
            .clone()
            .expect("offset input");
        input.update(cx, |state, cx| state.set_value("200", window, cx));
        assert!(
            gpui_kit::Focusable::focus_handle(input.read(cx), cx).is_focused(window),
            "偏移输入框应保有焦点以接收回车"
        );
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!app.read(cx).subtitle_offset_open, "回车必须关闭偏移卡");
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .unwrap()
                .doc
                .get(3)
                .unwrap()
                .start_ms,
            3300
        );
        assert!(window.try_find("se-offset-card").is_none());
        app.update(cx, |app, cx| app.subtitle_undo(cx));
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .unwrap()
                .doc
                .get(3)
                .unwrap()
                .start_ms,
            3100
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_offset_panel_fits_narrow_english_and_hides_duplicate_range(cx: &mut TestAppContext) {
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(&dir, "偏移窄窗.srt", FOUR_CUES);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.sidebar_collapsed = Some(true);
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1280.0, 680.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.range_select(1, false);
            app.subtitle_style.inspector_open = true;
            app.pick_offset_panel(true, window, cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("se-selection-count").is_some());
        let card = window.find("se-offset-card").bounds();
        let slop = px(1.0);
        assert!(
            card.left() >= px(0.0) && card.right() <= px(1280.0) + slop,
            "偏移卡溢出窗口：{card:?}"
        );
        for id in [
            "se-offset-minus",
            "se-offset-plus",
            "se-offset-cancel",
            "se-offset-apply",
        ] {
            let b = window.find(id).bounds();
            assert!(
                b.left() >= card.left() - slop && b.right() <= card.right() + slop,
                "{id} 溢出偏移卡：{b:?} vs {card:?}"
            );
        }
        let minus = window.find("se-offset-minus").bounds();
        let plus = window.find("se-offset-plus").bounds();
        assert!(minus.right() <= plus.left() + slop, "微调按钮不能重叠");
        let cancel = window.find("se-offset-cancel").bounds();
        let apply = window.find("se-offset-apply").bounds();
        assert!(cancel.right() <= apply.left() + slop, "取消/应用不能重叠");
        assert!(cancel.top() > minus.bottom(), "取消/应用应单独在下方一行");
        assert!(
            window.try_find("se-selection-range").is_none(),
            "窄列表应优先隐藏与底栏重复的时间范围"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_selection_bar_shortcuts_open_find_replace_and_quality(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = open_editor_with(cx, "选区快捷.srt", FOUR_CUES);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.range_select(1, false);
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("se-selection-find").is_some());
        assert!(window.try_find("se-selection-play").is_some());
        assert!(window.try_find("se-selection-quality").is_some());
        assert!(window.try_find("se-selection-range").is_some());
        // 查找按钮直接打开查找卡，卡内可一键展开替换。
        window.click("se-selection-find", cx);
        window.render_frame(cx);
        assert!(window.try_find("se-find-card").is_some());
        assert!(!app.read(cx).subtitle_find.as_ref().unwrap().replace);
        window.click("se-find-replace-toggle", cx);
        window.render_frame(cx);
        assert!(app.read(cx).subtitle_find.as_ref().unwrap().replace);
        assert!(window.try_find("se-find-replace-one").is_some());
        assert!(window.try_find("se-find-replace-all").is_some());
        assert!(app.read(cx).subtitle_find_input_focused(window, cx));
        app.update(cx, |app, cx| app.close_subtitle_find(window, cx));
        // 质量按钮直达质量面板。
        window.click("se-selection-quality", cx);
        window.render_frame(cx);
        assert!(window.try_find("se-quality-panel").is_some());
        window.click("se-selection-quality", cx);
        window.render_frame(cx);
        assert!(window.try_find("se-quality-panel").is_none());
        // 播放所选按钮直达范围播放。
        window.click("se-selection-play", cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().playing);
        assert_eq!(app.read(cx).style_state().position_ms, 100);
        app.update(cx, |app, _| app.stop_preview());
        // 键盘可聚焦到选区栏快捷按钮，并用 Enter 触发。
        let mut reached = false;
        for _ in 0..120 {
            window.focus_next(cx);
            window.render_frame(cx);
            if window
                .try_find("se-selection-find")
                .and_then(|el| el.focused())
                == Some(true)
            {
                reached = true;
                break;
            }
        }
        assert!(reached, "选区栏查找按钮必须可通过键盘聚焦");
        window.press("enter", cx);
        window.render_frame(cx);
        assert!(app.read(cx).subtitle_find.as_ref().is_some_and(|f| f.open));
    })
    .unwrap();
}

/// 真实按键连续校对（Alt+Down / Alt+Up）：提交当前行、进入相邻行正文编辑，
/// 播放头定位目标行；有关联媒体时重播目标条并停在条尾，时间错误与首尾不离开。
#[gpui_kit::test]
fn subtitle_alt_arrow_continues_editing_with_review_and_boundaries(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let body = "\
1
00:00:00,100 --> 00:00:01,000
一

2
00:00:01,100 --> 00:00:02,000
二

3
00:00:02,100 --> 00:00:03,000
三
";
    let (app, handle) = open_editor_with(cx, "连续校对.srt", body);
    let media = pin_data_root().join("连续校对.mp4");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, _cx| {
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: media.clone(),
                duration_sec: Some(12.0),
                dimensions: Some((16, 9)),
                fps: Some(24.0),
            });
        });
        app.update(cx, |app, cx| app.begin_subtitle_edit(1, window, cx));
        window.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_editing_ix(), Some(1));
    })
    .unwrap();
    let edit = cx.update(|cx| app.read(cx).subtitle_edit.clone().expect("editing"));
    cx.update_window(handle, |_, window, cx| {
        edit.3
            .update(cx, |input, cx| input.set_value("二改", window, cx));
        window.press("alt-down", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let state = app.read(cx).subtitle_state().unwrap();
        assert_eq!(
            state.doc.get(1).unwrap().text,
            "二改",
            "当前行应在跳转前提交"
        );
        assert_eq!(app.read(cx).subtitle_editing_ix(), Some(2));
        assert_eq!(
            app.read(cx).style_state().position_ms,
            2100,
            "播放头定位目标条开头"
        );
        assert!(
            app.read(cx).style_state().playing,
            "有关联媒体时应重播目标条"
        );
        assert_eq!(
            app.read(cx).style_state().selection_playback,
            Some((2100, 3000)),
            "目标条边界必须保留在 selection_playback"
        );
        // 到达目标条结尾（未循环）自动停下并停在条尾。
        app.update(cx, |app, cx| {
            assert!(app.wrap_preview_tick(3000, 12_000, cx));
        });
        window.render_frame(cx);
        assert!(!app.read(cx).style_state().playing);
        assert_eq!(app.read(cx).style_state().position_ms, 3000);
        assert_eq!(
            app.read(cx).subtitle_editing_ix(),
            Some(2),
            "继续停在目标条编辑"
        );
    })
    .unwrap();

    // Alt+Up 回到上一条正文编辑（不再重播提交前的行）。
    cx.update_window(handle, |_, window, cx| {
        window.press("alt-up", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_editing_ix(), Some(1));
        assert_eq!(app.read(cx).style_state().position_ms, 1100);
        assert_eq!(
            app.read(cx).style_state().selection_playback,
            Some((1100, 2000))
        );
    })
    .unwrap();

    // 非法时间：Alt+Down 不离开、不覆盖输入、不改文档。
    let edit = cx.update(|cx| app.read(cx).subtitle_edit.clone().expect("editing"));
    cx.update_window(handle, |_, window, cx| {
        edit.1
            .update(cx, |input, cx| input.set_value("坏时间", window, cx));
        edit.3
            .update(cx, |input, cx| input.set_value("草稿未提交", window, cx));
        window.press("alt-down", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_editing_ix(), Some(1));
        assert_eq!(edit.1.read(cx).value(), "坏时间", "非法时间输入保留");
        assert_eq!(edit.3.read(cx).value(), "草稿未提交", "草稿不被覆盖");
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .unwrap()
                .doc
                .get(1)
                .unwrap()
                .text,
            "二改",
            "非法时间不得写入文档"
        );
    })
    .unwrap();

    // 首尾不回绕，且保留当前输入框和草稿（连当前行也不提交）。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.cancel_subtitle_edit(cx));
        app.update(cx, |app, cx| app.begin_subtitle_edit(0, window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    let edit = cx.update(|cx| app.read(cx).subtitle_edit.clone().expect("editing"));
    cx.update_window(handle, |_, window, cx| {
        edit.3
            .update(cx, |input, cx| input.set_value("首条草稿", window, cx));
        window.press("alt-up", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_editing_ix(), Some(0), "首条不回绕");
        assert_eq!(edit.3.read(cx).value(), "首条草稿", "首条草稿保留");
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .unwrap()
                .doc
                .get(0)
                .unwrap()
                .text,
            "一",
            "无上一条时不提交当前行"
        );
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.cancel_subtitle_edit(cx));
        app.update(cx, |app, cx| app.begin_subtitle_edit(2, window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    let edit = cx.update(|cx| app.read(cx).subtitle_edit.clone().expect("editing"));
    cx.update_window(handle, |_, window, cx| {
        edit.3
            .update(cx, |input, cx| input.set_value("末条草稿", window, cx));
        window.press("alt-down", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_editing_ix(), Some(2), "末条不回绕");
        assert_eq!(edit.3.read(cx).value(), "末条草稿", "末条草稿保留");
        assert_eq!(
            app.read(cx)
                .subtitle_state()
                .unwrap()
                .doc
                .get(2)
                .unwrap()
                .text,
            "三",
            "无下一条时不提交当前行"
        );
    })
    .unwrap();
}

/// 无媒体也能连续校对；Shift+Tab 必须在三个输入框之间反向循环。
#[gpui_kit::test]
fn subtitle_alt_arrow_without_media_and_shift_tab_cycles_back(cx: &mut TestAppContext) {
    use gpui_kit::Focusable as _;
    use gpui_kit::test::TestWindowExt as _;

    let body = "\
1
00:00:00,100 --> 00:00:01,000
一

2
00:00:01,100 --> 00:00:02,000
二
";
    let (app, handle) = open_editor_with(cx, "连续校对无媒体.srt", body);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| app.begin_subtitle_edit(0, window, cx));
        window.render_frame(cx);
        let edit = app.read(cx).subtitle_edit.clone().expect("editing");
        let fields = [
            edit.1.read(cx).focus_handle(cx),
            edit.2.read(cx).focus_handle(cx),
            edit.3.read(cx).focus_handle(cx),
        ];
        assert!(fields[2].is_focused(window), "进入编辑默认聚焦正文");
        window.press("shift-tab", cx);
        window.render_frame(cx);
        assert!(fields[1].is_focused(window), "Shift+Tab 应回到结束时间");
        window.press("tab", cx);
        window.render_frame(cx);
        assert!(fields[2].is_focused(window), "Tab 应回到正文");
        window.press("alt-down", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_editing_ix(), Some(1));
        assert_eq!(app.read(cx).style_state().position_ms, 1100);
        assert!(!app.read(cx).style_state().playing, "无媒体不应播放");
        assert_eq!(app.read(cx).style_state().selection_playback, None);
        let edit = app.read(cx).subtitle_edit.clone().expect("editing");
        assert!(
            edit.3.read(cx).focus_handle(cx).is_focused(window),
            "跳转后应聚焦目标行正文"
        );
        window.press("alt-up", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_editing_ix(), Some(0));
        assert_eq!(app.read(cx).style_state().position_ms, 100);
    })
    .unwrap();
}

#[gpui_kit::test]
fn new_editor_shortcuts_replay_merge_offset_and_quality(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    let body = "\
1
00:00:00,100 --> 00:00:01,000
短

2
00:00:00,500 --> 00:00:02,000
这一句特别特别特别特别特别特别特别特别特别长

3
00:00:02,100 --> 00:00:03,000
第三句
";
    let (app, handle) = open_editor_with(cx, "新增快捷.srt", body);
    let mod_key = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            app.select_subtitle_cue(1, cx);
            app.subtitle_style.position_ms = 0;
        });
        window.key_down("r", false, cx);
        assert!(app.read(cx).style_state().playing, "R 应开始播放");
        assert_eq!(
            app.read(cx).style_state().position_ms,
            500,
            "R 应回到当前条起点"
        );
        app.update(cx, |app, _| app.stop_preview());

        let offset_key = format!("{mod_key}-t");
        window.key_down(&offset_key, false, cx);
        window.render_frame(cx);
        assert!(
            window.try_find("se-offset-card").is_some(),
            "Ctrl/Cmd+T 打开偏移面板"
        );
        window.key_down(&offset_key, false, cx);
        window.render_frame(cx);
        assert!(
            window.try_find("se-offset-card").is_none(),
            "再按一次关闭偏移面板"
        );

        app.update(cx, |app, cx| {
            let state = app.subtitle.as_mut().unwrap();
            state.select_single(0);
            state.range_select(1, false);
            cx.notify();
        });
        let merge_key = format!("{mod_key}-shift-m");
        window.key_down(&merge_key, false, cx);
        assert_eq!(
            app.read(cx).subtitle_state().unwrap().doc.len(),
            2,
            "Ctrl/Cmd+Shift+M 合并所选条目"
        );
        app.update(cx, |app, cx| app.subtitle_undo(cx));
        assert_eq!(app.read(cx).subtitle_state().unwrap().doc.len(), 3);

        let before = app.read(cx).subtitle_state().unwrap().selected;
        let issues = app.read(cx).subtitle_quality_issues();
        assert!(!issues.is_empty(), "夹具必须有质量问题");
        let expected = issues
            .iter()
            .find(|issue| before.is_none_or(|cur| issue.cue_ix > cur))
            .or_else(|| issues.first())
            .unwrap()
            .cue_ix;
        let quality_key = format!("{mod_key}-e");
        window.key_down(&quality_key, false, cx);
        window.render_frame(cx);
        assert!(
            app.read(cx).subtitle_quality_open,
            "Ctrl/Cmd+E 打开质量面板"
        );
        assert!(window.try_find("se-quality-panel").is_some());
        assert_eq!(
            app.read(cx).subtitle_state().unwrap().selected,
            Some(expected),
            "Ctrl/Cmd+E 跳到下一条质量问题"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn keymap_rebind_hot_reloads_and_invalid_input_override_is_ignored(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    let (app, handle) = open_editor_with(cx, "改键热更新.srt", FOUR_CUES);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.keybindings
                    .insert("play-toggle".to_owned(), "shift-p".to_owned());
                s.keybindings
                    .insert("cue-continue-next".to_owned(), "k".to_owned());
            });
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.key_down("space", false, cx);
        assert!(
            !app.read(cx).style_state().playing,
            "改键后旧键位应立即失效"
        );
        window.key_down("shift-p", false, cx);
        assert!(
            app.read(cx).style_state().playing,
            "改键后新键位应立即生效（无需重启）"
        );
        app.update(cx, |app, _| app.stop_preview());

        app.update(cx, |app, cx| app.begin_subtitle_edit(0, window, cx));
        window.render_frame(cx);
        window.key_down("k", false, cx);
        assert_eq!(
            app.read(cx).subtitle_editing_ix(),
            Some(0),
            "会抢走输入的危险覆盖必须被忽略，不能跳去下一条"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn shortcut_sheet_opens_from_f1_ctrl_slash_and_toolbar_and_closes(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};
    let (app, handle) = open_editor_with(cx, "快捷键一览.srt", FOUR_CUES);
    let mod_key = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.keybindings
                    .insert("play-toggle".to_owned(), "shift-p".to_owned());
            });
        });
    });
    let settle = |cx: &mut TestAppContext| {
        cx.executor()
            .advance_clock(crate::design::motion::DUR_EXIT * 2);
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
        })
        .unwrap();
    };
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.key_down("f1", false, cx);
        window.render_frame(cx);
        assert!(app.read(cx).shortcut_sheet_open, "F1 打开快捷键一览");
        assert!(window.try_find("shortcut-sheet").is_some());
        assert!(window.try_find("shortcut-sheet-title").is_some());
        for group in [
            "Playback",
            "Proofreading",
            "TimingAndSplit",
            "SelectionAndNav",
            "Global",
        ] {
            assert!(
                window.try_find(format!("shortcut-group-{group}")).is_some(),
                "快捷键一览缺少分组 {group}"
            );
        }
        assert_eq!(
            window.find("sc-record-play-toggle").label(),
            Some("Shift+P"),
            "快捷键浮层必须显示实时生效键位"
        );
        assert_eq!(
            window.find("sc-record-cue-merge").label(),
            Some(if cfg!(target_os = "macos") {
                "Cmd+Shift+M"
            } else {
                "Ctrl+Shift+M"
            })
        );
        window.key_down("escape", false, cx);
        window.render_frame(cx);
        assert!(!app.read(cx).shortcut_sheet_open, "Esc 关闭快捷键一览");
    })
    .unwrap();
    settle(cx);
    cx.update_window(handle, |_, window, cx| {
        assert!(window.try_find("shortcut-sheet").is_none());
        let slash = format!("{mod_key}-/");
        window.key_down(&slash, false, cx);
        window.render_frame(cx);
        assert!(
            app.read(cx).shortcut_sheet_open,
            "Ctrl/Cmd+/ 打开快捷键一览"
        );
        window.pointer_move(point(px(12.0), px(12.0)), None, cx);
        window.pointer_down(point(px(12.0), px(12.0)), MouseButton::Left, cx);
        window.pointer_up(point(px(12.0), px(12.0)), MouseButton::Left, cx);
        window.render_frame(cx);
        assert!(
            !app.read(cx).shortcut_sheet_open,
            "点击空白处关闭快捷键一览"
        );
    })
    .unwrap();
    settle(cx);
    cx.update_window(handle, |_, window, cx| {
        window.click("se-shortcuts", cx);
        window.render_frame(cx);
        assert!(
            app.read(cx).shortcut_sheet_open,
            "工具栏键盘按钮打开快捷键一览"
        );
        window.click("shortcut-sheet-close", cx);
        window.render_frame(cx);
        assert!(!app.read(cx).shortcut_sheet_open, "关闭按钮关闭快捷键一览");
    })
    .unwrap();
    settle(cx);
    cx.update_window(handle, |_, window, _| {
        assert!(window.try_find("shortcut-sheet").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_caret_after_short_text(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = keyboard_editor(cx, "双击句尾.srt");
    cx.update_window(handle, |_, w, cx| {
        w.double_click("cue-1", cx);
        w.render_frame(cx);
        let text = &app.read(cx).subtitle_edit.as_ref().unwrap().3;
        assert_eq!(
            text.read(cx).cursor(),
            "好的。".len(),
            "正文右侧空白应定位句尾"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_caret_split_enter(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = keyboard_editor(cx, "光标拆分.srt");
    cx.update_window(handle, |_, w, cx| {
        w.double_click("cue-1", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let text = app.read(cx).subtitle_edit.clone().unwrap().3;
        text.update(cx, |s, cx| s.set_selected_range(3..3, cx));
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let doc = &app.read(cx).subtitle_state().unwrap().doc;
        assert_eq!(doc.len(), 3, "正文中间 Enter 应拆分");
        let (a, b) = (doc.get(1).unwrap(), doc.get(2).unwrap());
        assert_eq!((a.text.as_str(), b.text.as_str()), ("好", "的。"));
        assert_eq!(a.end_ms, b.start_ms);
        assert_eq!((a.start_ms, b.end_ms), (1200, 2500));
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_caret_newline_then_apply_and_rebind(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let (app, handle) = keyboard_editor(cx, "换行与确认.srt");
    let apply = if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-enter"
    };
    cx.update_window(handle, |_, w, cx| {
        w.double_click("cue-1", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let text = app.read(cx).subtitle_edit.clone().unwrap().3;
        text.update(cx, |s, cx| s.set_selected_range(3..3, cx));
        w.press("shift-enter", cx);
        w.render_frame(cx);
        assert_eq!(text.read(cx).value().as_str(), "好\n的。");
        w.press(apply, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(app.read(cx).subtitle_edit.is_none());
        let doc = &app.read(cx).subtitle_state().unwrap().doc;
        assert_eq!(doc.len(), 2);
        assert_eq!(doc.get(1).unwrap().text, "好\n的。");
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.keybindings.insert("cue-split-edit".into(), apply.into());
            })
        });
        w.double_click("cue-1", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let text = app.read(cx).subtitle_edit.clone().unwrap().3;
        text.update(cx, |s, cx| s.set_selected_range(3..3, cx));
        w.press(apply, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_state().unwrap().doc.len(), 3);
    })
    .unwrap();
}

fn scroll_anchor_fixture(
    cx: &mut TestAppContext,
    tag: &str,
) -> (
    gpui_kit::Entity<crate::app::OneAsrApp>,
    gpui_kit::AnyWindowHandle,
) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let mut body = String::new();
    for i in 0..80 {
        let start = i * 1200;
        let end = start + if i % 5 == 0 { 500 } else { 1000 };
        let text = if i == 60 {
            format!("needle-{i} unique match")
        } else if i % 3 == 0 {
            format!("line {i} alpha\nline {i} beta")
        } else {
            format!("cue {i} text")
        };
        body.push_str(&format!(
            "{}\n{:02}:{:02}:{:02},{:03} --> {:02}:{:02}:{:02},{:03}\n{}\n\n",
            i + 1,
            start / 3600000,
            (start / 60000) % 60,
            (start / 1000) % 60,
            start % 1000,
            end / 3600000,
            (end / 60000) % 60,
            (end / 1000) % 60,
            end % 1000,
            text
        ));
    }
    let srt = write_srt(&dir, &format!("{tag}.srt"), &body);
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
        window.render_frame(cx);
    })
    .unwrap();
    (app, handle)
}

fn first_intersecting_cue(
    window: &mut gpui_kit::Window,
    count: usize,
    vp: gpui_kit::Bounds<gpui_kit::Pixels>,
) -> Option<(usize, gpui_kit::Bounds<gpui_kit::Pixels>)> {
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;
    (0..count).find_map(|ix| {
        window.try_find(format!("cue-{ix}")).and_then(|node| {
            let b = node.bounds();
            (b.bottom() > vp.top() + px(0.5) && b.top() < vp.bottom()).then_some((ix, b))
        })
    })
}

#[gpui_kit::test]
fn find_open_keeps_first_cue_fully_visible_bounds(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px};
    let (app, handle) = scroll_anchor_fixture(cx, "anchor-top");
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.toggle_subtitle_quality(cx));
        window.render_frame(cx);
        window.render_frame(cx);
        // 关掉查找之外的干扰：把第 1 条正文顶边对齐到列表视口顶边（自然滚过它的质检附加行）。
        let vp = app.read(cx).subtitle_scroll.bounds();
        let c0 = window.find("cue-0").bounds();
        let cur_off = app.read(cx).subtitle_scroll.offset().y;
        let delta = c0.top() - vp.top();
        app.read(cx).subtitle_scroll.set_offset(point(px(0.), cur_off - delta));
        window.render_frame(cx);
        let vp_before = app.read(cx).subtitle_scroll.bounds();
        let c0_before = window.find("cue-0").bounds();
        assert!((c0_before.top() - vp_before.top()).abs() <= px(0.5), "前置：cue 0 起点完整贴顶");

        // 空查询打开 find_card：不做查找跳转，只挂载面板并关闭质检面板。
        app.update(cx, |app, cx| app.open_subtitle_find(false, window, cx));
        window.render_frame(cx);
        assert!(window.try_find("se-find-card").is_some(), "find_card 已挂载");
        let vp_after = app.read(cx).subtitle_scroll.bounds();
        let c0_after = window.find("cue-0").bounds();
        let top_diff = c0_after.top() - vp_after.top();
        assert!(
            top_diff >= px(-0.5) && top_diff <= px(1.0),
            "打开查找/收起质检后第 1 行被切或偏离视口顶边：diff={top_diff:?} cue0={c0_after:?} vp={vp_after:?}"
        );
        assert!(
            (c0_after.size.height - c0_before.size.height).abs() <= px(1.0),
            "第 1 行高度不应被压缩：before={} after={}",
            f32::from(c0_before.size.height),
            f32::from(c0_after.size.height)
        );
    }).unwrap();
}

#[gpui_kit::test]
fn quality_panel_preserves_middle_and_clamps_bottom_bounds(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px};
    let (app, handle) = scroll_anchor_fixture(cx, "anchor-mid-bottom");
    let last_ix = cx.update(|cx| {
        app.read(cx)
            .subtitle_state()
            .map(|s| s.doc.len())
            .unwrap_or(0)
    }) - 1;
    cx.update_window(handle, |_, window, cx| {
        // 中间位置：首个可见 cue 的身份与相对顶边位置在挂载质检面板后保持。
        app.read(cx).subtitle_scroll.set_offset(point(px(0.), px(-520.)));
        window.render_frame(cx);
        let vp0 = app.read(cx).subtitle_scroll.bounds();
        let (anchor_ix, anchor_b0) = first_intersecting_cue(window, last_ix + 1, vp0).expect("中间有可见行");
        let rel0 = anchor_b0.top() - vp0.top();
        app.update(cx, |app, cx| app.toggle_subtitle_quality(cx));
        window.render_frame(cx);
        let vp1 = app.read(cx).subtitle_scroll.bounds();
        let anchor_b1 = window.find(format!("cue-{anchor_ix}")).bounds();
        let rel1 = anchor_b1.top() - vp1.top();
        assert!(
            (rel1 - rel0).abs() <= px(1.0),
            "打开质检后原首个可见 cue 应保持位置：cue {anchor_ix} rel {rel0:?} -> {rel1:?}"
        );
        // 修正只做一次：之后用户主动滚动 offset 不能被锚点拉回。
        app.read(cx).subtitle_scroll.set_offset(point(px(0.), px(-333.)));
        window.render_frame(cx);
        window.render_frame(cx);
        assert!((f32::from(app.read(cx).subtitle_scroll.offset().y) - -333.0).abs() <= 0.5);

        // 底部位置：滚到底后挂载质检面板，末行仍应完整贴住新视口底边而不是被推出界。
        app.read(cx).subtitle_scroll.set_offset(point(px(0.), px(-1_000_000.)));
        window.render_frame(cx);
        window.render_frame(cx);
        let vp_bot0 = app.read(cx).subtitle_scroll.bounds();
        let last_b0 = window.find(format!("cue-{last_ix}")).bounds();
        assert!((last_b0.bottom() - vp_bot0.bottom()).abs() <= px(1.5), "前置：列表已滚到底");

        app.update(cx, |app, cx| app.toggle_subtitle_quality(cx));
        window.render_frame(cx);
        let vp_bot1 = app.read(cx).subtitle_scroll.bounds();
        let last_b1 = window.find(format!("cue-{last_ix}")).bounds();
        let bottom_diff = last_b1.bottom() - vp_bot1.bottom();
        assert!(
            bottom_diff.abs() <= px(1.5) && last_b1.bottom() <= vp_bot1.bottom() + px(1.0),
            "底部 clamp 失效：last cue bottom 越过或偏离视口底边 diff={bottom_diff:?} last={last_b1:?} vp={vp_bot1:?}"
        );
    }).unwrap();
}

#[gpui_kit::test]
fn find_navigation_takes_priority_over_panel_anchor_bounds(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px};
    let (app, handle) = scroll_anchor_fixture(cx, "anchor-nav-priority");
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.toggle_subtitle_quality(cx));
        window.render_frame(cx);
        app.read(cx)
            .subtitle_scroll
            .set_offset(point(px(0.), px(-200.)));
        window.render_frame(cx);
        app.update(cx, |app, cx| app.open_subtitle_find(false, window, cx));
        let query = app.read(cx).subtitle_find.as_ref().unwrap().query.clone();
        app.update(cx, |_app, cx| {
            query.update(cx, |input, cx| input.set_value("needle-60", window, cx));
        });
        // InputEvent::Change 订阅内已触发 locate_subtitle_find_first；再显式定位一次并渲染。
        app.update(cx, |app, cx| app.locate_subtitle_find_first(window, cx));
        window.render_frame(cx);
        let vp = app.read(cx).subtitle_scroll.bounds();
        let target = window.find("cue-60").bounds();
        assert!(
            (target.center().y - vp.center().y).abs() <= px(3.0),
            "查找导航 Center 定位应优先于锚点保持：target={target:?} vp={vp:?}"
        );
    })
    .unwrap();
}

fn rects_overlap(
    a: gpui_kit::Bounds<gpui_kit::Pixels>,
    b: gpui_kit::Bounds<gpui_kit::Pixels>,
) -> bool {
    f32::from(a.right().min(b.right()) - a.left().max(b.left())) > 0.5
        && f32::from(a.bottom().min(b.bottom()) - a.top().max(b.top())) > 0.5
}

fn run_subtitle_responsive_matrix(cx: &mut TestAppContext, lang: oneasr_core::i18n::UiLang) {
    use crate::ui::subtitle_style::{CueListTier, body_layout};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px, size};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let mut body = String::new();
    for i in 0..40 {
        let start = i * 1_200;
        let end = start + 1_000;
        body.push_str(&format!(
            "{}\n{:02}:{:02}:{:02},{:03} --> {:02}:{:02}:{:02},{:03}\n第 {i} 句字幕内容 sample line {i}\n\n",
            i + 1, start / 3600000, (start / 60000) % 60, (start / 1000) % 60, start % 1000,
            end / 3600000, (end / 60000) % 60, (end / 1000) % 60, end % 1000
        ));
    }
    let srt = write_srt(&dir, &format!("matrix-{lang:?}.srt"), &body);
    cx.update(|cx| {
        oneasr_core::i18n::set_ui_lang(lang);
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 800.0);
    let mut cur_w = 1360.0_f32;
    let mut cell_no = 0_u64;

    for width in [880.0, 1000.0, 1100.0, 1280.0, 1360.0] {
        for side_mode in [None, Some(false), Some(true)] {
            for inspector_want in [false, true] {
                cell_no += 1;
                if (width - cur_w).abs() > 0.01 {
                    cx.simulate_window_resize(handle, size(px(width), px(800.0)));
                    cur_w = width;
                }
                cx.update(|cx| {
                    app.update(cx, |app, cx| {
                        app.sidebar_collapsed = side_mode;
                        cx.notify();
                    });
                });
                // 手动侧栏宽度走 spring：推进时钟到落定态，布局模型按 settled_sidebar_width 取值。
                cx.executor()
                    .advance_clock(std::time::Duration::from_millis(800));
                cx.run_until_parked();
                cx.update_window(handle, |_, window, cx| {
                    if app.read(cx).style_state().inspector_open != inspector_want {
                        window.click("se-style-toggle", cx);
                    }
                    window.render_frame(cx);
                    window.render_frame(cx);
                    app.update(cx, |app, cx| {
                        app.subtitle_scroll.set_offset(point(px(0.), px(0.)));
                        app.subtitle_focus.focus(window, cx);
                        cx.notify();
                    });
                    window.render_frame(cx);

                    let ctx_label = format!("{lang:?} w={width} side={side_mode:?} insp={inspector_want}");
                    assert_eq!(app.read(cx).style_state().inspector_open, inspector_want, "{ctx_label}");
                    let sidebar = crate::ui::chrome::settled_sidebar_width(width, side_mode, lang);
                    let expected = body_layout(width, sidebar, inspector_want, false);
                    assert!(expected.show_list, "{ctx_label} 模型必须保留列表");

                    assert!(
                        window.try_find("subtitle-list-wrap").is_some(),
                        "{ctx_label} 窄窗列表未真实挂载（列表宽应 >=360，模型 list_w={}）",
                        expected.list_w
                    );
                    let wrap = window.find("subtitle-list-wrap").bounds();
                    let header = window.find("subtitle-header").bounds();
                    assert!(
                        f32::from(wrap.size.width) >= 359.5,
                        "{ctx_label} 列表实宽低于 360：{wrap:?} expected list_w={}",
                        expected.list_w
                    );
                    assert!(
                        (f32::from(wrap.size.width) - expected.list_w).abs() <= 1.5,
                        "{ctx_label} 列表实宽 {} 与模型 {} 不一致",
                        f32::from(wrap.size.width),
                        expected.list_w
                    );
                    assert_eq!(
                        window.try_find("subtitle-col-units").is_some(),
                        expected.list_tier == CueListTier::Full,
                        "{ctx_label} 统计列档位不符"
                    );
                    window.find("cue-0");

                    let preview = window.find("se-preview-card").bounds();
                    if inspector_want {
                        let insp = window.find("se-inspector").bounds();
                        if expected.inspector_drawer {
                            assert!(
                                insp.right() <= wrap.left() + px(1.0),
                                "{ctx_label} 抽屉盖住列表：insp={insp:?} list={wrap:?}"
                            );
                            assert!(
                                insp.left() >= preview.left() - px(1.0),
                                "{ctx_label} 抽屉未附着在预览侧：insp={insp:?} preview={preview:?}"
                            );
                            window.find("se-inspector-drawer-collapse");
                            assert!(window.try_find("se-sample-box").is_some(), "{ctx_label} 抽屉缺样例预览");
                        } else {
                            assert!(insp.left() >= header.right() - px(1.0), "{ctx_label} 三栏检查器位置异常");
                        }
                    } else {
                        assert!(window.try_find("se-inspector").is_none(), "{ctx_label} 检查器应关闭");
                    }

                    // 表头、行、编辑器的双时间可编辑（精简档走紧凑时间入口）。
                    if expected.list_tier == CueListTier::Minimal {
                        window.click("cue-time-0", cx);
                        window.render_frame(cx);
                    } else {
                        window.double_click("cue-0", cx);
                        window.render_frame(cx);
                    }
                    assert!(app.read(cx).subtitle_edit.is_some(), "{ctx_label} 未进入编辑");
                    if expected.list_tier == CueListTier::Minimal {
                        let s_box = window.find("se-start-time-box").bounds();
                        let e_box = window.find("se-end-time-box").bounds();
                        let row_b = window.find("cue-0").bounds();
                        assert!(
                            s_box.left() >= row_b.left() - px(0.5) && s_box.right() <= row_b.right() + px(0.5)
                                && e_box.left() >= row_b.left() - px(0.5) && e_box.right() <= row_b.right() + px(0.5)
                                && s_box.bottom() <= e_box.top() + px(0.5),
                            "{ctx_label} 精简编辑双时间框越界或重叠：start={s_box:?} end={e_box:?} row={row_b:?}"
                        );
                    }
                    let base_s = 10_000 + cell_no * 17;
                    let base_e = base_s + 900;
                    let (st, en) = {
                        let edit = app.read(cx).subtitle_edit.as_ref().unwrap();
                        (edit.1.clone(), edit.2.clone())
                    };
                    let fmt = |ms: u64| {
                        format!("{:02}:{:02}:{:02},{:03}", ms / 3600000, (ms / 60000) % 60, (ms / 1000) % 60, ms % 1000)
                    };
                    st.update(cx, |input, cx| input.set_value(fmt(base_s), window, cx));
                    en.update(cx, |input, cx| input.set_value(fmt(base_e), window, cx));
                    app.update(cx, |app, cx| app.commit_subtitle_edit(cx));
                    window.render_frame(cx);
                    let cue0 = app.read(cx).subtitle_state().unwrap().doc.get(0).unwrap().clone();
                    assert_eq!(
                        (cue0.start_ms, cue0.end_ms),
                        (base_s, base_e),
                        "{ctx_label} 开始与结束时间都需可编辑提交"
                    );

                    // 工具栏无越界、无互相重叠。
                    let tb = window.find("subtitle-toolbar").bounds();
                    assert!(tb.left() >= px(-0.5) && tb.right() <= px(width + 1.0), "{ctx_label} toolbar 越界");
                    let tb_ids = [
                        "se-add-cue", "se-delete-cue", "se-split-cue", "se-merge-cue",
                        "se-tools-menu", "se-shortcuts", "se-style-toggle", "se-close-subtitle",
                    ];
                    let mut tb_boxes = Vec::new();
                    for id in tb_ids {
                        if let Some(node) = window.try_find(id) {
                            let b = node.bounds();
                            assert!(
                                b.left() >= tb.left() - px(1.0) && b.right() <= tb.right() + px(1.0)
                                    && b.left() >= px(-0.5) && b.right() <= px(width + 1.0),
                                "{ctx_label} {id} 超出工具栏：{b:?} vs {tb:?}"
                            );
                            for (other_id, ob) in &tb_boxes {
                                assert!(!rects_overlap(b, *ob), "{ctx_label} {id} 与 {other_id} 重叠");
                            }
                            tb_boxes.push((id, b));
                        }
                    }

                    let sel_bar = window.find("se-selection-bar").bounds();
                    assert!(sel_bar.left() >= wrap.left() - px(1.0) && sel_bar.right() <= wrap.right() + px(1.0));
                    let mut sel_boxes = Vec::new();
                    for id in ["se-selection-find", "se-selection-play", "se-selection-quality"] {
                        let b = window.find(id).bounds();
                        assert!(b.left() >= sel_bar.left() - px(0.5) && b.right() <= sel_bar.right() + px(0.5), "{ctx_label} {id} 溢出 selection_bar");
                        for (oid, ob) in &sel_boxes {
                            assert!(!rects_overlap(b, *ob), "{ctx_label} {id} 与 {oid} 重叠");
                        }
                        sel_boxes.push((id, b));
                    }

                    // 播控（完整或紧凑 + 更多菜单）所有在场控件都落在预览卡内且互不重叠。
                    let transport_ids = [
                        "se-seek-back", "se-prev-cue", "se-play-toggle", "se-next-cue",
                        "se-seek-fwd", "se-loop-cue", "se-speed-toggle", "se-mute-toggle",
                        "se-transport-clock", "se-transport-more", "se-fullscreen-toggle",
                    ];
                    let mut t_boxes = Vec::new();
                    for id in transport_ids {
                        if let Some(node) = window.try_find(id) {
                            let b = node.bounds();
                            assert!(
                                b.left() >= preview.left() - px(1.0) && b.right() <= preview.right() + px(1.0),
                                "{ctx_label} {id} 横向溢出预览：{b:?} vs {preview:?}"
                            );
                            for (oid, ob) in &t_boxes {
                                assert!(!rects_overlap(b, *ob), "{ctx_label} {id} 与 {oid} 重叠");
                            }
                            t_boxes.push((id, b));
                        }
                    }
                    if window.try_find("se-transport-more").is_some() {
                        assert!(window.try_find("se-seek-back").is_none(), "{ctx_label} 紧凑播控 ±5s 应收进菜单");

                        // 自动侧栏格顺带验证查找+替换工具栏在窄列表里不越界。
                        if side_mode.is_none() {
                            app.update(cx, |app, cx| {
                                app.open_subtitle_find(true, window, cx);
                                if let Some(find) = app.subtitle_find.as_mut() {
                                    find.replace = true;
                                }
                                cx.notify();
                            });
                            window.render_frame(cx);
                            window.render_frame(cx);
                            let fc = window.find("se-find-card").bounds();
                            assert!(fc.left() >= wrap.left() - px(1.0) && fc.right() <= wrap.right() + px(1.0), "{ctx_label} find_card 横向越界");
                            assert!(fc.bottom() <= window.find("subtitle-header").bounds().top() + px(0.5));
                            for id in ["se-find-replace-one", "se-find-replace-all", "se-find-close"] {
                                if let Some(n) = window.try_find(id) {
                                    let b = n.bounds();
                                    assert!(
                                        b.left() >= fc.left() - px(0.5) && b.right() <= fc.right() + px(0.5),
                                        "{ctx_label} {id} 超出 find_card：{b:?} vs {fc:?}"
                                    );
                                }
                            }
                            window.find("se-find-replace-all");
                            app.update(cx, |app, cx| app.close_subtitle_find(window, cx));
                            window.render_frame(cx);
                        }
                    }
                }).unwrap();
            }
        }
    }
}

#[gpui_kit::test]
fn subtitle_responsive_matrix_zh(cx: &mut TestAppContext) {
    run_subtitle_responsive_matrix(cx, oneasr_core::i18n::UiLang::Zh);
}

#[gpui_kit::test]
fn subtitle_responsive_matrix_en(cx: &mut TestAppContext) {
    run_subtitle_responsive_matrix(cx, oneasr_core::i18n::UiLang::En);
}

#[gpui_kit::test]
fn preview_drawer_close_preserves_list_edit_and_find_state(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px};
    let (app, handle) = scroll_anchor_fixture(cx, "drawer-keep-state");
    cx.simulate_window_resize(handle, gpui_kit::size(px(1000.0), px(760.0)));
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.sidebar_collapsed = Some(true);
            cx.notify();
        });
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(!app.read(cx).style_state().inspector_open);

        // 1) 列表编辑草稿在抽屉开合后保留。
        app.update(cx, |app, cx| app.begin_subtitle_edit(3, window, cx));
        window.render_frame(cx);
        let text_entity = app.read(cx).subtitle_edit.as_ref().unwrap().3.clone();
        text_entity.update(cx, |input, cx| {
            input.set_value("草稿不丢 draft", window, cx)
        });
        window.render_frame(cx);

        window.click("se-style-toggle", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().inspector_open);
        assert!(window.try_find("se-sample-box").is_some());
        let insp = window.find("se-inspector").bounds();
        let wrap = window.find("subtitle-list-wrap").bounds();
        assert!(insp.right() <= wrap.left() + px(1.0), "抽屉不能盖住列表");

        window.click("se-inspector-drawer-collapse", cx);
        window.render_frame(cx);
        assert!(!app.read(cx).style_state().inspector_open);
        let edit = app
            .read(cx)
            .subtitle_edit
            .as_ref()
            .expect("抽屉关闭后编辑态保留");
        assert_eq!(edit.0, 3);
        assert_eq!(edit.3.read(cx).value(), "草稿不丢 draft");
        assert_eq!(app.read(cx).subtitle_state().unwrap().selected, Some(3));

        app.update(cx, |app, cx| {
            app.cancel_subtitle_edit(cx);
            app.subtitle_scroll.set_offset(point(px(0.), px(-300.)));
            cx.notify();
        });
        window.render_frame(cx);

        // 2) 查找打开与查询状态、滚动位置在抽屉开合后保留。
        app.update(cx, |app, cx| app.open_subtitle_find(false, window, cx));
        let query = app.read(cx).subtitle_find.as_ref().unwrap().query.clone();
        query.update(cx, |input, cx| input.set_value("needle-60", window, cx));
        window.render_frame(cx);
        window.render_frame(cx);
        let off_before = f32::from(app.read(cx).subtitle_scroll.offset().y);

        window.click("se-style-toggle", cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().inspector_open);
        assert_eq!(
            f32::from(app.read(cx).subtitle_scroll.offset().y),
            off_before,
            "开抽屉不改列表滚动"
        );

        window.click("se-inspector-close", cx);
        window.render_frame(cx);
        assert!(!app.read(cx).style_state().inspector_open);
        let find = app
            .read(cx)
            .subtitle_find
            .as_ref()
            .expect("查找面板状态保留");
        assert!(find.open, "抽屉关闭不能关掉查找");
        assert_eq!(find.query.read(cx).value(), "needle-60");
        assert_eq!(
            f32::from(app.read(cx).subtitle_scroll.offset().y),
            off_before,
            "关抽屉不改列表滚动"
        );
        assert!(
            window.try_find("se-find-card").is_some(),
            "查找卡片仍在列表内"
        );
    })
    .unwrap();
}

fn run_narrow_mount_and_edit_check(cx: &mut TestAppContext, width: f32) {
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        &format!("narrow-mount-{width:.0}.srt"),
        "1\n00:00:00,000 --> 00:00:02,000\n第一行完整字幕内容 sample one\n\n2\n00:00:02,000 --> 00:00:04,000\n第二行字幕内容 sample two\n\n3\n00:00:04,000 --> 00:00:06,000\n第三行字幕内容 sample three\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.sidebar_collapsed = Some(false);
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
        });
    });
    let handle = open_sized_window(cx, &app, width, 800.0);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(800));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("se-style-toggle", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().inspector_open);

        // 真挂载断言放在模型断言之前：断骨恢复 show_list=false 时首先红在真实 UI 列表未挂载。
        assert!(
            window.try_find("subtitle-list-wrap").is_some(),
            "{width:.0}px 检查器打开时字幕列表未真实挂载（subtitle-list-wrap 缺失）"
        );
        let wrap = window.find("subtitle-list-wrap").bounds();
        let header = window.find("subtitle-header").bounds();
        assert!(
            f32::from(wrap.size.width) >= 359.5,
            "{width:.0}px 列表实宽 {wrap:?} < 360"
        );
        let insp = window.find("se-inspector").bounds();
        assert!(
            insp.right() <= wrap.left() + px(1.0),
            "{width:.0}px 抽屉盖住列表"
        );

        // 列表真实可操作：进入编辑并提交起止两个时间。
        let is_minimal = header.size.width < px(514.0);
        if is_minimal {
            window.click("cue-time-0", cx);
        } else {
            window.double_click("cue-0", cx);
        }
        window.render_frame(cx);
        assert!(
            app.read(cx).subtitle_edit.is_some(),
            "{width:.0}px 行未进入编辑"
        );
        let (st, en) = {
            let edit = app.read(cx).subtitle_edit.as_ref().unwrap();
            (edit.1.clone(), edit.2.clone())
        };
        st.update(cx, |input, cx| input.set_value("00:00:01,250", window, cx));
        en.update(cx, |input, cx| input.set_value("00:00:03,750", window, cx));
        app.update(cx, |app, cx| app.commit_subtitle_edit(cx));
        window.render_frame(cx);
        let cue0 = app
            .read(cx)
            .subtitle_state()
            .unwrap()
            .doc
            .get(0)
            .unwrap()
            .clone();
        assert_eq!(
            (cue0.start_ms, cue0.end_ms),
            (1250, 3750),
            "{width:.0}px 双时间编辑提交失败"
        );

        let tb = window.find("subtitle-toolbar").bounds();
        assert!(
            tb.left() >= px(-0.5) && tb.right() <= px(width + 1.0),
            "{width:.0}px 工具栏越界"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn narrow_880_mounts_list_and_edits(cx: &mut TestAppContext) {
    run_narrow_mount_and_edit_check(cx, 880.0);
}

#[gpui_kit::test]
fn narrow_1000_mounts_list_and_edits(cx: &mut TestAppContext) {
    run_narrow_mount_and_edit_check(cx, 1000.0);
}
#[gpui_kit::test]
fn timeline_pill_width_tiers_grapheme_fit_and_narrow_double_click(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "胶囊分级宽度.srt",
        "1\n00:00:01,020 --> 00:00:01,050\n窄胶囊测试\n\n\
         2\n00:00:01,300 --> 00:00:01,360\ne\u{0301}中abc混合文本\n\n\
         3\n00:00:01,600 --> 00:00:01,800\n第三段需要足够长才能触发省略号截断的中文字幕正文\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: None,
                fps: None,
                duration_sec: Some(30.),
            });
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.subtitle_focus.clone().focus(window, cx));
        window.render_frame(cx);
        let track_w = f32::from(window.find("se-timeline").bounds().size.width);
        let span_len = track_w.round().max(500.0) as u64;
        let ms_per_px = span_len as f32 / track_w;
        // 21px 内容 + 两侧 7px 手柄留白 + 2px 边框 + 2px 间隔 = 39px slot（手柄稳定显示）。
        let dur0 = (39.0 * ms_per_px).round().max(1.0) as u64;
        let dur1 = (52.0 * ms_per_px).round().max(1.0) as u64;
        let dur2 = (158.0 * ms_per_px).round().max(1.0) as u64;
        app.update(cx, |app, cx| {
            app.subtitle_style.timeline.follow_playhead = false;
            app.subtitle_style.timeline.view_start_ms = 1_000;
            app.subtitle_style.timeline.view_len_ms = Some(span_len);
            let state = app.subtitle.as_mut().unwrap();
            state.doc.set_times(0, 1_020, 1_020 + dur0).unwrap();
            state.doc.set_times(1, 1_300, 1_300 + dur1).unwrap();
            state.doc.set_times(2, 1_600, 1_600 + dur2).unwrap();
            cx.notify();
        });
        window.render_frame(cx);

        let mut content_ws = Vec::new();
        for ix in 0..3 {
            let b = window.find(format!("se-block-{ix}")).bounds();
            let has_handles = window
                .try_find(format!("se-block-{ix}-trim-start"))
                .is_some();
            let slot_w = f32::from(b.size.width) + 2.0;
            let inset = if has_handles { 7.0 } else { 1.0 };
            let cw = (slot_w - 4.0 - 2.0 * inset).max(0.0);
            content_ws.push(cw);
        }

        assert!(
            content_ws[0] < 22.0 && (content_ws[0] - 21.0).abs() <= 1.5,
            "第 0 条应精确落在 ~21px 窄胶囊档，实际 content_w={}",
            content_ws[0]
        );
        assert!(
            window.try_find("se-block-0-trim-start").is_some(),
            "21px 目标胶囊按带手柄实测宽度计算"
        );
        assert!(
            window.try_find("se-block-text-0").is_none(),
            "纯色条胶囊不得渲染文字或省略号节点"
        );

        assert!(
            (22.0..48.0).contains(&content_ws[1]),
            "第 1 条应落在 22..48px 档，实际 content_w={}",
            content_ws[1]
        );
        let mid_label = window.find("se-block-text-1").label().unwrap().to_owned();
        let full1 = "e\u{0301}中abc混合文本";
        assert!(!mid_label.is_empty(), "22..48px 应显示放得下的字素");
        assert!(
            !mid_label.contains('…'),
            "22..48px 中胶囊不画省略号：{mid_label:?}"
        );
        assert!(
            full1.starts_with(&mid_label),
            "中胶囊内容必须是原文前缀：{mid_label:?}"
        );
        let rest = &full1[mid_label.len()..];
        assert!(
            !rest.starts_with('\u{0301}') && !rest.starts_with('\u{200d}'),
            "不得切碎组合字符或 ZWJ 序列：{mid_label:?} | 剩余 {rest:?}"
        );

        assert!(
            content_ws[2] >= 48.0,
            "第 2 条应 >=48px，实际 {}",
            content_ws[2]
        );
        assert_eq!(
            window.find("se-block-text-2").label(),
            Some("第三段需要足够长才能触发省略号截断的中文字幕正文"),
            ">=48px 胶囊正常挂载完整文本并走省略号排版"
        );

        // 字素穷举在 subtitle_tracks::tests::pill_fitted_text_never_splits_graphemes_at_any_budget。

        // 窄胶囊无文字 layout 时双击仍安全打开正文编辑且光标位置合法。
        window.double_click("se-block-0", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).subtitle_editing_ix(), Some(0));
        let editing_text = app
            .read(cx)
            .subtitle_edit
            .as_ref()
            .map(|(_, _, _, input)| input.read(cx).value().to_string());
        assert_eq!(editing_text.as_deref(), Some("窄胶囊测试"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn timeline_pill_tooltip_and_drag_boundary_feedback(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};
    use std::time::Duration;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = write_srt(
        &dir,
        "拖动间隙反馈.srt",
        "1\n00:00:01,000 --> 00:00:02,000\n前一条字幕正文\n\n\
         2\n00:00:02,003 --> 00:00:03,003\n后一条完整正文\n",
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_ui_language("zh", cx);
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(crate::app::subtitle_style::LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: None,
                fps: None,
                duration_sec: Some(30.),
            });
            app.subtitle_style.timeline.follow_playhead = false;
            app.subtitle_style.timeline.snap_enabled = false;
            app.subtitle_style.timeline.view_start_ms = 1_000;
            app.subtitle_style.timeline.view_len_ms = Some(4_000);
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.hover("se-block-1", cx);
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("se-pill-tooltip").label(),
            Some("00:02.003 – 00:03.003\n后一条完整正文"),
            "胶囊 tooltip 必须给毫秒级起止时间与完整正文"
        );

        // 开始向左拖动 B 块：越过 3ms 间隙贴住 A 右端（2000ms）。
        let b = window.find("se-block-1").bounds();
        let start = point(b.origin.x + px(20.), b.origin.y + px(16.));
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Left, cx);
        let pushed = point(start.x - px(30.), start.y);
        window.pointer_move(pushed, Some(MouseButton::Left), cx);
        window.render_frame(cx);
        assert!(
            app.read(cx)
                .style_state()
                .timeline
                .cue_drag
                .is_some_and(|d| d.moved),
            "已越过死区进入拖拽"
        );
        let fb_label = window
            .find("se-drag-feedback")
            .label()
            .unwrap_or("")
            .to_owned();
        assert!(
            fb_label.contains("已紧邻上一条字幕") && fb_label.contains("00:02.000"),
            "贴住上一条时拖动反馈应给出紧邻提示与预览起点：{fb_label}"
        );

        // 往回松到精确 delta=-2ms：预览起点 2001ms、剩余间隔 1ms 且仍朝左推，无条件断言报实际剩余毫秒。
        let track_w = f32::from(window.find("se-timeline").bounds().size.width);
        let dx_for_minus_2ms = -2.0 * track_w / 4_000.0;
        window.pointer_move(
            point(start.x + px(dx_for_minus_2ms), start.y),
            Some(MouseButton::Left),
            cx,
        );
        window.render_frame(cx);
        let preview_start = app
            .read(cx)
            .style_state()
            .timeline
            .cue_drag
            .map(|d| d.preview_start_ms)
            .unwrap();
        assert_eq!(preview_start, 2_001, "delta=-2ms 时预览起点应为 2001ms");
        let gap = preview_start - 2_000;
        assert!(gap > 0, "非零剩余间隙必须实际走到");
        let fb_label = window
            .find("se-drag-feedback")
            .label()
            .unwrap_or("")
            .to_owned();
        assert!(
            fb_label.contains(&format!("{gap} ms")) && !fb_label.contains("已紧邻"),
            "剩余 {gap}ms 间隔应如实报出：{fb_label}"
        );

        // 拖动期间普通 hover tooltip 暂停（不弹 se-pill-tooltip）。
        window.hover("se-block-1", cx);
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("se-pill-tooltip").is_none(),
            "拖拽过程中不得再弹普通胶囊 tooltip"
        );
        // 松手收尾，清理拖拽状态。
        window.pointer_up(gpui_kit::point(px(5.0), px(5.0)), MouseButton::Left, cx);
        window.render_frame(cx);
        assert!(app.read(cx).style_state().timeline.cue_drag.is_none());
    })
    .unwrap();
}
