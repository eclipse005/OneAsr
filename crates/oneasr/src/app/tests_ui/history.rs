use std::path::PathBuf;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};

use super::shared::*;

fn history_entry(id: &str, name: &str) -> crate::history::HistoryEntry {
    let dir = pin_data_root().join("history").join(id);
    crate::history::HistoryEntry {
        id: id.into(),
        created_at: "2026-11-25 10:00:00".into(),
        day: "2026-11-25".into(),
        name: name.into(),
        stem: name.into(),
        source: PathBuf::from(format!("{name}.wav")),
        language: "zh".into(),
        media_sec: 12.0,
        process_sec: 3.0,
        formats: vec!["srt".to_owned()],
        dir,
        has_timeline: false,
        preset: "standard".into(),
        script: String::new(),
        beautify: false,
        has_transcript: false,
        alignment: false,
        asr_model: "0.6b".into(),
        aligner_model: "ultra".into(),
        size_bytes: 1024,
        stages: Vec::new(),
    }
}

#[gpui_kit::test]
fn history_status_bar_shows_filtered_visible_and_selected_counts(cx: &mut TestAppContext) {
    use crate::i18n::history_filter_summary_in;

    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.notice = None;
            app.screen = crate::ui::Screen::History;
            cx.notify();
        });
    });
    // 即便队列里还有自动任务，历史页底栏也只讲历史记录。
    let dir = pin_data_root();
    let media = dir.join("history-bottom-queue.wav");
    std::fs::write(&media, b"stub").unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.add_paths(vec![media], cx);
            app.screen = crate::ui::Screen::History;
            app.notice = None;
            cx.notify();
        });
        history.update(cx, |view, cx| {
            view.push_entry(history_entry("hb-alpha", "访谈 alpha"), cx);
            view.push_entry(history_entry("hb-beta", "访谈 beta"), cx);
            view.push_entry(history_entry("hb-gamma", "其他 gamma"), cx);
            view.on_toggle_row_checked("hb-alpha", true, cx);
            view.on_toggle_row_checked("hb-beta", true, cx);
        });
    });

    let lang = cx.update(|cx| app.read(cx).ui_lang());
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);
    let bottom_label = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.ensure_history_search(window, cx);
                app.notice = None;
                cx.notify();
            });
            window.render_frame(cx);
            window.render_frame(cx);
            window
                .try_find("status-message")
                .and_then(|el| el.label().map(str::to_owned))
        })
        .unwrap()
    };

    assert_eq!(
        bottom_label(cx).as_deref(),
        Some(history_filter_summary_in(lang, 3, 2).as_str()),
        "历史页底栏要显示可见 3 / 已选 2"
    );

    // 搜索过滤后可见数变 1；checked 同步保留可见项，选中数变 1。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_history_query_for_test("alpha", cx);
            app.notice = None;
            cx.notify();
        });
    });
    assert_eq!(
        bottom_label(cx).as_deref(),
        Some(history_filter_summary_in(lang, 1, 1).as_str()),
        "过滤后底栏必须同步显示可见 1 / 已选 1"
    );

    // 切回队列页：底栏显示该页队列汇总，不再是历史条数。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = crate::ui::Screen::Queue;
            app.notice = None;
            cx.notify();
        });
    });
    let expected_queue = cx.update(|cx| {
        app.read(cx)
            .queue_summary(crate::app::task::TaskPageKind::Auto)
    });
    assert_eq!(bottom_label(cx).as_deref(), Some(expected_queue.as_str()));
}
