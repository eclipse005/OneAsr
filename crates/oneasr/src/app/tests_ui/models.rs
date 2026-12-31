use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;

#[gpui_kit::test]
fn queue_empty_state_hides_readiness_when_ready_and_stacks_strip_when_missing(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let ready_asr = create_stub_ready_model_dir(&dir, oneasr_core::ModelId::Qwen3Asr06B);
    let ready_aligner = create_stub_ready_model_dir(&dir, oneasr_core::ModelId::QwenAlignUltra);
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.update_settings(cx, |s| {
                s.select_asr_model(oneasr_core::ModelId::Qwen3Asr06B);
                s.set_model_dir(oneasr_core::ModelId::Qwen3Asr06B, dir.join("missing-asr"));
                s.set_model_dir(
                    oneasr_core::ModelId::QwenAlignUltra,
                    dir.join("missing-aligner"),
                );
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    for (w, h, label) in [(1600.0, 900.0, "Wide 1600"), (880.0, 560.0, "Compact 880")] {
        cx.simulate_window_resize(handle, gpui_kit::size(gpui_kit::px(w), gpui_kit::px(h)));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let add = window.find("queue-empty-add").bounds();
            let readiness = window
                .try_find("queue-readiness")
                .expect("缺失模型时应提示并给出模型库入口")
                .bounds();
            assert!(
                readiness.origin.y > add.origin.y + add.size.height,
                "{label}：就绪提示应作为紧凑条收在拖放区下方，而不是占右侧整栏（add={add:?}, readiness={readiness:?}）"
            );
        })
        .expect("render missing-model empty queue");
    }

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.set_model_dir(oneasr_core::ModelId::Qwen3Asr06B, ready_asr);
                s.set_model_dir(oneasr_core::ModelId::QwenAlignUltra, ready_aligner);
            });
        });
    });
    cx.simulate_window_resize(
        handle,
        gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)),
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("queue-readiness").is_none(),
            "模型全部就绪时，空队列页面不应再常驻「开始前检查」面板"
        );
        assert!(window.try_find("queue-empty-add").is_some());
    })
    .expect("render ready empty queue");
}

#[gpui_kit::test]
fn model_card_head_keeps_its_height_when_the_badge_appears(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

    // 英文推荐 Cohere；这里故意选 Qwen3-ASR 0.6B，
    // 「推荐」徽章就落到网格里的 Cohere 卡上。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            let setup = app.setup.as_mut().expect("向导应在打开状态");
            setup.step = crate::ui::setup::SetupStep::AsrModel;
            setup.language = "en".to_owned();
            setup.asr_base = ModelId::Qwen3Asr06B;
            setup.asr_more_open = true;
            cx.notify();
        });
    });

    cx.update_window(handle, |_, window: &mut gpui_kit::Window, cx| {
        window.render_frame(cx);
        // 同一排里，有「推荐」徽章的卡与没有徽章的卡：卡头行的位置与高度必须一致，
        // 否则徽章一出现，下面所有内容就跟着跳。
        let head = |id: &str| {
            let card = window.find(format!("setup-model-{id}")).bounds();
            let head = window.find(format!("setup-model-head-{id}")).bounds();
            (
                f32::from(head.origin.y) - f32::from(card.origin.y),
                f32::from(head.size.height),
            )
        };
        let recommended = head("cohere-transcribe-2.0");
        let plain = head("Qwen3-ASR-1.7B-hf");
        assert_eq!(
            recommended, plain,
            "同一排卡片，徽章出现前后头部行的位置与高度必须一致（否则下面内容会跳）"
        );
    })
    .expect("量卡头行");
}

#[gpui_kit::test]
fn the_model_card_keeps_its_status_in_the_head_row(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            let setup = app.setup.as_mut().expect("向导应在打开状态");
            setup.step = crate::ui::setup::SetupStep::AsrModel;
            setup.language = "zh".to_owned();
            setup.asr_base = ModelId::Qwen3Asr06B;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1180.0, 760.0);

    cx.update_window(handle, |_, window: &mut gpui_kit::Window, cx| {
        window.render_frame(cx);
        // 「已就绪 / 未下载」统一在卡片右上角：它必须落在卡头那一行里。
        let head = window.find("setup-model-head-Qwen3-ASR-0.6B-hf").bounds();
        let status = window.find("setup-model-status-Qwen3-ASR-0.6B-hf").bounds();
        let head_bottom = f32::from(head.origin.y) + f32::from(head.size.height);
        let status_top = f32::from(status.origin.y);
        let status_bottom = status_top + f32::from(status.size.height);
        assert!(
            status_top >= f32::from(head.origin.y) - 0.5 && status_bottom <= head_bottom + 0.5,
            "就绪状态必须在卡头那一行里：head={head:?} status={status:?}"
        );
    })
    .expect("量卡头与状态");
}

#[gpui_kit::test]
fn models_wide_layout_fills_body_and_shows_the_status_strip(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Models;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);

    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
        window.render_frame(cx);
        for id in [
            "models-stack-vad",
            "models-stack-asr",
            "models-stack-timing",
        ] {
            assert!(window.try_find(id).is_some(), "缺少 {id}");
        }
        let strip = window.find("models-stack").bounds();
        assert!(
            f32::from(strip.size.height) <= 40.0,
            "状态条必须是单行 40px，实际 {}",
            strip.size.height
        );
        let body = window.find("models-body").bounds();
        // 全宽后正文应占满画布宽（窗口宽 − 侧栏 − 两侧 gutter），
        // 不再是旧的 1440 限宽列（两侧各留白）。用相对量断言，
        // 不写死像素数——侧栏宽度在不同平台字体下有几个像素差异。
        let sidebar = window.find("sidebar").bounds();
        let expected = 1600.0
            - f32::from(sidebar.size.width)
            - 2.0 * crate::design::tokens::layout::Width::Wide.gutter();
        assert!(
            f32::from(body.size.width) >= expected - 1.0,
            "模型页应占满宽度：body={} expected>={expected}",
            body.size.width
        );
    })
    .expect("render wide models");
}

#[gpui_kit::test]
fn models_selection_frame_slides_to_the_clicked_card(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Models;
            // 起始选中框先停在 Qwen 卡上，再点 Nano 看滑动（默认 ASR 已是 Nano）。
            // 预选要保存干净：设置处于未保存状态时点卡会被拦下。
            app.update_settings(cx, |s| {
                s.select_asr_model(oneasr_core::ModelId::Qwen3Asr06B);
            });
            app.settings_save(cx);
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let executor = cx.executor();
    // 先播完页面入场（top 偏移 5px），再量坐标，避免入场偏移污染基线。
    executor.advance_clock(std::time::Duration::from_millis(300));

    let frame_rect = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let frame = window.find("model-select-frame").bounds();
            (
                f32::from(frame.origin.x),
                f32::from(frame.origin.y),
                f32::from(frame.size.width),
                f32::from(frame.size.height),
            )
        })
        .expect("render models frame")
    };
    let nano_rect = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let card = window
                .find("models-card-cohere-transcribe-2.0-nano")
                .bounds();
            (
                f32::from(card.origin.x),
                f32::from(card.origin.y),
                f32::from(card.size.width),
                f32::from(card.size.height),
            )
        })
        .expect("render nano card");

    let start = frame_rect(cx);
    assert!(
        (start.2 - nano_rect.2).abs() > 1.0 || (start.1 - nano_rect.1).abs() > 20.0,
        "初始选中框不应已在 Nano 卡上：start={start:?} nano={nano_rect:?}"
    );

    cx.update_window(handle, |_, window, cx| {
        window.click("models-title-cohere-transcribe-2.0-nano", cx);
    })
    .expect("click nano card title");
    // 不再用卡身坐标：卡身空白点击现在不应改默认，选中框移动由显式标题入口触发。

    executor.advance_clock(std::time::Duration::from_millis(60));
    let mid = frame_rect(cx);
    assert!(
        mid.1 < start.1 - 15.0 && mid.1 > nano_rect.1 + 15.0,
        "60ms 时选中框应在飞往 Nano 的半路（y {start:?} → {mid:?} → {nano_rect:?}）"
    );

    executor.advance_clock(std::time::Duration::from_secs(1));
    let settled = frame_rect(cx);
    assert!(
        (settled.0 - nano_rect.0).abs() <= 2.0
            && (settled.1 - nano_rect.1).abs() <= 2.0
            && (settled.2 - nano_rect.2).abs() <= 2.0
            && (settled.3 - nano_rect.3).abs() <= 2.0,
        "补间结束后选中框必须落在 Nano 卡上：settled={settled:?} nano={nano_rect:?}"
    );
}

#[gpui_kit::test]
fn models_asr_cards_keep_uniform_height_when_switching_to_fluid(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.set_default_model(ModelId::Qwen3Asr06B, cx);
        });
    });

    let (opts_under_qwen, qwen_h_before, fluid_h_before, nano_h, cohere_h) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window.try_find("models-options-fluid-speech-pro").is_some(),
                window
                    .find("models-card-Qwen3-ASR-0.6B-hf")
                    .bounds()
                    .size
                    .height,
                window
                    .find("models-card-fluid-speech-pro")
                    .bounds()
                    .size
                    .height,
                window
                    .find("models-card-cohere-transcribe-2.0-nano")
                    .bounds()
                    .size
                    .height,
                window
                    .find("models-card-cohere-transcribe-2.0")
                    .bounds()
                    .size
                    .height,
            )
        })
        .expect("render models with qwen");
    assert!(
        opts_under_qwen,
        "Fluid 单行开关条应常驻在卡片里，不需要点击后才跳出"
    );
    // 新顺序第一行是 Nano / 2.0 / Fluid：同一行由网格拉伸等高。
    // 跨行不必等高——第二行（Qwen 两档 + SenseVoice）内容自然高度不同，
    // 强行全表等高只会留白；真正不能变的是「切换默认时卡不动」。
    assert_eq!(nano_h, fluid_h_before, "第一行 Nano 与 Fluid 必须等高");
    assert_eq!(cohere_h, fluid_h_before, "第一行 2.0 与 Fluid 必须等高");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_default_model(ModelId::FluidSpeechPro, cx);
        });
    });

    let (qwen_h_after, fluid_h_after) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window
                    .find("models-card-Qwen3-ASR-0.6B-hf")
                    .bounds()
                    .size
                    .height,
                window
                    .find("models-card-fluid-speech-pro")
                    .bounds()
                    .size
                    .height,
            )
        })
        .expect("render models with fluid");
    assert_eq!(
        qwen_h_before, qwen_h_after,
        "点击切到 Fluid 时 Qwen 卡片高度不能跳变"
    );
    assert_eq!(
        fluid_h_before, fluid_h_after,
        "点击切到 Fluid 时 Fluid 卡片高度不能跳变"
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_clean_mode(ModelId::FluidSpeechPro, true, cx);
            app.set_asr_timing(
                ModelId::FluidSpeechPro,
                oneasr_core::settings::AsrTiming::Aligner(ModelId::QwenAlignUltra),
                cx,
            );
        });
    });
    cx.update(|cx| {
        let s = app.read(cx).settings();
        assert!(s.clean_mode_of(ModelId::FluidSpeechPro));
        assert!(!s.uses_native_timestamps());
    });
}

#[gpui_kit::test]
fn models_card_shows_variant_badge_only_on_the_other_spec(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.set_model_card_variant(ModelId::Qwen3Asr06B, false, cx);
        });
    });
    let absent_on_standard = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("models-variant-badge-Qwen3-ASR-0.6B-hf")
                .is_none()
        })
        .expect("render models standard variant");
    assert!(absent_on_standard, "原版卡片不应挂规格标签");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_model_card_variant(ModelId::Qwen3Asr06B, true, cx);
        });
    });
    let present_on_variant = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("models-variant-badge-Qwen3-ASR-0.6B-hf")
                .is_some()
        })
        .expect("render models int8 variant");
    assert!(present_on_variant, "切到 int8 后卡片标签行必须出现规格标签");
}

#[gpui_kit::test]
fn cohere_nano_is_its_own_card_and_standard_switches_to_quantized(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

    // Nano 与 2.0 像 0.6B 与 1.7B 一样各是一张卡；2.0 的另一个规格是量化版。
    assert!(
        ModelId::asr_choices().contains(&ModelId::CohereTranscribeNano),
        "Nano 必须单独成卡"
    );
    assert!(ModelId::asr_choices().contains(&ModelId::CohereTranscribe2B));
    assert!(
        !ModelId::asr_choices().contains(&ModelId::CohereTranscribe2BInt8),
        "量化版不单独成卡，是 2.0 卡上的切换项"
    );
    assert!(
        !ModelId::asr_choices().contains(&ModelId::CohereTranscribeNanoInt8),
        "Nano 量化版不单独成卡，是 Nano 卡上的切换项"
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.set_model_card_variant(ModelId::CohereTranscribe2B, false, cx);
        });
    });
    // 切换项两格：第一格是标准规格，第二格是量化（页面字样不写 int8）。
    let expected_tag = crate::i18n::variant_display_tag(
        ModelId::CohereTranscribe2BInt8,
        oneasr_core::i18n::ui_lang(),
    );
    let cells = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window
                    .find("models-var-cohere-transcribe-2.0-0")
                    .label()
                    .map(str::to_owned),
                window
                    .find("models-var-cohere-transcribe-2.0-1")
                    .label()
                    .map(str::to_owned),
            )
        })
        .expect("read cohere variant switch");
    assert!(cells.0.is_some(), "Cohere 那张卡必须有标准规格这一格");
    assert_eq!(
        cells.1.as_deref(),
        Some(expected_tag),
        "Cohere 那张卡的第二格必须是量化（不是 Nano、不是 int8 字样）"
    );

    let standard = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window
                    .try_find("models-meter-cohere-transcribe-2.0")
                    .is_some(),
                window
                    .try_find("models-meter-cohere-transcribe-2.0-int8")
                    .is_none(),
                window
                    .try_find("models-card-cohere-transcribe-2.0-nano")
                    .is_some(),
                window
                    .try_find("models-meter-cohere-transcribe-2.0-nano")
                    .is_some(),
            )
        })
        .expect("render cohere standard spec");
    assert!(standard.0, "标准版必须显示自己的评分");
    assert!(standard.1, "标准版不该显示量化版的评分");
    assert!(standard.2, "Nano 必须有自己的一张卡");
    assert!(standard.3, "Nano 卡必须显示 Nano 的评分");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_model_card_variant(ModelId::CohereTranscribe2B, true, cx);
        });
    });
    let quant = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window
                    .try_find("models-meter-cohere-transcribe-2.0-int8")
                    .is_some(),
                window
                    .try_find("models-variant-badge-cohere-transcribe-2.0")
                    .is_some(),
            )
        })
        .expect("render cohere quantized spec");
    assert!(quant.0, "切到量化后评分必须跟着换");
    assert!(quant.1, "切到量化后卡片要挂量化规格标签");
}

#[gpui_kit::test]
fn models_fluid_switches_sit_above_footer_and_blank_click_keeps_default_while_title_sets_it(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());
    assert!(
        !cx.update(|cx| app.read(cx).model_ready(ModelId::FluidSpeechPro)),
        "本用例专门验证未下载状态的卡片点空白不改默认、点显式标题入口可设默认"
    );
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.set_default_model(ModelId::Qwen3Asr06B, cx);
        });
    });

    let settings_file = oneasr_core::Settings::config_path().expect("settings path in test");
    let bytes_before = std::fs::read(&settings_file).unwrap();
    let (no_star, has_more, no_direct_pick, size_label) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let bounds = window.find("models-card-fluid-speech-pro").bounds();
            // 卡身底部内边距（页脚内容之下、卡片下边框之上）是纯空白区。
            let at = point(
                bounds.origin.x + bounds.size.width / 2.0,
                bounds.bottom() - px(6.0),
            );
            crate::app::activation_probe::reset();
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
            window.render_frame(cx);
            (
                window.try_find("models-default-fluid-speech-pro").is_none(),
                window.try_find("models-more-fluid-speech-pro").is_some(),
                window.try_find("models-pick-fluid-speech-pro").is_none(),
                window
                    .find(format!("models-size-{}", ModelId::FluidSpeechPro.as_str()))
                    .label()
                    .unwrap_or("")
                    .to_owned(),
            )
        })
        .expect("click blank area of fluid card");

    assert!(no_star, "模型卡已去掉收藏/星标按钮");
    assert!(has_more);
    assert!(no_direct_pick);
    assert_eq!(
        cx.update(|cx| app.read(cx).settings().selected_asr_id()),
        ModelId::Qwen3Asr06B,
        "点模型卡空白区绝不能改默认模型"
    );
    assert_eq!(
        cx.update(|_| crate::app::activation_probe::get()),
        0,
        "点卡身空白不得触发 set_default_model"
    );
    assert_eq!(
        std::fs::read(&settings_file).unwrap(),
        bytes_before,
        "点卡身空白不得写回或改动 settings.json 字节"
    );
    assert!(
        size_label.starts_with("Download size ") || size_label.starts_with("下载体积 "),
        "卡片大小必须标明下载体积，实际：{size_label}"
    );

    // 显式标题按钮：未下载模型点一次即生效。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        crate::app::activation_probe::reset();
        window.click("models-title-fluid-speech-pro", cx);
    })
    .expect("click fluid title");
    assert_eq!(
        cx.update(|cx| app.read(cx).settings().selected_asr_id()),
        ModelId::FluidSpeechPro,
        "未下载模型通过显式标题按钮仍可设为默认"
    );
    assert_eq!(
        cx.update(|_| crate::app::activation_probe::get()),
        1,
        "标题按钮一次点击只生效一次"
    );

    let (opts_y, footer_y) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let opts = window.find("models-options-fluid-speech-pro").bounds();
            let footer = window.find("models-footer-fluid-speech-pro").bounds();
            (opts.origin.y, footer.origin.y)
        })
        .expect("measure fluid options and footer");
    assert!(
        opts_y < footer_y,
        "Fluid 的时间轴/口语净化开关必须在底部大小与操作栏之上（opts_y={opts_y:?}, footer_y={footer_y:?}）"
    );
}

#[gpui_kit::test]
fn model_card_menu_matches_the_more_menu_and_closes_on_escape(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::Role;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.set_default_model(ModelId::Qwen3Asr06B, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let card = "models-card-Qwen3-ASR-1.7B-hf";

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let snapshot = window.find(card);
        let lang = oneasr_core::i18n::ui_lang();
        assert_eq!(
            snapshot.role(),
            Some(Role::Group),
            "整张卡是分组，里面的控件不能再套一层按钮"
        );
        assert_eq!(
            snapshot.label(),
            Some(ModelId::Qwen3Asr17B.label(lang)),
            "分组用模型名"
        );
        let title = window.find("models-title-Qwen3-ASR-1.7B-hf");
        assert_eq!(title.role(), Some(Role::Button), "标题是选择按钮");
        assert_eq!(
            title.label(),
            Some(
                crate::i18n::models_card_action(lang, ModelId::Qwen3Asr17B.label(lang), false)
                    .as_str()
            ),
            "读屏名字要说清动词与对象"
        );
        window.right_click(card, cx);
    })
    .expect("right click the model card");
    cx.run_until_parked();

    let expected = [
        t(L::MODELS_ACT_SET_DEFAULT),
        t(L::MODELS_ACT_OPEN_DIR),
        t(L::MODELS_ACT_PICK_DIR),
    ];
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_some(),
            "模型卡右键应开菜单"
        );
        for label in expected {
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(label)
                    .is_some(),
                "模型卡菜单里缺少 {label}"
            );
        }
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::MODELS_ACT_RESET_DIR))
                .is_none(),
            "目录没改过就不该有「恢复默认目录」"
        );
        assert!(
            window
                .within("popup-menu")
                .try_find_by_label(t(L::MODELS_ACT_DOWNLOAD))
                .is_none(),
            "下载按钮已经在卡片上，菜单里不应再有一条下载"
        );
        window.within("popup-menu").press("escape", cx);
    })
    .expect("inspect the card menu");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("popup-menu").is_none(),
            "Esc 要能关掉模型卡菜单"
        );
        window.click(format!("models-more-{}", ModelId::Qwen3Asr17B.as_str()), cx);
    })
    .expect("open the more menu");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("popup-menu").is_some(), "「…」应开菜单");
        for label in expected {
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(label)
                    .is_some(),
                "「…」与右键菜单必须是同一份内容，缺了 {label}"
            );
        }
        let rows = window
            .within("popup-menu")
            .elements()
            .into_iter()
            .filter(|element| element.label() == Some(t(L::MODELS_ACT_OPEN_DIR)))
            .count();
        assert_eq!(rows, 1, "同一个命令只出现一次");
    })
    .expect("inspect the more menu");
}

#[gpui_kit::test]
fn model_title_enter_selects_once(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.set_default_model(ModelId::Qwen3Asr06B, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let title = "models-title-Qwen3-ASR-1.7B-hf";
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        crate::app::activation_probe::reset();
        window.click(title, cx);
    })
    .expect("click the model title");
    cx.update(|cx| {
        assert_eq!(
            crate::app::activation_probe::get(),
            1,
            "点标题只能选中一次，不能再冒泡到卡身"
        );
        assert_eq!(
            app.read(cx).settings().selected_asr_id().asr_base(),
            ModelId::Qwen3Asr17B
        );
        app.update(cx, |app, cx| {
            app.set_default_model(ModelId::Qwen3Asr06B, cx)
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(title).focused(),
            Some(true),
            "标题必须能保持键盘焦点"
        );
        crate::app::activation_probe::reset();
        window.press("enter", cx);
    })
    .expect("enter on the model title");
    cx.update(|cx| {
        assert_eq!(crate::app::activation_probe::get(), 1, "Enter 只能选中一次");
        assert_eq!(
            app.read(cx).settings().selected_asr_id().asr_base(),
            ModelId::Qwen3Asr17B
        );
    });
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_default_model(ModelId::Qwen3Asr06B, cx)
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        crate::app::activation_probe::reset();
        window.press("space", cx);
    })
    .expect("space on the model title");
    cx.update(|cx| {
        assert_eq!(crate::app::activation_probe::get(), 1, "Space 只能选中一次");
        assert_eq!(
            app.read(cx).settings().selected_asr_id().asr_base(),
            ModelId::Qwen3Asr17B
        );
    });
}

#[gpui_kit::test]
fn models_asr_uses_two_per_row_grid_on_compact_and_medium(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
        });
    });

    for (width, height) in [(960.0, 620.0), (1180.0, 720.0)] {
        let handle = open_sized_window(cx, &app, width, height);
        cx.update_window(handle, |_, window, cx| {
            window.resize(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)));
            window.render_frame(cx);
            let bounds: Vec<_> = ModelId::asr_choices()
                .iter()
                .map(|id| window.find(format!("models-card-{}", id.as_str())).bounds())
                .collect();
            assert_eq!(bounds.len(), 6);
            let widths: Vec<f32> = bounds.iter().map(|b| f32::from(b.size.width)).collect();
            assert!(
                widths
                    .windows(2)
                    .all(|pair| (pair[0] - pair[1]).abs() <= 2.0),
                "{width}px 下六张卡不等宽（出现横幅孤儿？）：{widths:?}"
            );
            let ys: Vec<f32> = bounds.iter().map(|b| f32::from(b.origin.y)).collect();
            let first = ys[0];
            assert!((ys[1] - first).abs() <= 2.0, "第一行两张卡应同排：{ys:?}");
            assert!(
                ys[2] > first + 20.0 && ys[3] > first + 20.0,
                "第三、四张卡必须落在第二行：{ys:?}"
            );
            assert!((ys[2] - ys[3]).abs() <= 2.0, "第二行两张卡应同排：{ys:?}");
            assert!(ys[4] > ys[2] + 20.0, "第五张卡必须落在第三行：{ys:?}");
            assert!((ys[5] - ys[4]).abs() <= 2.0, "第三行两张卡应同排：{ys:?}");
        })
        .expect("measure models cards");
    }
}

#[gpui_kit::test]
fn sliding_frame_stops_requesting_frames_at_pixel_tolerance(cx: &mut TestAppContext) {
    use gpui_kit::{Context, IntoElement, Render, Window, px, size};

    // 单独挂载选框，避免页面入场等其他动画的帧请求干扰计数。
    struct Frame(f32);
    impl Render for Frame {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::ui::motion::frame::sliding_rect_frame(
                "probe",
                "probe-frame",
                (self.0, self.0, 100.0 + self.0, 60.0 + self.0),
                &crate::design::ink(cx),
                window,
                cx,
            )
        }
    }

    cx.update(gpui_kit::init);
    let handle = cx.open_window(size(px(300.), px(200.)), |_, _| Frame(0.0));
    cx.run_until_parked();
    let pending = |cx: &mut TestAppContext| {
        handle
            .update(cx, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap()
    };
    pending(cx);
    handle
        .update(cx, |view, window, _| {
            view.0 = 16.0;
            window.refresh();
        })
        .unwrap();
    cx.run_until_parked();
    assert!(pending(cx) > 0);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
    pending(cx);
    cx.run_until_parked();
    assert_eq!(pending(cx), 0, "选框落位后仍请求帧");
}

#[gpui_kit::test]
fn models_asr_card_footers_share_the_row_baseline(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{px, size};

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
        });
    });

    for (width, height, label) in [(1360.0, 760.0, "3-col 1360"), (1024.0, 700.0, "2-col 1024")] {
        let handle = open_sized_window(cx, &app, width, height);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.update_window(handle, |_, window, cx| {
            window.resize(size(px(width), px(height)));
            window.render_frame(cx);
            let nano = window
                .find("models-card-cohere-transcribe-2.0-nano")
                .bounds();
            let cohere = window.find("models-card-cohere-transcribe-2.0").bounds();
            let fluid = window.find("models-card-fluid-speech-pro").bounds();
            let same_row = |a: gpui_kit::Bounds<gpui_kit::Pixels>,
                            b: gpui_kit::Bounds<gpui_kit::Pixels>| {
                (f32::from(a.origin.y) - f32::from(b.origin.y)).abs() <= 2.0
            };
            assert!(
                same_row(nano, cohere),
                "{label}：Nano 与 Cohere 2.0 必须同排：nano={nano:?} cohere={cohere:?}"
            );
            let mut row = vec![
                ("cohere-transcribe-2.0-nano", nano),
                ("cohere-transcribe-2.0", cohere),
            ];
            if same_row(fluid, cohere) {
                row.push(("fluid-speech-pro", fluid));
            }
            let bottoms: Vec<f32> = row
                .iter()
                .map(|(id, _)| {
                    let footer = window.find(format!("models-footer-{id}")).bounds();
                    f32::from(footer.bottom())
                })
                .collect();
            assert!(
                bottoms
                    .windows(2)
                    .all(|pair| (pair[0] - pair[1]).abs() <= 1.0),
                "{label}：同一排页脚底边必须对齐：{bottoms:?}"
            );
            let cohere_opts = window
                .find("models-asr-options-cohere-transcribe-2.0")
                .bounds();
            let nano_opts = window
                .find("models-asr-options-cohere-transcribe-2.0-nano")
                .bounds();
            let fluid_opts = window
                .find("models-asr-options-fluid-speech-pro")
                .bounds();
            assert!(
                f32::from(cohere_opts.size.height) > f32::from(fluid_opts.size.height) + 8.0
                    && f32::from(nano_opts.size.height) > f32::from(fluid_opts.size.height) + 8.0,
                "{label}：Cohere 2.0 与 Nano 的规格行必须让选项区比 Fluid 高，而不是把 Fluid 选项区拉高：cohere={:?} nano={:?} fluid={:?}",
                cohere_opts.size.height,
                nano_opts.size.height,
                fluid_opts.size.height
            );
            let nano_footer = window
                .find("models-footer-cohere-transcribe-2.0-nano")
                .bounds();
            assert!(
                nano_opts.bottom() <= nano_footer.top(),
                "{label}：选项区必须停在页脚之上：opts={nano_opts:?} footer={nano_footer:?}"
            );
            let title = window.find("models-title-cohere-transcribe-2.0").bounds();
            let status = window.find("models-status-cohere-transcribe-2.0").bounds();
            assert!(
                f32::from(title.right()) <= f32::from(status.origin.x) + 0.5,
                "{label}：英文长标题不得压到状态胶囊：title={title:?} status={status:?}"
            );
        })
        .expect("measure model card footers");
    }
}

#[gpui_kit::test]
fn models_reset_dir_asks_before_clearing_the_custom_path(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let custom = dir.join("custom-asr");
    std::fs::create_dir_all(&custom).unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.update_settings(cx, |s| {
                s.set_model_dir(ModelId::Qwen3Asr17B, custom.clone());
            });
            app.settings_save(cx);
        });
    });
    assert!(
        cx.update(|cx| app
            .read(cx)
            .settings()
            .model_dir_is_custom(ModelId::Qwen3Asr17B)),
        "用例先把目录改成自定义，才能测恢复确认"
    );

    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let more = format!("models-more-{}", ModelId::Qwen3Asr17B.as_str());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(more.clone(), cx);
    })
    .expect("open the more menu");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        click_menu_label(window, cx, t(L::MODELS_ACT_RESET_DIR));
    })
    .expect("click reset folder");
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.has_active_dialog(cx),
            "点「恢复默认目录」必须先弹确认，不能立刻清掉自定义路径"
        );
    })
    .expect("confirm dialog opened");
    assert!(
        cx.update(|cx| app
            .read(cx)
            .settings()
            .model_dir_is_custom(ModelId::Qwen3Asr17B)),
        "确认框还开着时，自定义路径必须还在"
    );

    cx.update_window(handle, |_, window, cx| {
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx), "取消应关掉确认框");
    })
    .expect("cancel the confirm dialog");
    cx.run_until_parked();
    assert!(
        cx.update(|cx| app
            .read(cx)
            .settings()
            .model_dir_is_custom(ModelId::Qwen3Asr17B)),
        "取消确认之后自定义路径必须还在"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(more, cx);
    })
    .expect("open the more menu again");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        click_menu_label(window, cx, t(L::MODELS_ACT_RESET_DIR));
    })
    .expect("click reset folder again");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("ok", cx);
    })
    .expect("confirm reset folder");
    cx.run_until_parked();
    assert!(
        !cx.update(|cx| app
            .read(cx)
            .settings()
            .model_dir_is_custom(ModelId::Qwen3Asr17B)),
        "确认之后必须清掉自定义路径"
    );
}

#[gpui_kit::test]
fn model_card_variant_does_not_desync_preview_when_save_fails(cx: &mut TestAppContext) {
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.set_default_model(ModelId::Qwen3Asr06B, cx);
        });
    });
    let dir = pin_data_root();
    let path = dir.join("settings.json");
    std::fs::remove_file(&path).ok();
    std::fs::create_dir(&path).expect("make settings path unwritable as a directory");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_model_card_variant(ModelId::Qwen3Asr06B, true, cx);
        });
    });
    cx.update(|cx| {
        let app = app.read(cx);
        assert_eq!(
            app.settings().selected_asr_id(),
            ModelId::Qwen3Asr06B,
            "保存失败应保持原选中规格"
        );
        assert_eq!(
            app.model_card_variant(ModelId::Qwen3Asr06B),
            ModelId::Qwen3Asr06B,
            "保存失败后预览规格不能被提前改成 int8"
        );
    });
    std::fs::remove_dir(&path).ok();
}

#[gpui_kit::test]
fn model_card_keeps_sibling_download_visible_and_disables_folder_menu(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    let custom = dir.join("custom-qwen");
    std::fs::create_dir_all(&custom).unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.update_settings(cx, |s| {
                s.set_model_dir(ModelId::Qwen3Asr06B, custom.clone())
            });
            app.settings_save(cx);
            app.set_default_model(ModelId::Qwen3Asr06B, cx);
            // 正在下载的是这张卡的兄弟规格（int8），当前预览仍是标准规格。
            app.downloads
                .mark_active_for_test(ModelId::Qwen3Asr06BInt8, 42);
            app.set_model_card_variant(ModelId::Qwen3Asr06B, false, cx);
            app.open_models(cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("models-prog-Qwen3-ASR-0.6B-int8").is_some(),
            "兄弟规格在下载时卡片仍要显示进度条"
        );
        assert!(
            window
                .try_find("models-cancel-Qwen3-ASR-0.6B-int8")
                .is_some(),
            "兄弟规格在下载时卡片仍要给出取消入口"
        );
        assert!(
            window
                .try_find("models-download-Qwen3-ASR-0.6B-hf")
                .is_none(),
            "下载中不应把取消入口换成另一个下载按钮"
        );
    })
    .expect("render model card");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // 进度条把卡片撑高后页脚可能滚出视口；右键卡面打开同一份菜单。
        right_click_at(
            window,
            "models-card-Qwen3-ASR-0.6B-hf",
            gpui_kit::point(gpui_kit::px(16.0), gpui_kit::px(16.0)),
            cx,
        );
    })
    .expect("open card menu");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let pick = window
            .within("popup-menu")
            .find_by_label(t(L::MODELS_ACT_PICK_DIR));
        assert_eq!(pick.disabled(), Some(true), "下载中「选择目录…」必须置灰");
        let reset = window
            .within("popup-menu")
            .find_by_label(t(L::MODELS_ACT_RESET_DIR));
        assert_eq!(
            reset.disabled(),
            Some(true),
            "下载中「恢复默认目录…」必须置灰"
        );
    })
    .expect("inspect disabled folder menu items");
}

#[gpui_kit::test]
fn native_timing_counts_one_download(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    clear_rows(cx, &app);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.update_settings(cx, |s| {
                let id = oneasr_core::ModelId::CohereTranscribeNano;
                s.select_asr_model(id);
                s.set_model_dir(id, dir.join("missing-nano"));
            });
        })
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let summary = crate::i18n::models_ready_summary(0, 1);
        assert_eq!(
            w.find("queue-readiness").label(),
            Some(summary.as_str()),
            "内置时间轴只需下载一份模型"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn script_status_targets_ctc_and_dismisses_media_hint(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    clear_rows(cx, &app);
    let script = dir.join("only.txt");
    std::fs::write(&script, "hello").unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.update_settings(cx, |s| {
                s.set_model_dir(
                    oneasr_core::plan::TRANSCRIPT_ALIGNER,
                    dir.join("missing-ctc"),
                )
            });
            app.add_paths(vec![script], cx);
        })
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let canvas = w.find("canvas-wrap").bounds();
        w.click("nav-transcript", cx);
        w.render_frame(cx);
        assert!(
            w.try_find("script-ctc-status").is_some(),
            "文稿页应显示 CTC 状态"
        );
        assert!(
            app.read(cx)
                .notice
                .as_ref()
                .is_none_or(|n| n.text != crate::i18n::t(crate::i18n::L::QUEUE_MEDIA_ONLY_NOTICE))
        );
        assert_eq!(
            w.find("canvas-wrap").bounds(),
            canvas,
            "切到文稿页时底栏不能跳动"
        );
        let label = w.find("script-ctc-status").label().unwrap().to_owned();
        assert!(
            label.starts_with(crate::i18n::t(crate::i18n::L::MODELS_NATIVE_TS))
                && label.contains("CTC")
        );
        w.click("script-ctc-status", cx);
        w.render_frame(cx);
        assert_eq!(app.read(cx).screen, crate::ui::Screen::Models);
    })
    .unwrap();
}

#[gpui_kit::test]
fn hotword_download_matches_model_catalog(cx: &mut TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    let dir = pin_data_root();
    let id = oneasr_core::ModelId::SenseVoiceSmall;
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Hotwords;
            app.update_settings(cx, |s| s.set_model_dir(id, dir.join("missing-sensevoice")));
        })
    });
    let handle = open_sized_window(cx, &app, 1360., 760.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let size = crate::i18n::format_size(oneasr_core::model::model_total_bytes(id));
        let label = format!(
            "{} {size}",
            crate::i18n::t(crate::i18n::L::MODELS_ACT_DOWNLOAD)
        );
        assert!(
            w.try_find_by_label(&label).is_some(),
            "热词下载应显示 {label}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn models_recommendation_badge_tracks_language_with_at_most_one_and_fixed_geometry(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(300));

    for lang in ["auto", "en", "zh", "uk", "th"] {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.update_settings(cx, |s| s.language = lang.to_owned());
                cx.notify();
            });
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let expected = crate::ui::models::recommended_card_for_language(lang).asr_base();
            let badged: Vec<ModelId> = ModelId::asr_choices()
                .into_iter()
                .filter(|base| {
                    window
                        .try_find(format!("models-recommended-{}", base.as_str()))
                        .is_some()
                })
                .collect();
            assert_eq!(
                badged,
                vec![expected],
                "语言 {lang} 下恰好一张卡带推荐徽章，且复用向导推荐规则"
            );
            if lang == "auto" {
                assert_eq!(expected, ModelId::CohereTranscribe2B);
            }
            if lang == "uk" {
                assert_eq!(expected, ModelId::FluidSpeechPro);
            }
            if lang == "th" {
                assert_eq!(expected, ModelId::Qwen3Asr06B);
            }
        })
        .expect("check recommendation badge count");
    }

    // 同一卡片在「带推荐徽章」与「不带推荐徽章」两种语言下几何完全不变。
    let mut sample = |lang: &str| {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.update_settings(cx, |s| s.language = lang.to_owned());
                cx.notify();
            });
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let card = window.find("models-card-cohere-transcribe-2.0").bounds();
            let footer = window.find("models-footer-cohere-transcribe-2.0").bounds();
            (
                card.origin,
                card.size,
                f32::from(footer.origin.y) - f32::from(card.origin.y),
            )
        })
        .expect("measure card with/without badge")
    };
    let en = sample("en"); // Cohere 2B 有徽章
    let uk = sample("uk"); // Fluid 有徽章，Cohere 2B 无徽章
    assert_eq!(en, uk, "推荐徽章出现/消失不得改变卡片高度、位置或页脚偏移");
}

#[gpui_kit::test]
fn models_card_border_and_footer_baseline_do_not_jump_when_ready_or_missing(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let root = pin_data_root();
    let absent = root.join("absent-fluid-model-dir");
    let ready_dir =
        create_stub_ready_model_dir(&root.join("ready-fluid-stub"), ModelId::FluidSpeechPro);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.update_settings(cx, |s| {
                s.set_model_dir(ModelId::FluidSpeechPro, absent.clone())
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(300));

    let measure = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let card = window.find("models-card-fluid-speech-pro").bounds();
            let footer = window.find("models-footer-fluid-speech-pro").bounds();
            (card.origin, card.size, footer.origin, footer.size)
        })
        .expect("measure fluid card")
    };
    let before = measure(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.set_model_dir(ModelId::FluidSpeechPro, ready_dir.clone())
            });
        });
    });
    let after = measure(cx);
    assert!(cx.update(|cx| app.read(cx).model_ready(ModelId::FluidSpeechPro)));
    assert_eq!(
        before, after,
        "常驻 1px 边框下，未下载（虚线）与就绪（实线）卡片与页脚几何必须完全一致"
    );
}

#[gpui_kit::test]
fn models_stack_bar_prefers_short_model_and_spec_and_no_duplicate_native_name(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;
    use oneasr_core::settings::AsrTiming;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.update_settings(cx, |s| {
                s.select_asr_model(ModelId::CohereTranscribe2B);
                s.set_asr_timing(ModelId::CohereTranscribe2B, AsrTiming::Builtin);
                s.output_srt = true;
            });
        });
    });
    let handle = open_sized_window(cx, &app, 960.0, 700.0);
    let labels = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window
                    .find("models-stack-asr")
                    .label()
                    .unwrap_or("")
                    .to_owned(),
                window
                    .find("models-stack-timing")
                    .label()
                    .unwrap_or("")
                    .to_owned(),
            )
        })
        .expect("read stack bar labels")
    };
    let (asr_label, timing_label) = labels(cx);
    assert_eq!(asr_label, "Cohere 2B");
    assert_eq!(
        timing_label,
        crate::i18n::t(crate::i18n::L::MODELS_BADGE_NATIVE_TIMING),
        "内置时间轴段不再重复模型名"
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.select_asr_model(ModelId::Qwen3Asr06B);
                s.set_asr_timing(
                    ModelId::Qwen3Asr06B,
                    AsrTiming::Aligner(ModelId::QwenAlignUltra),
                );
            });
        });
    });
    let (asr_label2, timing_label2) = labels(cx);
    assert_eq!(asr_label2, "Qwen 0.6B");
    assert_eq!(timing_label2, "Ultra", "外置时间轴在摘要条用统一短名 Ultra");
}

#[gpui_kit::test]
fn model_more_menu_sets_absent_model_as_default(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    assert!(!cx.update(|cx| app.read(cx).model_ready(ModelId::Qwen3Asr17B)));
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.set_default_model(ModelId::Qwen3Asr06B, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let more = format!("models-more-{}", ModelId::Qwen3Asr17B.as_str());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(more, cx);
    })
    .expect("open more menu");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        click_menu_label(window, cx, t(L::MODELS_ACT_SET_DEFAULT));
    })
    .expect("click set default in more menu");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| app.read(cx).settings().selected_asr_id()),
        ModelId::Qwen3Asr17B,
        "未下载模型仍可经更多菜单的「设为默认」显式设为默认"
    );
}

#[gpui_kit::test]
fn models_stack_bar_compact_keeps_distinct_absent_and_incomplete_labels(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;
    use oneasr_core::settings::AsrTiming;

    let app = fresh_app(cx);
    let root = pin_data_root();
    let absent_asr = root.join("absent-asr-summary");
    // 建一个存在但缺文件的目录 → Incomplete。
    let partial_asr = root.join("partial-asr-summary");
    std::fs::create_dir_all(&partial_asr).unwrap();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
            app.update_settings(cx, |s| {
                s.select_asr_model(ModelId::Qwen3Asr06B);
                s.set_asr_timing(
                    ModelId::Qwen3Asr06B,
                    AsrTiming::Aligner(ModelId::QwenAlignUltra),
                );
                s.output_srt = true;
                s.set_model_dir(ModelId::Qwen3Asr06B, partial_asr.clone());
            });
        });
    });
    let handle = open_sized_window(cx, &app, 1024.0, 740.0);
    let partial_text = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .find("models-stack-status-asr")
                .label()
                .unwrap_or("")
                .to_owned()
        })
        .expect("read partial status");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.set_model_dir(ModelId::Qwen3Asr06B, absent_asr.clone())
            });
        });
    });
    let (absent_text, asr_value) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window
                    .find("models-stack-status-asr")
                    .label()
                    .unwrap_or("")
                    .to_owned(),
                window
                    .find("models-stack-asr")
                    .label()
                    .unwrap_or("")
                    .to_owned(),
            )
        })
        .expect("read absent status");
    assert!(!partial_text.is_empty() && !absent_text.is_empty());
    assert_ne!(
        partial_text, absent_text,
        "紧凑窗下「不完整」与「缺失」文案也必须可区分：{partial_text} vs {absent_text}"
    );
    assert_eq!(
        asr_value, "Qwen 0.6B",
        "状态字再长也不挤掉型号：{asr_value}"
    );
}
