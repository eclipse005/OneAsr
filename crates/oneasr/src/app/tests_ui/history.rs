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

#[gpui_kit::test]
fn history_detail_shows_recorded_plan_source_snapshot_and_legacy_without_guessing(
    cx: &mut TestAppContext,
) {
    use oneasr_core::ModelId;
    use oneasr_core::i18n::ui_lang;

    let app = fresh_app(cx);
    let root = pin_data_root().join("history-source-ui");
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();

    // 跑的时候是 Qwen3-ASR 0.6B + 外置 CTC；落盘后把「当前设置」改成 Ultra + TXT。
    let mut s = oneasr_core::Settings {
        output_srt: true,
        output_txt: false,
        ..oneasr_core::Settings::default()
    };
    s.select_asr_model(ModelId::Qwen3Asr06B);
    s.set_asr_timing(
        ModelId::Qwen3Asr06B,
        oneasr_core::settings::AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
    );
    let mut task = crate::app::task::Task::from_path(src.join("ext-ctc.wav"), "zh");
    task.name = "ext-ctc.wav".into();
    let out = src.join("ext-ctc.srt");
    std::fs::write(&out, "1\n00:00:00,000 --> 00:00:01,000\n字\n").unwrap();
    let plan = oneasr_core::PipelinePlan::for_transcribe(&s, &Default::default());
    let snap = crate::history::timeline_source_for_plan(&plan);
    let entry_ctc =
        crate::history::record_success(&task, &out, None, 1.0, &s, &root, snap).unwrap();

    // 同一次跑法若只是纯 TXT：快照为「无需时间轴」，全局 aligner 仍是 Ultra。
    let txt_out = src.join("txt-only.txt");
    std::fs::write(&txt_out, "纯文本\n").unwrap();
    let mut stxt = oneasr_core::Settings {
        output_srt: false,
        output_txt: true,
        ..oneasr_core::Settings::default()
    };
    stxt.select_asr_model(ModelId::Qwen3Asr06B);
    let mut ttask = crate::app::task::Task::from_path(src.join("txt-only.wav"), "zh");
    ttask.name = "txt-only.wav".into();
    let txt_snap = crate::history::timeline_source_for_plan(
        &oneasr_core::PipelinePlan::for_transcribe(&stxt, &Default::default()),
    );
    let entry_txt =
        crate::history::record_success(&ttask, &txt_out, None, 1.0, &stxt, &root, txt_snap)
            .unwrap();
    let txt_id = entry_txt.id.clone();

    // 旧记录：无 timeline_source 字段，aligner_model 写着 Ultra 但不可当成已用来源。
    let legacy_entry = {
        let dir = root.join("20260101-000000-legacy");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("meta.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "created_at": "2026-01-01 00:00:00",
                "day": "2026-01-01",
                "name": "legacy.wav",
                "stem": "legacy",
                "source": "legacy.wav",
                "language": "zh",
                "formats": ["srt"],
                "asr_model": ModelId::Qwen3Asr06B.as_str(),
                "aligner_model": ModelId::QwenAlignUltra.as_str(),
            }))
            .unwrap(),
        )
        .unwrap();
        crate::history::load_all(&root)
            .into_iter()
            .find(|e| e.id == "20260101-000000-legacy")
            .unwrap()
    };
    let legacy_id = legacy_entry.id.clone();
    let legacy_for_label = legacy_entry.clone();

    let history = cx.update(|cx| app.read(cx).history_view().clone());
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            view.push_entry(legacy_entry, cx);
            view.push_entry(entry_txt.clone(), cx);
            view.push_entry(entry_ctc.clone(), cx);
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            // 当前设置改成别的（Ultra / TXT），绝不能影响已落盘快照展示。
            app.update_settings(cx, |st| {
                st.select_asr_model(ModelId::Qwen3Asr17B);
                st.select_aligner_model(ModelId::QwenAlignUltra);
                st.output_srt = false;
                st.output_txt = true;
            });
            app.screen = crate::ui::Screen::History;
            cx.notify();
        });
    });

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let lang = ui_lang();
    let expected_ctc = crate::ui::history::history_stack_label(&entry_ctc, Some(snap), lang);
    assert_eq!(
        expected_ctc,
        "Qwen3-ASR 0.6B · CTC".to_owned(),
        "短名统一为 CTC"
    );

    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(format!("hist-row-{}", entry_ctc.id), cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("history-model-stack").label(),
            Some(expected_ctc.as_str()),
            "历史详情应按快照显示 CTC"
        );

        // 切到旧记录：不凭旧配置或当前设置猜时间轴来源。
        w.click(format!("hist-row-{legacy_id}"), cx);
        w.render_frame(cx);
        let expected_legacy =
            crate::ui::history::history_stack_label(&legacy_for_label, None, lang);
        let got_legacy = w
            .find("history-model-stack")
            .label()
            .unwrap_or("")
            .to_owned();
        assert_eq!(got_legacy, expected_legacy, "旧记录缺来源字段时不臆测");
        assert!(
            !got_legacy.contains("Ultra") && !got_legacy.contains("CTC"),
            "旧记录不得把旧 aligner_model 或当前设置展示成实际时间轴模型：{got_legacy}"
        );

        // 纯 TXT 记录：显示「无需时间轴」，不显示全局配置的 Ultra。
        w.click(format!("hist-row-{txt_id}"), cx);
        w.render_frame(cx);
        let got_txt = w
            .find("history-model-stack")
            .label()
            .unwrap_or("")
            .to_owned();
        assert!(
            got_txt.contains(crate::i18n::t(crate::i18n::L::TIMING_NONE))
                && !got_txt.contains("Ultra"),
            "{got_txt}"
        );
    })
    .expect("inspect history source labels");
}

#[gpui_kit::test]
fn history_export_exit_is_draw_only_and_real_click_reaches_underlying_control(
    cx: &mut TestAppContext,
) {
    use crate::ui::Screen;
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};

    cx.update(|cx| cx.set_reduce_motion(false));
    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let ids: Vec<String> = (0..8).map(|ix| format!("exp-exit-{ix}")).collect();
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            for id in &ids {
                view.push_entry(history_entry(id, &format!("{id}.wav")), cx);
            }
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.notice = None;
            app.screen = Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1500.0, 900.0);

    let (target_row, under_pt) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let mut rows: Vec<(String, gpui_kit::Bounds<gpui_kit::Pixels>)> = ids
                .iter()
                .map(|row_id| {
                    let b = window.find(format!("hist-row-{row_id}")).bounds();
                    (row_id.clone(), b)
                })
                .collect();
            rows.sort_by(|a, b| f32::from(a.1.origin.y).total_cmp(&f32::from(b.1.origin.y)));
            // 从中间行打开，上下都有相邻行落在浮层覆盖范围内。
            let anchor_row = rows[rows.len() / 2].0.clone();
            let anchor_elem = format!("hist-export-{anchor_row}");
            window.click(anchor_elem.clone(), cx);
            window.render_frame(cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("history-export-cancel").role(),
                Some(gpui_kit::Role::Button),
                "逻辑打开态必须挂活动 Popover 与控件角色"
            );
            assert!(window.find("history-fmt-srt").role().is_some());
            assert!(window.try_find("history-export-anchor").is_some());
            let open_panel = window.find("history-export-panel").bounds();
            let export_btns: Vec<gpui_kit::Bounds<gpui_kit::Pixels>> = ids
                .iter()
                .map(|id| window.find(format!("hist-export-{id}")).bounds())
                .collect();
            rows.iter()
                .filter(|(row_id, _)| *row_id != anchor_row)
                .find_map(|(row_id, rb)| {
                    let left = open_panel.left().max(rb.left());
                    let right = open_panel.right().min(rb.right());
                    let top = open_panel.top().max(rb.top());
                    let bottom = open_panel.bottom().min(rb.bottom());
                    if right <= left || bottom <= top {
                        return None;
                    }
                    // 取重叠区靠左的点，避开行尾的导出按钮等独立子按钮。
                    let x = (left + gpui_kit::px(16.)).min(right - gpui_kit::px(2.));
                    let y = top + (bottom - top) * 0.5;
                    let pt = gpui_kit::point(x, y);
                    if export_btns.iter().any(|eb| eb.contains(&pt)) {
                        return None;
                    }
                    assert!(rb.contains(&pt) && open_panel.contains(&pt));
                    Some((row_id.clone(), pt))
                })
                .expect("导出浮层覆盖区下应有相邻历史行可供穿透点击")
        })
        .unwrap();

    // 先推进时钟让活动 Popover 完全打开落位，再逻辑关闭。
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(300));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("history-export-anchor").is_some());
    })
    .unwrap();

    // 逻辑关闭：活动层当帧卸载，退场只留纯绘制快照；推进到退场中段动画仍在播。
    cx.update(|cx| {
        app.update(cx, |app, cx| app.dismiss_history_export(cx));
    });
    // 先渲染关闭当帧让 Presence 记录改向（与真实一帧流程一致），再推进到退场中段。
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.try_find("history-export-panel").is_some(),
            "逻辑关闭当帧纯绘制快照应立即接替活动层继续绘制"
        );
    })
    .unwrap();
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT / 4);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(history.read(cx).state().export().is_none());
        assert!(
            w.try_find("history-export-panel").is_some(),
            "退场期间纯绘制快照仍在画"
        );
        let exit_panel = w.find("history-export-panel").bounds();
        assert!(
            exit_panel.contains(&under_pt),
            "点击点应仍在退场快照覆盖范围内：panel={exit_panel:?} pt={under_pt:?}"
        );
        assert!(history.read(cx).state().selected_entries().is_empty());

        // 真实指针点击该位置（down + up）：必须穿透快照命中底下的历史行。
        w.pointer_down(under_pt, gpui_kit::MouseButton::Left, cx);
        w.pointer_up(under_pt, gpui_kit::MouseButton::Left, cx);
        w.render_frame(cx);
    })
    .unwrap();

    cx.update(|cx| {
        let checked_hit = history
            .read(cx)
            .state()
            .selected_entries()
            .iter()
            .any(|e| e.id == target_row);
        assert!(
            checked_hit,
            "退场期间真实点击必须穿透命中底层历史行 {target_row}（勾选状态未变说明被退场层拦截）"
        );
    });

    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.try_find("history-export-anchor").is_none(),
            "活动 Popover 触发层已卸载"
        );
        assert_eq!(
            w.find("history-export-cancel").role(),
            None,
            "退场按钮角色已卸载"
        );
        assert_eq!(
            w.find("history-fmt-srt").role(),
            None,
            "退场复选框角色已卸载"
        );
        for id in [
            "history-fmt-srt",
            "history-export-cancel",
            "history-export-confirm",
        ] {
            assert_eq!(w.find(id).disabled(), Some(true), "{id}");
        }
    })
    .unwrap();

    // 再关掉并推进时钟，确认退场层彻底清干净。
    cx.update(|cx| {
        app.update(cx, |app, cx| app.dismiss_history_export(cx));
    });
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT * 3);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.try_find("history-export-panel").is_none(),
            "退场结束后快照应清理卸载"
        );
    })
    .unwrap();
}
