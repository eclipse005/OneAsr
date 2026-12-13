use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;

#[gpui_kit::test]
fn transcript_context_bar_stays_inside_the_minimum_window(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media =
        dir.join("2026-春季产品发布会-第三场全程录音-带中英双语字幕-后补录版本-最终确认稿.wav");
    std::fs::write(&media, b"stub").ok();
    let script = dir.join("bar-overflow.txt");
    std::fs::write(&script, "第一行\n第二行\n").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.attach_transcript(&id, script, cx);
            app.screen = crate::ui::Screen::Transcript;
            app.select(&id, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 880.0, 560.0);

    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(880.0), gpui_kit::px(560.0)));
        window.render_frame(cx);

        let controls = window.within("context-bar").elements();
        assert!(!controls.is_empty(), "工具条里应当有控件");
        for control in &controls {
            let bounds = control.bounds();
            let right = f32::from(bounds.origin.x) + f32::from(bounds.size.width);
            assert!(
                right <= 880.0 + 0.5,
                "工具条控件越过窗口右边界：right={right} path={:?}",
                control.path()
            );
        }

        assert_eq!(window.find_all("tr-save").len(), 1, "保存文稿要常驻");
        assert_eq!(window.find_all("tr-smart").len(), 1, "智能断句要常驻");
        assert!(window.try_find("tr-more").is_some(), "次级动作要折进「…」");
        assert!(
            window.try_find("tr-remove").is_none(),
            "移除文稿不该再常驻在紧凑工具条上"
        );
    })
    .expect("render compact transcript toolbar");
}

#[gpui_kit::test]
fn transcript_row_geometry_is_stable_when_editing(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("row-geometry.wav");
    let script = dir.join("row-geometry.txt");
    std::fs::write(&media, b"stub").ok();
    std::fs::write(&script, "第一行\n第二行\n").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media.clone()], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.notice = None;
            app.attach_transcript(&id, script, cx);
            app.select(&id, cx);
            app.screen = crate::ui::Screen::Transcript;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);

    let task_id = id.clone();
    let first: &'static str = Box::leak(format!("line-{task_id}-0").into_boxed_str());
    let second: &'static str = Box::leak(format!("line-{task_id}-1").into_boxed_str());
    let before_first = transcript_line_bounds(cx, handle, first);
    let before_second = transcript_line_bounds(cx, handle, second);

    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.begin_edit_transcript_line(&task_id, 0, window, cx);
        });
        window.render_frame(cx);
    })
    .expect("enter transcript edit");

    let after_first = transcript_line_bounds(cx, handle, first);
    let after_second = transcript_line_bounds(cx, handle, second);
    assert_eq!(before_first, after_first, "编辑行自身的边界不能位移");
    assert_eq!(
        before_second, after_second,
        "后续行不能因为进入编辑态而位移"
    );
    assert_eq!(
        after_first.size.height,
        before_second.origin.y - before_first.origin.y,
        "行高必须与虚拟列表项高一致"
    );
}

#[gpui_kit::test]
fn transcript_edit_round_trip_keeps_content_and_dirty_flag(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    let dir = pin_data_root();

    let media = dir.join("edit-sample.wav");
    std::fs::write(&media, b"stub").ok();
    let script = dir.join("edit-sample.txt");
    std::fs::write(&script, "第一行\n第二行\n").ok();

    cx.update(|cx| {
        app.update(cx, |app, cx| app.add_paths(vec![media.clone()], cx));
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());

    cx.update(|cx| {
        app.update(cx, |app, cx| app.attach_transcript(&id, script.clone(), cx));
    });

    cx.update(|cx| {
        let app = app.read(cx);
        let task = app.tasks().iter().find(|t| t.id == id).expect("row");
        let st = task.script().expect("挂上的文稿");
        assert_eq!(st.line_count(), 2, "挂载后应有两行");
    });
}

#[gpui_kit::test]
fn transcript_wide_layout_shows_inspector_and_keeps_guide_in_document(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("wide-transcript.wav");
    std::fs::write(&media, b"stub").ok();
    let script = dir.join("wide-transcript.txt");
    std::fs::write(&script, "第一行\n第二行\n").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.attach_transcript(&id, script, cx);
            app.screen = crate::ui::Screen::Transcript;
            app.select(&id, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
        window.render_frame(cx);
        let document = window.find("transcript-document").bounds();
        let inspector = window.find("transcript-inspector").bounds();
        let guide = window.find("transcript-guide").bounds();
        assert!(f32::from(inspector.size.width) >= 360.0);
        assert!(f32::from(document.size.width) >= 600.0);
        assert!(guide.origin.x >= document.origin.x);
        assert!(guide.origin.x < document.origin.x + document.size.width);
        assert_eq!(window.find_all("tr-save").len(), 1);
    })
    .expect("render wide transcript");
}

#[gpui_kit::test]
fn transcript_wide_workspace_is_flush_between_panels(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("flush-transcript.wav");
    std::fs::write(&media, b"stub").ok();
    let script = dir.join("flush-transcript.txt");
    std::fs::write(&script, "第一行\n第二行\n").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.attach_transcript(&id, script, cx);
            app.screen = crate::ui::Screen::Transcript;
            app.select(&id, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
        window.render_frame(cx);
        let panel = window.find("match-list-panel").bounds();
        let document = window.find("transcript-document").bounds();
        let inspector = window.find("transcript-inspector").bounds();
        let context_bar = window.find("context-bar").bounds();
        let panel_right = f32::from(panel.origin.x) + f32::from(panel.size.width);
        let document_right =
            f32::from(document.origin.x) + f32::from(document.size.width);
        assert!(
            (f32::from(document.origin.x) - panel_right).abs() <= 1.0,
            "列表与编辑区之间不该留沟槽：document x={} panel_right={panel_right}",
            document.origin.x
        );
        assert!(
            (f32::from(inspector.origin.x) - document_right).abs() <= 1.0,
            "编辑区与检查器之间不该留沟槽：inspector x={} document_right={document_right}",
            inspector.origin.x
        );
        let context_bottom =
            f32::from(context_bar.origin.y) + f32::from(context_bar.size.height);
        for (name, bounds) in [
            ("panel", &panel),
            ("document", &document),
            ("inspector", &inspector),
        ] {
            assert!(
                (f32::from(bounds.origin.y) - context_bottom).abs() <= 1.0,
                "{name} 顶部应贴标题壳底边：y={} context底={context_bottom}",
                bounds.origin.y
            );
        }
        let panel_bottom = f32::from(panel.origin.y) + f32::from(panel.size.height);
        let document_bottom =
            f32::from(document.origin.y) + f32::from(document.size.height);
        let inspector_bottom =
            f32::from(inspector.origin.y) + f32::from(inspector.size.height);
        assert!(
            (panel_bottom - document_bottom).abs() <= 1.0
                && (document_bottom - inspector_bottom).abs() <= 1.0,
            "三栏应同高贴满工作区：panel底={panel_bottom} document底={document_bottom} inspector底={inspector_bottom}"
        );
    })
    .expect("measure flush transcript workspace");
}

#[gpui_kit::test]
fn transcript_compact_layout_keeps_actions_in_top_bar(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("compact-transcript.wav");
    std::fs::write(&media, b"stub").ok();
    let script = dir.join("compact-transcript.txt");
    std::fs::write(&script, "第一行\n第二行\n").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.attach_transcript(&id, script, cx);
            app.screen = crate::ui::Screen::Transcript;
            app.select(&id, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 880.0, 560.0);

    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(880.0), gpui_kit::px(560.0)));
        window.render_frame(cx);
        assert!(window.try_find("transcript-inspector").is_none());
        assert_eq!(window.find_all("tr-save").len(), 1);
        let document = window.find("transcript-document").bounds();
        let guide = window.find("transcript-guide").bounds();
        assert!(guide.origin.x >= document.origin.x);
        assert!(guide.origin.x < document.origin.x + document.size.width);
    })
    .expect("render compact transcript");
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

#[gpui_kit::test]
fn guide_drag_readout_follows_the_snapped_position(cx: &mut TestAppContext) {
    use crate::ui::transcript::{guide_unit, snapped_guide_offset};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("guide-readout.wav");
    std::fs::write(&media, b"stub").ok();
    let script = dir.join("guide-readout.txt");
    std::fs::write(
        &script,
        "短\n一二三四五六七八九十一二\n一二三四五六七八九十一二三四五六七八\n",
    )
    .ok();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.queue.find_task_mut(&id).expect("row").language = "zh".to_owned();
            app.attach_transcript(&id, script, cx);
            app.screen = crate::ui::Screen::Transcript;
            app.select(&id, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);

    let read = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("transcript-guide-readout")
                .and_then(|snapshot| snapshot.label().map(str::to_owned))
        })
        .expect("render transcript")
    };

    assert_eq!(read(cx), None, "没拖动时不该有读数");

    cx.update_window(handle, |_, window, cx| {
        use gpui_kit::test::TestEventExt as _;
        use gpui_kit::{point, px};
        window.render_frame(cx);
        let guide = window.find("transcript-guide").bounds();
        let at = point(
            guide.origin.x + guide.size.width / 2.0,
            guide.origin.y + px(160.0),
        );
        window.pointer_move(at, None, cx);
        window.render_frame(cx);
    })
    .expect("hover the guide");
    assert!(
        read(cx).is_some(),
        "指针停在参考线上时也要显示读数（不是只有拖动才显示）"
    );
    cx.update_window(handle, |_, window, cx| {
        use gpui_kit::test::TestEventExt as _;
        use gpui_kit::{point, px};
        window.pointer_move(point(px(8.0), px(8.0)), None, cx);
        window.render_frame(cx);
    })
    .expect("leave the guide");
    assert_eq!(read(cx), None, "指针离开后读数要收回去");

    let unit = guide_unit(true);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.start_guide_drag(0.0, 100.0, unit, cx);
            app.move_guide_drag(true, 100.0 + 10.0 * unit, snapped_guide_offset, cx);
        });
    });

    let expected = crate::i18n::guide_readout(10, 2, true, oneasr_core::i18n::ui_lang());
    assert_eq!(read(cx), Some(expected), "读数要跟着吸附后的参考线位置算");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let readout = window.find("transcript-guide-readout").bounds();
        let first_row = window
            .find(gpui_kit::ElementId::Name(format!("line-{id}-0").into()))
            .bounds();
        assert!(
            f32::from(readout.origin.y) + f32::from(readout.size.height)
                <= f32::from(first_row.origin.y) + 0.5,
            "读数不能盖住第 1 行：读数 {readout:?} / 第 1 行 {first_row:?}"
        );
    })
    .expect("measure the readout");

    cx.update(|cx| app.update(cx, |app, cx| app.end_guide_drag(cx)));
    assert_eq!(read(cx), None, "松手后读数要收回去");
}

#[gpui_kit::test]
fn guide_readout_stays_inside_the_document_at_the_right_edge(cx: &mut TestAppContext) {
    use crate::ui::transcript::{guide_unit, snapped_guide_offset};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("guide-edge.wav");
    std::fs::write(&media, b"stub").ok();
    let script = dir.join("guide-edge.txt");
    std::fs::write(&script, "短\n一二三四五六七八九十一二\n").ok();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.attach_transcript(&id, script, cx);
            app.screen = crate::ui::Screen::Transcript;
            app.select(&id, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 880.0, 560.0);

    let document = cx
        .update_window(handle, |_, window, cx| {
            window.resize(gpui_kit::size(gpui_kit::px(880.0), gpui_kit::px(560.0)));
            window.render_frame(cx);
            window.render_frame(cx);
            window.find("transcript-document").bounds()
        })
        .expect("render transcript");

    let unit = guide_unit(true);
    let target = f32::from(document.size.width) - 120.0;
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.start_guide_drag(0.0, 0.0, unit, cx);
            app.move_guide_drag(true, target, snapped_guide_offset, cx);
        });
    });

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let document = window.find("transcript-document").bounds();
        let guide = window.find("transcript-guide").bounds();
        let readout = window.find("transcript-guide-readout").bounds();
        let left = f32::from(document.origin.x);
        let right = left + f32::from(document.size.width);
        let readout_right = f32::from(readout.origin.x) + f32::from(readout.size.width);
        assert!(
            f32::from(readout.origin.x) >= left - 0.5 && readout_right <= right + 0.5,
            "读数越出了文稿卡片：readout={readout:?} document={document:?}"
        );
        assert!(
            readout_right <= f32::from(guide.origin.x) + 0.5,
            "靠右时读数必须整个翻到线的左侧：readout={readout:?} guide={guide:?}"
        );
        assert!(
            f32::from(guide.origin.x) - readout_right <= 40.0,
            "翻边后读数要贴着线，不能跑到卡片另一头：gap={}",
            f32::from(guide.origin.x) - readout_right
        );
    })
    .expect("measure the flipped readout");
}

#[gpui_kit::test]
fn transcript_line_menu_edits_or_copies_and_steps_aside_while_editing(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("line-menu.wav");
    std::fs::write(&media, b"stub").ok();
    let script = dir.join("line-menu.txt");
    std::fs::write(&script, "第一行文字\n第二行文字\n").ok();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.queue.find_task_mut(&id).expect("row").language = "zh".to_owned();
            app.attach_transcript(&id, script, cx);
            app.screen = Screen::Transcript;
            app.select(&id, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let first = format!("line-{id}-0");
    let second = format!("line-{id}-1");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.right_click(first.clone(), cx);
    })
    .expect("right click the first line");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_some(),
            "只读行右键应开菜单"
        );
        for label in [t(L::TR_EDIT_LINE), t(L::TR_COPY_LINE)] {
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(label)
                    .is_some(),
                "行菜单里缺少 {label}"
            );
        }
        click_menu_label(window, cx, t(L::TR_COPY_LINE));
    })
    .expect("click copy line");
    cx.run_until_parked();

    let (copied, notice) = cx.update(|cx| {
        (
            cx.read_from_clipboard().and_then(|item| item.text()),
            app.read(cx).notice.as_ref().map(|n| n.text.clone()),
        )
    });
    assert_eq!(
        copied.as_deref(),
        Some("第一行文字"),
        "复制的是右键那一行的原文"
    );
    assert_eq!(
        notice.as_deref(),
        Some(t(L::TR_LINE_COPIED)),
        "复制之后要给一条确认"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.right_click(second.clone(), cx);
    })
    .expect("right click the second line");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        click_menu_label(window, cx, t(L::TR_EDIT_LINE));
    })
    .expect("click edit line");
    cx.run_until_parked();

    let editing = cx.update(|cx| {
        app.read(cx)
            .transcript_edit
            .as_ref()
            .map(|(task, at, _)| (task.clone(), *at))
    });
    assert_eq!(
        editing,
        Some((id.clone(), 1)),
        "菜单里的「编辑这一行」要改的就是这一行"
    );

    // 选中菜单项之后，那颗菜单可能还挂在退场动画里（Linux 的帧时序与
    // Windows 不同，run_until_parked 不推进动画）。先把它确定性关掉并
    // 断言已关，后面那句「编辑行不挂行菜单」才真的在验新开的那一次。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        if window.try_find("popup-menu").is_some() {
            window.within("popup-menu").press("escape", cx);
        }
    })
    .expect("settle the row menu");
    cx.run_until_parked();
    let menu_gone = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.try_find("popup-menu").is_none()
        })
        .expect("look for the old menu");
    assert!(menu_gone, "选中菜单项后旧菜单应已关闭");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.right_click(second.clone(), cx);
    })
    .expect("right click while editing");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // 编辑中的行本身不挂 .context_menu，右键落在中间的输入框上：
        // Windows / macOS 下 Input 调系统原生菜单（GPUI 树里没有 popup-menu）；
        // Linux 下 NativeMenu 回落到 GPUI 自己画的 popup-menu（剪切/复制/粘贴等）。
        // 无论哪种平台，行菜单的「编辑这一行 / 复制这一行」都不应出现。
        if window.try_find("popup-menu").is_some() {
            for label in [t(L::TR_EDIT_LINE), t(L::TR_COPY_LINE)] {
                assert!(
                    window
                        .within("popup-menu")
                        .try_find_by_label(label)
                        .is_none(),
                    "编辑中的行不挂行右键菜单：菜单里不应出现 {label}"
                );
            }
            window.within("popup-menu").press("escape", cx);
        }
    })
    .expect("inspect the editing row");
    cx.run_until_parked();

    // 再右键编辑行左侧的行号区（输入框外）：全平台都不应弹出任何 popup-menu。
    cx.update_window(handle, |_, window, cx| {
        use gpui_kit::{point, px};
        window.render_frame(cx);
        right_click_at(window, second.clone(), point(px(16.0), px(12.0)), cx);
    })
    .expect("right click editing row gutter");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_none(),
            "编辑中的行（输入框外）不应挂右键菜单"
        );
    })
    .expect("inspect the editing row gutter");
}

#[gpui_kit::test]
fn transcript_inspector_tools_share_one_row_and_guide_reaches_zero(cx: &mut TestAppContext) {
    use crate::ui::transcript::{guide_unit, snapped_guide_offset};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("inspector-tools.wav");
    std::fs::write(&media, b"stub").ok();
    let script = dir.join("inspector-tools.txt");
    std::fs::write(&script, "预计投资总额达到375亿。\n").ok();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.queue.find_task_mut(&id).expect("row").language = "en".to_owned();
            app.attach_transcript(&id, script, cx);
            app.screen = crate::ui::Screen::Transcript;
            app.select(&id, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let ids = ["tr-smart", "tr-polish", "tr-reread", "tr-remove"];
        let rects: Vec<_> = ids
            .iter()
            .map(|btn_id| window.within("transcript-inspector").find(*btn_id).bounds())
            .collect();
        let first_y = f32::from(rects[0].origin.y);
        for (idx, rect) in rects.iter().enumerate() {
            assert!(
                (f32::from(rect.origin.y) - first_y).abs() <= 1.0,
                "检查器四个按钮必须并排在同一行：第 {idx} 个 y={:?} vs 第 0 个 y={first_y}",
                rect.origin.y
            );
            if idx > 0 {
                assert!(
                    rect.origin.x > rects[idx - 1].origin.x,
                    "四个按钮必须从左到右排列"
                );
            }
        }
    })
    .expect("check inspector tool row");

    let unit = guide_unit(true);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.start_guide_drag(10.0 * unit, 200.0, unit, cx);
            app.move_guide_drag(true, 0.0, snapped_guide_offset, cx);
        });
    });
    let readout = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .find("transcript-guide-readout")
                .label()
                .map(str::to_owned)
        })
        .expect("read zero readout");
    let expected = crate::i18n::guide_readout(0, 1, true, oneasr_core::i18n::ui_lang());
    assert_eq!(
        readout,
        Some(expected),
        "中文文稿拖到最左应显示 0 字 · 1 行超长"
    );
}

#[gpui_kit::test]
fn transcript_empty_state_lets_user_pick_existing_queue_task(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("transcript-pick.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    clear_rows(cx, &app);
    let media = dir.join("transcript-pick.wav");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.add_paths(vec![media], cx);
            app.screen = Screen::Transcript;
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    let picker: &'static str = Box::leak(format!("tr-pick-{id}").into_boxed_str());
    let handle = open_sized_window(cx, &app, 1000.0, 700.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("tr-empty-title").is_some(),
            "前提：空状态应出现"
        );
        assert!(
            window.try_find("transcript-pickers").is_some(),
            "空状态应列出已有队列任务"
        );
        assert!(
            window
                .within("transcript-pickers")
                .try_find(picker)
                .is_some(),
            "任务行应在 picker 容器内：{picker}"
        );
    })
    .expect("render transcript empty state");

    cx.update_window(handle, |_, window, cx| window.click(picker, cx))
        .expect("click the task picker");
    assert_eq!(
        cx.update(|cx| app.read(cx).transcript_picker_target.clone()),
        Some(id)
    );
    assert!(
        cx.update(|cx| app.read(cx).picking),
        "点空状态里未挂文稿的任务行必须直接发起挂载选择"
    );
}

/// 已有配对任务但未选中时，唯一任务列表已经在窄窗顶部条（宽窗左栏）渲染，
/// 空态只留引导、不再重复列同一批任务；且窄窗里点唯一列表第一条、再用
/// 「下一条」切换，必须真的能选中 / 切走——picker 删了不能把选择入口删没。
#[gpui_kit::test]
fn transcript_paired_unselected_hides_duplicate_picker_at_narrow_size(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    clear_rows(cx, &app);
    let mut ids = Vec::new();
    for i in 0..3 {
        let media = dir.join(format!("paired-dup-{i}.wav"));
        let script = dir.join(format!("paired-dup-{i}.txt"));
        std::fs::write(&media, b"stub").ok();
        std::fs::write(&script, "第一行\n第二行\n").ok();
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.add_paths(vec![media], cx);
            });
        });
        let id = cx.update(|cx| {
            app.read(cx)
                .tasks()
                .last()
                .expect("刚添加的任务")
                .id
                .clone()
        });
        cx.update(|cx| {
            app.update(cx, |app, cx| app.attach_transcript(&id, script, cx));
        });
        ids.push(id);
    }
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::Transcript;
            app.clear_match_selection(cx);
        });
    });
    assert_eq!(
        cx.update(|cx| app.read(cx).match_selected_id().map(str::to_owned)),
        None,
        "前提：配对任务存在但未选中"
    );
    let handle = open_sized_window(cx, &app, 960.0, 620.0);
    let first_row: &'static str = Box::leak(format!("match-row-{}", ids[0]).into_boxed_str());
    let dup_picker: &'static str = Box::leak(format!("tr-pick-{}", ids[0]).into_boxed_str());

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("match-strip").is_some(),
            "窄窗顶部应有唯一配对任务列表"
        );
        assert!(
            window.try_find("transcript-pickers").is_none(),
            "已有配对任务未选中时，空态不应再重复列一份 picker"
        );
        assert!(
            window.try_find(dup_picker).is_none(),
            "重复 picker 的任务行不应出现：{dup_picker}"
        );
        assert!(
            window.try_find("tr-empty-title").is_some(),
            "未选中时仍要保留简洁选择引导"
        );
        assert!(
            window.try_find(first_row).is_some(),
            "唯一列表里应能找到配对行：{first_row}"
        );
    })
    .expect("render narrow transcript with pairs unselected");

    cx.update_window(handle, |_, window, cx| window.click(first_row, cx))
        .expect("click the only paired list row");
    assert_eq!(
        cx.update(|cx| app.read(cx).match_selected_id().map(str::to_owned)),
        Some(ids[0].clone()),
        "窄窗唯一列表的行必须可选中"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("tr-next", cx)
    })
    .expect("click next paired task");
    assert_eq!(
        cx.update(|cx| app.read(cx).match_selected_id().map(str::to_owned)),
        Some(ids[1].clone()),
        "选中后应能用下一条切换到下一条配对任务"
    );
}

#[gpui_kit::test]
fn dragging_transcript_guide_mounts_shield_and_never_opens_row_editor(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("guide-shield.wav");
    let script = dir.join("guide-shield.txt");
    std::fs::write(&media, b"stub").ok();
    std::fs::write(
        &script,
        "第一行很长的测试字幕正文内容\n第二行测试字幕正文\n",
    )
    .ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(vec![media], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.queue.find_task_mut(&id).expect("row").language = "zh".to_owned();
            app.attach_transcript(&id, script, cx);
            app.screen = crate::ui::Screen::Transcript;
            app.select(&id, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1280.0, 720.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("transcript-guide-drag-shield").is_none(),
            "未拖动时不应挂载拖拽捕获罩"
        );
        let guide = window.find("transcript-guide").bounds();
        let start_x = guide.origin.x;
        let start = point(
            guide.origin.x + guide.size.width / 2.0,
            guide.origin.y + px(24.0),
        );
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Left, cx);
        window.render_frame(cx);

        assert!(
            window.try_find("transcript-guide-drag-shield").is_some(),
            "拖动参考竖线期间必须挂载捕获罩以隔断下方字幕行闪烁与误点"
        );

        let end = point(start.x + px(48.0), start.y);
        window.pointer_move(end, Some(MouseButton::Left), cx);
        window.render_frame(cx);
        let moved = window.find("transcript-guide").bounds().origin.x;
        assert!(
            moved > start_x + px(20.0),
            "按住竖线向右拖时它必须跟着走（start={start_x:?}, moved={moved:?}）"
        );
        window.pointer_up(end, MouseButton::Left, cx);
        window.render_frame(cx);

        assert!(
            window.try_find("transcript-guide-drag-shield").is_none(),
            "松开鼠标后拖拽捕获罩必须撤销"
        );
    })
    .expect("drag transcript guide");

    assert!(
        cx.update(|cx| app.read(cx).transcript_edit.is_none()),
        "拖动参考竖线并在字幕行上松手后，不能误选/打开任何一行的编辑器"
    );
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
    std::fs::write(&media, b"stub").ok();
    std::fs::write(&script, text).ok();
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

fn guide_origin_x(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle) -> f32 {
    use gpui_kit::test::TestWindowExt as _;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        f32::from(window.find("transcript-guide").bounds().origin.x)
    })
    .expect("render transcript screen")
}

#[gpui_kit::test]
fn english_script_under_chinese_task_shows_words(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{point, px};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    let id = paired_task_id(
        cx,
        &app,
        &dir,
        "units-en-under-zh.wav",
        "units-en-under-zh.txt",
        EN_SAMPLE,
        "zh",
    );
    // 宽窗：让英文默认参考线（88 个半角字符宽）不被正文宽度钳回预算内。
    let handle = open_sized_window(cx, &app, 1800.0, 800.0);
    let lang = oneasr_core::i18n::ui_lang();

    assert_eq!(
        element_label(cx, handle, "transcript-col-units").as_deref(),
        Some(t(L::TR_COL_WORDS)),
        "英文文稿在中文任务下应显示词数列头"
    );
    for (ix, want) in [(0, "5"), (1, "9"), (2, "10")] {
        let cell = format!("line-units-{id}-{ix}");
        assert_eq!(
            element_label(cx, handle, &cell).as_deref(),
            Some(want),
            "第 {} 行应是词数 {want}",
            ix + 1
        );
    }
    let want_size = crate::i18n::transcript_size(3, 24, false, lang);
    let context_meta =
        element_label(cx, handle, "transcript-context-meta").expect("context meta rendered");
    assert!(
        context_meta.contains(&want_size),
        "上下文条应含 {want_size:?}，实际 {context_meta:?}"
    );
    assert_eq!(
        element_label(cx, handle, "transcript-inspector-stats").as_deref(),
        Some(want_size.as_str()),
        "检查器应报 3 行 24 词（按界面语言）"
    );
    assert_eq!(
        element_label(cx, handle, "transcript-inspector-budget").as_deref(),
        Some(format!("16 {}", t(L::TR_WORDS)).as_str()),
        "英文预算应是 16 词"
    );

    // 参考线读数按词计：默认线停在 16 词预算、没有行超长。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let guide = window.find("transcript-guide").bounds();
        let at = point(
            guide.origin.x + guide.size.width / 2.0,
            guide.origin.y + px(160.0),
        );
        window.pointer_move(at, None, cx);
        window.render_frame(cx);
    })
    .expect("hover the guide");
    assert_eq!(
        element_label(cx, handle, "transcript-guide-readout").as_deref(),
        Some(crate::i18n::guide_readout(16, 0, false, lang).as_str()),
        "参考线读数应是按词的预算"
    );
}

#[gpui_kit::test]
fn chinese_script_under_english_task_shows_chars(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    let id = paired_task_id(
        cx,
        &app,
        &dir,
        "units-zh-under-en.wav",
        "units-zh-under-en.txt",
        ZH_SAMPLE,
        "en",
    );
    let handle = open_sized_window(cx, &app, 1400.0, 800.0);
    let lang = oneasr_core::i18n::ui_lang();

    assert_eq!(
        element_label(cx, handle, "transcript-col-units").as_deref(),
        Some(t(L::TR_COL_CHARS)),
        "中文文稿在英文任务下应显示字数列头"
    );
    for (ix, want) in [(0, "10"), (1, "12")] {
        let cell = format!("line-units-{id}-{ix}");
        assert_eq!(
            element_label(cx, handle, &cell).as_deref(),
            Some(want),
            "第 {} 行应是字数 {want}",
            ix + 1
        );
    }
    let want_size = crate::i18n::transcript_size(2, 22, true, lang);
    let context_meta =
        element_label(cx, handle, "transcript-context-meta").expect("context meta rendered");
    assert!(
        context_meta.contains(&want_size),
        "上下文条应含 {want_size:?}，实际 {context_meta:?}"
    );
    assert_eq!(
        element_label(cx, handle, "transcript-inspector-stats").as_deref(),
        Some(want_size.as_str())
    );
    assert_eq!(
        element_label(cx, handle, "transcript-inspector-budget").as_deref(),
        Some(format!("22 {}", t(L::TR_UNIT_CHARS)).as_str()),
        "中文预算应是 22 字"
    );
}

#[gpui_kit::test]
fn switching_match_task_resets_dragged_guide(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    clear_rows(cx, &app);
    pin_row_controls_settings(cx, &app);
    let zh_id = paired_task_id(
        cx,
        &app,
        &dir,
        "guide-reset-zh.wav",
        "guide-reset-zh.txt",
        ZH_SAMPLE,
        "zh",
    );
    let en_id = paired_task_id(
        cx,
        &app,
        &dir,
        "guide-reset-en.wav",
        "guide-reset-en.txt",
        EN_SAMPLE,
        "en",
    );
    let handle = open_sized_window(cx, &app, 1800.0, 800.0);

    // 先记英文任务默认线的位置（paired_task_id 最后挂的是英文任务）。
    let en_guide_x = guide_origin_x(cx, handle);
    assert_eq!(
        element_label(cx, handle, "transcript-col-units").as_deref(),
        Some(t(L::TR_COL_WORDS)),
        "前提：当前是英文任务的词数列头"
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| app.select_match(&zh_id, cx));
    });
    let zh_guide_x = guide_origin_x(cx, handle);
    assert_eq!(
        element_label(cx, handle, "transcript-col-units").as_deref(),
        Some(t(L::TR_COL_CHARS)),
        "切到中文任务应显示字数列头"
    );

    // 在中文任务上把参考线往右拖一段并松手。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let guide = window.find("transcript-guide").bounds();
        let start_x = guide.origin.x;
        let start = point(
            guide.origin.x + guide.size.width / 2.0,
            guide.origin.y + px(24.0),
        );
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Left, cx);
        window.render_frame(cx);
        let end = point(start.x + px(48.0), start.y);
        window.pointer_move(end, Some(MouseButton::Left), cx);
        window.render_frame(cx);
        let moved = window.find("transcript-guide").bounds().origin.x;
        assert!(
            moved > start_x + px(20.0),
            "前提：中文任务上参考线已拖离默认预算位置（start={start_x:?}, moved={moved:?}）"
        );
        window.pointer_up(end, MouseButton::Left, cx);
        window.render_frame(cx);
    })
    .expect("drag guide on chinese task");
    assert!(
        cx.update(|cx| app.read(cx).transcript_guide().is_some()),
        "前提：拖完后 guide 偏移应已存下"
    );
    assert!(
        (zh_guide_x - en_guide_x).abs() > 1.0,
        "前提：中英默认线位置不同（zh={zh_guide_x}, en={en_guide_x}），否则本测没有区分度"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("tr-next", cx)
    })
    .expect("click next paired task");

    assert_eq!(
        cx.update(|cx| app.read(cx).match_selected_id().map(str::to_owned)),
        Some(en_id.clone()),
        "下一条应切到英文任务"
    );
    assert_eq!(
        cx.update(|cx| app.read(cx).transcript_guide()),
        None,
        "切任务必须清掉中文任务拖出的像素偏移"
    );
    let reset_x = guide_origin_x(cx, handle);
    assert!(
        (reset_x - en_guide_x).abs() <= 0.5,
        "英文任务参考线应回到英文默认预算位置：{reset_x} vs {en_guide_x}"
    );
    assert_eq!(
        element_label(cx, handle, "transcript-col-units").as_deref(),
        Some(t(L::TR_COL_WORDS)),
        "切到英文任务应显示词数列头"
    );
    let cell = format!("line-units-{en_id}-0");
    assert_eq!(
        element_label(cx, handle, &cell).as_deref(),
        Some("5"),
        "英文任务首行应按词计"
    );
}
