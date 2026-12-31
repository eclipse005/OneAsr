use std::path::PathBuf;

use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;
use crate::app::OneAsrApp;

#[gpui_kit::test]
fn status_bar_engine_popover_opens_upward_from_the_bar(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    // 紧凑窗是浮层高度的下限：两行模型卡也不许顶出窗口。
    let handle = open_sized_window(cx, &app, 1024.0, 700.0);

    // 左下角状态栏的模型切换浮层必须向上展开（触发器贴着窗口底），
    // 向下展开会直接溢出窗口底部。直接置开合状态（合成点击会被
    // Popover 的双路切换关掉）；这里测的是位置行为，不是点击链路。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.select_asr_model(oneasr_core::ModelId::Qwen3Asr06B);
            });
            app.set_engine_menu("asr", true, cx);
        });
    });
    cx.run_until_parked();
    assert!(
        cx.update(|cx| app.read(cx).engine_menu_open("asr")),
        "状态应已打开"
    );

    cx.update_window(handle, |_, window, cx| {
        // 浮层内容在延迟层渲染，多走一帧等内容挂上。
        window.render_frame(cx);
        window.render_frame(cx);
        let trigger = window
            .find(format!(
                "engine-asr-{}",
                oneasr_core::ModelId::Qwen3Asr06B.as_str()
            ))
            .bounds();
        let panel = window.find("engine-popover-panel-asr").bounds();
        let popover_bottom = f32::from(panel.origin.y) + f32::from(panel.size.height);
        let trigger_top = f32::from(trigger.origin.y);
        assert!(
            popover_bottom <= trigger_top + 9.0,
            "浮层应贴在状态栏上方（浮层底 {popover_bottom}，触发器顶 {trigger_top}）"
        );
        assert!(f32::from(panel.origin.y) >= 0.0, "浮层不许溢出窗口顶部");
        let panel_bottom = f32::from(panel.origin.y) + f32::from(panel.size.height);
        assert!(
            panel_bottom <= 700.0,
            "浮层底不许贴出 700 高的窗口（bottom={panel_bottom}）"
        );
        // 内容宽 364：上行名称+状态，下行时间轴+规格。2px 容差给边框。
        let panel_w = f32::from(panel.size.width);
        assert!(
            (panel_w - 364.0).abs() <= 2.0,
            "两行模型卡的浮层内容宽是 364（panel_w={panel_w}）"
        );
    })
    .expect("量状态栏浮层");
}

#[gpui_kit::test]
fn engine_popover_rows_keep_english_names_on_one_line_above_the_batch_bar(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;
    use oneasr_core::i18n::UiLang;

    /// 按这一帧的字体把整段字符串排成一行，得到不截断时的宽度。
    fn ink_width(window: &gpui_kit::Window, text: &str, size_px: f32, weight: f32) -> f32 {
        let mut style = window.text_style();
        style.font_size = gpui_kit::px(size_px).into();
        style.font_weight = gpui_kit::FontWeight(weight);
        let shaped = window.text_system().shape_line(
            text.to_owned().into(),
            gpui_kit::px(size_px),
            &[style.to_run(text.len())],
            None,
        );
        f32::from(shaped.width())
    }

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let files: Vec<_> = ["popover-a.wav", "popover-b.wav"]
        .into_iter()
        .map(|name| {
            let path = dir.join(name);
            std::fs::write(&path, b"stub").unwrap();
            path
        })
        .collect();
    clear_rows(cx, &app);
    // 目录必须不存在：空目录会被读成「文件不完整」，测不到更长的 “Not downloaded”。
    let empty = dir.join("absent-models");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.set_ui_language("en", cx);
            app.update_settings(cx, |settings| {
                for id in ModelId::all() {
                    settings.set_model_dir(id, empty.clone());
                }
            });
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

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let check = |cx: &mut TestAppContext, width: f32, height: f32| {
        cx.simulate_window_resize(
            handle,
            gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)),
        );
        // 批量栏和浮层都有入场位移。位移结束前绘制坐标和布局盒子对不上。
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let panel = window.find("engine-popover-panel-asr").bounds();
            let panel_top = f32::from(panel.origin.y);
            let panel_left = f32::from(panel.origin.x);
            let panel_right = panel_left + f32::from(panel.size.width);
            let panel_bottom = panel_top + f32::from(panel.size.height);
            assert!(
                panel_top >= 0.0 && panel_bottom <= height && panel_right <= width,
                "{width}×{height} 浮层必须整块落在窗口内：{panel:?}"
            );
            assert!(
                (f32::from(panel.size.width) - 364.0).abs() <= 2.0,
                "内容宽应保持 364"
            );

            // 盒子比整段字符串窄，nowrap + ellipsis 就会截断。高度超过一行则是折行。
            let fits = |id: String, text: &str, size_px: f32, weight: f32, max_h: f32| {
                let bounds = window.find(id).bounds();
                let left = f32::from(bounds.origin.x);
                let top = f32::from(bounds.origin.y);
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                let need = ink_width(window, text, size_px, weight);
                assert!(
                    h <= max_h && w + 1.0 >= need,
                    "{width}×{height} {text:?} 被折行或截断：box={w}×{h} need={need}"
                );
                assert!(
                    left >= panel_left - 1.0
                        && left + w <= panel_right + 1.0
                        && top >= panel_top - 1.0
                        && top + h <= panel_bottom + 1.0,
                    "{text:?} 超出浮层：left={left} right={} top={top} bottom={}",
                    left + w,
                    top + h
                );
            };

            let lang = UiLang::En;
            let absent = crate::i18n::t(crate::i18n::L::MODELS_STATE_ABSENT);
            let builtin = crate::i18n::t(crate::i18n::L::MODELS_BADGE_NATIVE_TIMING);
            let (variants, _) = crate::ui::models::variant_choices(lang, ModelId::Qwen3Asr06B);
            for id in [
                ModelId::Qwen3Asr06B,
                ModelId::Qwen3Asr17B,
                ModelId::CohereTranscribe2B,
            ] {
                let slug = id.as_str();
                fits(
                    format!("engine-name-{slug}"),
                    &crate::i18n::short_label_in(id, lang),
                    crate::design::tokens::fs::BODY,
                    400.0,
                    28.0,
                );
                fits(
                    format!("engine-state-{slug}"),
                    absent,
                    crate::design::tokens::fs::META,
                    400.0,
                    22.0,
                );
            }
            fits(
                format!("engine-time-{}", ModelId::CohereTranscribe2B.as_str()),
                builtin,
                crate::design::tokens::fs::META,
                400.0,
                22.0,
            );
            fits(
                format!("engine-time-{}", ModelId::Qwen3Asr06B.as_str()),
                &crate::i18n::short_label_in(ModelId::default_aligner(), lang),
                crate::design::tokens::fs::META,
                400.0,
                22.0,
            );
            fits(
                format!("engine-var-{}-0", ModelId::Qwen3Asr06B.as_str()),
                variants[0],
                crate::design::tokens::fs::META,
                500.0,
                24.0,
            );
            fits(
                format!("engine-var-{}-1", ModelId::Qwen3Asr06B.as_str()),
                variants[1],
                crate::design::tokens::fs::META,
                400.0,
                24.0,
            );

            let name = window
                .find(format!("engine-name-{}", ModelId::Qwen3Asr06B.as_str()))
                .bounds();
            let timing = window
                .find(format!("engine-time-{}", ModelId::Qwen3Asr06B.as_str()))
                .bounds();
            let name_left = f32::from(name.origin.x);
            let timing_left = f32::from(timing.origin.x);
            assert!(
                (name_left - timing_left).abs() <= 1.5,
                "时间轴应落在名称正下方：name={name_left} timing={timing_left}"
            );

            // 四边形按绘制顺序排列。浮层是延迟层，最后画到浮层里的块必须晚于批量栏。
            let bar = window.find("queue-batch-bar").bounds();
            let quads = window.painted_quads();
            let scale = window.scale_factor();
            let last_in = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| {
                let scaled = bounds.scale(scale);
                quads
                    .iter()
                    .rposition(|quad| scaled.contains(&quad.bounds.center()))
            };
            let batch_at = last_in(bar);
            let popover_at = last_in(panel);
            assert!(
                batch_at.is_some() && popover_at.is_some() && popover_at > batch_at,
                "{width}×{height} 引擎浮层必须画在批量栏之后（命中测试才点得到浮层）：batch={batch_at:?} popover={popover_at:?}"
            );
        })
        .expect("measure engine rows");
    };

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("queue-check-{}", ids[0]), cx);
        window.click(format!("queue-check-{}", ids[1]), cx);
        app.update(cx, |app, cx| app.set_engine_menu("asr", true, cx));
    })
    .expect("open the engine popover over a multi-selection");
    check(cx, 1360.0, 760.0);
    check(cx, 1024.0, 700.0);
}

#[gpui_kit::test]
fn engine_popover_lists_unready_selects_without_closing_and_switches_timing(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            // 走 set_default_model 本身（保存并同步快照）：
            // update_settings 会标脏，后续点击会被 save_first 守卫挡掉。
            app.set_default_model(oneasr_core::ModelId::Qwen3Asr06B, cx);
            app.set_engine_menu("asr", true, cx);
        });
    });
    cx.run_until_parked();
    let render = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
        })
        .expect("render engine popover frame");
    };
    let has = |cx: &mut TestAppContext, id: String| {
        cx.update_window(handle, |_, window, _cx| window.try_find(id).is_some())
            .expect("find engine popover element")
    };
    render(cx);

    // 全部模型在列（pin 根下没有真模型文件，全部未就绪）——旧逻辑
    // 会把整列过滤空只剩一句提示，这条在旧代码上必须红。
    for base in oneasr_core::ModelId::asr_choices() {
        assert!(
            has(cx, format!("engine-row-{}", base.as_str())),
            "{base:?} 未下载也必须出现在切换浮层里"
        );
    }
    // Qwen 无内置时间轴：只有两档。
    assert!(has(cx, "engine-timing-1".to_owned()));
    assert!(!has(cx, "engine-timing-2".to_owned()));

    // 点未下载行：直接选中（不跳模型页），浮层不关——时间轴要连着切。
    cx.update_window(handle, |_, window, cx| {
        window.click(
            format!(
                "engine-row-{}",
                oneasr_core::ModelId::CohereTranscribe2B.as_str()
            ),
            cx,
        );
    })
    .expect("click unready row");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| app.read(cx).settings().selected_asr_id().asr_base()),
        oneasr_core::ModelId::CohereTranscribe2B,
        "未下载模型点选后直接成为当前模型"
    );
    assert!(
        cx.update(|cx| app.read(cx).engine_menu_open("asr")),
        "选完模型浮层不许关（时间轴要连着设）"
    );
    render(cx);
    // Cohere 自带时间轴：档位变三档，点第三档切 CTC。
    assert!(
        has(cx, "engine-timing-2".to_owned()),
        "自带时间轴模型应有三档"
    );
    cx.update_window(handle, |_, window, cx| window.click("engine-timing-2", cx))
        .expect("click timing option");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| {
            app.read(cx)
                .settings()
                .asr_timing_of(oneasr_core::ModelId::CohereTranscribe2B)
        }),
        oneasr_core::settings::AsrTiming::Aligner(oneasr_core::ModelId::OmniAsrCtc300M),
        "时间轴档位点击应落到设置里"
    );
    assert!(cx.update(|cx| app.read(cx).engine_menu_open("asr")));

    // 切回无内置时间轴的模型：档位缩回两档。
    render(cx);
    cx.update_window(handle, |_, window, cx| {
        window.click(
            format!("engine-row-{}", oneasr_core::ModelId::Qwen3Asr06B.as_str()),
            cx,
        );
    })
    .expect("click back to qwen row");
    cx.run_until_parked();
    render(cx);
    assert!(
        !has(cx, "engine-timing-2".to_owned()),
        "切到 Qwen 后三档应缩回两档（选项集跟随当前模型）"
    );

    // 量化规格 duo：非当前卡点规格只记预览，不动当前模型（与模型卡同语义）。
    render(cx);
    cx.update_window(handle, |_, window, cx| {
        window.click(
            format!(
                "engine-var-{}-1",
                oneasr_core::ModelId::CohereTranscribe2B.as_str()
            ),
            cx,
        );
    })
    .expect("click variant seg of inactive card");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| app.read(cx).settings().selected_asr_id()),
        oneasr_core::ModelId::Qwen3Asr06B,
        "点别的卡的规格不许顺手换当前模型"
    );
    assert!(
        cx.update(|cx| {
            app.read(cx)
                .model_card_variant(oneasr_core::ModelId::CohereTranscribe2B)
                .is_variant()
        }),
        "非当前卡的规格点击只记预览"
    );

    // 当前卡点量化：立即生效为默认模型的量化规格。
    render(cx);
    cx.update_window(handle, |_, window, cx| {
        window.click(
            format!(
                "engine-var-{}-1",
                oneasr_core::ModelId::Qwen3Asr06B.as_str()
            ),
            cx,
        );
    })
    .expect("click variant seg of current card");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| app.read(cx).settings().selected_asr_id()),
        oneasr_core::ModelId::Qwen3Asr06BInt8,
        "当前卡点量化规格应立即生效"
    );
    assert!(cx.update(|cx| app.read(cx).engine_menu_open("asr")));
}

#[gpui_kit::test]
fn nav_enter_activates_once(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("nav-stats", cx);
    })
    .expect("click stats nav");
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.screen = crate::ui::Screen::Queue;
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("nav-stats").focused(),
            Some(true),
            "导航项必须能拿到键盘焦点"
        );
        crate::app::activation_probe::reset();
        window.press("enter", cx);
    })
    .expect("enter on stats nav");
    cx.update(|cx| {
        assert_eq!(crate::app::activation_probe::get(), 1, "Enter 只能切一次页");
        assert_eq!(app.read(cx).screen, crate::ui::Screen::Stats);
    });
}

#[gpui_kit::test]
fn engine_row_enter_selects_once_without_nesting_variant_buttons(cx: &mut TestAppContext) {
    use gpui_kit::Role;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let cohere = ModelId::CohereTranscribe2B;
    let qwen = ModelId::Qwen3Asr06B;
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.set_default_model(qwen, cx);
            app.set_engine_menu("asr", true, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let row = format!("engine-row-{}", cohere.as_str());
    let opt = format!("engine-opt-{}", cohere.as_str());
    let var = format!("engine-var-{}-0", cohere.as_str());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find(opt).role(),
            None,
            "外层卡片不能是按钮，规格钮不能套在里面"
        );
        assert_eq!(
            window.find(row.clone()).role(),
            Some(Role::RadioButton),
            "名称行是可键盘选中的单选项"
        );
        assert_eq!(
            window.find(var).role(),
            Some(Role::Button),
            "规格钮必须是名称行的兄弟按钮"
        );
        window.click(row.clone(), cx);
    })
    .expect("click cohere row");
    cx.update(|cx| {
        app.update(cx, |app, cx| app.set_default_model(qwen, cx));
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find(row).focused(),
            Some(true),
            "名称行必须能保持键盘焦点"
        );
        assert!(app.read(cx).engine_menu_open("asr"));
        crate::app::activation_probe::reset();
        window.press("enter", cx);
    })
    .expect("enter selects the row");
    cx.update(|cx| {
        assert_eq!(crate::app::activation_probe::get(), 1, "Enter 只能选中一次");
        assert_eq!(app.read(cx).settings().selected_asr_id().asr_base(), cohere);
        assert!(app.read(cx).engine_menu_open("asr"), "选中不许关掉浮层");
    });
}

#[gpui_kit::test]
fn selecting_a_theme_updates_settings_and_active_theme(cx: &mut TestAppContext) {
    use gpui_kit::component::Theme;

    let app = fresh_app(cx);
    let initial = cx.update(|cx| app.read(cx).settings().selected_theme.clone());
    assert_eq!(initial, "celadon");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| s.selected_theme = "pine-soot".to_owned());
            crate::design::theme::apply_by_id("pine-soot", cx);
        });
    });

    let selected = cx.update(|cx| app.read(cx).settings().selected_theme.clone());
    assert_eq!(selected, "pine-soot");
    cx.update(|cx| assert!(Theme::global(cx).is_dark()));
}

#[gpui_kit::test]
fn switching_the_ui_language_leaves_no_chinese_in_the_status_bar(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("status-lang.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.set_ui_language("zh", cx);
            app.update_settings(cx, |s| {
                s.language = "zh".to_owned();
                s.asr_model_dir = dir.join("__no_such_asr__");
            });
            app.add_paths(vec![media], cx);
        });
    });

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    let chinese_in_status = |cx: &mut TestAppContext| -> Vec<String> {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .within("status-right")
                .elements()
                .into_iter()
                .filter_map(|element| {
                    element
                        .label()
                        .map(str::to_owned)
                        .or_else(|| element.value().map(str::to_owned))
                })
                .filter(|text| text.chars().any(is_cjk))
                .collect::<Vec<_>>()
        })
        .expect("read status bar labels")
    };

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let reason = app.start_blocker().expect("模型目录不存在时必须能拦住启动");
            app.notice = Some(crate::app::blocked_notice(reason));
            cx.notify();
        });
    });
    let before = chinese_in_status(cx);
    assert!(
        !before.is_empty(),
        "前提：中文态下底栏本来就有中文，否则这条用例证明不了任何事（实际 {before:?}）"
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| app.set_ui_language("en", cx));
    });
    assert_eq!(
        cx.update(|cx| app.read(cx).ui_lang()),
        oneasr_core::i18n::UiLang::En,
        "设置切到英文后 App 的语言必须立刻是英文"
    );

    let leftovers = chinese_in_status(cx);
    assert!(
        leftovers.is_empty(),
        "切成英文后底栏仍有中文：{leftovers:?}"
    );
}

#[gpui_kit::test]
fn queue_keeps_incompatible_task_language_and_blocks_start(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("zh-under-fluid.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);

    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.set_default_model(ModelId::Qwen3Asr06B, cx);
            app.add_paths(vec![media.clone()], cx);
        });
    });
    let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_language(&id, "zh", cx);
            app.set_default_model(ModelId::FluidSpeechPro, cx);
        });
    });

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
    })
    .expect("render queue with incompatible language");

    cx.update(|cx| {
        let app = app.read(cx);
        let task = app.tasks().iter().find(|t| t.id == id).expect("task");
        assert_eq!(task.language, "zh", "切换模型时不能悄悄改写已有任务的语言");
        assert!(
            app.start_blocker_for(task).is_some(),
            "当前 Fluid 模型不支持 zh，开跑门禁必须拦下"
        );
    });
}

#[gpui_kit::test]
fn lang_picker_opens_collapsed_then_expands_in_place(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            app.set_default_model(ModelId::FluidSpeechPro, cx);
            app.set_asr_timing(
                ModelId::FluidSpeechPro,
                oneasr_core::settings::AsrTiming::Builtin,
                cx,
            );
            app.set_lang_picker_open("settings".into(), true, cx);
        });
    });

    let (has_en, has_nl, has_toggle) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window.try_find("lang-opt-settings-en").is_some(),
                window.try_find("lang-opt-settings-nl").is_some(),
                window.try_find("lang-picker-toggle").is_some(),
            )
        })
        .expect("render collapsed lang picker");
    assert!(has_en, "折叠态应渲染前 5 种主语言中的 en");
    assert!(!has_nl, "折叠态不该提前渲染 5 项之外的 nl");
    assert!(has_toggle, "超出 5 项时必须显示展开按钮");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.toggle_lang_picker_expanded("settings", cx);
        });
    });

    let nl_visible = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.try_find("lang-opt-settings-nl").is_some()
        })
        .expect("render expanded lang picker");
    assert!(nl_visible, "点击更多后必须就地展开完整语言列表（含 nl）");
    assert_eq!(
        cx.update(|cx| app.read(cx).lang_picker_open("settings")),
        (true, true),
        "展开后浮层应保持打开态"
    );
}

#[gpui_kit::test]
fn status_bar_timing_slot_reports_the_real_provider(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::Context;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let fluid_dir = cx.update(|cx| app.read(cx).model_home_dir(ModelId::FluidSpeechPro));
    let align_dir = cx.update(|cx| app.read(cx).model_home_dir(ModelId::QwenAlignUltra));

    let set = |app: &mut OneAsrApp, cx: &mut Context<OneAsrApp>, fluid_on: bool, srt: bool| {
        app.update_settings(cx, |s| {
            s.asr_model = ModelId::FluidSpeechPro.as_str().into();
            s.asr_model_dir = fluid_dir.clone();
            s.aligner_model = ModelId::QwenAlignUltra.as_str().into();
            s.aligner_model_dir = align_dir.clone();
            s.set_asr_timing(
                ModelId::FluidSpeechPro,
                if fluid_on {
                    oneasr_core::settings::AsrTiming::Builtin
                } else {
                    oneasr_core::settings::AsrTiming::Aligner(ModelId::QwenAlignUltra)
                },
            );
            s.output_srt = srt;
            s.output_ass = false;
            s.output_txt = !srt;
        });
    };

    cx.update(|cx| app.update(cx, |app, cx| set(app, cx, true, true)));
    let (asr, align) = cx.update(|cx| app.read(cx).engine_status());
    assert_eq!(align.label, ModelId::FluidSpeechPro.short_label());
    assert_eq!(align.label, asr.label, "第二格报的就是这个转写模型本身");
    assert!(
        align.skipped.is_none(),
        "自带时间轴不是「不参与」：时间轴有人在做"
    );
    assert_eq!(align.ready, asr.ready, "就绪与否跟着 ASR 自己");
    assert_eq!(
        align.reason, asr.reason,
        "缺模型时给 ASR 的理由，不是对齐模型的"
    );

    cx.update(|cx| app.update(cx, |app, cx| set(app, cx, false, true)));
    let (_, align) = cx.update(|cx| app.read(cx).engine_status());
    assert_eq!(align.label, ModelId::QwenAlignUltra.short_label());
    assert_eq!(align.label, "Ultra", "时间轴短名统一为 Ultra");
    assert!(
        align.skipped.is_none(),
        "关掉自带时间轴后由对齐模型出时间轴"
    );

    cx.update(|cx| app.update(cx, |app, cx| set(app, cx, true, false)));
    let (_, align) = cx.update(|cx| app.read(cx).engine_status());
    assert_eq!(
        align.skipped.as_deref(),
        Some(t(L::ENGINE_SKIPPED)),
        "纯 TXT 时第二格是「不参与」"
    );
    assert_eq!(
        align.label,
        ModelId::QwenAlignUltra.short_label(),
        "不参与时仍报对齐模型名"
    );
    assert!(!align.ready);

    // 只开 JSON：JSON 带时间轴，第二格不能再说「不参与」。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.asr_model = ModelId::FluidSpeechPro.as_str().into();
                s.asr_model_dir = fluid_dir.clone();
                s.set_asr_timing(
                    ModelId::FluidSpeechPro,
                    oneasr_core::settings::AsrTiming::Builtin,
                );
                s.output_srt = false;
                s.output_vtt = false;
                s.output_ass = false;
                s.output_txt = false;
                s.output_json = true;
            });
        });
    });
    let (asr, align) = cx.update(|cx| app.read(cx).engine_status());
    assert!(
        align.skipped.is_none(),
        "只开 JSON 也要时间轴，第二格不能报不参与"
    );
    assert_eq!(align.label, asr.label);
    assert_eq!(align.label, ModelId::FluidSpeechPro.short_label());
}

#[gpui_kit::test]
fn language_picker_offers_auto_for_qwen_with_the_forced_aligner(cx: &mut TestAppContext) {
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.set_default_model(ModelId::Qwen3Asr06B, cx);
            app.set_default_model(ModelId::QwenAlignUltra, cx);
        });
    });
    let avail = cx.update(|cx| app.read(cx).settings().available_languages());
    assert_eq!(avail.ids, oneasr_core::lang::QWEN_ALIGN_LANGUAGE_IDS);
    assert!(avail.supports_auto, "Qwen 自己会检测，并交给对齐模型");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.output_srt = false;
                s.output_ass = false;
                s.output_txt = true;
            });
        });
    });
    let avail = cx.update(|cx| app.read(cx).settings().available_languages());
    assert_eq!(avail.ids, oneasr_core::lang::QWEN_ASR_LANGUAGE_IDS);
    assert!(avail.supports_auto);
}

/// 评分明细浮层必须贴着光标显示，不能落在卡片中间。
///
/// 之前用 HoverCard：它贴着触发元素（横跨整张卡的刻度行）的盒子摆，
/// 于是浮层落在卡片正中，离鼠标指着的那根刻度很远——看着像别的控件的提示。
#[gpui_kit::test]
fn the_score_tip_shows_up_at_the_cursor(cx: &mut TestAppContext) {
    // 显式双语验证：避免本机中文短文案掩盖英文长文案在居中光标处的越界回退。
    for ui_lang in ["zh", "en"] {
        assert_score_tip_shows_up_at_the_cursor(cx, ui_lang);
    }
}

fn assert_score_tip_shows_up_at_the_cursor(cx: &mut TestAppContext, ui_lang: &str) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{point, px};

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_ui_language(ui_lang, cx);
            app.setup = None;
            app.open_models(cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    // 挑一个此刻确实看得见的刻度行：页面下半截的会被滚动区裁掉，悬停不到。
    let meter_id = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            [
                "models-meter-Qwen3-ASR-0.6B-hf",
                "models-meter-Qwen3-ASR-1.7B-hf",
                "models-meter-fluid-speech-pro",
                "models-meter-cohere-transcribe-2.0",
                "models-meter-SenseVoiceSmall",
            ]
            .into_iter()
            .find(|id| window.try_find(*id).is_some_and(|snap| snap.visible()))
            .map(str::to_owned)
        })
        .expect("找刻度行")
        .expect("模型页应有看得见的刻度行");

    // 把鼠标停在刻度行上。
    let meter = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let bounds = window.find(meter_id.clone()).bounds();
            window.hover(meter_id.clone(), cx);
            bounds
        })
        .expect("悬停评分刻度");
    let cursor = meter.center();

    // 延时没到之前不许出现：鼠标扫过一排卡不该一路弹提示。
    let early = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.try_find("score-tip").is_some()
        })
        .expect("渲染评分浮层");
    assert!(!early, "延时没到，浮层不该出现");

    // 延时到了浮层才出现。
    //
    // 推进时钟必须在 App 借用之外：`cx.update(...)` 会借住 App，
    // 而被唤醒的前台任务还要再借一次，借重了直接 panic。
    // 400ms 打开延时边界：差 20ms 不开，越过 400ms 才开。
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(
            crate::design::motion::DELAY_HOVER_OPEN
                .as_millis()
                .saturating_sub(20) as u64,
        ));
    cx.run_until_parked();
    let still_early = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.try_find("score-tip").is_some()
        })
        .expect("渲染评分浮层");
    assert!(!still_early, "DELAY_HOVER_OPEN 未满 400ms 前浮层不许出现");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(40));
    cx.run_until_parked();

    let tip = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("score-tip")
                .map(|snapshot| snapshot.bounds())
        })
        .expect("渲染评分浮层")
        .expect("悬停后应出现评分明细浮层");

    // 浮层就在光标边上：不许落在卡片中间，也不许盖住指针。
    let gap_x = (f32::from(tip.origin.x) - f32::from(cursor.x))
        .max(0.0)
        .max(f32::from(cursor.x) - f32::from(tip.right()));
    let gap_y = (f32::from(tip.origin.y) - f32::from(cursor.y))
        .max(0.0)
        .max(f32::from(cursor.y) - f32::from(tip.bottom()));
    assert!(
        gap_x <= 1.0 && gap_y <= 60.0,
        "[{ui_lang}] 浮层水平方向必须贴住光标且垂直不远：cursor={cursor:?} tip={tip:?} gap=({gap_x}, {gap_y})"
    );
    assert!(
        !tip.contains(&cursor),
        "浮层不许盖住指针：cursor={cursor:?} tip={tip:?}"
    );
    // 浮层得是一张写着明细的纸条，不是空壳：文字没写进去时它只剩 16×8 像素，
    // 位置再对也看不见。
    assert!(
        f32::from(tip.size.width) >= 80.0 && f32::from(tip.size.height) >= 16.0,
        "浮层要有明细文字，不能是空壳：tip={tip:?}"
    );
    let source_card = cx
        .update(|cx| {
            let map = app.read(cx).score_tip_card_rects.borrow();
            map.values().find(|r| r.contains(&cursor)).copied()
        })
        .expect("模型页卡片 prepaint 应上报源卡窗口矩形");
    assert!(
        tip.left() >= source_card.left() - px(1.0) && tip.right() <= source_card.right() + px(1.0),
        "[{ui_lang}] 评分浮层必须收在源卡左右边界内、减少遮挡邻卡分数：tip={tip:?} card={source_card:?}"
    );
    assert!(
        tip.top() >= source_card.top() - px(1.0) && tip.bottom() <= source_card.bottom() + px(1.0),
        "[{ui_lang}] 评分浮层必须收在源卡上下边界内：tip={tip:?} card={source_card:?}"
    );
    let detail = cx.update(|cx| app.read(cx).score_tip.text.clone());
    assert!(
        detail.contains('·') && detail.chars().any(|c| c.is_ascii_digit()),
        "浮层文字应写明各档评分：{detail:?}"
    );

    // 鼠标再动，浮层跟着走。
    let moved = point(
        (cursor.x - px(30.0)).max(meter.origin.x + px(1.0)),
        cursor.y,
    );
    cx.update_window(handle, |_, window, cx| {
        window.simulate_mouse_move(moved, cx);
        window.render_frame(cx);
    })
    .expect("移动鼠标");
    let tip_after = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("score-tip")
                .map(|snapshot| snapshot.bounds())
        })
        .expect("渲染评分浮层")
        .expect("鼠标还在刻度上，浮层不该消失");
    assert!(
        f32::from(tip_after.origin.x) != f32::from(tip.origin.x)
            || f32::from(tip_after.origin.y) != f32::from(tip.origin.y),
        "鼠标移动后浮层必须跟着走：before={tip:?} after={tip_after:?}"
    );

    // 鼠标离开刻度行，浮层收起来。
    cx.update_window(handle, |_, window, cx| {
        window.simulate_mouse_move(point(px(5.0), px(5.0)), cx);
        window.render_frame(cx);
    })
    .expect("移开鼠标");
    let gone = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.try_find("score-tip").is_none()
        })
        .expect("渲染评分浮层");
    assert!(gone, "鼠标离开刻度行后浮层必须收起来");
}

#[gpui_kit::test]
fn status_bar_shows_queue_summary_on_queue_screen(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("status-bar-queue.wav");
    std::fs::write(&media, b"stub").ok();

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.clear_queue_for_test();
            app.notice = None;
            app.add_paths(vec![media.clone()], cx);
            app.notice = None;
            app.screen = crate::ui::Screen::Queue;
        });
    });
    assert_eq!(cx.update(|cx| app.read(cx).tasks().len()), 1);
    let expected = cx.update(|cx| {
        app.read(cx)
            .queue_summary(crate::app::task::TaskPageKind::Auto)
    });
    assert!(expected.contains("1") && !expected.is_empty(), "汇总非空");

    let handle = open_sized_window(cx, &app, 1200.0, 800.0);
    let label = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let status = window.find("status-message");
            status.label().map(|s| s.to_owned())
        })
        .expect("render status bar");
    assert_eq!(
        label.as_deref(),
        Some(expected.as_str()),
        "队列页右下角必须显示队列汇总，而不是空白"
    );
}

#[gpui_kit::test]
fn the_dirty_state_is_one_clickable_chip_in_the_status_bar(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{MouseButton, point, px};

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            // 先清掉启动提示，这一例只测「有未保存改动」时的底栏。
            app.notice = None;
            app.update_settings(cx, |s| s.sound = !s.sound);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    // 界面语言跟着应用走：渲染层用的是 app.ui_lang()，
    // 这里写死中文就会在英文 runner 上拼出「中文 + 英文」的混合串。
    let ui = cx.update(|cx| app.read(cx).ui_lang());
    assert!(
        cx.update(|cx| app.read(cx).settings_dirty()),
        "前提：设置必须处于未保存状态（脏提示文本：{:?}）",
        cx.update(|cx| app.read(cx).dirty_hint_text(ui))
    );

    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .expect("render status bar");
    let texts = cx
        .update_window(handle, |_, window, _| {
            window
                .within("status-right")
                .elements()
                .into_iter()
                .filter_map(|element| {
                    element
                        .label()
                        .map(str::to_owned)
                        .or_else(|| element.value().map(str::to_owned))
                })
                .collect::<Vec<_>>()
        })
        .expect("read status bar labels");
    assert!(
        cx.update_window(handle, |_, window, _| window
            .try_find("status-unsaved")
            .is_some())
            .expect("read status bar"),
        "有未保存的改动时，右下角必须出现那颗可点的提示胶囊（底栏内容：{texts:?}）"
    );
    assert!(
        cx.update_window(handle, |_, window, _| window
            .try_find("status-dirty")
            .is_none())
            .expect("read status bar"),
        "不能再单独摆一个脏状态胶囊：提示位只留一个"
    );
    let label = cx
        .update_window(handle, |_, window, _| {
            window.find("status-unsaved").label().map(str::to_owned)
        })
        .expect("read the unsaved chip");
    let expected = format!(
        "{} · {}",
        crate::i18n::dirty_settings_in(ui),
        crate::i18n::L::DIRTY_GO_SAVE.get(ui)
    );
    assert_eq!(
        label.as_deref(),
        Some(expected.as_str()),
        "胶囊要同时说清是什么事和点了能去哪儿"
    );

    cx.update_window(handle, |_, window, cx| {
        use gpui_kit::test::TestEventExt as _;
        let bounds = window.find("status-unsaved-go").bounds();
        let at = point(bounds.origin.x + px(8.0), bounds.origin.y + px(8.0));
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    })
    .expect("click the unsaved prompt");
    assert_eq!(
        cx.update(|cx| app.read(cx).screen),
        crate::ui::Screen::Settings,
        "点「去处理」必须跳到设置页"
    );
}

#[gpui_kit::test]
fn exiting_unsaved_notice_has_no_action(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    cx.update(|cx| {
        cx.set_reduce_motion(false);
        app.update(cx, |a, _| {
            a.setup = None;
            a.screen = crate::ui::Screen::Queue;
            a.notice = Some(crate::app::Notice::warn_go_unsaved("未保存"));
        });
    });
    let h = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.find("status-unsaved-go");
    })
    .unwrap();
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        app.update(cx, |a, cx| {
            a.notice = None;
            cx.notify();
        });
        w.render_frame(cx);
        w.find("status-unsaved");
        assert!(w.try_find("status-unsaved-go").is_none());
    })
    .unwrap();
}
#[gpui_kit::test]
fn status_bar_notice_fades_out_instead_of_vanishing(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.notice = Some(crate::app::Notice::info("已保存"));
        });
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);
    let executor = cx.executor();

    let show = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.find("status-message").label().map(|s| s.to_owned())
        })
        .expect("render status bar")
    };

    assert_eq!(show(cx).as_deref(), Some("已保存"));

    // 先让进场播完再清：官方 Presence 按剩余距离算退场，同一帧内清掉
    // 没有可退的距离，会直接判 absent（进场还没可见时消失是合理的）。
    executor.advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.update(|cx| {
        app.update(cx, |app, _| app.notice = None);
    });
    assert_eq!(
        show(cx).as_deref(),
        Some("已保存"),
        "清掉通知的那一帧必须还在画它"
    );

    executor.advance_clock(crate::design::motion::DUR_EXIT * 2);
    let after = show(cx);
    assert_ne!(
        after.as_deref(),
        Some("已保存"),
        "退场结束后不该还把那条通知留在状态栏里"
    );
}

#[gpui_kit::test]
fn compact_context_bar_keeps_top_clearance(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1000.0, 700.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let bar = window.find("context-bar").bounds();
        let add = window.find("add-media").bounds();
        let top_clearance = f32::from(add.origin.y) - f32::from(bar.origin.y);
        let bottom_clearance = f32::from(bar.origin.y) + f32::from(bar.size.height)
            - f32::from(add.origin.y)
            - f32::from(add.size.height);
        assert!(
            top_clearance >= 8.0,
            "控件距 context-bar 顶部至少 8px，否则贴着标题栏底边：add={add:?} bar={bar:?}"
        );
        assert!(
            bottom_clearance >= 8.0,
            "上下内边距必须对称，否则顶栏只有单侧留白：add={add:?} bar={bar:?}"
        );
    })
    .expect("measure compact context bar");
}

#[gpui_kit::test]
fn stats_renders_cleanly_in_compact_and_wide_dark_theme(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{px, size};

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let ledger = dir.join(oneasr_core::stats::LEDGER_FILE);
    let record = |day: &str| oneasr_core::stats::StatsRecord {
        v: oneasr_core::stats::LEDGER_VERSION,
        day: day.to_owned(),
        media_sec: Some(600.0),
        process_ms: 60_000,
        lang: "zh".to_owned(),
        transcript: true,
        ok: true,
        cues: 120,
    };
    std::fs::write(
        &ledger,
        serde_json::to_string(&record("2026-11-05")).unwrap()
            + "\n"
            + &serde_json::to_string(&record("2026-11-06")).unwrap()
            + "\n",
    )
    .expect("write deterministic stats ledger");
    cx.update(gpui_kit::init);
    cx.update(crate::design::theme::init);
    cx.update(|cx| crate::design::theme::apply_by_id("pine-soot", cx));
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.stats.reload();
            app.screen = crate::ui::Screen::Stats;
            cx.notify();
        });
    });

    let wide = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(wide, |_, window, cx| {
        window.resize(size(px(1360.0), px(760.0)));
        window.render_frame(cx);
        assert!(
            window.try_find("stats-compression-track").is_none(),
            "汇总卡中间进度条已删除，不应再出现"
        );
        assert!(
            window
                .within("oneasr-root")
                .find("stats-hero-facts")
                .bounds()
                .size
                .height
                <= px(80.0)
        );
    })
    .expect("render wide stats");

    let compact = open_sized_window(cx, &app, 960.0, 620.0);
    cx.update_window(compact, |_, window, cx| {
        window.resize(size(px(960.0), px(620.0)));
        window.render_frame(cx);
        assert!(window.try_find("stats-compression-track").is_none());
        let facts = window
            .within("oneasr-root")
            .find("stats-hero-facts")
            .bounds();
        let summary = window
            .within("oneasr-root")
            .find("stats-hero-summary")
            .bounds();
        assert!(
            facts.size.height <= px(80.0),
            "Compact Hero 必须保持水平，实际高度 {}",
            facts.size.height
        );
        assert!(
            facts.origin.x > summary.origin.x,
            "Compact 的压缩事实应留在摘要右侧：facts={facts:?} summary={summary:?}"
        );
    })
    .expect("render compact stats");
}

#[gpui_kit::test]
fn stats_body_aligns_with_page_title_at_wide_viewport(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let ledger = dir.join(oneasr_core::stats::LEDGER_FILE);
    let record = oneasr_core::stats::StatsRecord {
        v: oneasr_core::stats::LEDGER_VERSION,
        day: "2026-11-05".to_owned(),
        media_sec: Some(600.0),
        process_ms: 60_000,
        lang: "zh".to_owned(),
        transcript: true,
        ok: true,
        cues: 120,
    };
    let line = serde_json::to_string(&record).expect("serialize deterministic stats record");
    std::fs::write(&ledger, line + "\n").expect("write deterministic stats ledger");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.stats.reload();
            app.screen = crate::ui::Screen::Stats;
            cx.notify();
        });
    });

    let handle = open_sized_window(cx, &app, 1920.0, 1032.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let title = window.find("page-title").bounds();
        let body = window.find("stats-body").bounds();
        let scroll = window.find("stats-scroll").bounds();
        assert!(
            (f32::from(body.origin.x) - f32::from(title.origin.x)).abs() <= 1.0,
            "统计内容左缘应与标题对齐：body={body:?} title={title:?}"
        );
        assert!(
            f32::from(scroll.origin.x) + f32::from(scroll.size.width)
                > f32::from(body.origin.x) + f32::from(body.size.width),
            "统计滚动层应延伸到窗口最右缘，为滚动条留出通道：scroll={scroll:?} body={body:?}"
        );
    })
    .expect("measure wide stats alignment");
}

#[gpui_kit::test]
fn page_title_shares_one_spine_across_screens(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, _| app.setup = None);
    });
    let handle = open_sized_window(cx, &app, 1920.0, 1032.0);

    let mut xs = Vec::new();
    for screen in [
        crate::ui::Screen::Queue,
        crate::ui::Screen::Models,
        crate::ui::Screen::Settings,
        crate::ui::Screen::Stats,
        crate::ui::Screen::History,
        crate::ui::Screen::Hotwords,
    ] {
        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.screen = screen;
                cx.notify();
            });
            window.render_frame(cx);
        })
        .expect("switch screen");
        let x = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                f32::from(window.find("page-title").bounds().origin.x)
            })
            .expect("measure page title x");
        xs.push((screen.nav_id(), x));
    }
    let first = xs[0].1;
    for (screen, x) in &xs {
        assert!(
            (x - first).abs() <= 1.0,
            "切页时标题横向跳动：{screen} x={x}, Queue x={first}; all={xs:?}"
        );
    }
}

#[gpui_kit::test]
fn queue_list_card_aligns_with_page_title(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("queue-spine.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let title = window.find("page-title").bounds();
        let card = window.find("queue-list-card").bounds();
        let sidebar = window.find("sidebar").bounds();
        let context_bar = window.find("context-bar").bounds();
        // 贴边新布局：列表左缘紧贴 sidebar 右缘（外边距归零，不再与标题同线），
        // 标题仍保留响应式 gutter 内缩；列表顶缘与 context-bar 底缘贴合。
        let sidebar_right = f32::from(sidebar.origin.x) + f32::from(sidebar.size.width);
        let gutter =
            crate::design::tokens::layout::Width::from_px(1360.0).gutter();
        assert!(
            (f32::from(card.origin.x) - sidebar_right).abs() <= 1.0,
            "Queue 列表左缘应紧贴 sidebar 右缘：card={card:?} sidebar={sidebar:?}"
        );
        assert!(
            (f32::from(title.origin.x) - sidebar_right - gutter).abs() <= 1.0,
            "页面标题应距 sidebar 右缘一个 gutter：title={title:?} sidebar={sidebar:?} gutter={gutter}"
        );
        let context_bottom =
            f32::from(context_bar.origin.y) + f32::from(context_bar.size.height);
        assert!(
            (f32::from(card.origin.y) - context_bottom).abs() <= 1.0,
            "Queue 列表顶缘应与 context-bar 底缘贴合：card={card:?} context_bar={context_bar:?}"
        );
    })
    .expect("measure queue list spine");
}

#[gpui_kit::test]
fn page_title_scales_to_card_title_when_compact(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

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

    // 1200px 侧栏是展开的：顶栏不再复读「语音转录」，空队列左槽留空，
    // 所以它比空态章节标题矮。1000px 收成图标轨，#page-title 才写回导航名。
    let wide_title = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let title = window.find("page-title").bounds();
            let section = window.find("queue-empty-title").bounds();
            assert!(
                title.size.height < section.size.height,
                "展开侧栏的顶栏不能再是一枚章节标题：title={title:?} section={section:?}"
            );
            assert!(window.try_find("context-bar").is_some());
            assert!(window.try_find("start-all").is_some());
            title
        })
        .expect("measure the page title");

    let compact = open_sized_window(cx, &app, 1000.0, 700.0);
    cx.update_window(compact, |_, window, cx| {
        window.render_frame(cx);
        let compact_title = window
            .try_find("page-title")
            .expect("紧凑视口下必须保留页面标题，不能留左上空白")
            .bounds();
        let section = window.find("queue-empty-title").bounds();
        assert!(
            compact_title.size.height > wide_title.size.height,
            "图标轨必须写出导航名，展开侧栏的空队列不再复读：compact={compact_title:?}, wide={wide_title:?}"
        );
        assert!(
            compact_title.size.height < section.size.height,
            "图标轨上的导航名是卡片标题级，不是大标题：compact={compact_title:?} section={section:?}"
        );
        let add = window.find("add-media").bounds();
        assert!(
            compact_title.bottom() > add.top() && add.bottom() > compact_title.top(),
            "紧凑标题必须与右侧操作落在同一水平页头行：title={compact_title:?}, add={add:?}"
        );
        assert!(
            window.try_find("queue-empty-title").is_some(),
            "内容本身仍在：标题与内容共存"
        );
    })
    .expect("render compact page title");
}

#[gpui_kit::test]
fn compact_sidebar_collapses_to_icon_rail_and_preserves_workspace(cx: &mut TestAppContext) {
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 960.0, 620.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let sidebar = window.find("sidebar").bounds();
        assert_eq!(
            sidebar.size.width,
            px(crate::design::tokens::size::SIDEBAR_COMPACT),
            "紧凑视口侧栏必须收拢为 56 px 图标轨：{sidebar:?}"
        );
        let pill = window.find("nav-magic-pill-top").bounds();
        assert!(
            pill.left() >= sidebar.left()
                && pill.right() <= sidebar.right()
                && pill.top() >= sidebar.top()
                && pill.bottom() <= sidebar.bottom(),
            "选中胶囊必须严格留在图标轨内部：pill={pill:?}, sidebar={sidebar:?}"
        );
    })
    .expect("measure compact icon rail sidebar");

    cx.simulate_window_resize(handle, gpui_kit::size(px(1360.0), px(760.0)));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let sidebar = window.find("sidebar").bounds();
        assert!(
            f32::from(sidebar.size.width) >= crate::design::tokens::size::SIDEBAR,
            "宽窗侧栏必须自动展开回图标+文字宽度：{sidebar:?}"
        );
    })
    .expect("measure expanded sidebar at wide width");
}

#[gpui_kit::test]
fn sidebar_toggle_collapses_to_centered_icons_and_expands_back(cx: &mut TestAppContext) {
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.sidebar_collapsed = None;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let executor = cx.executor();
    let settle = |cx: &mut TestAppContext| {
        executor.advance_clock(std::time::Duration::from_secs(1));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
        })
        .expect("render sidebar toggle frame");
    };

    let expanded_bar_w = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let sidebar = window.find("sidebar").bounds();
            assert!(
                f32::from(sidebar.size.width) > crate::design::tokens::size::SIDEBAR_COMPACT + 10.0,
                "默认侧栏必须展开：{sidebar:?}"
            );
            assert!(
                window.try_find("nav-guide").is_none(),
                "侧栏不该再有使用说明"
            );
            let toggle = window.find("sidebar-toggle");
            assert_eq!(
                toggle.label(),
                Some(crate::i18n::t(crate::i18n::L::SIDEBAR_COLLAPSE)),
                "展开时切换按钮名必须是收起"
            );
            assert_ne!(
                toggle.selected(),
                Some(true),
                "收起按钮不是导航目的地，不能呈选中态"
            );
            assert!(window.try_find("nav-queue-label").is_some(), "展开时标签在");
            assert!(
                window.try_find("sidebar-toggle-label").is_some(),
                "展开时收起按钮要带文字"
            );
            let settings = window.find("nav-settings").bounds();
            let toggle_bounds = toggle.bounds();
            assert!(
                settings.bottom() <= toggle_bounds.top() + px(1.0),
                "收起按钮必须排在偏好设置下面：settings={settings:?} toggle={toggle_bounds:?}"
            );
            assert!(
                toggle_bounds.top() >= sidebar.top()
                    && toggle_bounds.bottom() <= sidebar.bottom() + px(1.0),
                "收起按钮必须在侧栏里：toggle={toggle_bounds:?} sidebar={sidebar:?}"
            );
            window.find("context-bar").bounds().size.width
        })
        .expect("measure expanded sidebar");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("sidebar-toggle", cx);
    })
    .expect("click sidebar toggle");
    settle(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let sidebar = window.find("sidebar").bounds();
        assert!(
            (f32::from(sidebar.size.width) - crate::design::tokens::size::SIDEBAR_COMPACT).abs()
                <= 1.5,
            "点切换后侧栏必须收成图标轨宽：{sidebar:?}"
        );
        assert!(
            window.try_find("nav-queue-label").is_none(),
            "收起时导航标签必须不在（只留图标）"
        );
        assert!(
            window.try_find("sidebar-toggle-label").is_none(),
            "收起时收起按钮只留图标"
        );
        let icon = window.find("nav-queue-icon").bounds();
        let icon_center = f32::from(icon.origin.x) + f32::from(icon.size.width) / 2.0;
        let toggle_icon = window.find("sidebar-toggle-icon").bounds();
        let toggle_center =
            f32::from(toggle_icon.origin.x) + f32::from(toggle_icon.size.width) / 2.0;
        let sidebar_center = f32::from(sidebar.origin.x) + f32::from(sidebar.size.width) / 2.0;
        assert!(
            (icon_center - sidebar_center).abs() <= 2.0,
            "收起时图标必须居中：icon={icon:?} sidebar={sidebar:?}"
        );
        assert!(
            (toggle_center - sidebar_center).abs() <= 2.0,
            "收起时切换图标必须居中：icon={toggle_icon:?} sidebar={sidebar:?}"
        );
        assert_eq!(
            window.find("sidebar-toggle").label(),
            Some(crate::i18n::t(crate::i18n::L::SIDEBAR_EXPAND)),
            "收起时切换按钮名必须是展开"
        );
        assert_ne!(window.find("sidebar-toggle").selected(), Some(true));
        assert_eq!(
            window.find("sidebar-toggle").focused(),
            Some(true),
            "切换按钮必须能拿到键盘焦点"
        );
        let bar_w = window.find("context-bar").bounds().size.width;
        assert!(
            bar_w > expanded_bar_w + px(30.0),
            "收起后主区必须回收宽度：{bar_w:?} vs 展开时 {expanded_bar_w:?}"
        );
    })
    .expect("measure collapsed sidebar");
    cx.update(|cx| {
        assert_eq!(
            app.read(cx).sidebar_collapsed,
            Some(true),
            "点击必须记下手动收起覆盖"
        );
    });

    // 焦点留在切换按钮上。Enter 只翻转一次：再挂一层 key_down 会翻回去。
    cx.update_window(handle, |_, window, cx| window.press("enter", cx))
        .expect("press enter on sidebar toggle");
    cx.update(|cx| {
        assert_eq!(
            app.read(cx).sidebar_collapsed,
            Some(false),
            "Enter 必须只翻转一次，落在展开"
        );
    });
    settle(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let sidebar = window.find("sidebar").bounds();
        assert!(
            f32::from(sidebar.size.width) >= crate::design::tokens::size::SIDEBAR,
            "Enter 展开后侧栏必须回到图标+文字宽度：{sidebar:?}"
        );
        assert!(
            window.try_find("nav-queue-label").is_some(),
            "展开后导航标签必须回来"
        );
        let queue_row = window.find("nav-queue").bounds();
        let hotwords_row = window.find("nav-hotwords").bounds();
        let models_row = window.find("nav-models").bounds();
        let toggle_row = window.find("sidebar-toggle").bounds();
        assert!(
            queue_row.origin.y < hotwords_row.origin.y
                && hotwords_row.origin.y < models_row.origin.y
                && models_row.origin.y < toggle_row.origin.y,
            "导航分组顺序应为主区→次区→底部，收起按钮在最下：queue={queue_row:?} hotwords={hotwords_row:?} models={models_row:?} toggle={toggle_row:?}"
        );
    })
    .expect("measure re-expanded sidebar");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = crate::ui::Screen::Settings;
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let pill = window.find("nav-magic-pill-bottom").bounds();
        let toggle = window.find("sidebar-toggle").bounds();
        assert!(
            pill.bottom() <= toggle.top() + px(1.0),
            "选中胶囊不能盖到收起按钮上：pill={pill:?} toggle={toggle:?}"
        );
        assert_ne!(window.find("sidebar-toggle").selected(), Some(true));
    })
    .expect("pill stays off the toggle");
}

#[gpui_kit::test]
fn titlebar_logo_opens_homepage_without_collapsing_the_sidebar(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.sidebar_collapsed = Some(false);
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let logo = window.find("titlebar-logo");
        let label = logo.label().unwrap_or_default();
        assert!(
            label.contains("oneasr.app"),
            "标志的可达名必须说明会打开官网：{label}"
        );
        assert_eq!(logo.role(), Some(gpui_kit::Role::Link));
        window.click("titlebar-logo", cx);
    })
    .expect("click titlebar logo");
    cx.update(|cx| {
        let app = app.read(cx);
        assert_eq!(
            app.last_opened_url.as_deref(),
            Some(oneasr_core::update::HOMEPAGE),
            "标志必须打开官网"
        );
        assert_eq!(app.sidebar_collapsed, Some(false), "点标志不能收起侧栏");
    });
}

#[gpui_kit::test]
fn sidebar_missing_model_dot_never_overlaps_models_label(cx: &mut TestAppContext) {
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.update_settings(cx, |s| {
                s.asr_model_dir = dir.join("__no_such_asr__");
            });
        });
    });

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    for ui_lang in ["zh", "en"] {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.set_ui_language(ui_lang, cx);
            });
        });
        cx.simulate_window_resize(handle, gpui_kit::size(px(1360.0), px(760.0)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let row = window.find("nav-models").bounds();
            let icon = window.find("nav-models-icon").bounds();
            let label = window.find("nav-models-label").bounds();
            let dot = window.find("nav-models-dot").bounds();
            assert!(
                dot.right() < label.left(),
                "{ui_lang} 缺失红点不能压在文字上：dot={dot:?}, label={label:?}"
            );
            assert!(
                dot.left() >= row.left()
                    && dot.right() <= row.right()
                    && dot.top() >= row.top()
                    && dot.bottom() <= row.bottom(),
                "{ui_lang} 缺失红点应留在模型导航项内：dot={dot:?}, row={row:?}"
            );
            assert!(
                dot.right() <= icon.right() + px(3.0),
                "{ui_lang} 缺失红点应贴在图标右上角：dot={dot:?}, icon={icon:?}"
            );
        })
        .expect("measure expanded sidebar dot");

        cx.simulate_window_resize(handle, gpui_kit::size(px(960.0), px(620.0)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let row = window.find("nav-models").bounds();
            let icon = window.find("nav-models-icon").bounds();
            let dot = window.find("nav-models-dot").bounds();
            assert!(
                dot.left() >= row.left()
                    && dot.right() <= row.right()
                    && dot.top() >= row.top()
                    && dot.bottom() <= row.bottom(),
                "{ui_lang} 紧凑图标轨下的红点应留在导航项内：dot={dot:?}, row={row:?}"
            );
            assert!(
                dot.right() <= icon.right() + px(3.0) && dot.top() <= icon.top() + px(2.0),
                "{ui_lang} 紧凑图标轨下红点应锚在图标右上角：dot={dot:?}, icon={icon:?}"
            );
        })
        .expect("measure compact sidebar dot");
    }
    oneasr_core::i18n::set_ui_lang(oneasr_core::i18n::detect_system_lang());
}

fn history_run(dir: &std::path::Path, id: &str) -> crate::history::HistoryEntry {
    crate::history::HistoryEntry {
        id: id.to_owned(),
        created_at: "2026-11-25 12:00:00".to_owned(),
        day: "2026-11-25".to_owned(),
        name: format!("{id}.wav"),
        stem: id.to_owned(),
        source: PathBuf::from(format!("{id}.wav")),
        language: "zh".to_owned(),
        media_sec: 12.0,
        process_sec: 2.0,
        formats: ["srt".to_owned()].into_iter().collect(),
        dir: dir.join("history").join(id),
        has_timeline: false,
        preset: "standard".to_owned(),
        script: String::new(),
        beautify: false,
        has_transcript: false,
        alignment: false,
        asr_model: "0.6b".to_owned(),
        aligner_model: "ultra".to_owned(),
        size_bytes: 512,
        stages: Vec::new(),
    }
}

#[gpui_kit::test]
fn history_inspector_switch_stays_steady(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let ids = ["first", "second"];
    cx.update(|cx| {
        app.read(cx).history_view().clone().update(cx, |view, cx| {
            for id in ids {
                view.push_entry(history_run(&dir, id), cx);
            }
        });
        app.update(cx, |a, cx| {
            a.setup = None;
            a.screen = crate::ui::Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(format!("hist-row-{}", ids[0]), cx);
        w.render_frame(cx);
    })
    .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.update_window(handle, |_, w, cx| {
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        super::queue::assert_inspector_steady(w, "history-detail", |w| {
            w.click(format!("hist-row-{}", ids[1]), cx);
            w.render_frame(cx);
            assert_eq!(
                app.read(cx)
                    .history_view()
                    .read(cx)
                    .state()
                    .selected_entries()[0]
                    .id,
                ids[1]
            );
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
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_inspector_follows_selection_and_opens_exact_run(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root().join("inspector-fixture");
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            for id in ["first", "second"] {
                let mut entry = history_run(&dir, id);
                entry.stages = vec![(id.into(), 1200)];
                std::fs::create_dir_all(&entry.dir).unwrap();
                std::fs::write(
                    entry.dir.join(format!("{id}.srt")),
                    format!("1\n00:00:00,000 --> 00:00:01,000\n{id}\n"),
                )
                .unwrap();
                view.push_entry(entry, cx);
            }
        });
        app.update(cx, |a, cx| {
            a.setup = None;
            a.screen = Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        app.update(cx, |a, cx| a.ensure_history_search(w, cx));
        w.render_frame(cx);
        w.find("history-detail-empty");
        app.update(cx, |a, cx| {
            a.set_history_query_for_test("unmatched-inspector", cx)
        });
        w.render_frame(cx);
        w.find("history-no-match-title");
        w.find("history-detail-empty");
        w.find("history-toolbar");
        w.click("history-clear-search", cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("history-toolbar").bounds().right(),
            w.find("history-detail").bounds().left()
        );
        for id in ["second", "first"] {
            w.click(format!("hist-row-{id}"), cx);
            w.render_frame(cx);
            w.find("history-detail-preview");
            w.find("history-detail-stages");
            assert_eq!(history.read(cx).preview().unwrap().lines, [id]);
        }
        w.click("history-detail-edit", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(app.read(cx).screen, Screen::SubtitleEdit);
        assert_eq!(app.read(cx).subtitle_state().unwrap().title, "first");
    });
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn history_strip_yields_to_batch_bar(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    cx.update(|cx| {
        cx.set_reduce_motion(false);
        history.update(cx, |view, cx| {
            for id in ["strip-a", "strip-b"] {
                view.push_entry(history_run(&pin_data_root(), id), cx);
            }
        });
        app.update(cx, |a, cx| {
            a.setup = None;
            a.screen = crate::ui::Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 960., 620.);
    cx.update_window(handle, |_, w, cx| {
        app.update(cx, |a, cx| a.ensure_history_search(w, cx));
        w.render_frame(cx);
        assert!(w.try_find("history-detail").is_none());
        w.click("hist-row-strip-a", cx);
        w.render_frame(cx);
        w.find("history-detail-strip");
        w.click("hist-check-strip-b", cx);
        w.render_frame(cx);
        w.find("history-batch-bar");
        assert!(w.try_find("history-detail-strip").is_none());
    })
    .unwrap();
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.update_window(handle, |_, w, cx| {
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        w.click("history-batch-clear", cx);
        w.render_frame(cx);
        w.find("history-batch-bar-exiting");
        assert!(w.try_find("history-batch-bar").is_none());
    })
    .unwrap();
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.update_window(handle, |_, w, cx| {
        w.simulate_next_frame(cx);
        w.render_frame(cx);
        assert!(w.try_find("history-batch-bar-exiting").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_export_popover_opens_at_the_row_button_and_stays_compact(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    cx.update(|cx| cx.set_reduce_motion(false));
    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    let id = "export-anchor-target";
    cx.update(|cx| {
        history.update(cx, |view, cx| view.push_entry(history_run(&dir, id), cx));
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    // 点单行的导出按钮：浮层应贴着这个按钮展开，而不是跑到顶部工具栏。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(format!("hist-export-{id}"), cx);
    })
    .expect("点单行导出按钮");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let button = window.find(format!("hist-export-{id}")).bounds();
        let surface = window.find("history-export-panel").bounds();
        let (sw, sh) = (
            f32::from(surface.size.width),
            f32::from(surface.size.height),
        );
        assert!(sw <= 232.0 && sh <= 210.0, "导出浮层又宽又空：{sw}x{sh}");
        assert!(
            f32::from(surface.origin.x) >= 0.0
                && f32::from(surface.origin.y) >= 0.0
                && f32::from(surface.origin.x) + sw <= 1600.0
                && f32::from(surface.origin.y) + sh <= 900.0,
            "导出浮层溢出窗口：origin=({:?},{:?}) size={sw}x{sh}",
            surface.origin.x,
            surface.origin.y
        );
        // 贴着按钮展开：浮层上缘在按钮下缘附近（下方弹出），或下缘贴着按钮上缘（向上翻转）。
        let top = f32::from(surface.origin.y);
        let btn_top = f32::from(button.origin.y);
        let btn_bottom = btn_top + f32::from(button.size.height);
        assert!(
            (top >= btn_top - 8.0 && top <= btn_bottom + 24.0) || top + sh <= btn_top + 8.0,
            "浮层应贴着单行导出按钮（按钮 y {btn_top}..{btn_bottom}，浮层 top {top} 高 {sh}）"
        );
        // 水平上也要贴着按钮（锚点在按钮上）：浮层左右缘不许离按钮一个浮层宽以上。
        let left = f32::from(surface.origin.x);
        let btn_left = f32::from(button.origin.x);
        let btn_right = btn_left + f32::from(button.size.width);
        assert!(
            left >= btn_left - sw - 24.0 && left <= btn_right + 24.0,
            "浮层应贴着单行导出按钮（按钮 x {btn_left}..{btn_right}，浮层 left {left} 宽 {sw}）"
        );
    })
    .expect("量导出浮层");
    cx.update(|cx| {
        let view = history.read(cx);
        let export = view.state().export().expect("导出状态应打开");
        assert_eq!(export.ids, vec![id.to_owned()]);
    });
    let exit = crate::design::motion::DUR_EXIT;
    cx.executor().advance_clock(exit * 2);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("history-export-cancel", cx);
        w.render_frame(cx);
        assert!(history.read(cx).state().export().is_none());
    })
    .unwrap();
    cx.executor().advance_clock(exit / 2);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("history-export-panel").role(), None);
        assert!(
            w.try_find("history-export-anchor").is_none(),
            "逻辑关闭后退场期间活动 Popover 触发层必须已卸载"
        );
        for id in [
            "history-fmt-srt",
            "history-export-cancel",
            "history-export-confirm",
        ] {
            assert_eq!(w.find(id).disabled(), Some(true), "{id}");
            assert_eq!(w.find(id).role(), None, "退场控件角色必须卸载：{id}");
        }
    })
    .unwrap();
    cx.executor().advance_clock(exit / 2);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("history-export-panel").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn history_export_popover_stays_in_the_list_pane_and_dismisses_on_navigation_resize_and_scroll(
    cx: &mut TestAppContext,
) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{ScrollDelta, point, px, size};

    cx.update(|cx| cx.set_reduce_motion(false));
    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            for ix in 0..24 {
                view.push_entry(history_run(&dir, &format!("export-row-{ix}")), cx);
            }
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    // 打开后向左展开，右缘不越过列表/详情分隔线。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("hist-export-export-row-23", cx);
        window.render_frame(cx);
        let panel = window.find("history-export-panel").bounds();
        let detail = window.find("history-detail").bounds();
        assert!(
            panel.right() <= detail.left() + px(1.0),
            "导出浮层不能盖住右侧任务详情：panel={panel:?} detail={detail:?}"
        );
        assert!(
            panel.left() >= px(0.0)
                && panel.top() >= px(0.0)
                && panel.right() <= px(1600.0)
                && panel.bottom() <= px(900.0),
            "导出浮层要钳在窗口内：{panel:?}"
        );
    })
    .unwrap();
    assert!(cx.update(|cx| {
        app.read(cx)
            .history_view()
            .read(cx)
            .state()
            .export()
            .is_some()
    }));

    // 切页关闭。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.go_screen(Screen::Queue, window, cx));
        window.render_frame(cx);
        app.update(cx, |app, cx| app.go_screen(Screen::History, window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    assert!(
        cx.update(|cx| app
            .read(cx)
            .history_view()
            .read(cx)
            .state()
            .export()
            .is_none()),
        "切页应关闭导出浮层"
    );

    // 改窗口尺寸关闭。
    cx.simulate_window_resize(handle, size(px(1500.0), px(820.0)));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("hist-export-export-row-23", cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert!(cx.update(|cx| {
        app.read(cx)
            .history_view()
            .read(cx)
            .state()
            .export()
            .is_some()
    }));
    cx.simulate_window_resize(handle, size(px(1600.0), px(900.0)));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
    assert!(
        cx.update(|cx| app
            .read(cx)
            .history_view()
            .read(cx)
            .state()
            .export()
            .is_none()),
        "窗口尺寸变化应关闭导出浮层（旧锚点已过时）"
    );

    // 列表滚动关闭。
    cx.update_window(handle, |_, window, cx| {
        window.click("hist-export-export-row-23", cx);
        window.render_frame(cx);
        window.scroll(
            "hist-row-export-row-23",
            ScrollDelta::Pixels(point(px(0.0), px(-240.0))),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();
    assert!(
        cx.update(|cx| app
            .read(cx)
            .history_view()
            .read(cx)
            .state()
            .export()
            .is_none()),
        "列表滚动应关闭导出浮层"
    );
}

#[gpui_kit::test]
fn history_swipe_leaving_the_list_does_not_swallow_the_next_click(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, px};

    let app = fresh_app(cx);
    let history = cx.update(|cx| app.read(cx).history_view().clone());
    let dir = pin_data_root();
    cx.update(|cx| {
        history.update(cx, |view, cx| {
            view.push_entry(history_run(&dir, "swipe-a"), cx);
            view.push_entry(history_run(&dir, "swipe-b"), cx);
        });
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::History;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let row_pt = |window: &mut gpui_kit::Window, id: &str| {
            let bound = window.find(format!("hist-row-{id}")).bounds();
            gpui_kit::point(bound.origin.x + px(120.0), bound.center().y)
        };
        let pa = row_pt(window, "swipe-a");
        let pb = row_pt(window, "swipe-b");
        window.pointer_move(pa, None, cx);
        window.pointer_down(pa, MouseButton::Left, cx);
        window.pointer_move(pb, Some(MouseButton::Left), cx);
        assert_eq!(
            history.read(cx).state().checked().len(),
            2,
            "拖拽应多选两行"
        );
        // 在列表外松开：不能把 suppress_click 留到下一次点击。
        window.pointer_up(gpui_kit::point(px(1200.0), pb.y), MouseButton::Left, cx);
        window.render_frame(cx);
        window.click("hist-row-swipe-b", cx);
        window.render_frame(cx);
        let checked: Vec<_> = history.read(cx).state().checked().iter().cloned().collect();
        assert_eq!(
            checked,
            vec!["swipe-b".to_owned()],
            "列表外松开后的下一次点击不能被吞掉"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn score_tip_closes_when_leaving_or_dismissing_overlays(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let tip = cx.update(|cx| {
        cx.new(|_| {
            crate::ui::score_tip::ScoreTip::new(
                "精度 5.0".into(),
                gpui_kit::point(gpui_kit::px(40.0), gpui_kit::px(40.0)),
            )
        })
    });
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.setup = None;
            app.score_tip.shown = Some(tip.clone());
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| app.dismiss_overlays(window, cx));
        window.render_frame(cx);
        assert!(
            app.read(cx).score_tip.shown.is_none(),
            "Esc/取消浮层时应收起评分浮层"
        );
    })
    .unwrap();

    let tip = cx.update(|cx| {
        cx.new(|_| {
            crate::ui::score_tip::ScoreTip::new(
                "速度 4.0".into(),
                gpui_kit::point(gpui_kit::px(40.0), gpui_kit::px(40.0)),
            )
        })
    });
    cx.update(|cx| {
        app.update(cx, |app, _| app.score_tip.shown = Some(tip));
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        app.update(cx, |app, cx| app.go_screen(Screen::Stats, window, cx));
        window.render_frame(cx);
        assert!(
            app.read(cx).score_tip.shown.is_none(),
            "切页后不能留着跟着光标的评分浮层"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn stats_year_total_and_column_hover_label_and_go_screen_clear(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let ledger = dir.join(oneasr_core::stats::LEDGER_FILE);
    let record = |day: &str| oneasr_core::stats::StatsRecord {
        v: oneasr_core::stats::LEDGER_VERSION,
        day: day.to_owned(),
        media_sec: Some(600.0),
        process_ms: 60_000,
        lang: "zh".to_owned(),
        transcript: false,
        ok: true,
        cues: 10,
    };
    std::fs::write(
        &ledger,
        serde_json::to_string(&record("2026-11-05")).unwrap()
            + "\n"
            + &serde_json::to_string(&record("2026-11-06")).unwrap()
            + "\n",
    )
    .unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.stats.reload();
            app.screen = Screen::Stats;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 1600.0);
    let lang = oneasr_core::i18n::ui_lang();
    let total = crate::ui::stats::human_secs_in(lang, 1200.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let shown = window.find("stats-year-total");
        assert_eq!(
            shown.label(),
            Some(total.as_str()),
            "年度汇总必须显示总时长（宽屏/堆叠两条路一致）"
        );

        window.hover("stats-month-slot-m11", cx);
        window.render_frame(cx);
        let hover = app.read(cx).stats_hover().expect("month bar hover");
        assert_eq!(hover.chart, "stats-month");
        let month = crate::i18n::stats_month_tick(11);
        assert!(
            hover.text.contains(&month) && hover.text.contains(&total),
            "柱图悬停读数要带月份标签和时长：{:?}",
            hover.text
        );

        app.update(cx, |app, cx| {
            app.set_stats_bar_hover(true, "trend", "2026-11-05".into(), "stale".into(), cx);
            app.go_screen(Screen::Queue, window, cx);
        });
        window.render_frame(cx);
        assert!(
            app.read(cx).stats_hover().is_none(),
            "切页后不能留着上次柱子的悬停读数"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn settings_enabled_formats_counts_json_and_theme_cards_switch_theme(cx: &mut TestAppContext) {
    use gpui_kit::component::Theme;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.set_ui_language("zh", cx);
            app.update_settings(cx, |s| {
                s.output_srt = false;
                s.output_txt = false;
                s.output_vtt = false;
                s.output_ass = false;
                s.output_json = true;
            });
            app.screen = crate::ui::Screen::Settings;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1180.0, 720.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("theme-pick-pine-soot", cx);
    })
    .expect("click theme swatch");
    cx.update(|cx| {
        assert_eq!(
            app.read(cx).settings().selected_theme,
            "pine-soot",
            "点主题预览卡必须立刻切换草稿主题"
        );
        assert!(Theme::global(cx).is_dark(), "松烟应为暗色主题");
    });

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let json = window.find("fmt-json");
        assert_eq!(
            json.disabled(),
            Some(true),
            "JSON 是唯一格式时不能被取消勾选（enabled_formats 必须算上 JSON）"
        );
    })
    .expect("check JSON toggle");
}

/// 英文全名比中文长得多：五枚色卡按英文全名排开要 580 px，而 Wide 双栏的控件区只剩
/// 450–490 px，曾经被压成「Cela…」「P…」。现在 Wide 排 3 列 × 2 行等宽网格，
/// 单栏（Compact / Medium）仍守一行；任何宽度下色卡都不得比自己的自然宽度更窄。
#[gpui_kit::test]
fn settings_theme_chips_keep_full_labels_at_every_window_width(cx: &mut TestAppContext) {
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;

    const IDS: [&str; 5] = ["celadon", "paper", "moonlight", "pine-soot", "dusk-hill"];

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1180.0, 760.0);

    for ui_lang in ["zh", "en"] {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.set_ui_language(ui_lang, cx);
            });
        });

        // 单栏 Medium 宽度充裕：这里量到的就是五枚色卡的自然宽度，作为「没被压窄」的基准。
        cx.simulate_window_resize(handle, gpui_kit::size(px(1180.0), px(760.0)));
        let natural = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                IDS.map(|id| f32::from(window.find(format!("theme-pick-{id}")).bounds().size.width))
            })
            .expect("measure natural theme card width");

        for (w, h, label, grid) in [
            (880.0_f32, 560.0_f32, "Compact 880", false),
            (1280.0, 720.0, "Wide 1280", true),
            (1360.0, 760.0, "Wide 1360", true),
        ] {
            cx.simulate_window_resize(handle, gpui_kit::size(px(w), px(h)));
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let card = window.find("settings-block-general").bounds();
                let mut cards = Vec::new();
                for (ix, id) in IDS.iter().enumerate() {
                    let bounds = window.find(format!("theme-pick-{id}")).bounds();
                    assert!(
                        bounds.left() >= card.left() - px(0.5)
                            && bounds.right() <= card.right() + px(0.5),
                        "{ui_lang} {label}：{id} 越过通用卡片边界：{bounds:?} / {card:?}"
                    );
                    let width = f32::from(bounds.size.width);
                    assert!(
                        width >= natural[ix] - 0.5,
                        "{ui_lang} {label}：{id} 被压窄到 {width}（单栏自然宽 {}），标签会变省略号",
                        natural[ix]
                    );
                    cards.push((*id, f32::from(bounds.origin.y), width));
                }
                if grid {
                    let widest = cards.iter().map(|c| c.2).fold(0.0_f32, f32::max);
                    let narrowest = cards.iter().map(|c| c.2).fold(f32::MAX, f32::min);
                    assert!(
                        widest - narrowest <= 0.5,
                        "{ui_lang} {label}：网格里的五枚色卡必须等宽：{cards:?}"
                    );
                    assert!(
                        (cards[0].1 - cards[2].1).abs() <= 0.5
                            && (cards[3].1 - cards[4].1).abs() <= 0.5
                            && cards[3].1 > cards[0].1,
                        "{ui_lang} {label}：应排成 3 + 2 两行：{cards:?}"
                    );
                } else {
                    for (id, y, _) in &cards {
                        assert!(
                            (y - cards[0].1).abs() <= 1.0,
                            "{ui_lang} {label}：单栏里五枚色卡必须单行排齐，{id} 掉到了另一行：{cards:?}"
                        );
                    }
                }
            })
            .expect("measure theme chips row");
        }
    }
}

#[gpui_kit::test]
fn compact_status_chip_ellipsis_keeps_full_hint(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;
    use oneasr_core::settings::AsrTiming;

    fn ink_width(window: &gpui_kit::Window, text: &str, size_px: f32, weight: f32) -> f32 {
        let mut style = window.text_style();
        style.font_size = gpui_kit::px(size_px).into();
        style.font_weight = gpui_kit::FontWeight(weight);
        let shaped = window.text_system().shape_line(
            text.to_owned().into(),
            gpui_kit::px(size_px),
            &[style.to_run(text.len())],
            None,
        );
        f32::from(shaped.width())
    }

    let app = fresh_app(cx);
    let absent = pin_data_root().join("absent-chip-models");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.notice = Some(crate::app::Notice::info(
                "The model folder is not on this machine, so the status line stays long.",
            ));
            app.update_settings(cx, |settings| {
                settings.select_asr_model(ModelId::CohereTranscribe2B);
                settings.set_asr_timing(
                    ModelId::CohereTranscribe2B,
                    AsrTiming::Aligner(ModelId::QwenAlignUltra),
                );
                settings.set_model_dir(ModelId::CohereTranscribe2B, absent.clone());
                settings.set_model_dir(ModelId::QwenAlignUltra, absent.clone());
            });
        });
    });

    let handle = open_sized_window(cx, &app, 1024.0, 700.0);
    let trigger_id = format!("engine-asr-{}", ModelId::CohereTranscribe2B.as_str());
    let mut ellipsized = false;
    // 右侧提示槽宽度现在跟着窗口收，芯片在 640 之前已经不会被挤到省略号；
    // 再往下收到 520 仍必须能触发省略号，且悬停全文不丢。
    for width in [1024.0_f32, 880.0, 760.0, 720.0, 640.0, 560.0, 520.0] {
        cx.simulate_window_resize(
            handle,
            gpui_kit::size(gpui_kit::px(width), gpui_kit::px(700.0)),
        );
        let clipped = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.render_frame(cx);
                let trigger = window.find(trigger_id.clone()).bounds();
                let right = window.find("status-right").bounds();
                let trigger_right = f32::from(trigger.origin.x) + f32::from(trigger.size.width);
                let right_left = f32::from(right.origin.x);
                assert!(
                    trigger_right <= right_left + 1.0,
                    "{width} 芯片压到了右侧状态槽：trigger_right={trigger_right} right_left={right_left}"
                );
                let hint = window
                    .find(trigger_id.clone())
                    .label()
                    .unwrap_or("")
                    .to_owned();
                assert!(
                    hint.contains("Cohere 2B") && hint.contains("Ultra"),
                    "{width} 悬停全文应保留模型名，实际 {hint}"
                );
                let inside = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>, name: &str| {
                    let left = f32::from(bounds.origin.x);
                    let top = f32::from(bounds.origin.y);
                    let box_right = left + f32::from(bounds.size.width);
                    let bottom = top + f32::from(bounds.size.height);
                    let outer_left = f32::from(trigger.origin.x);
                    let outer_top = f32::from(trigger.origin.y);
                    let outer_right = outer_left + f32::from(trigger.size.width);
                    let outer_bottom = outer_top + f32::from(trigger.size.height);
                    assert!(
                        left >= outer_left - 1.0
                            && box_right <= outer_right + 1.0
                            && top >= outer_top - 1.0
                            && bottom <= outer_bottom + 1.0,
                        "{width} {name} 画出了芯片：box={bounds:?} trigger={trigger:?}"
                    );
                };
                let asr = window.find("engine-chip-asr").bounds();
                let timing = window.find("engine-chip-timing").bounds();
                inside(asr, "engine-chip-asr");
                inside(timing, "engine-chip-timing");
                let need = ink_width(window, "Cohere 2B", 12.0, 500.0);
                let asr_w = f32::from(asr.size.width);
                asr_w + 1.0 < need
            })
            .expect("measure status chip");
        if clipped {
            ellipsized = true;
            break;
        }
    }
    assert!(
        ellipsized,
        "收窄后「Cohere 2B」仍按整词宽度排版，省略号没有生效"
    );
}

#[gpui_kit::test]
fn status_bar_right_slot_does_not_starve_engine_chip_at_min_window(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.set_default_model(ModelId::CohereTranscribe2B, cx);
            app.notice = Some(crate::app::Notice::warn(
                "A long notice that would otherwise take the whole right side of the status bar",
            ));
            app.update_settings(cx, |s| s.sound = !s.sound);
        });
    });
    let handle = open_sized_window(cx, &app, 880.0, 560.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let trigger = window
            .find(format!(
                "engine-asr-{}",
                ModelId::CohereTranscribe2B.as_str()
            ))
            .bounds();
        let width = f32::from(trigger.size.width);
        assert!(
            width >= 180.0,
            "880px（WINDOW_MIN_W）下右侧槽不能把引擎芯片挤到只剩 {width}px：trigger={trigger:?}"
        );
        let right = window.find("status-right").bounds();
        assert!(
            f32::from(trigger.origin.x) + width <= f32::from(right.origin.x) + 1.0,
            "芯片不许压到右侧槽：trigger={trigger:?} right={right:?}"
        );
    })
    .expect("measure chip at min window");
}

#[gpui_kit::test]
fn status_bar_surfaces_notice_detail_in_accessible_label(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.notice = Some(
                crate::app::Notice::error("字幕打开失败")
                    .with_detail("unsupported subtitle extension"),
            );
        });
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);
    let description = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .find("status-message-text")
                .description()
                .map(str::to_owned)
        })
        .expect("render status bar");
    let description = description.expect("status message detail description");
    assert_eq!(description, "unsupported subtitle extension");
}

#[gpui_kit::test]
fn status_bar_keeps_progress_and_notice_or_undo_while_running(cx: &mut TestAppContext) {
    use crate::app::Notice;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("running-feedback.wav");
    std::fs::write(&media, b"stub").unwrap();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.add_paths(vec![media], cx);
            app.notice = None;
            app.runner.set_test_progress("run-active", Some(0.5));
            app.notice = Some(Notice::warn("运行中也要看到这条通知"));
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 880.0, 560.0);
    let assert_feedback = |cx: &mut TestAppContext, width: f32, message: &str| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(
                window.try_find("status-right").is_some(),
                "{width}：运行中右侧反馈槽不能被进度顶掉"
            );
            let right = window.find("status-right").bounds();
            let slot = window.find("status-message");
            assert_eq!(
                slot.label(),
                Some(message.to_owned()).as_deref(),
                "{width}：提示文案没有显示出来"
            );
            assert!(
                window.try_find("status-run").is_some(),
                "{width}：批次进度不能在运行中消失"
            );
            assert!(
                window.try_find("status-run-progress").is_some(),
                "{width}：进度条必须仍在"
            );
            let run = window.find("status-run").bounds();
            assert!(
                f32::from(run.size.width) > 1.0 && f32::from(run.size.height) > 1.0,
                "{width}：进度被压成 0 尺寸：{run:?}"
            );
            assert!(
                f32::from(run.origin.x) + f32::from(run.size.width)
                    <= f32::from(right.origin.x) + 1.0,
                "{width}：进度区压到了右侧反馈槽：run={run:?} right={right:?}"
            );
            assert!(
                f32::from(right.origin.x) + f32::from(right.size.width) <= width + 0.5,
                "{width}：右侧反馈溢出窗口：right={right:?}"
            );
        })
        .expect("render status bar while running");
    };
    assert_feedback(cx, 880.0, "运行中也要看到这条通知");
    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(1360.0), gpui_kit::px(760.0)));
        window.render_frame(cx);
    })
    .unwrap();
    assert_feedback(cx, 1360.0, "运行中也要看到这条通知");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let id = app.tasks()[0].id.clone();
            app.queue.remove_task(&id, std::time::Instant::now());
            app.notice = None;
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(880.0), gpui_kit::px(560.0)));
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("status-run").is_some());
        assert!(
            window.try_find("undo-last").is_some(),
            "运行中撤销条也必须可见、可点"
        );
        let run = window.find("status-run").bounds();
        let right = window.find("status-right").bounds();
        assert!(
            f32::from(run.origin.x) + f32::from(run.size.width) <= f32::from(right.origin.x) + 1.0,
            "撤销条出现时进度不能被挤出去：run={run:?} right={right:?}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn engine_popover_timing_and_open_models_rows_are_keyboard_focusable(cx: &mut TestAppContext) {
    use gpui_kit::Role;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;
    use oneasr_core::settings::AsrTiming;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.set_default_model(ModelId::CohereTranscribe2B, cx);
            app.set_asr_timing(ModelId::CohereTranscribe2B, AsrTiming::Builtin, cx);
            app.set_engine_menu("asr", true, cx);
        });
    });
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("engine-timing-0").role(),
            Some(Role::RadioButton),
            "时间轴档位是可键盘选中的单选项"
        );
        assert!(window.find("engine-timing-0").label().is_some());
        assert_eq!(
            window.find("engine-open-models-asr").role(),
            Some(Role::Button)
        );
        assert_eq!(
            window.find("engine-open-models-asr").label(),
            Some(crate::i18n::t(crate::i18n::L::ENGINE_OPEN_MODELS))
        );
        window.click("engine-timing-1", cx);
    })
    .expect("click timing option");
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            app.read(cx)
                .settings()
                .asr_timing_of(ModelId::CohereTranscribe2B),
            AsrTiming::Aligner(ModelId::QwenAlignUltra),
            "点时间轴档位应落到设置"
        );
        app.update(cx, |app, cx| {
            app.set_asr_timing(ModelId::CohereTranscribe2B, AsrTiming::Builtin, cx);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("engine-timing-1").focused(),
            Some(true),
            "时间轴档位要能保持键盘焦点"
        );
        window.press("enter", cx);
    })
    .expect("enter timing option");
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            app.read(cx)
                .settings()
                .asr_timing_of(ModelId::CohereTranscribe2B),
            AsrTiming::Aligner(ModelId::QwenAlignUltra),
            "Enter 应选中聚焦的时间轴档位"
        );
        assert!(
            app.read(cx).engine_menu_open("asr"),
            "切换时间轴档位不关浮层"
        );
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("engine-timing-2", cx);
        window.render_frame(cx);
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("engine-open-models-asr").focused(),
            Some(true),
            "Tab 应进入「打开模型库」行"
        );
        window.press("enter", cx);
    })
    .expect("enter open models row");
    cx.run_until_parked();
    cx.update(|cx| {
        let app = app.read(cx);
        assert_eq!(app.screen, crate::ui::Screen::Models, "Enter 应打开模型页");
        assert!(!app.engine_menu_open("asr"), "打开模型页后引擎浮层收起");
    });
}

#[gpui_kit::test]
fn window_menu_and_engine_popover_are_mutually_exclusive(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.set_default_model(ModelId::Qwen3Asr06B, cx);
        });
    });
    // 1. 引擎浮层已开时打开卡片右键菜单：引擎浮层必须让位。
    cx.update(|cx| {
        app.update(cx, |app, cx| app.set_engine_menu("asr", true, cx));
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("engine-popover-panel-asr").is_some(),
            "前提：引擎浮层已渲染"
        );
        right_click_at(
            window,
            "models-card-fluid-speech-pro",
            gpui_kit::point(gpui_kit::px(16.0), gpui_kit::px(16.0)),
            cx,
        );
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("popup-menu").is_some(), "右键菜单应打开");
        assert!(
            !app.read(cx).engine_menu_open("asr"),
            "菜单打开后引擎浮层状态必须清掉"
        );
        assert!(
            window.try_find("engine-popover-panel-asr").is_none(),
            "引擎浮层内容必须收起"
        );
    })
    .expect("menu closes engine popover");
    // 2. 反过来：菜单开着时打开引擎浮层，菜单必须关闭。
    cx.update(|cx| {
        app.update(cx, |app, cx| app.set_engine_menu("asr", true, cx));
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("engine-popover-panel-asr").is_some(),
            "引擎浮层应重新打开"
        );
        assert!(
            window.try_find("popup-menu").is_none(),
            "菜单必须被引擎浮层顶掉"
        );
        assert!(app.read(cx).engine_menu_open("asr"));
    })
    .expect("engine popover closes menu");
}

#[gpui_kit::test]
fn ctrl_z_scope_only_undoes_queue_on_queue_and_transcript_but_button_always_works(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let media = dir.join("undo-scope.wav");
    std::fs::write(&media, b"stub").ok();
    clear_rows(cx, &app);
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update(|cx| {
        app.update(cx, |app, _cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
        });
    });
    for screen in [
        crate::ui::Screen::Hotwords,
        crate::ui::Screen::History,
        crate::ui::Screen::Stats,
        crate::ui::Screen::Models,
        crate::ui::Screen::Settings,
    ] {
        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, cx| {
                if app.tasks().is_empty() {
                    app.add_paths(vec![media.clone()], cx);
                }
                let id = app.tasks()[0].id.clone();
                app.remove_task(&id, cx);
                app.go_screen(screen, window, cx);
            });
            window.render_frame(cx);
        })
        .expect("switch screen");
        cx.update(|cx| {
            assert_eq!(app.read(cx).tasks().len(), 0);
            assert!(
                app.read(cx).undo_live().is_some(),
                "前提：有可撤销的队列删除"
            );
            app.update(cx, |app, cx| app.undo_last(cx));
        });
        cx.update(|cx| {
            assert_eq!(
                app.read(cx).tasks().len(),
                0,
                "在 {} 页按 Ctrl+Z 不许偷偷撤销队列删除",
                screen.nav_label()
            );
            assert!(app.read(cx).undo_live().is_some(), "撤销条应仍在");
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("undo-last", cx);
            window.render_frame(cx);
        })
        .expect("click undo-last button");
        cx.update(|cx| {
            assert_eq!(
                app.read(cx).tasks().len(),
                1,
                "底栏撤销按钮在 {} 页也必须能用",
                screen.nav_label()
            );
        });
    }
}

#[gpui_kit::test]
fn status_bar_context_summary_scopes_to_page_and_keeps_batch_progress_at_min_window(
    cx: &mut TestAppContext,
) {
    use crate::app::task::{TaskPageKind, TaskStatus};
    use crate::i18n::{L, history_filter_summary_in};
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::i18n::UiLang;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let mut paths = Vec::new();
    for name in [
        "ctx-a0.wav",
        "ctx-a1.wav",
        "ctx-a2.wav",
        "ctx-s0.wav",
        "ctx-s1.wav",
    ] {
        let path = dir.join(name);
        std::fs::write(&path, b"stub").unwrap();
        paths.push(path);
    }
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_paths(paths, cx);
            app.notice = None;
            let ids: Vec<String> = app.tasks().iter().map(|t| t.id.clone()).collect();
            assert_eq!(ids.len(), 5);
            for (i, id) in ids.iter().enumerate() {
                let task = app.queue.find_task_mut(id).unwrap();
                task.page = if i < 3 {
                    TaskPageKind::Auto
                } else {
                    TaskPageKind::Script
                };
                task.status = match i {
                    0 => TaskStatus::Pending,
                    1 => TaskStatus::Queued,
                    2 => TaskStatus::Error,
                    3 => TaskStatus::Pending, // 未挂文稿的 Script 行
                    _ => TaskStatus::Done,
                };
            }
            app.queue.find_task_mut(&ids[2]).unwrap().error = Some("decode failed".into());
            app.screen = Screen::Queue;
            cx.notify();
        });
    });

    let lang = cx.update(|cx| app.read(cx).ui_lang());
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);
    let status_label = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("status-message")
                .and_then(|el| el.label().map(str::to_owned))
        })
        .expect("render status bar")
    };

    let expected_auto = cx.update(|cx| app.read(cx).queue_summary(TaskPageKind::Auto));
    assert_eq!(status_label(cx).as_deref(), Some(expected_auto.as_str()));
    match lang {
        UiLang::Zh => {
            assert!(expected_auto.starts_with("3 个任务"), "{expected_auto}");
            for part in ["1 待处理", "1 排队中", "1 失败"] {
                assert!(
                    expected_auto.contains(part),
                    "摘要缺 {part}：{expected_auto}"
                );
            }
        }
        UiLang::En => {
            assert!(expected_auto.starts_with("3 tasks"), "{expected_auto}");
            for part in ["1 pending", "1 queued", "1 failed"] {
                assert!(
                    expected_auto.contains(part),
                    "summary missing {part}: {expected_auto}"
                );
            }
        }
    }

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::Transcript;
            cx.notify();
        });
    });
    let expected_script = cx.update(|cx| app.read(cx).queue_summary(TaskPageKind::Script));
    assert_eq!(status_label(cx).as_deref(), Some(expected_script.as_str()));
    match lang {
        UiLang::Zh => assert!(
            expected_script.starts_with("2 个任务"),
            "未挂文稿的 Script 行要计入：{expected_script}"
        ),
        UiLang::En => assert!(
            expected_script.starts_with("2 tasks"),
            "unpaired Script row counts: {expected_script}"
        ),
    }

    // 单页为空时显示该页空提示，而不是另一页或全表的汇总。
    let script_ids: Vec<String> = cx.update(|cx| {
        app.read(cx)
            .tasks()
            .iter()
            .filter(|t| t.page_kind() == TaskPageKind::Script)
            .map(|t| t.id.clone())
            .collect()
    });
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            for id in &script_ids {
                app.queue.find_task_mut(id).unwrap().page = TaskPageKind::Auto;
            }
            app.screen = Screen::Transcript;
            cx.notify();
        });
    });
    assert_eq!(status_label(cx).as_deref(), Some(L::MATCH_EMPTY.get(lang)));

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            for id in &script_ids {
                app.queue.find_task_mut(id).unwrap().page = TaskPageKind::Script;
            }
            cx.notify();
        });
    });

    // 历史页底栏显示过滤后历史计数（此处历史为空 => 0 条），不是队列汇总。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::History;
            app.ensure_history_search(window, cx);
            app.notice = None;
            cx.notify();
        });
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(
        status_label(cx).as_deref(),
        Some(history_filter_summary_in(lang, 0, 0).as_str())
    );

    // 其他页面不摆无关队列摘要。
    for screen in [
        Screen::Hotwords,
        Screen::Stats,
        Screen::Models,
        Screen::Settings,
    ] {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.screen = screen;
                app.notice = None;
                cx.notify();
            });
        });
        assert!(
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("status-message").is_none()
            })
            .unwrap(),
            "{screen:?} 不应显示队列待处理摘要"
        );
    }

    // 最小窗口 880px：长一点的队列汇总 + 排队/失败明细也不能挤掉左侧引擎入口。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::Queue;
            cx.notify();
        });
    });
    cx.simulate_window_resize(
        handle,
        gpui_kit::size(gpui_kit::px(880.0), gpui_kit::px(560.0)),
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let chip = window.find("engine-chip-asr").bounds();
        let summary = window.find("status-message").bounds();
        assert!(
            f32::from(chip.size.width) > 40.0,
            "引擎芯片不能被压没：{chip:?}"
        );
        assert!(
            f32::from(chip.origin.x) + f32::from(chip.size.width)
                <= f32::from(summary.origin.x) + 1.0,
            "引擎芯片与右侧摘要重叠：chip={chip:?} summary={summary:?}"
        );
    })
    .unwrap();

    // 非任务页在任务运行中仍保留全局批次进度条与阶段提示。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::Hotwords;
            let id = app
                .tasks()
                .iter()
                .find(|t| t.page_kind() == TaskPageKind::Auto)
                .unwrap()
                .id
                .clone();
            app.queue.find_task_mut(&id).unwrap().status = TaskStatus::Processing;
            app.runner.set_test_progress(&id, Some(0.5));
            app.notice = None;
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("status-run").is_some(),
            "其他页运行中也必须保留批次进度"
        );
        assert!(
            window.try_find("status-run-progress").is_some(),
            "进度条必须保留"
        );
        let run = window.find("status-run");
        assert!(run.label().is_some_and(|s| !s.is_empty()));
        let chip = window.find("engine-chip-asr").bounds();
        let rb = run.bounds();
        assert!(
            f32::from(rb.origin.x) + f32::from(rb.size.width) <= 880.5,
            "运行进度不能溢出 880px 窗口：{rb:?}"
        );
        assert!(
            f32::from(rb.origin.x) >= f32::from(chip.origin.x) + f32::from(chip.size.width) - 1.0,
            "运行进度不能压住引擎入口：chip={chip:?} run={rb:?}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn subtitle_edit_dirty_only_here_shows_status_without_go_button(cx: &mut TestAppContext) {
    use crate::app::subtitle_edit::SubtitleOpenRequest;
    use crate::i18n::se_dirty_status_in;
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::i18n::UiLang;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = dir.join("sample.srt");
    std::fs::write(
        &srt,
        "1\n00:00:00,000 --> 00:00:01,000\n第一句\n\n2\n00:00:01,000 --> 00:00:02,000\n第二句\n",
    )
    .unwrap();

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.load_subtitle(SubtitleOpenRequest::External(srt.clone()), cx);
            app.subtitle
                .as_mut()
                .unwrap()
                .doc
                .set_texts(&[(0, "改过的字幕".to_owned())]);
            app.screen = Screen::SubtitleEdit;
            app.notice = None;
            cx.notify();
        });
    });

    let title = cx.update(|cx| app.read(cx).subtitle_state().unwrap().title.clone());
    assert!(cx.update(|cx| app.read(cx).only_current_subtitle_dirty()));

    // 不在字幕页时底栏给出统一状态句，中英文都不带「的字幕」粘连。
    let hint = cx.update(|cx| {
        app.update(cx, |app, _| {
            app.screen = Screen::Queue;
            (
                app.dirty_hint_text(UiLang::Zh),
                app.dirty_hint_text(UiLang::En),
            )
        })
    });
    assert_eq!(
        hint.0.as_deref(),
        Some(format!("字幕：{title} 未保存").as_str())
    );
    assert_eq!(
        hint.1.as_deref(),
        Some(format!("Subtitle: {title} unsaved").as_str())
    );
    assert!(!hint.0.as_deref().unwrap().contains("的字幕"));

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::SubtitleEdit;
            app.notice = None;
            cx.notify();
        });
    });
    let lang = cx.update(|cx| app.read(cx).ui_lang());
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("status-unsaved").is_some(),
            "字幕页应保留未保存状态提示"
        );
        assert!(
            window.try_find("status-unsaved-go").is_none(),
            "已在当前字幕页且只有当前字幕脏时不能再摆原地打转的「去处理」"
        );
        let label = window.find("status-unsaved").label().map(str::to_owned);
        assert_eq!(
            label.as_deref(),
            Some(se_dirty_status_in(lang, &title).as_str())
        );
        assert_eq!(
            label.as_deref(),
            window.find("status-unsaved").label(),
            "可达名称与提示一致"
        );
    })
    .unwrap();

    // 若同时还有别处未保存（如设置），点击可跳到别处，按钮仍保留。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.settings.mutate(|s| s.sound = !s.sound);
            app.notice = None;
            cx.notify();
        });
    });
    assert!(!cx.update(|cx| app.read(cx).only_current_subtitle_dirty()));
    let confirm_body = cx.update(|cx| app.read(cx).close_guard().unwrap().body.clone());
    assert!(
        confirm_body.contains(&title),
        "关闭确认要列出脏字幕对象：{confirm_body}"
    );
    assert!(
        !confirm_body.contains("的字幕"),
        "关闭确认对象名不能出现「的字幕」：{confirm_body}"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("status-unsaved-go").is_some(),
            "另有未保存目标时去处理能跳走"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn ctc_status_tooltip_explains_fixed_ctc_and_click_lands_on_ctc_card(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    for (w_px, h_px) in [(1360.0, 760.0), (1024.0, 700.0), (880.0, 700.0)] {
        let app = fresh_app(cx);
        let dir = pin_data_root();
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.set_ui_language("zh", cx);
                app.setup = None;
                app.screen = crate::ui::Screen::Transcript;
                app.update_settings(cx, |s| {
                    s.set_model_dir(
                        oneasr_core::ModelId::OmniAsrCtc300M,
                        dir.join(format!("ctc-ready-{w_px}")),
                    );
                });
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, w_px, h_px);
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let status = w.find("script-ctc-status");
            let desc = status.description().unwrap_or("");
            assert!(
                desc.contains("文稿匹配固定使用 CTC 时间轴模型，不受转写模型的时间轴选择影响"),
                "CTC 状态提示必须说明文稿匹配固定使用 CTC 且不受转写模型选择影响：{desc:?} (viewport {w_px}x{h_px})"
            );
            assert!(
                !desc.contains("最快") && !desc.contains("更快"),
                "CTC 提示不写未经验证的速度宣传：{desc}"
            );
            w.click("script-ctc-status", cx);
            w.render_frame(cx);
            assert_eq!(app.read(cx).screen, crate::ui::Screen::Models);

            let card_id = format!(
                "models-install-{}",
                oneasr_core::ModelId::OmniAsrCtc300M.as_str()
            );
            let card = w.find(card_id.clone()).bounds();
            let view = w.find("models-scroll").bounds();
            assert!(
                card.top() >= view.top() - gpui_kit::px(1.0)
                    && card.bottom() <= view.bottom() + gpui_kit::px(1.0),
                "点击 CTC 状态后 CTC 卡片必须完整落在模型页滚动视口内 (viewport {w_px}x{h_px}): card={card:?} view={view:?}"
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn burn_progress_entry_shared_across_tabs_jumps_to_inspector_and_fits_min_window(
    cx: &mut TestAppContext,
) {
    use crate::app::subtitle_edit::SubtitleOpenRequest;
    use crate::app::subtitle_style::{CapsState, LinkedVideo};
    use crate::app::task::TaskStatus;
    use crate::i18n;
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{px, size};
    use oneasr_core::subtitle::burn::{BurnCaps, BurnEncoder, BurnPhase, BurnProgress};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let srt = dir.join("burn-global-entry.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:02,000\n你好\n").unwrap();
    let media = dir.join("batch-alongside-burn.wav");
    std::fs::write(&media, b"stub").unwrap();
    clear_rows(cx, &app);
    cx.update(|cx| cx.set_reduce_motion(true));

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::SubtitleEdit;
            app.load_subtitle(SubtitleOpenRequest::External(srt), cx);
            app.subtitle_style.video = Some(LinkedVideo {
                path: dir.join("clip.mp4"),
                dimensions: Some((1920, 1080)),
                duration_sec: Some(10.0),
                fps: Some(24.0),
            });
            app.subtitle_style.ffmpeg_path = Some(dir.join("ffmpeg"));
            app.subtitle_style.caps = CapsState::Ready(BurnCaps {
                has_ass_filter: true,
                has_libx264: true,
                ..BurnCaps::NONE
            });
            app.subtitle_style.inspector_open = false;
            app.notice = None;
            let cancel = Arc::new(AtomicBool::new(false));
            app.install_burn_run(11, dir.join("burn-global-out.mp4"), cancel);
            app.on_burn_progress(
                11,
                BurnProgress {
                    out_sec: 5.0,
                    duration_sec: Some(10.0),
                    fraction: Some(0.5),
                    speed: Some(1.0),
                    encoder: BurnEncoder::Libx264,
                    phase: BurnPhase::Encoding,
                },
                cx,
            );
            // 固定一组速率样本（0.25 / 8s = 1/32 精确二进制速率），ETA 恒为精确 16 秒。
            let now = std::time::Instant::now();
            if let Some(run) = app.subtitle_style.burn.as_mut() {
                run.samples = vec![(now - std::time::Duration::from_secs(8), 0.25), (now, 0.5)];
            }
        });
    });

    let lang = cx.update(|cx| app.read(cx).ui_lang());
    let label = i18n::burn_progress_text_in(BurnPhase::Encoding, Some(0.5), lang);
    let eta_text =
        i18n::remaining_in(lang, std::time::Duration::from_secs(16)).expect("16s 应有 ETA 文案");
    let expected_full = format!("{label} · {eta_text}");

    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("status-burn-progress").is_some());
        assert_eq!(
            window.find("status-burn-progress").label(),
            Some(expected_full.as_str()),
            "字幕编辑底栏必须显示压制百分比与 ETA"
        );
    })
    .unwrap();

    // 切到其他 Tab（非字幕编辑页用普通底栏）后入口仍在且内容一致。
    for screen in [
        Screen::Models,
        Screen::Queue,
        Screen::History,
        Screen::Stats,
    ] {
        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, cx| app.go_screen(screen, window, cx));
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(
                window.try_find("status-burn-progress").is_some(),
                "切到 {screen:?} 后底栏仍要看到压制进度入口"
            );
            assert_eq!(
                window.find("status-burn-progress").label(),
                Some(expected_full.as_str()),
                "{screen:?} 底栏压制入口文案应一致"
            );
        })
        .unwrap();
    }

    // 880px 最小窗口：同时有批次进度与压制入口时也不挤掉左侧引擎入口。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.go_screen(Screen::Queue, window, cx);
            app.add_paths(vec![media.clone()], cx);
            let batch_id = app
                .tasks()
                .iter()
                .find(|t| t.path == media)
                .map(|t| t.id.clone())
                .expect("批次媒体已入队");
            app.queue.find_task_mut(&batch_id).unwrap().status = TaskStatus::Processing;
            app.runner.set_test_progress(&batch_id, Some(0.3));
            app.notice = None;
        });
    })
    .unwrap();
    cx.simulate_window_resize(handle, size(px(880.0), px(560.0)));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            f32::from(window.viewport_size().width),
            880.0,
            "窗口确实已缩到 880px"
        );
        let chip = window.find("engine-chip-asr").bounds();
        let burn = window.find("status-burn-progress").bounds();
        let run = window.find("status-run").bounds();
        let f = f32::from;
        assert!(
            f(chip.size.width) > 40.0,
            "880px 引擎入口不能被挤没：{chip:?}"
        );
        assert!(f(burn.size.width) > 1.0 && f(burn.size.height) > 1.0);
        assert!(
            f(chip.origin.x) + f(chip.size.width) <= f(burn.origin.x) + 1.0,
            "压制入口不能压住引擎入口：chip={chip:?} burn={burn:?}"
        );
        assert!(
            f(chip.origin.x) + f(chip.size.width) <= f(run.origin.x) + 1.0,
            "批次进度不能压住引擎入口：chip={chip:?} run={run:?}"
        );
        assert!(
            f(burn.origin.x) + f(burn.size.width) <= 880.5,
            "压制入口不溢出窗口：{burn:?}"
        );
    })
    .unwrap();

    // 切到别的 Tab 后点击底栏入口：回字幕编辑页、开检查器并滚到进度区。
    cx.simulate_window_resize(handle, size(px(1360.0), px(760.0)));
    for from_screen in [Screen::Models, Screen::Queue] {
        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.go_screen(from_screen, window, cx);
                if app.subtitle_style.inspector_open {
                    app.toggle_style_inspector(window, cx);
                }
            });
            window.render_frame(cx);
            assert!(window.try_find("status-burn-progress").is_some());
            window.click("status-burn-progress", cx);
            for _ in 0..4 {
                window.render_frame(cx);
            }
            app.read(cx);
        })
        .unwrap();
        let (screen, inspector_open) = cx.update(|cx| {
            let app = app.read(cx);
            (app.screen, app.style_state().inspector_open)
        });
        assert_eq!(screen, Screen::SubtitleEdit, "点击后回到字幕编辑页");
        assert!(inspector_open, "点击后样式检查器必须展开");

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let viewport = window.find("se-inspector-scroll").bounds();
            let panel = window.find("se-burn-panel").bounds();
            assert!(
                f32::from(panel.top()) >= f32::from(viewport.top()) - 1.0
                    && f32::from(panel.bottom()) <= f32::from(viewport.bottom()) + 1.0,
                "压制进度区必须滚进检查器可视区域：panel={panel:?} view={viewport:?}"
            );
            assert_eq!(
                window.find("rolling-row-se-burn-remaining").label(),
                Some(eta_text.as_str()),
                "检查器压制 ETA 与底栏共用同一格式与已发布文本"
            );
        })
        .unwrap();
    }

    // X18：底栏压制入口是内部命令 Button（默认箭头光标语义），Tab 可聚焦、Enter 可触发。
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.go_screen(Screen::Queue, window, cx);
        });
        window.render_frame(cx);
        assert_eq!(
            window.find("status-burn-progress").role(),
            Some(gpui_kit::Role::Button)
        );
        let mut tabbed = false;
        for _ in 0..120 {
            if window.find("status-burn-progress").focused() == Some(true) {
                tabbed = true;
                break;
            }
            window.press("tab", cx);
        }
        assert!(tabbed, "Tab 必须能把焦点移到 status-burn-progress");
        window.press("enter", cx);
        for _ in 0..4 {
            window.render_frame(cx);
        }
        assert_eq!(
            app.read(cx).screen,
            Screen::SubtitleEdit,
            "Enter 激活压制入口应跳回字幕编辑页"
        );
    })
    .unwrap();

    cx.update(|cx| cx.set_reduce_motion(false));
}

#[gpui_kit::test]
fn screen_shell_fades_only_on_first_visit_per_session(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;
    use std::time::Duration;

    cx.update(|cx| cx.set_reduce_motion(false));
    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Queue;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    let render_opacity = |cx: &mut TestAppContext, advance_ms: u64| -> f32 {
        cx.executor()
            .advance_clock(Duration::from_millis(advance_ms));
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            app.read(cx).last_screen_shell_opacity
        })
        .expect("render shell frame")
    };

    // 初始页 Queue 首次进入淡入：同刻下一帧 render 不得掐断进行中的动画。
    assert_eq!(render_opacity(cx, 0), 0.0, "首次进入首帧从 0 开始淡入");
    let q_mid = render_opacity(cx, 30);
    assert!(
        q_mid > 0.0 && q_mid < 1.0,
        "Queue 淡入途中应在 0..1 之间：{q_mid}"
    );
    assert_eq!(
        render_opacity(cx, 0),
        q_mid,
        "进行中的首次淡入不能被下一帧 render 提前掐成 1.0"
    );
    assert_eq!(render_opacity(cx, 400), 1.0);

    // 首次进入 A=Models，播到一半切去 B=Hotwords，再快速回访 A。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::Models;
            cx.notify();
        });
    });
    assert_eq!(render_opacity(cx, 0), 0.0);
    let a_mid = render_opacity(cx, 35);
    assert!(a_mid > 0.0 && a_mid < 1.0, "A 淡入途中：{a_mid}");
    assert_eq!(
        render_opacity(cx, 0),
        a_mid,
        "A 进行中的首次进场不被下一帧掐断"
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::Hotwords;
            cx.notify();
        });
    });
    assert_eq!(render_opacity(cx, 0), 0.0, "B 首次进入也播放淡入");
    let b_mid = render_opacity(cx, 15);
    assert!(b_mid > 0.0 && b_mid < 1.0, "B 淡入途中：{b_mid}");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::Models;
            cx.notify();
        });
    });
    assert_eq!(
        render_opacity(cx, 0),
        1.0,
        "快速回访 A：首帧透明度必须直接 == 1.0，不重播进场"
    );
    assert_eq!(render_opacity(cx, 0), 1.0);

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::Hotwords;
            cx.notify();
        });
    });
    assert_eq!(render_opacity(cx, 0), 1.0, "回访 B 首帧同样是 1.0");

    // 统计页由自身 EntranceMemo 独立管理，壳层不叠淡入。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::Stats;
            cx.notify();
        });
    });
    assert_eq!(render_opacity(cx, 0), 1.0, "统计页壳层不叠首次淡入");

    // reduce_motion 首次进入与途中改开都直达 1.0。
    cx.update(|cx| cx.set_reduce_motion(true));
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::SubtitleEdit;
            cx.notify();
        });
    });
    assert_eq!(render_opacity(cx, 0), 1.0, "reduce_motion 首次进入直达 1.0");

    cx.update(|cx| cx.set_reduce_motion(false));
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = Screen::Transcript;
            cx.notify();
        });
    });
    assert_eq!(render_opacity(cx, 0), 0.0);
    assert!(render_opacity(cx, 30) < 1.0);
    cx.update(|cx| cx.set_reduce_motion(true));
    assert_eq!(
        render_opacity(cx, 0),
        1.0,
        "途中开启 reduce_motion 直接落位 1.0"
    );
}

#[gpui_kit::test]
fn sidebar_labels_fade_continuously_and_survive_90ms_reversal(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use std::time::Duration;

    cx.update(|cx| cx.set_reduce_motion(false));
    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.sidebar_collapsed = Some(false);
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    let step = |cx: &mut TestAppContext, ms: u64| -> (f32, f32, bool) {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let width = f32::from(w.find("sidebar").bounds().size.width);
            let op = app.read(cx).last_sidebar_label_opacity.get();
            let present = w.try_find("nav-queue-label").is_some();
            (width, op, present)
        })
        .expect("sample sidebar frame")
    };

    step(cx, 1000);
    let (w0, op0, _) = step(cx, 0);
    assert_eq!(op0, 1.0, "展开稳定态文字不透明");

    // 点收起：90ms 内每 10ms 采样一次。
    cx.update_window(handle, |_, w, cx| {
        w.click("sidebar-toggle", cx);
        w.render_frame(cx);
    })
    .unwrap();
    let mut series = vec![(w0, op0, true)];
    for _ in 0..9 {
        series.push(step(cx, 10));
    }
    for pair in series.windows(2) {
        let op_drop = pair[0].1 - pair[1].1;
        assert!(
            (-1e-5..=0.30).contains(&op_drop),
            "收起过程文字透明度必须连续：{series:?}"
        );
    }
    assert!(
        series[3].1 > 0.0 && series[3].1 < 1.0,
        "30ms 应看到非 0 非 1 的渐变文字：{:?}",
        series[3]
    );
    let compact = crate::design::tokens::size::SIDEBAR_COMPACT;
    // 完全收起前确实存在「透明度已到 0、宽度弹簧未完全收起、文字仍挂载」的中间帧。
    assert!(
        series
            .iter()
            .any(|(w, op, present)| *op == 0.0 && *w > compact + 1.0 && *present),
        "完全收起前不可见文字必须保持挂载（不许提前卸载）：{series:?}"
    );
    let (w90, op90, _) = series[9];

    // 90ms 处快速反向展开：同刻首帧宽度与文字透明度都不跳变，随后反向回升。
    cx.update(|cx| {
        app.update(cx, |app, cx| app.toggle_sidebar(true, cx));
    });
    let (w_rev0, op_rev0, present_rev0) = step(cx, 0);
    assert!(
        (w_rev0 - w90).abs() < 0.05,
        "反向首帧弹簧位置必须连续：{w90} -> {w_rev0}"
    );
    assert!(
        (op_rev0 - op90).abs() < 1e-4,
        "反向首帧文字透明度必须连续：{op90} -> {op_rev0}"
    );
    assert!(present_rev0);
    let (_, op_rev30, _) = step(cx, 30);
    let (w_rev60, op_rev60, _) = step(cx, 30);
    assert!(
        w_rev60 > w_rev0 && op_rev60 >= op_rev30 && op_rev30 >= op_rev0,
        "反向展开后宽度回升、文字重新渐显"
    );
    let (_, op_settled, present_settled) = step(cx, 1000);
    assert_eq!(op_settled, 1.0);
    assert!(present_settled, "反向展开完成后文字回到可见");

    // 在非零透明度处（40ms）再次反向：改向帧位置与透明度同样连续。
    cx.update_window(handle, |_, w, cx| {
        w.click("sidebar-toggle", cx);
    })
    .unwrap();
    step(cx, 0);
    let mut mid40 = (w0, op0, true);
    for _ in 0..4 {
        mid40 = step(cx, 10);
    }
    assert!(
        mid40.1 > 0.0 && mid40.1 < 1.0,
        "第二次 40ms 处透明度应非 0 非 1：{mid40:?}"
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| app.toggle_sidebar(true, cx));
    });
    let (wr, opr, _) = step(cx, 0);
    assert!((wr - mid40.0).abs() < 0.05);
    assert!(
        (opr - mid40.1).abs() < 1e-4,
        "非零透明度处 40ms 反向不得瞬时跳变"
    );
}
