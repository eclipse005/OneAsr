use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;

#[gpui_kit::test]
fn first_launch_setup_never_shows_model_missing_banner(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1280.0, 720.0);

    // 先模拟在主界面带有模型缺失提示，再进入/重开引导向导，顶部不应显示模型缺失横幅。
    cx.update(|cx| {
        app.update(cx, |app, _cx| {
            let reason = app.start_blocker().expect("缺失模型");
            app.notice = Some(crate::app::blocked_notice(reason));
        });
    });
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.restart_setup(window, cx));
        window.render_frame(cx);
        assert!(app.read(cx).in_setup(), "前提：应处于引导向导");
        assert!(
            window.try_find("setup-notice").is_none(),
            "进入引导时顶部不应出现模型缺失警告条"
        );
    })
    .expect("check restart setup notice absence");

    // 即便引导期间再次被写入 blocked_notice，引导层也不应渲染它。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let reason = app.start_blocker().expect("缺失模型");
            app.notice = Some(crate::app::blocked_notice(reason));
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("setup-notice").is_none(),
            "引导向导内绝不应显示模型缺失横幅"
        );
    })
    .expect("check blocked notice suppressed in setup");

    // 但真正的错误（如保存配置失败）仍然要显示通知条。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.notice = Some(crate::app::Notice::error("保存设置失败"));
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("setup-notice").is_some(),
            "真实操作错误仍应在引导顶部给出提示"
        );
    })
    .expect("check real error notice shown");
}

#[gpui_kit::test]
fn finishing_setup_writes_welcome_done_and_leaves_the_wizard(cx: &mut TestAppContext) {
    let app = fresh_app(cx);

    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

    cx.update(|cx| {
        app.update(cx, |app, _| {
            app.enter_setup_for_test();
        });
    });

    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.setup_finish_to(Some(crate::ui::Screen::Queue), window, cx);
        });
    })
    .expect("update window");

    cx.update(|cx| {
        let app = app.read(cx);
        assert!(!app.in_setup(), "完成后必须关闭向导");
        assert!(app.settings().welcome_done, "完成后必须落盘 welcome_done");
        assert_eq!(app.screen, crate::ui::Screen::Queue, "完成后应回到队列");
    });
}

#[gpui_kit::test]
fn setup_third_step_keeps_next_inside_the_default_window(cx: &mut TestAppContext) {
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

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    }

    impl Rect {
        fn of(window: &gpui_kit::Window, id: &'static str) -> Self {
            let bounds = window.find(id).bounds();
            Self {
                x: f32::from(bounds.origin.x),
                y: f32::from(bounds.origin.y),
                w: f32::from(bounds.size.width),
                h: f32::from(bounds.size.height),
            }
        }

        fn try_of(window: &gpui_kit::Window, id: &str) -> Option<Self> {
            let bounds = window.try_find(id.to_owned())?.bounds();
            Some(Self {
                x: f32::from(bounds.origin.x),
                y: f32::from(bounds.origin.y),
                w: f32::from(bounds.size.width),
                h: f32::from(bounds.size.height),
            })
        }

        fn same_as(self, other: Self) -> bool {
            (self.x - other.x).abs() < 0.5
                && (self.y - other.y).abs() < 0.5
                && (self.w - other.w).abs() < 0.5
                && (self.h - other.h).abs() < 0.5
        }
    }

    let select = |cx: &mut TestAppContext, base: ModelId, variant: bool| {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.enter_setup_for_test();
                let setup = app.setup.as_mut().expect("向导应在打开状态");
                setup.step = crate::ui::setup::SetupStep::AsrModel;
                setup.asr_base = base;
                setup.asr_variant = variant;
                cx.notify();
            });
        });
    };
    let measure = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window: &mut gpui_kit::Window, cx| {
            window.render_frame(cx);
            let cards: Vec<(ModelId, Rect)> = ModelId::asr_choices()
                .iter()
                .filter_map(|id| {
                    Rect::try_of(window, &format!("setup-model-{}", id.as_str()))
                        .map(|rect| (*id, rect))
                })
                .collect();
            let next = Rect::of(window, "setup-next");
            let options: Vec<Rect> = ["setup-variant", "setup-native-ts", "setup-clean"]
                .iter()
                .filter_map(|id| Rect::try_of(window, id))
                .collect();
            (cards, next, options)
        })
        .expect("render setup step 3")
    };

    select(cx, ModelId::Qwen3Asr06B, false);
    let (cards, next, options) = measure(cx);
    // 默认只画一张：当前选中的那张在顶部，其余收在「更多」后面。
    assert_eq!(cards.len(), 1, "默认只显示当前选中的那一张卡：{cards:?}");
    assert_eq!(cards[0].0, ModelId::Qwen3Asr06B);
    assert_eq!(
        options.len(),
        1,
        "Qwen 选中时规格开关应显示在卡上：{options:?}"
    );
    let card = cards[0].1;
    assert!(
        options.iter().all(|r| {
            r.y >= card.y - 0.5
                && r.y + r.h <= card.y + card.h + 0.5
                && r.x >= card.x - 0.5
                && r.x + r.w <= card.x + card.w + 0.5
        }),
        "规格开关必须装在选中卡内：card={card:?} options={options:?}"
    );

    assert!(
        next.y >= 0.0 && next.y + next.h <= 760.0,
        "「下一步」必须留在 1180x760 窗口内：{next:?}"
    );
    for (base, variant) in [
        (ModelId::Qwen3Asr06B, true),
        (ModelId::Qwen3Asr17B, false),
        (ModelId::Qwen3Asr17B, true),
        (ModelId::FluidSpeechPro, false),
        (ModelId::SenseVoiceSmall, false),
        (ModelId::CohereTranscribe2B, false),
        (ModelId::CohereTranscribe2B, true),
    ] {
        select(cx, base, variant);
        let (other_cards, other_next, other_options) = measure(cx);
        assert_eq!(
            other_cards.len(),
            1,
            "默认仍然只显示一张卡：base={base:?} variant={variant} cards={other_cards:?}"
        );
        assert!(
            (other_cards[0].1.x - cards[0].1.x).abs() < 0.5
                && (other_cards[0].1.y - cards[0].1.y).abs() < 0.5
                && (other_cards[0].1.w - cards[0].1.w).abs() < 0.5,
            "切换模型 / 切换规格后选中卡横向几何不能变（高度可随配置项行数变）：{base:?} variant={variant} before={cards:?} after={other_cards:?}"
        );
        assert!(
            next.same_as(other_next),
            "切换模型 / 切换规格后「下一步」发生位移：{base:?} variant={variant}"
        );
        let other_card_bottom = other_cards[0].1.y + other_cards[0].1.h;
        let rendered = |cx: &mut TestAppContext, id: &'static str| {
            cx.update_window(handle, |_, window: &mut gpui_kit::Window, cx| {
                window.render_frame(cx);
                window.try_find(id).is_some()
            })
            .expect("检查选项区")
        };
        match base {
            ModelId::Qwen3Asr06B | ModelId::Qwen3Asr17B => {
                assert!(
                    other_options.iter().any(|r| r.w > 0.0 && r.h > 0.0),
                    "Qwen 模型必须显示 int8 规格开关：{other_options:?}"
                );
                assert!(
                    other_options.iter().all(|r| {
                        r.y >= other_cards[0].1.y - 0.5 && r.y + r.h <= other_card_bottom + 0.5
                    }),
                    "规格开关必须装在选中卡内：{other_options:?}"
                );
                assert!(!rendered(cx, "setup-native-ts"));
                assert!(!rendered(cx, "setup-clean"));
            }
            ModelId::CohereTranscribe2B => {
                assert_eq!(
                    other_options.len(),
                    3,
                    "Cohere 必须同时显示规格切换、时间轴与口语净化：{other_options:?}"
                );
                assert!(
                    other_options.iter().all(|r| {
                        r.w > 0.0
                            && r.y >= other_cards[0].1.y - 0.5
                            && r.y + r.h <= other_card_bottom + 0.5
                    }),
                    "Cohere 的三项选项必须装在选中卡内：{other_options:?}"
                );
                assert!(rendered(cx, "setup-variant"));
                assert!(rendered(cx, "setup-native-ts"));
                assert!(rendered(cx, "setup-clean"));
                let switch_label = cx
                    .update_window(handle, |_, window, cx| {
                        window.render_frame(cx);
                        window.find("setup-variant").label().map(str::to_owned)
                    })
                    .expect("read variant switch label");
                assert!(
                    switch_label
                        .as_deref()
                        .is_some_and(|label| label.contains("量化")
                            || label.to_lowercase().contains("quantized")),
                    "Cohere 的规格开关必须写明量化：{switch_label:?}"
                );
            }
            ModelId::FluidSpeechPro => {
                assert_eq!(
                    other_options.len(),
                    2,
                    "Fluid 必须显示两项原生选项：{other_options:?}"
                );
                assert!(
                    other_options.iter().all(|r| {
                        r.w > 0.0
                            && r.y >= other_cards[0].1.y - 0.5
                            && r.y + r.h <= other_card_bottom + 0.5
                    }),
                    "Fluid 选项必须装在选中卡内：{other_options:?}"
                );
                assert!(!rendered(cx, "setup-variant"));
            }
            ModelId::SenseVoiceSmall => {
                assert!(
                    other_options.is_empty(),
                    "SenseVoice 不应有额外选项：{other_options:?}"
                );
                assert!(!rendered(cx, "setup-variant"));
                assert!(!rendered(cx, "setup-native-ts"));
                assert!(!rendered(cx, "setup-clean"));
            }
            _ => unreachable!("asr_choices() 之外的模型"),
        }
    }
}

#[gpui_kit::test]
fn aligner_step_cards_have_uniform_fixed_geometry(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            let setup = app.setup.as_mut().expect("向导应在打开状态");
            setup.step = crate::ui::setup::SetupStep::AlignerModel;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1180.0, 760.0);

    cx.update_window(handle, |_, window: &mut gpui_kit::Window, cx| {
        window.render_frame(cx);
        let rects: Vec<_> = [ModelId::QwenAlignUltra, ModelId::OmniAsrCtc300M]
            .iter()
            .map(|id| {
                let bounds = window.find(format!("setup-model-{}", id.as_str())).bounds();
                (f32::from(bounds.size.width), f32::from(bounds.size.height))
            })
            .collect();
        assert!(
            (rects[0].0 - rects[1].0).abs() < 0.5 && (rects[0].1 - rects[1].1).abs() < 0.5,
            "两张时间轴模型卡片必须等宽等高：{rects:?}"
        );
        assert!(
            (rects[0].0 - 322.0).abs() < 0.5 && (rects[0].1 - 124.0).abs() < 0.5,
            "时间轴模型卡片必须是固定 322x124：{rects:?}"
        );
    })
    .expect("render aligner step");
}

#[gpui_kit::test]
fn the_step_head_starts_with_the_title(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            let setup = app.setup.as_mut().expect("向导应在打开状态");
            setup.step = crate::ui::setup::SetupStep::AsrModel;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1180.0, 760.0);

    cx.update_window(handle, |_, window: &mut gpui_kit::Window, cx| {
        window.render_frame(cx);
        // 步骤头上面那行小字（识别语言 / 字幕格式…）删了：标题就是第一行。
        let head = window.find("setup-step-head").bounds();
        let title = window.find("setup-step-title").bounds();
        let head_top = f32::from(head.origin.y);
        let title_top = f32::from(title.origin.y);
        assert!(
            title_top - head_top <= 4.0,
            "标题必须是步骤头的第一行（上面不该有小字）：head_top={head_top} title_top={title_top}"
        );
    })
    .expect("量步骤头");
}

#[gpui_kit::test]
fn setup_asr_step_keeps_one_card_and_expands_the_rest_on_demand(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            let setup = app.setup.as_mut().expect("向导应在打开状态");
            setup.step = crate::ui::setup::SetupStep::AsrModel;
            setup.language = "en".to_owned();
            setup.asr_base = ModelId::CohereTranscribe2B;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1180.0, 760.0);

    let visible = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window: &mut gpui_kit::Window, cx| {
            window.render_frame(cx);
            ModelId::asr_choices()
                .iter()
                .filter(|id| {
                    window
                        .try_find(format!("setup-model-{}", id.as_str()))
                        .is_some()
                })
                .copied()
                .collect::<Vec<_>>()
        })
        .expect("render setup asr step")
    };
    let toggle = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window: &mut gpui_kit::Window, cx| {
            window.render_frame(cx);
            window.click("setup-asr-more", cx);
        })
        .expect("点「更多」");
    };

    // 默认只有一张：按语言推荐（英文 → Cohere）的那张。
    let cards = visible(cx);
    assert_eq!(
        cards,
        vec![ModelId::CohereTranscribe2B],
        "默认只显示选中的那一张：{cards:?}"
    );

    // 点开：其余五张都铺出来。
    toggle(cx);
    let cards = visible(cx);
    assert_eq!(cards.len(), 6, "展开后六张卡都在：{cards:?}");

    // 再点一次：收回去。
    toggle(cx);
    let cards = visible(cx);
    assert_eq!(
        cards,
        vec![ModelId::CohereTranscribe2B],
        "收起后只剩一张：{cards:?}"
    );
}

#[gpui_kit::test]
fn setup_format_card_toggles_from_the_blank_area_of_the_card(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            let setup = app.setup.as_mut().expect("向导应在打开状态");
            setup.step = crate::ui::setup::SetupStep::Formats;
            setup.output_srt = true;
            setup.output_txt = false;
            setup.output_ass = false;
            cx.notify();
        });
    });

    fn click_below_checkbox(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
        let row = window.find("setup-fmt-txt").bounds();
        let at = point(
            row.origin.x + px(4.0),
            row.origin.y + row.size.height + px(6.0),
        );
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    }

    cx.update_window(handle, |_, window, cx| click_below_checkbox(window, cx))
        .expect("点击卡片");
    let txt = cx.update(|cx| app.read(cx).setup.as_ref().map(|s| s.output_txt));
    assert_eq!(txt, Some(true), "点卡片但避开复选框也要勾上 TXT");

    cx.update_window(handle, |_, window, cx| click_below_checkbox(window, cx))
        .expect("再次点击卡片");
    let txt = cx.update(|cx| app.read(cx).setup.as_ref().map(|s| s.output_txt));
    assert_eq!(txt, Some(false), "再点一次卡片应取消勾选 TXT");
}

#[gpui_kit::test]
fn setup_ukrainian_picks_fluid_and_skips_the_aligner_step(cx: &mut TestAppContext) {
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            app.setup_set_native_timestamps(true, cx);
            app.setup_set_clean_mode(false, cx);
            app.setup_set_language("uk", cx);
        });
    });

    cx.update(|cx| {
        let setup = app.read(cx).setup.as_ref().expect("向导应打开");
        assert_eq!(setup.asr_base, ModelId::FluidSpeechPro);
        assert!(setup.native_timestamps);
        assert!(!setup.needs_aligner());
    });

    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.setup_go(crate::ui::setup::SetupStep::AsrModel, window, cx);
            app.setup_set_clean_mode(true, cx);
            app.setup_next(window, cx);
        });
    })
    .expect("advance from asr");

    cx.update(|cx| {
        let app = app.read(cx);
        let setup = app.setup.as_ref().expect("向导仍在下载页");
        assert_eq!(setup.step, crate::ui::setup::SetupStep::Download);
        assert_eq!(app.settings().selected_asr_id(), ModelId::FluidSpeechPro);
        assert!(app.settings().clean_mode_of(ModelId::FluidSpeechPro));
        assert!(app.settings().uses_native_timestamps());
    });

    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.setup_escape(window, cx);
        });
    })
    .expect("escape from download");

    cx.update(|cx| {
        let setup = app.read(cx).setup.as_ref().expect("向导仍在");
        assert_eq!(setup.step, crate::ui::setup::SetupStep::AsrModel);
    });
}

#[gpui_kit::test]
fn setup_language_picker_opens_directly_without_quick_picks(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            app.set_lang_picker_open("setup".into(), true, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1180.0, 760.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("lang-opt-setup-yue").is_some());
        assert!(window.try_find("lang-opt-setup-nl").is_some());
        for id in ["auto", "zh", "en", "ja", "ko"] {
            assert!(
                window.try_find(format!("lang-opt-setup-{id}")).is_none(),
                "快捷语言 {id} 不该在「更多语言」里重复"
            );
        }
        assert!(window.try_find("lang-picker-toggle").is_none());

        let panel = window.find("lang-panel-setup").bounds();
        let trigger = window.find("setup-lang").bounds();
        let footer = window.find("setup-next").bounds();
        assert!(
            panel.origin.y > trigger.origin.y,
            "浮层应打开在触发器下方：panel={panel:?} trigger={trigger:?}"
        );
        assert!(
            panel.bottom() <= footer.bottom(),
            "浮层不该越过底部操作区：panel={panel:?} footer={footer:?}"
        );
    })
    .expect("render setup lang picker");

    cx.update_window(handle, |_, window, cx| {
        window.click("lang-opt-setup-yue", cx)
    })
    .expect("click yue language option");
    assert_eq!(
        cx.update(|cx| app.read(cx).setup.as_ref().map(|s| s.language.clone())),
        Some("yue".to_owned())
    );
    assert_eq!(
        cx.update(|cx| app.read(cx).lang_picker_open("setup")),
        (false, false)
    );
}

#[gpui_kit::test]
fn the_setup_language_cells_are_all_the_same_size(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, _cx| {
            app.enter_setup_for_test();
        });
    });
    let handle = open_sized_window(cx, &app, 1180.0, 760.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // 五个语言卡 + 第 6 格（更多语言）：六个方框必须一样大。
        let card = window.find("setup-lang-zh").bounds();
        let trigger = window.find("setup-lang").bounds();
        assert_eq!(
            card.size, trigger.size,
            "「更多语言」那格要和语言卡一样大：card={card:?} trigger={trigger:?}"
        );
        for id in ["auto", "en", "ja", "ko"] {
            let bounds = window.find(format!("setup-lang-{id}")).bounds();
            assert_eq!(
                bounds.size, card.size,
                "{id} 那格大小跟别的不一样：{bounds:?} vs {card:?}"
            );
        }
        // 没选「更多」里的语言时，第 6 格是个下拉触发器，不是语言卡。
        assert_eq!(
            window.find("setup-lang").label().map(str::to_owned),
            Some(t(L::SETUP_LANG_PICK_OTHER).to_owned()),
            "第 6 格没选中语言时应提示「选择其他语言」"
        );
    })
    .expect("render setup language step");

    // 点第 6 格要能真的打开语言下拉。
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("setup-lang", cx)
    })
    .expect("click the more-languages trigger");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("lang-panel-setup").is_some(),
            "点第 6 格应打开语言下拉"
        );
    })
    .expect("check the more-languages popover");

    // 选了「更多」里的语言后，第 6 格改成显示那个语言——
    // 六个方框里总得有一个标着选中。
    cx.update_window(handle, |_, window, cx| {
        window.click("lang-opt-setup-yue", cx)
    })
    .expect("pick yue from the more-languages popover");
    let ui = cx.update(|cx| app.read(cx).ui_lang());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("setup-lang").label().map(str::to_owned),
            Some(crate::i18n::queue_language(
                &crate::i18n::source_language_label("yue", ui),
                ui
            )),
            "选了「更多」里的语言后，第 6 格要显示那个语言"
        );
    })
    .expect("render setup language step with a picked language");
}

#[gpui_kit::test]
fn the_option_groups_are_named_and_each_option_explains_itself(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.open_models(cx);
        });
    });

    let lang = oneasr_core::i18n::ui_lang();
    let group_name = crate::i18n::L::MODELS_OPT_MODEL.get(lang);
    let (group, first_cell, hint, named_groups) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window
                    .find("seg-group-models-var-Qwen3-ASR-0.6B-hf")
                    .bounds(),
                window.find("models-var-Qwen3-ASR-0.6B-hf-0").bounds(),
                window
                    .find("models-var-Qwen3-ASR-0.6B-hf-1")
                    .description()
                    .map(str::to_owned),
                window
                    .within("models-card-Qwen3-ASR-0.6B-hf")
                    .find_all_by_label(group_name)
                    .len(),
            )
        })
        .expect("render model card options");
    // 组名在选项左边——用户一眼知道这一组是干什么的。
    assert!(
        group.origin.x + group.size.width <= first_cell.origin.x,
        "组名不能压在选项上"
    );
    // 每个选项都要有一句说明（悬停显示的那句）。
    assert!(
        hint.as_deref().is_some_and(|text| !text.is_empty()),
        "int8 那一格必须带说明"
    );
    // 分组控件要有可访问名，读屏时听到的是组名而不是孤零零的选项。
    assert!(named_groups > 0, "规格组必须带组名");

    // 自带时间轴的卡多一档「内置」，那格也得带说明。
    let builtin_hint = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .find("models-timing-fluid-speech-pro-0")
                .description()
                .map(str::to_owned)
        })
        .expect("render fluid timing options");
    assert!(
        builtin_hint.as_deref().is_some_and(|text| !text.is_empty()),
        "「内置」那一格必须带说明"
    );
}

#[gpui_kit::test]
fn setup_footer_aligns_within_stage_at_fullscreen_and_language_cards_select(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, _| app.enter_setup_for_test());
    });
    let handle = open_sized_window(cx, &app, 1920.0, 1032.0);

    cx.update_window(handle, |_, window, cx| {
        window.resize(gpui_kit::size(gpui_kit::px(1920.0), gpui_kit::px(1032.0)));
        window.render_frame(cx);
        let next = window.find("setup-next").bounds();
        let right = f32::from(next.origin.x) + f32::from(next.size.width);
        assert!(
            right <= 1920.0 / 2.0 + 410.0 + 16.0,
            "下一步越过 820px 内容舞台：right={right} bounds={next:?}"
        );
    })
    .expect("measure setup footer");

    cx.update_window(handle, |_, window, cx| window.click("setup-lang-ja", cx))
        .expect("click Japanese language card");
    assert_eq!(
        cx.update(|cx| app.read(cx).setup.as_ref().map(|s| s.language.clone())),
        Some("ja".to_owned()),
        "点快捷语言卡应立即更新 setup.language"
    );
}

#[gpui_kit::test]
fn setup_language_frame_slides_to_the_clicked_card(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, _| app.enter_setup_for_test());
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let executor = cx.executor();
    executor.advance_clock(std::time::Duration::from_millis(300));

    let rect_of = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let b = window.find(id).bounds();
            (
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            )
        })
        .expect("measure setup language element")
    };

    // 初始选中是默认语言 zh：选框首帧量到直接落位，不该飞入。
    let zh = rect_of(cx, "setup-lang-zh");
    let en = rect_of(cx, "setup-lang-en");
    let start = rect_of(cx, "setup-lang-frame");
    assert!(
        (start.0 - zh.0).abs() <= 2.0 && (start.1 - zh.1).abs() <= 2.0,
        "初始选框应在 zh 卡上：start={start:?} zh={zh:?}"
    );

    cx.update_window(handle, |_, window, cx| window.click("setup-lang-en", cx))
        .expect("click English language card");
    cx.run_until_parked();
    executor.advance_clock(std::time::Duration::from_millis(60));
    let mid = rect_of(cx, "setup-lang-frame");
    assert!(
        mid.0 > zh.0 + 5.0 && mid.0 < en.0 - 5.0,
        "60ms 时选框应在 zh→en 半路：mid={mid:?} zh={zh:?} en={en:?}"
    );

    executor.advance_clock(std::time::Duration::from_secs(1));
    let settled = rect_of(cx, "setup-lang-frame");
    assert!(
        (settled.0 - en.0).abs() <= 2.0 && (settled.1 - en.1).abs() <= 2.0,
        "补间结束选框必须落在 en 卡上：settled={settled:?} en={en:?}"
    );

    // 选了「更多」里的语言时，选框落在触发器那一格。
    cx.update(|cx| {
        app.update(cx, |app, cx| app.setup_set_language("yue", cx));
    });
    cx.run_until_parked();
    executor.advance_clock(std::time::Duration::from_secs(1));
    let trigger = rect_of(cx, "setup-lang");
    let settled = rect_of(cx, "setup-lang-frame");
    assert!(
        (settled.0 - trigger.0).abs() <= 2.0 && (settled.1 - trigger.1).abs() <= 2.0,
        "更多语言时选框必须落在触发器格：settled={settled:?} trigger={trigger:?}"
    );
}

#[gpui_kit::test]
fn setup_aligner_frame_slides_to_the_clicked_card(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.select_asr_model(oneasr_core::ModelId::Qwen3Asr06B);
            });
            app.settings_save(cx);
            app.enter_setup_for_test();
            if let Some(s) = app.setup.as_mut() {
                s.step = crate::ui::setup::SetupStep::AlignerModel;
            }
        });
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let executor = cx.executor();
    executor.advance_clock(std::time::Duration::from_millis(300));

    let rect_of = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let b = window.find(id).bounds();
            (
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            )
        })
        .expect("measure setup aligner element")
    };

    let ultra = rect_of(cx, "setup-model-Qwen3-ForcedAligner-Ultra");
    let ctc = rect_of(cx, "setup-model-omniASR-CTC-300M-v2-hf");
    let start = rect_of(cx, "setup-aligner-frame");
    assert!(
        (start.0 - ultra.0).abs() <= 2.0 && (start.1 - ultra.1).abs() <= 2.0,
        "初始选框应在 Ultra 卡上：start={start:?} ultra={ultra:?}"
    );

    cx.update_window(handle, |_, window, cx| {
        window.click("setup-model-omniASR-CTC-300M-v2-hf", cx)
    })
    .expect("click CTC aligner card");
    cx.run_until_parked();
    executor.advance_clock(std::time::Duration::from_millis(60));
    let mid = rect_of(cx, "setup-aligner-frame");
    assert!(
        mid.0 > ultra.0 + 5.0 && mid.0 < ctc.0 - 5.0,
        "60ms 时选框应在 Ultra→CTC 半路：mid={mid:?} ultra={ultra:?} ctc={ctc:?}"
    );

    executor.advance_clock(std::time::Duration::from_secs(1));
    let settled = rect_of(cx, "setup-aligner-frame");
    assert!(
        (settled.0 - ctc.0).abs() <= 2.0 && (settled.1 - ctc.1).abs() <= 2.0,
        "补间结束选框必须落在 CTC 卡上：settled={settled:?} ctc={ctc:?}"
    );
}

#[gpui_kit::test]
fn setup_asr_featured_widget_crossfades_and_springs_height(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, _| app.enter_setup_for_test());
    });
    let handle = open_sized_window(cx, &app, 1600.0, 900.0);
    let executor = cx.executor();
    executor.advance_clock(std::time::Duration::from_millis(300));
    for _ in 0..2 {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("setup-next", cx);
        })
        .expect("advance the setup wizard");
        cx.run_until_parked();
        executor.advance_clock(std::time::Duration::from_millis(300));
    }

    let rect_of = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let b = window.find(id).bounds();
            (
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            )
        })
        .expect("measure setup asr element")
    };

    // 默认 Nano 置顶（原生时间轴+净化两行配置项）：槽高应落到 Nano 卡高。
    let nano = rect_of(cx, "setup-model-cohere-transcribe-2.0-nano");
    let slot0 = rect_of(cx, "setup-featured");
    assert!(
        (slot0.3 - nano.3).abs() <= 2.0,
        "初始槽高应等于 Nano 卡高：slot={slot0:?} nano={nano:?}"
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("setup-asr-more", cx);
    })
    .expect("open more models");
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("setup-model-Qwen3-ASR-0.6B-hf", cx);
    })
    .expect("pick Qwen 0.6B from the grid");
    cx.run_until_parked();
    // 真实事件循环在点击后还会画一帧把新卡高度量进弹簧目标；
    // 这里补上这一帧，时钟推进后的半路采样才有起点。
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .expect("measure the newly picked card");

    // Qwen 只有规格行（一行配置），比 Nano 矮：60ms 时槽高应在半路。
    executor.advance_clock(std::time::Duration::from_millis(60));
    let mid = rect_of(cx, "setup-featured");
    let qwen = rect_of(cx, "setup-model-Qwen3-ASR-0.6B-hf");
    assert!(
        mid.3 < slot0.3 - 2.0 && mid.3 > qwen.3 + 2.0,
        "60ms 时槽高应在 Nano→Qwen 半路：mid={mid:?} slot0={slot0:?} qwen={qwen:?}"
    );

    executor.advance_clock(std::time::Duration::from_secs(1));
    let settled = rect_of(cx, "setup-featured");
    assert!(
        (settled.3 - qwen.3).abs() <= 2.0,
        "补间结束槽高必须落到 Qwen 卡高：settled={settled:?} qwen={qwen:?}"
    );
}

#[gpui_kit::test]
fn setup_last_format_card_stays_disabled(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1280.0, 760.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            let setup = app.setup.as_mut().expect("向导应在打开状态");
            setup.step = crate::ui::setup::SetupStep::Formats;
            setup.output_srt = true;
            setup.output_txt = false;
            setup.output_vtt = false;
            setup.output_ass = false;
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let checkbox = window.find("setup-fmt-srt");
        assert_eq!(
            checkbox.disabled(),
            Some(true),
            "只剩 SRT 时这枚复选框必须禁用"
        );
        if let Some(description) = checkbox.description() {
            assert_eq!(description, crate::i18n::t(crate::i18n::L::S_ONE_FORMAT));
        }
        window.click("setup-fmt-card-srt", cx);
        window.render_frame(cx);
        assert_eq!(window.find("setup-fmt-srt").disabled(), Some(true));
    })
    .expect("lock the last format");
    assert_eq!(
        cx.update(|cx| app.read(cx).setup.as_ref().map(|s| s.output_srt)),
        Some(true),
        "点最后一张已选格式卡不能把它关掉"
    );
}

#[gpui_kit::test]
fn setup_language_cards_accept_keyboard(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, _| app.enter_setup_for_test());
    });
    let handle = open_sized_window(cx, &app, 1280.0, 760.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("setup-lang-zh", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("setup-lang-zh").focused(),
            Some(true),
            "语言卡应能获得键盘焦点"
        );
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("setup-lang-en").focused(),
            Some(true),
            "Tab 应从中文卡走到英文卡"
        );
        window.press("enter", cx);
        assert_eq!(
            app.read(cx).setup.as_ref().map(|s| s.language.clone()),
            Some("en".to_owned()),
            "Enter 应选中当前语言卡"
        );
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(window.find("setup-lang-ja").focused(), Some(true));
        window.press("space", cx);
        assert_eq!(
            app.read(cx).setup.as_ref().map(|s| s.language.clone()),
            Some("ja".to_owned()),
            "空格应选中当前语言卡"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn setup_formats_lists_json_counts_it_and_keyboard_toggles_the_checkbox(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1280.0, 760.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            let setup = app.setup.as_mut().expect("向导应在打开状态");
            setup.step = crate::ui::setup::SetupStep::Formats;
            setup.asr_base = oneasr_core::ModelId::Qwen3Asr06B;
            setup.asr_variant = false;
            setup.native_timestamps = false;
            setup.output_srt = true;
            setup.output_txt = false;
            setup.output_vtt = false;
            setup.output_ass = false;
            setup.output_lrc = false;
            setup.output_json = false;
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("setup-fmt-card-lrc").is_some(),
            "格式步必须列出 LRC 卡片"
        );
        assert!(
            window.try_find("setup-fmt-card-json").is_some(),
            "格式步必须列出 JSON 卡片"
        );
        assert!(window.try_find("setup-fmt-json").is_some());
        // 点复选框本身：只能切换一次（回调阻断冒泡，不能和卡片点击互相抵销）。
        window.click("setup-fmt-txt", cx);
    })
    .expect("click txt checkbox");
    cx.update(|cx| {
        assert_eq!(
            app.read(cx).setup.as_ref().map(|s| s.output_txt),
            Some(true),
            "点复选框必须勾上 TXT，且只切一次"
        );
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // 复选框保留「指针按下不夺焦点」的约定：键盘用户要靠 Tab 走到它。
        let mut focused = false;
        for _ in 0..20 {
            window.focus_next(cx);
            window.render_frame(cx);
            if window.find("setup-fmt-txt").focused() == Some(true) {
                focused = true;
                break;
            }
        }
        assert!(focused, "格式复选框必须能被 Tab 聚焦");
        window.press("space", cx);
        assert_eq!(
            app.read(cx).setup.as_ref().map(|s| s.output_txt),
            Some(false),
            "空格应通过复选框自己的开关取消勾选"
        );
        window.press("enter", cx);
        assert_eq!(
            app.read(cx).setup.as_ref().map(|s| s.output_txt),
            Some(true),
            "Enter 同样切换一次"
        );
    })
    .expect("keyboard toggle txt checkbox");

    // JSON 成为唯一格式：复选框禁用、卡片点击无效、setup_set_format 也不能把它关掉。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let setup = app.setup.as_mut().expect("向导应在打开状态");
            setup.output_srt = false;
            setup.output_txt = false;
            setup.output_vtt = false;
            setup.output_ass = false;
            setup.output_lrc = false;
            setup.output_json = true;
            app.setup_set_format("json", false, cx);
            assert!(
                app.setup.as_ref().is_some_and(|s| s.output_json),
                "只剩 JSON 时关闭必须被挡住（计数必须算上 JSON）"
            );
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("setup-fmt-json").disabled(),
            Some(true),
            "只剩 JSON 时复选框必须禁用"
        );
        window.click("setup-fmt-card-json", cx);
        window.render_frame(cx);
        assert!(app.read(cx).setup.as_ref().is_some_and(|s| s.output_json));
        // 只有 JSON 勾选时 JSON 带时间轴：没有内置时间轴的卡仍需要时间轴模型。
        assert!(
            app.read(cx)
                .setup
                .as_ref()
                .is_some_and(|s| s.needs_aligner())
        );
    })
    .expect("json-only lock");
}

#[gpui_kit::test]
fn setup_model_and_language_handlers_refresh_variant_clean_and_native_flags(
    cx: &mut TestAppContext,
) {
    use oneasr_core::ModelId;
    use oneasr_core::settings::AsrTiming;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.set_clean_mode_for(ModelId::CohereTranscribe2B, true);
                s.set_asr_timing(
                    ModelId::CohereTranscribe2B,
                    AsrTiming::Aligner(ModelId::OmniAsrCtc300M),
                );
                s.set_clean_mode_for(ModelId::Qwen3Asr06B, true);
                s.set_clean_mode_for(ModelId::FluidSpeechPro, false);
                s.set_asr_timing(ModelId::FluidSpeechPro, AsrTiming::Builtin);
            });
            app.enter_setup_for_test();
            let setup = app.setup.as_mut().expect("向导应在打开状态");
            setup.asr_base = ModelId::Qwen3Asr06B;
            setup.asr_variant = true;
            setup.clean_mode = false;
            setup.native_timestamps = true;
            app.setup_set_language("zh", cx);
            let setup = app.setup.as_ref().expect("setup");
            assert_eq!(setup.asr_base, ModelId::CohereTranscribe2B);
            assert!(!setup.asr_variant, "换语言要重置规格为标准");
            assert!(setup.clean_mode, "口语净化必须刷新成新卡记着的值");
            assert!(
                !setup.native_timestamps,
                "时间轴要刷新成新卡记着的值（Cohere 2.0 记的是外挂对齐器）"
            );
        });
        app.update(cx, |app, cx| {
            let setup = app.setup.as_mut().expect("setup");
            setup.asr_variant = true;
            app.setup_set_language("en", cx);
            let setup = app.setup.as_ref().expect("setup");
            assert_eq!(setup.asr_base, ModelId::CohereTranscribe2B);
            assert!(!setup.asr_variant, "同卡换语言也要重置规格");
            assert!(setup.clean_mode);
            assert!(!setup.native_timestamps);
        });
        app.update(cx, |app, cx| {
            let setup = app.setup.as_mut().expect("setup");
            setup.asr_base = ModelId::CohereTranscribe2B;
            setup.asr_variant = true;
            setup.clean_mode = false;
            setup.native_timestamps = false;
            app.setup_set_asr(ModelId::Qwen3Asr06B, cx);
            let setup = app.setup.as_ref().expect("setup");
            assert_eq!(setup.asr_base, ModelId::Qwen3Asr06B);
            assert!(!setup.asr_variant);
            assert!(setup.clean_mode);
            assert!(!setup.native_timestamps, "Qwen 没有内置时间轴");
        });
        app.update(cx, |app, cx| {
            let setup = app.setup.as_mut().expect("setup");
            setup.asr_base = ModelId::Qwen3Asr06B;
            setup.asr_variant = true;
            setup.clean_mode = true;
            setup.native_timestamps = false;
            app.setup_set_asr(ModelId::FluidSpeechPro, cx);
            let setup = app.setup.as_ref().expect("setup");
            assert_eq!(setup.asr_base, ModelId::FluidSpeechPro);
            assert!(!setup.asr_variant);
            assert!(!setup.clean_mode, "Fluid 记着的净化是关");
            assert!(setup.native_timestamps, "Fluid 记着的时间轴是内置");
        });
    });
}

#[gpui_kit::test]
fn setup_more_grid_shows_the_standard_variant_clicking_it_selects(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1180.0, 760.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            let setup = app.setup.as_mut().expect("setup");
            setup.step = crate::ui::setup::SetupStep::AsrModel;
            setup.language = "zh".to_owned();
            setup.asr_base = ModelId::Qwen3Asr06B;
            setup.asr_variant = true; // 顶部卡开着量化，兄弟卡不能被传染
            setup.asr_more_open = true;
            cx.notify();
        });
    });
    let card_id = format!("setup-model-{}", ModelId::CohereTranscribe2B.as_str());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let lang = oneasr_core::i18n::ui_lang();
        let expected = format!(
            "{} · {}",
            ModelId::CohereTranscribe2B.label(lang),
            crate::i18n::format_size(oneasr_core::model::model_total_bytes(
                ModelId::CohereTranscribe2B
            ))
        );
        assert_eq!(
            window.find(card_id.clone()).label(),
            Some(expected.as_str()),
            "网格里的兄弟卡必须展示标准规格，与点它之后会选中的规格一致"
        );
        window.click(card_id.clone(), cx);
    })
    .expect("click cohere card");
    cx.update(|cx| {
        let setup = app.read(cx).setup.clone().expect("setup");
        assert_eq!(setup.asr_base, ModelId::CohereTranscribe2B);
        assert!(!setup.asr_variant, "点网格卡必须选中标准规格");
    });
}

#[gpui_kit::test]
fn restart_setup_guards_dirty_settings_and_cancel_returns_without_welcome_done(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            app.update_settings(cx, |s| s.sound = !s.sound);
            assert!(app.settings_dirty());
        });
    });
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.restart_setup(window, cx));
        assert!(
            !app.read(cx).in_setup(),
            "设置有未保存改动时必须拦下重新引导，不能让选目录动作再报一句无解的 save_first"
        );
        let notice = app.read(cx).notice.clone().expect("要有提示");
        assert_eq!(
            notice.message(app.read(cx).ui_lang()),
            crate::i18n::t(crate::i18n::L::SAVE_FIRST)
        );
    })
    .expect("guard dirty restart");

    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.settings_discard(window, cx));
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| s.welcome_done = false);
            app.settings_save(cx);
        });
        app.update(cx, |app, cx| app.restart_setup(window, cx));
    })
    .expect("restart with clean settings");
    cx.update(|cx| {
        let app = app.read(cx);
        assert!(app.in_setup(), "干净设置可以重新引导");
        assert!(!app.settings().welcome_done, "前提：首启标记还没写");
        assert_eq!(app.screen, crate::ui::Screen::Settings);
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("setup-skip").is_none(),
            "从设置页重跑第一步不该给会写 welcome_done 的「暂时跳过」"
        );
        assert!(
            window.try_find("setup-back-settings").is_some(),
            "第一步要能取消回设置页"
        );
        app.update(cx, |app, _| app.notice = None);
        window.click("setup-back-settings", cx);
        window.render_frame(cx);
        assert!(!app.read(cx).in_setup());
        assert!(
            app.read(cx).notice.is_none(),
            "取消不能走 finish_setup 写出 welcome_done 与完成通知"
        );
        assert!(
            !app.read(cx).settings().welcome_done,
            "取消不能把 welcome_done 写成 true"
        );
        assert_eq!(app.read(cx).screen, crate::ui::Screen::Settings);

        // Esc 同样回设置页，而不是卡死在第一步。
        app.update(cx, |app, cx| app.restart_setup(window, cx));
        window.render_frame(cx);
        app.update(cx, |app, cx| app.setup_escape(window, cx));
        window.render_frame(cx);
        assert!(!app.read(cx).in_setup(), "第一步 Esc 应回设置页");

        // GoUnsaved 通知在向导顶部要长出可点的「去处理」。
        app.update(cx, |app, cx| {
            app.restart_setup(window, cx);
            app.notice = Some(crate::app::Notice::save_first());
            cx.notify();
        });
        window.render_frame(cx);
        assert!(
            window.try_find("setup-notice-go").is_some(),
            "GoUnsaved 通知必须画出动作按钮"
        );
        window.click("setup-notice-go", cx);
        window.render_frame(cx);
        assert!(!app.read(cx).in_setup(), "点去处理应先离开向导");

        // 首启向导第一步仍保留「暂时跳过」，Esc 不关闭向导。
        app.update(cx, |app, cx| {
            app.setup = None;
            app.enter_setup_for_test();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(
            window.try_find("setup-skip").is_some(),
            "首启向导第一步仍保留暂时跳过"
        );
        app.update(cx, |app, cx| app.setup_escape(window, cx));
        assert!(app.read(cx).in_setup(), "首启向导第一步按 Esc 不应关闭向导");
        app.update(cx, |app, _| app.setup = None);
    })
    .expect("cancel back to settings");
}

#[gpui_kit::test]
fn language_popover_close_does_not_reopen_during_exit_fade(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            app.set_lang_picker_open("setup".into(), true, cx);
        });
    });
    let handle = open_sized_window(cx, &app, 1180.0, 760.0);
    let executor = cx.executor();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("lang-panel-setup").is_some(),
            "前提：浮层已打开"
        );
    })
    .expect("open language popover");
    // 让入场 Presence 走到稳态，退场才真的处在 100ms 淡出中。
    executor.advance_clock(std::time::Duration::from_millis(200));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("lang-opt-setup-yue", cx);
        assert_eq!(app.read(cx).lang_picker_open("setup"), (false, false));
        // 退场 100ms 淡出期间立刻再画一帧：逻辑关闭必须立即释放焦点与命中层，
        // 不能把 open=true 传回 Popover 重新激活、把面板又挂回来。
        window.render_frame(cx);
        assert!(
            window.try_find("lang-panel-setup").is_none(),
            "关闭后的退场帧不许再把语言面板挂回来"
        );
    })
    .expect("close language popover");
}

#[gpui_kit::test]
fn language_picker_rows_are_keyboard_focusable_and_navigable(cx: &mut TestAppContext) {
    use gpui_kit::Role;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.enter_setup_for_test();
            app.set_lang_picker_open("setup".into(), true, cx);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("lang-opt-setup-yue").role(),
            Some(Role::RadioButton),
            "语言选项必须是可读的单选项"
        );
        // 面板在 Tab 顺序里：从当前焦点往前走到第一个语言选项。
        let mut reached = false;
        for _ in 0..8 {
            window.focus_next(cx);
            window.render_frame(cx);
            if window.find("lang-opt-setup-yue").focused() == Some(true) {
                reached = true;
                break;
            }
        }
        assert!(reached, "语言选项必须能被 Tab 聚焦");
        window.press("down", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("lang-opt-setup-fr").focused(),
            Some(true),
            "方向键应把焦点移到下一个语言选项"
        );
        window.press("enter", cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).setup.as_ref().map(|s| s.language.clone()),
            Some("fr".to_owned()),
            "Enter 应选中当前聚焦的语言"
        );
        assert_eq!(app.read(cx).lang_picker_open("setup"), (false, false));
    })
    .expect("keyboard navigate language picker");
}

#[gpui_kit::test]
fn setup_done_step_shows_actual_timing_source_missing_count_and_actions(cx: &mut TestAppContext) {
    use crate::i18n::L;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    let app = fresh_app(cx);
    let root = pin_data_root();
    let cohere_dir =
        create_stub_ready_model_dir(&root.join("cohere-ready"), ModelId::CohereTranscribe2B);
    let qwen_dir = create_stub_ready_model_dir(&root.join("qwen-ready"), ModelId::Qwen3Asr06B);
    let ultra_dir = create_stub_ready_model_dir(&root.join("ultra-ready"), ModelId::QwenAlignUltra);
    let missing_dir = root.join("missing-aligner-dir");

    cx.update(|cx| {
        app.update(cx, |app, _cx| {
            app.enter_setup_for_test();
        });
    });
    let handle = open_sized_window(cx, &app, 1280.0, 820.0);

    // 1) 纯 TXT：无需时间轴；模型齐备时只有「进入工作台」。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let setup = app.setup.as_mut().unwrap();
            setup.step = crate::ui::setup::SetupStep::Done;
            setup.asr_base = ModelId::CohereTranscribe2B;
            setup.asr_variant = false;
            setup.output_srt = false;
            setup.output_txt = true;
            setup.output_vtt = false;
            setup.output_ass = false;
            setup.output_json = false;
            app.update_settings(cx, |s| {
                s.set_model_dir(ModelId::CohereTranscribe2B, cohere_dir.clone());
                s.set_model_dir(ModelId::Qwen3Asr06B, qwen_dir.clone());
                s.set_model_dir(ModelId::QwenAlignUltra, ultra_dir.clone());
            });
        });
    });
    let txt_text = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("setup-enter").is_some());
            assert!(
                window.try_find("setup-go-models").is_none(),
                "全就绪时不需去下载"
            );
            assert!(
                window.try_find("setup-done-missing").is_none(),
                "全就绪时不显示缺失模型状态行"
            );
            window
                .find("setup-done-timing")
                .label()
                .unwrap_or("")
                .to_owned()
        })
        .expect("txt summary");
    assert_eq!(
        txt_text,
        L::TIMING_NONE.get(oneasr_core::i18n::ui_lang()),
        "TXT-only 总结页明确写无需时间轴"
    );

    // 2) 内置时间轴 + SRT：显示内置时间轴（不再回显转写模型名）。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.select_asr_model(ModelId::CohereTranscribe2B);
                s.set_asr_timing(
                    ModelId::CohereTranscribe2B,
                    oneasr_core::settings::AsrTiming::Builtin,
                );
            });
            let setup = app.setup.as_mut().unwrap();
            setup.output_txt = false;
            setup.output_srt = true;
            setup.asr_base = ModelId::CohereTranscribe2B;
            setup.native_timestamps = true;
        });
    });
    let native_text = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .find("setup-done-timing")
                .label()
                .unwrap_or("")
                .to_owned()
        })
        .expect("native summary");
    assert_eq!(
        native_text,
        L::MODELS_BADGE_NATIVE_TIMING.get(oneasr_core::i18n::ui_lang())
    );

    // 3) 内置时间轴但 ASR 目录缺失：时间轴行只显示「内置时间轴」，缺失数量独立显示在「模型状态」行。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.set_model_dir(ModelId::CohereTranscribe2B, missing_dir.clone());
            });
            let setup = app.setup.as_mut().unwrap();
            setup.asr_base = ModelId::CohereTranscribe2B;
            setup.asr_variant = false;
            setup.native_timestamps = true;
            setup.output_srt = true;
        });
    });
    let lang = oneasr_core::i18n::ui_lang();
    let (builtin_timing, builtin_missing) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            (
                window
                    .find("setup-done-timing")
                    .label()
                    .unwrap_or("")
                    .to_owned(),
                window
                    .find("setup-done-missing")
                    .label()
                    .unwrap_or("")
                    .to_owned(),
            )
        })
        .expect("builtin missing summary");
    assert_eq!(
        builtin_timing,
        L::MODELS_BADGE_NATIVE_TIMING.get(lang),
        "缺 ASR 时不得把缺失数量挂在内置时间轴行"
    );
    assert_eq!(
        builtin_missing,
        crate::i18n::setup_done_missing_count(lang, 1)
    );

    // 4) 外置 Ultra，但 Ultra 目录缺失：时间轴行显示外置全名，缺失数量单独一行，
    //    同时保留「进入工作台」与主动前往下载两个按钮。
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.set_model_dir(ModelId::QwenAlignUltra, missing_dir.clone());
            });
            let setup = app.setup.as_mut().unwrap();
            setup.asr_base = ModelId::Qwen3Asr06B;
            setup.native_timestamps = false;
            setup.aligner = ModelId::QwenAlignUltra;
            setup.output_srt = true;
        });
    });
    let (ext_text, ext_missing) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("setup-enter").is_some(),
                "缺模型时仍可进入工作台"
            );
            assert!(
                window.try_find("setup-go-models").is_some(),
                "缺模型时提供去模型库下载按钮"
            );
            (
                window
                    .find("setup-done-timing")
                    .label()
                    .unwrap_or("")
                    .to_owned(),
                window
                    .find("setup-done-missing")
                    .label()
                    .unwrap_or("")
                    .to_owned(),
            )
        })
        .expect("external missing summary");
    assert_eq!(
        ext_text, "ForcedAligner Ultra",
        "外置模型行只显示完整模型名，不拼缺失数量"
    );
    assert_eq!(
        ext_missing,
        crate::i18n::setup_done_missing_count(lang, 1),
        "缺模型时在独立行写明缺少数量"
    );
}
