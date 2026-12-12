#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gpui_kit::AppContext as _;
    use gpui_kit::TestAppContext;

    use crate::app::{OneAsrApp, pin_test_data_root};

    fn is_cjk(c: char) -> bool {
        matches!(c as u32,
            0x3000..=0x303F | 0x4E00..=0x9FFF | 0xFF00..=0xFFEF)
    }

    fn pin_data_root() -> PathBuf {
        pin_test_data_root()
    }

    fn start_external_file_drag(
        cx: &mut TestAppContext,
        window: gpui_kit::AnyWindowHandle,
        at: gpui_kit::Point<gpui_kit::Pixels>,
    ) {
        use gpui_kit::InputEvent as _;
        let paths = gpui_kit::ExternalPaths(vec![std::path::PathBuf::from("drag.wav")].into());
        cx.update_window(window, move |_, window, cx| {
            window.draw(cx).clear(cx);
            window.dispatch_event(
                gpui_kit::FileDropEvent::Entered {
                    position: at,
                    paths,
                }
                .to_platform_input(),
                cx,
            );
        })
        .expect("dispatch external file drag");
    }

    fn overlay_label(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle) -> Option<String> {
        use gpui_kit::test::TestWindowExt as _;
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.find("drop-overlay-label").label().map(str::to_owned)
        })
        .expect("read drop overlay label")
    }

    fn transcript_line_bounds(
        cx: &mut TestAppContext,
        window: gpui_kit::AnyWindowHandle,
        id: &'static str,
    ) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        use gpui_kit::test::TestWindowExt as _;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
        .expect("measure transcript line bounds")
    }

    fn app_bounds(
        window: &mut gpui_kit::Window,
        id: &'static str,
    ) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        use gpui_kit::test::TestWindowExt as _;
        let scoped = window.within("oneasr-root");
        scoped.find(id).bounds()
    }

    #[gpui_kit::test]
    fn external_drag_overlay_never_shifts_root_layout(cx: &mut TestAppContext) {
        use crate::i18n::t;
        use crate::ui::Screen;
        use gpui_kit::test::TestWindowExt as _;
        use gpui_kit::{FileDropEvent, InputEvent as _, point, px};

        let app = fresh_app(cx);
        clear_rows(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = Screen::Queue;
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 1200.0, 800.0);

        let before = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let canvas = app_bounds(window, "canvas-wrap");
                let empty = app_bounds(window, "queue-empty-add");
                (canvas, empty)
            })
            .expect("measure idle layout");
        assert!(cx.update(|cx| !app.read(cx).external_drag_over));

        start_external_file_drag(cx, handle, point(px(300.0), px(240.0)));
        let (dragging, during) = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                (
                    app.read(cx).external_drag_over,
                    (
                        app_bounds(window, "canvas-wrap"),
                        app_bounds(window, "queue-empty-add"),
                    ),
                )
            })
            .expect("measure drag layout");
        assert!(dragging, "外部文件进入窗口必须点亮拖放遮罩");
        assert_eq!(before, during, "拖入遮罩只改透明度，根节点与内容区不能位移");
        assert_eq!(
            overlay_label(cx, handle),
            Some(t(crate::i18n::L::DROP_TO_ADD).to_owned()),
        );

        cx.update_window(handle, |_, window, cx| {
            window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
        })
        .expect("leave drag");
        let after = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                (
                    app_bounds(window, "canvas-wrap"),
                    app_bounds(window, "queue-empty-add"),
                )
            })
            .expect("measure restored layout");
        assert!(!cx.update(|cx| app.read(cx).external_drag_over));
        assert_eq!(before, after, "拖离后布局必须回到原处");
    }

    #[gpui_kit::test]
    fn external_drag_overlay_mounts_only_while_dragging_then_exits(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        use gpui_kit::{FileDropEvent, InputEvent as _, point, px};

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
        let executor = cx.executor();
        let overlay_state = |cx: &mut TestAppContext, id: &'static str| {
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).is_some()
            })
            .expect("read drop overlay presence")
        };

        assert!(
            !overlay_state(cx, "drop-overlay"),
            "空闲时拖放遮罩不该挂载（常驻 opacity-0 层会先于退场把状态演完）"
        );

        start_external_file_drag(cx, handle, point(px(300.0), px(240.0)));
        assert!(overlay_state(cx, "drop-overlay"), "拖入窗口必须挂载遮罩");
        assert!(overlay_state(cx, "drop-overlay-scrim"), "遮罩必须有暗幕层");
        assert!(
            overlay_state(cx, "drop-overlay-icon"),
            "遮罩 pill 必须带图标节点"
        );

        // 先让进场播完再离场：官方 Presence 按剩余距离算退场，逻辑关
        // 在进场未可见时判 absent 是合理的（status bar 同款约束）。
        executor.advance_clock(crate::design::motion::DUR_EXIT * 2);
        cx.update_window(handle, |_, window, cx| {
            window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
        })
        .expect("leave drag");
        assert!(
            overlay_state(cx, "drop-overlay"),
            "逻辑关后的第一帧遮罩必须还在退场中"
        );

        executor.advance_clock(crate::design::motion::DUR_EXIT * 2);
        assert!(
            !overlay_state(cx, "drop-overlay"),
            "退场播完后遮罩必须卸载，不留常驻透明层"
        );
    }

    fn fresh_app(cx: &mut TestAppContext) -> gpui_kit::Entity<OneAsrApp> {
        pin_data_root();
        cx.update(gpui_kit::init);
        cx.update(|cx| cx.new(|cx| OneAsrApp::new(cx, Vec::new())))
    }

    /// Drain a finished gpui Task after `cx.run_until_parked()`.
    /// Same pattern as gpui-kit 0.13's own test fixtures.
    fn ready<T: 'static>(task: gpui_kit::Task<T>) -> T {
        use std::future::Future as _;
        let mut task = std::pin::pin!(task);
        match task
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        {
            std::task::Poll::Ready(output) => output,
            std::task::Poll::Pending => {
                panic!("task not finished; call cx.run_until_parked() first")
            }
        }
    }

    /// gpui-kit 0.13: `open_window` returns a Task and wraps the builder result
    /// in `base::Root` itself — return `OneAsrApp`, not another Root.
    fn open_app_window(
        cx: &mut TestAppContext,
        app: &gpui_kit::Entity<OneAsrApp>,
        options: gpui_kit::WindowOptions,
    ) -> gpui_kit::AnyWindowHandle {
        let app = app.clone();
        let opening =
            cx.update(move |cx| gpui_kit::open_window(options, cx, move |_window, _cx| app));
        cx.run_until_parked();
        ready(opening).expect("open test window").0
    }

    fn open_sized_window(
        cx: &mut TestAppContext,
        app: &gpui_kit::Entity<OneAsrApp>,
        width: f32,
        height: f32,
    ) -> gpui_kit::AnyWindowHandle {
        open_app_window(
            cx,
            app,
            gpui_kit::WindowOptions {
                window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds {
                    origin: Default::default(),
                    size: gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
        )
    }

    fn clear_rows(cx: &mut TestAppContext, app: &gpui_kit::Entity<OneAsrApp>) {
        cx.update(|cx| {
            app.update(cx, |app, _| {
                app.clear_queue_for_test();
            });
        });
    }

    fn pin_row_controls_settings(cx: &mut TestAppContext, app: &gpui_kit::Entity<OneAsrApp>) {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.update_settings(cx, |s| {
                    s.language = "zh".to_owned();
                    s.subtitle_length_preset = "standard".to_owned();
                    s.select_asr_model(oneasr_core::ModelId::Qwen3Asr06B);
                });
            });
        });
    }

    fn click_menu_label(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App, label: &str) {
        use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
        use gpui_kit::{MouseButton, point, px};
        let bounds = window.within("popup-menu").find_by_label(label).bounds();
        let at = point(bounds.origin.x + px(8.0), bounds.origin.y + px(8.0));
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    }

    fn right_click_at(
        window: &mut gpui_kit::Window,
        id: impl Into<gpui_kit::ElementId>,
        offset: gpui_kit::Point<gpui_kit::Pixels>,
        cx: &mut gpui_kit::App,
    ) {
        use gpui_kit::MouseButton;
        use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
        let bounds = window.within("oneasr-root").find(id).bounds();
        let at = bounds.origin + offset;
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Right, cx);
        window.pointer_up(at, MouseButton::Right, cx);
    }

    #[gpui_kit::test]
    fn status_bar_engine_popover_opens_upward_from_the_bar(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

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
            // 面板放宽到容纳「名称＋状态徽章＋时间轴档位」三段（324），
            // 上限 340 是护栏不是目标：再宽就是浪费状态栏上方空间。
            let panel_w = f32::from(panel.size.width);
            assert!(
                panel_w > 100.0 && panel_w <= 340.0,
                "浮层应包住内容而不是写死宽（panel_w={panel_w}）"
            );
        })
        .expect("量状态栏浮层");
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
    fn settings_dirty_tracks_edit_and_save_updates_snapshot(cx: &mut TestAppContext) {
        let app = fresh_app(cx);

        let dirty = cx.update(|cx| app.read(cx).settings_dirty());
        assert!(!dirty, "新启动不该有未保存改动");

        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.update_settings(cx, |s| s.sound = !s.sound);
            });
        });
        let dirty = cx.update(|cx| app.read(cx).settings_dirty());
        assert!(dirty, "改过设置后必须标记未保存");

        let sound_before = cx.update(|cx| app.read(cx).settings().sound);
        cx.update(|cx| {
            app.update(cx, |app, cx| app.settings_save(cx));
        });
        cx.update(|cx| {
            let app = app.read(cx);
            assert!(!app.settings_dirty(), "保存后不该还是脏的");
            assert_eq!(
                app.settings_snapshot().sound,
                sound_before,
                "保存后快照必须等于当前值，否则放弃会跳回旧状态"
            );
        });
    }

    #[gpui_kit::test]
    fn hotword_edits_go_dirty_then_save_clears_them(cx: &mut TestAppContext) {
        let app = fresh_app(cx);

        cx.update(|cx| {
            app.update(cx, |app, cx| app.add_hotword_group(cx));
        });
        cx.update(|cx| {
            let app = app.read(cx);
            assert!(app.hotword_dirty(), "新建词组后必须标记未保存");
            assert!(app.hotword_current().is_some(), "新建后应选中该组");
        });

        cx.update(|cx| {
            app.update(cx, |app, cx| app.save_hotwords(cx));
        });
        cx.update(|cx| {
            let app = app.read(cx);
            assert!(!app.hotword_dirty(), "保存后不该还脏");
        });
    }

    #[gpui_kit::test]
    fn queue_rows_can_be_removed_and_undone(cx: &mut TestAppContext) {
        let app = fresh_app(cx);
        let dir = pin_data_root();

        let media = dir.join("sample.wav");
        std::fs::write(&media, b"stub").ok();
        clear_rows(cx, &app);

        cx.update(|cx| {
            app.update(cx, |app, cx| app.add_paths(vec![media.clone()], cx));
        });
        let id = cx.update(|cx| {
            let app = app.read(cx);
            assert_eq!(app.tasks().len(), 1, "拖入一个文件应产生一行");
            app.tasks()[0].id.clone()
        });

        cx.update(|cx| {
            app.update(cx, |app, cx| app.remove_task(&id, cx));
        });
        assert_eq!(
            cx.update(|cx| app.read(cx).tasks().len()),
            0,
            "删除后应为空"
        );

        cx.update(|cx| {
            app.update(cx, |app, cx| app.undo_last(cx));
        });
        let restored = cx.update(|cx| app.read(cx).tasks().len());
        assert_eq!(restored, 1, "撤销应恢复被删的那一行");
    }

    fn create_stub_ready_model_dir(root: &std::path::Path, id: oneasr_core::ModelId) -> PathBuf {
        oneasr_core::model::testing::install_catalog_dir(id, root)
    }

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
    fn the_app_reads_its_settings_from_its_own_scope(cx: &mut TestAppContext) {
        let scope = pin_data_root();
        // 作用域里写着「选中 Fluid」：App 必须读到它，证明设置确实来自本用例的
        // 目录，而不是进程级的那一份。作用域没生效时，这里读到的会是默认值。
        std::fs::write(
            scope.join("settings.json"),
            br#"{"asr_model":"fluid-speech-pro"}"#,
        )
        .unwrap();
        let app = fresh_app(cx);
        assert_eq!(
            cx.update(|cx| app.read(cx).settings().selected_asr_id()),
            oneasr_core::ModelId::FluidSpeechPro,
            "App 的设置必须来自本用例的作用域目录"
        );
    }

    #[gpui_kit::test]
    fn queue_wide_layout_pairs_list_with_selected_task_details(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let dir = pin_data_root();
        let media = dir.join("wide-queue.wav");
        std::fs::write(&media, b"stub").ok();
        clear_rows(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                app.add_paths(vec![media], cx);
            });
        });
        let id = cx.update(|cx| {
            let app = app.read(cx);
            app.tasks()[0].id.clone()
        });
        cx.update(|cx| app.update(cx, |app, cx| app.select(&id, cx)));
        let handle = open_sized_window(cx, &app, 1600.0, 900.0);

        cx.update_window(handle, |_, window, cx| {
            window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
            window.render_frame(cx);
            let list = window.find("queue-list-wrap").bounds();
            let detail = window.find("queue-detail").bounds();
            assert!(f32::from(list.size.width) >= 520.0);
            assert!(f32::from(detail.size.width) >= 360.0);
            assert!(detail.origin.x > list.origin.x + list.size.width);
        })
        .expect("render wide queue detail");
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
    fn queue_narrow_layout_opens_a_detail_strip_for_the_selected_row(cx: &mut TestAppContext) {
        use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
        use gpui_kit::{MouseButton, point, px};

        let app = fresh_app(cx);
        let dir = pin_data_root();
        let media = dir.join("narrow-detail.wav");
        std::fs::write(&media, b"stub").ok();
        clear_rows(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                app.add_paths(vec![media], cx);
            });
        });
        let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
        let handle = open_sized_window(cx, &app, 1000.0, 700.0);

        cx.update_window(handle, |_, window, cx| {
            window.resize(gpui_kit::size(px(1000.0), px(700.0)));
            window.render_frame(cx);
            assert!(
                window.try_find("queue-detail-strip").is_none(),
                "没选中行时底部不该留一条空详情带"
            );
        })
        .expect("render narrow queue before selecting");

        cx.update(|cx| app.update(cx, |app, cx| app.select(&id, cx)));

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let strip = window.find("queue-detail-strip").bounds();
            assert!(
                f32::from(strip.size.height) > 0.0,
                "选中行后底部详情带必须出现：{strip:?}"
            );
            assert!(
                f32::from(strip.size.height) <= 210.5,
                "紧凑底部详情带不得超过 210 px：{strip:?}"
            );
            let bottom = f32::from(strip.origin.y) + f32::from(strip.size.height);
            assert!(
                bottom <= 700.0 + 0.5,
                "详情带越出窗口：bottom={bottom} strip={strip:?}"
            );
            assert!(
                window.try_find("queue-detail-strip-body").is_some(),
                "详情带里要有真内容（复用右栏那份）"
            );

            let close = window.find("queue-detail-close").bounds();
            let at = point(
                close.origin.x + close.size.width / 2.0,
                close.origin.y + close.size.height / 2.0,
            );
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
            window.render_frame(cx);
            assert!(
                window.try_find("queue-detail-strip").is_none(),
                "点击关闭按钮后底部详情带必须收起"
            );
        })
        .expect("render narrow queue after selecting and closing");
        assert!(
            cx.update(|cx| app.read(cx).selected_id().is_none()),
            "点击关闭按钮后选中态必须清空"
        );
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
                app.update_settings(cx, |s| {
                    s.ui_language = "zh".to_owned();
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
            app.update(cx, |app, cx| {
                app.update_settings(cx, |s| s.ui_language = "en".to_owned())
            });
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
    fn history_search_filters_and_blank_query_is_not_active(cx: &mut TestAppContext) {
        let app = fresh_app(cx);
        let history = cx.update(|cx| app.read(cx).history_view().clone());

        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.set_history_query_for_test("", cx);
            });
            let view = history.read(cx);
            assert!(!view.state().search_active(), "空查询不该算搜索中");
            let all = view.state().filtered().len();
            assert_eq!(all, view.state().entries().len(), "空查询应返回全部条目");

            app.update(cx, |app, cx| {
                app.set_history_query_for_test("zzz-no-such-entry-zzz", cx);
            });
            let view = history.read(cx);
            assert!(view.state().search_active(), "有查询时必须算搜索中");
            assert!(view.state().filtered().is_empty(), "无匹配时应过滤为空");

            app.update(cx, |app, cx| {
                app.set_history_query_for_test("", cx);
            });
            let view = history.read(cx);
            assert!(!view.state().search_active());
            assert_eq!(view.state().filtered().len(), all);
        });
    }

    #[gpui_kit::test]
    fn history_view_renders_and_routes_events_without_reentrancy(cx: &mut TestAppContext) {
        let app = fresh_app(cx);
        let history = cx.update(|cx| app.read(cx).history_view().clone());
        let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

        let entry = crate::history::HistoryEntry {
            id: "phase3-sample".into(),
            created_at: "2026-11-25 12:00:00".into(),
            day: "2026-11-25".into(),
            name: "测试访谈".into(),
            stem: "测试访谈".into(),
            source: PathBuf::from("phase3-sample.wav"),
            language: "zh".into(),
            media_sec: 12.0,
            process_sec: 2.0,
            formats: ["srt".to_owned()].into_iter().collect(),
            dir: pin_data_root().join("history").join("phase3-sample"),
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
        };

        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.screen = crate::ui::Screen::History;
                app.ensure_history_search(window, cx);
                cx.notify();
            });
            history.update(cx, |view, cx| {
                view.push_entry(entry, cx);
                view.on_toggle_row_checked("phase3-sample", true, cx);
            });
            app.update(cx, |app, cx| {
                app.begin_history_export(cx);
            });
        })
        .expect("render and open export");
        cx.run_until_parked();

        cx.update(|cx| {
            assert!(
                history.read(cx).state().export().is_some(),
                "勾选含 srt 的条目后应打开导出弹层"
            );
            assert!(
                history.read(cx).state().checked().contains("phase3-sample"),
                "行勾选回调应更新选中集合"
            );
        });

        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.set_history_query_for_test("访谈", cx);
                app.dismiss_overlays(window, cx);
            });
            history.update(cx, |view, cx| {
                view.on_clear_search(window, cx);
                view.on_go_queue(cx);
            });
        })
        .expect("dismiss and emit child events");
        cx.run_until_parked();

        cx.update(|cx| {
            let app_ref = app.read(cx);
            let hist_ref = history.read(cx);
            assert!(hist_ref.state().export().is_none(), "Esc 应关闭导出弹层");
            assert!(
                !hist_ref.state().search_active(),
                "清空搜索后应恢复非搜索态"
            );
            assert_eq!(
                app_ref.screen,
                crate::ui::Screen::Queue,
                "HistoryEvent::GoToQueue 应切回队列页"
            );
        });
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
    fn settings_segmented_controls_slide(cx: &mut TestAppContext) {
        use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
        use gpui_kit::{MouseButton, point, px};

        fn click_cell(
            handle: gpui_kit::AnyWindowHandle,
            cx: &mut TestAppContext,
            id: &'static str,
        ) {
            cx.update_window(handle, move |_, window, cx| {
                let bounds = window.find(id).bounds();
                let at = point(bounds.origin.x + px(8.0), bounds.origin.y + px(8.0));
                window.pointer_move(at, None, cx);
                window.pointer_down(at, MouseButton::Left, cx);
                window.pointer_up(at, MouseButton::Left, cx);
            })
            .expect("click a segmented cell");
        }

        fn thumb_offset(
            window: &mut gpui_kit::Window,
            cell: &'static str,
            thumb: &'static str,
        ) -> (f32, f32) {
            let cell = window.find(cell).bounds();
            let thumb = window.find(thumb).bounds();
            (
                f32::from(thumb.origin.x) - f32::from(cell.origin.x),
                f32::from(thumb.size.width) - f32::from(cell.size.width),
            )
        }

        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Settings;
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 1280.0, 720.0);
        let executor = cx.executor();

        let settled = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.render_frame(cx);
                thumb_offset(window, "backend-0", "seg-thumb-backend")
            })
            .expect("render settings");
        assert!(
            settled.0.abs() <= 0.5 && settled.1.abs() <= 0.5,
            "静止时选中块必须正好盖住选中的那一格，偏差 {settled:?}"
        );

        click_cell(handle, cx, "backend-2");
        executor.advance_clock(std::time::Duration::from_millis(60));
        let mid = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let first = f32::from(window.find("backend-0").bounds().origin.x);
                let second = f32::from(window.find("backend-1").bounds().origin.x);
                let thumb = f32::from(window.find("seg-thumb-backend").bounds().origin.x);
                (first, second, thumb)
            })
            .expect("render mid-slide");
        let progress = (mid.2 - mid.0) / (mid.1 - mid.0);
        assert!(
            progress > 0.8 && progress < 1.25,
            "60ms 处应在去往第三格的半路（约中点一格），实际 {progress:.3}，位置 {mid:?}"
        );

        executor.advance_clock(std::time::Duration::from_secs(1));
        let moved = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                thumb_offset(window, "backend-2", "seg-thumb-backend")
            })
            .expect("render after the slide");
        assert!(
            moved.0.abs() <= 0.5 && moved.1.abs() <= 0.5,
            "补间结束后选中块必须移到「CPU」格上，偏差 {moved:?}"
        );

        let has_motion_control = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("motion-0").is_some()
            })
            .expect("render settings");
        assert!(!has_motion_control, "动态效果设置项已删除，不应再出现");
    }

    #[gpui_kit::test]
    fn models_selection_frame_slides_to_the_clicked_card(cx: &mut TestAppContext) {
        use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
        use gpui_kit::{MouseButton, point, px};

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
            let bounds = window
                .find("models-card-cohere-transcribe-2.0-nano")
                .bounds();
            let at = point(bounds.origin.x + px(8.0), bounds.origin.y + px(8.0));
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        })
        .expect("click nano card");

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
    fn settings_vad_refine_switch_writes_the_setting(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Settings;
                cx.notify();
            });
        });
        // 引擎区在设置页第二块，窗口矮了会被滚动区裁掉、元素不挂载。
        let handle = open_sized_window(cx, &app, 1280.0, 1600.0);

        let label = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.find("sw-vad-refine").label().map(str::to_owned)
            })
            .expect("render settings");
        assert!(
            label.as_deref().is_some_and(|l| l.contains("VAD")),
            "推理引擎区要有 VAD 精修开关，读屏标签带上名字：{label:?}"
        );

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("sw-vad-refine", cx);
        })
        .expect("click vad refine switch");
        cx.update(|cx| {
            assert!(app.read(cx).settings().vad_refine, "点开关必须把精修打开");
        });

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("sw-vad-refine", cx);
        })
        .expect("click again");
        cx.update(|cx| {
            assert!(!app.read(cx).settings().vad_refine, "再点一次必须关掉");
            assert!(app.read(cx).settings_dirty(), "改了设置要标记未保存");
        });
    }

    #[gpui_kit::test]
    fn settings_compact_layout_stacks_single_column(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Settings;
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 880.0, 560.0);

        cx.update_window(handle, |_, window, cx| {
            window.resize(gpui_kit::size(gpui_kit::px(880.0), gpui_kit::px(560.0)));
            window.render_frame(cx);
            assert!(window.try_find("settings-scroll").is_some());
            assert!(window.try_find("settings-save").is_some());
            assert!(window.try_find("theme-pick-celadon").is_some());
        })
        .expect("render compact settings");
    }

    #[gpui_kit::test]
    fn settings_cards_keep_every_row_inside_the_border(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Settings;
                cx.notify();
            });
        });

        for (width, height) in [(1920.0, 1080.0), (1180.0, 760.0), (880.0, 560.0)] {
            let handle = open_sized_window(cx, &app, width, height);
            cx.update_window(handle, |_, window, cx| {
                window.resize(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)));
                window.render_frame(cx);
                assert_settings_cards_inside_the_border(window);
            })
            .expect("render settings");
        }
    }

    fn assert_settings_cards_inside_the_border(window: &mut gpui_kit::Window) {
        use gpui_kit::test::TestWindowExt as _;

        let right_of = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| {
            f32::from(bounds.origin.x) + f32::from(bounds.size.width)
        };
        let scroll = window.find("settings-scroll").bounds();
        for id in [
            "settings-block-general",
            "settings-block-engine",
            "settings-block-output",
            "settings-block-system",
        ] {
            let card = window.find(id).bounds();
            assert!(
                f32::from(card.origin.x) >= f32::from(scroll.origin.x) - 0.5
                    && right_of(card) <= right_of(scroll) + 0.5,
                "{id} 自己越过了滚动区边界：{card:?} / {scroll:?}"
            );
            assert!(
                f32::from(card.size.width) <= 880.5,
                "{id} 单栏宽度 {} 超过 880 px",
                card.size.width
            );
            let card_left = f32::from(card.origin.x);
            let card_right = right_of(card);
            for element in window.within(id).elements() {
                let bounds = element.bounds();
                assert!(
                    f32::from(bounds.origin.x) >= card_left - 0.5
                        && right_of(bounds) <= card_right + 0.5,
                    "{id} 里的控件越过卡片边界：{:?} at {bounds:?}",
                    element.path()
                );
            }
        }

        let feedback = window.find("settings-feedback").bounds();
        assert!(
            f32::from(feedback.size.width) <= 260.0,
            "「打开 issue 页」必须贴合文案，不能拉伸成整列：{feedback:?}"
        );

        let github = window.find("update-github");
        assert_eq!(
            github.label(),
            Some(crate::i18n::t(crate::i18n::L::S_REPO_PAGE)),
            "GitHub 图标按钮要有可达名称说明去向"
        );
        assert!(
            f32::from(github.bounds().size.width) <= 40.0,
            "GitHub 图标按钮只能是图标宽：{:?}",
            github.bounds()
        );

        let reset = window.find("settings-reset").bounds();
        let gap = f32::from(reset.origin.y)
            - (f32::from(feedback.origin.y) + f32::from(feedback.size.height));
        assert!(
            gap <= 30.0,
            "反馈行下面多了内容（说明文字又回来了？）：与下一行相距 {gap} px"
        );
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
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("setup-lang").label().map(str::to_owned),
                Some(crate::i18n::queue_language(
                    &crate::i18n::source_language_label("yue", oneasr_core::i18n::ui_lang())
                )),
                "选了「更多」里的语言后，第 6 格要显示那个语言"
            );
        })
        .expect("render setup language step with a picked language");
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

    /// 评分明细浮层必须贴着光标显示，不能落在卡片中间。
    ///
    /// 之前用 HoverCard：它贴着触发元素（横跨整张卡的刻度行）的盒子摆，
    /// 于是浮层落在卡片正中，离鼠标指着的那根刻度很远——看着像别的控件的提示。
    #[gpui_kit::test]
    fn the_score_tip_shows_up_at_the_cursor(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        use gpui_kit::{point, px};

        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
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
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(600));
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
            gap_x <= 60.0 && gap_y <= 60.0,
            "浮层必须贴着光标显示：cursor={cursor:?} tip={tip:?}"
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

    /// 设置页：一键到说明书 + 一组取舍的逐项说明。
    #[gpui_kit::test]
    fn the_settings_page_links_its_sections_and_explains_every_choice(cx: &mut TestAppContext) {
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

        // 每个分区都要有分区说明和「看说明」入口。
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for part in crate::ui::manual::ManualSection::SETTINGS {
                window.find(format!("settings-block-{}", part.id()));
                window.find(format!("settings-manual-{}", part.id()));
            }
            // 一组取舍：每个选项都自带一句说明（读屏也念得到）。
            for id in ["ui-lang", "backend", "preset"] {
                for ix in 0..3 {
                    let hint = window
                        .find(format!("{id}-{ix}"))
                        .description()
                        .map(str::to_owned);
                    assert!(
                        hint.is_some_and(|text| !text.trim().is_empty()),
                        "{id}-{ix} 必须带一句说明"
                    );
                }
            }
        })
        .expect("渲染设置页");

        // 点「看说明」→ 说明书里同名的那一节。
        cx.update_window(handle, |_, window, cx| {
            window.click("settings-manual-output", cx);
        })
        .expect("点击看说明");
        assert_eq!(
            cx.update(|cx| app.read(cx).manual_section),
            crate::ui::manual::ManualSection::Output,
            "必须落在同名的那一节"
        );
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.find("manual-block-output");
        })
        .expect("说明书渲染");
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
                let gap = f32::from(body.origin.y)
                    - (f32::from(head.origin.y) + f32::from(head.size.height));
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
            let gap = f32::from(table.origin.y)
                - (f32::from(head.origin.y) + f32::from(head.size.height));
            assert!(
                gap <= 20.0,
                "说明书的分区名下面又挂了一句解释（间距 {gap} 像素）"
            );
        })
        .expect("渲染说明书");
    }

    /// 说明书按分区列参数：点分区切换到对应的那一节。
    #[gpui_kit::test]
    fn the_manual_lists_settings_by_partition(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.open_manual(crate::ui::manual::ManualTab::Settings, cx);
            });
        });

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            // 分区切换器：参数按分区列，一次只讲一个分区。
            window.find("manual-sections-0");
            window.find("manual-block-general");
        })
        .expect("渲染说明书");

        cx.update_window(handle, |_, window, cx| {
            window.click("manual-sections-2", cx);
        })
        .expect("切换分区");

        assert_eq!(
            cx.update(|cx| app.read(cx).manual_section),
            crate::ui::manual::ManualSection::Output
        );
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.find("manual-block-output");
        })
        .expect("渲染输出分区");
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
    fn models_fluid_switches_sit_above_footer_and_clicking_card_activates_even_if_absent(
        cx: &mut TestAppContext,
    ) {
        use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
        use gpui_kit::{MouseButton, point, px};
        use oneasr_core::ModelId;

        let app = fresh_app(cx);
        let handle = open_app_window(cx, &app, gpui_kit::WindowOptions::default());

        assert!(
            !cx.update(|cx| app.read(cx).model_ready(ModelId::FluidSpeechPro)),
            "本用例专门验证未下载状态的卡片同样可直接点击设为默认"
        );
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.open_models(cx);
                app.set_default_model(ModelId::Qwen3Asr06B, cx);
            });
        });

        let (no_star, has_more, no_direct_pick) = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let bounds = window.find("models-card-fluid-speech-pro").bounds();
                let at = point(bounds.origin.x + px(16.0), bounds.origin.y + px(16.0));
                window.pointer_move(at, None, cx);
                window.pointer_down(at, MouseButton::Left, cx);
                window.pointer_up(at, MouseButton::Left, cx);
                window.render_frame(cx);
                (
                    window.try_find("models-default-fluid-speech-pro").is_none(),
                    window.try_find("models-more-fluid-speech-pro").is_some(),
                    window.try_find("models-pick-fluid-speech-pro").is_none(),
                )
            })
            .expect("click fluid card");

        assert!(no_star, "模型卡已去掉收藏/星标按钮");
        assert!(
            has_more,
            "目录类次级命令（打开 / 选择 / 恢复默认）应由卡片尾部的「…」承载"
        );
        assert!(
            no_direct_pick,
            "选择目录不再是常驻图标：四个图标并排时卡片尾部像一排工具栏"
        );
        assert_eq!(
            cx.update(|cx| app.read(cx).settings().selected_asr_id()),
            ModelId::FluidSpeechPro,
            "未下载的模型卡直接点击也必须能设为默认"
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
        let expected = cx.update(|cx| app.read(cx).queue_summary());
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
        use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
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
    fn a_blocked_action_replaces_the_dirty_line_instead_of_standing_next_to_it(
        cx: &mut TestAppContext,
    ) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                // 改了设置没保存，又去动模型选项——两件事说的是同一件事。
                app.update_settings(cx, |s| s.sound = !s.sound);
                let fx = app
                    .settings
                    .set_default_model(oneasr_core::ModelId::FluidSpeechPro);
                app.apply_effects(fx, cx);
            });
        });
        let handle = open_sized_window(cx, &app, 1360.0, 760.0);

        let texts = cx
            .update_window(handle, |_, window, cx| {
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
                    .collect::<Vec<_>>()
            })
            .expect("read status bar labels");

        let save_first = crate::i18n::t(crate::i18n::L::SAVE_FIRST);
        assert!(
            texts.iter().any(|text| text.contains(save_first)),
            "被未保存挡住时，右下角必须说清要先保存：{texts:?}"
        );
        let dirty_hint = crate::i18n::dirty_settings_in(cx.update(|cx| app.read(cx).ui_lang()));
        assert!(
            !texts.iter().any(|text| text.contains(dirty_hint.as_str())),
            "同一件事只能出现一处，不能再并排出现底栏那条：{texts:?}"
        );
        assert!(
            cx.update_window(handle, |_, window, _| window
                .try_find("status-unsaved")
                .is_some())
                .expect("read status bar"),
            "这条提示也必须长成那颗可点的胶囊，而不是一条光秃秃的文字"
        );
    }

    #[gpui_kit::test]
    fn the_quit_request_takes_the_window_down_before_the_process_exits(cx: &mut TestAppContext) {
        // 退出时如果窗口还活着，原生窗口的销毁会拖到进程退出那一刻：弹层宿主挂在线程
        // 局部量上，它在析构里销毁弹层又要回调进自己，进程直接 abort（0xc0000409）。
        // 所以退出请求必须先把窗口摘掉，进程退出再由「最后一个窗口关闭」带走。
        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, _| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
            });
        });
        let handle = open_sized_window(cx, &app, 1360.0, 760.0);

        cx.update(|cx| {
            app.update(cx, |_, cx| {
                crate::app::request_quit(Some(handle), cx);
            });
        });

        let mut still_open = false;
        cx.update(|cx| {
            let _ = handle.update(cx, |_root, _window, _| still_open = true);
        });
        assert!(
            !still_open,
            "退出请求必须先把窗口摘掉：窗口还活着的话，原生窗口的销毁就拖到进程退出那一刻，\
             弹层宿主在析构里回调进自己，进程直接 abort（0xc0000409）"
        );
    }

    #[gpui_kit::test]
    fn discarding_the_unsaved_changes_closes_the_window_instead_of_just_quitting(
        cx: &mut TestAppContext,
    ) {
        use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
        use gpui_kit::{MouseButton, point, px};

        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                // 改了点没保存：退出前会先问「放弃并退出」。
                app.update_settings(cx, |s| s.sound = !s.sound);
            });
        });
        let handle = open_sized_window(cx, &app, 1360.0, 760.0);

        // 模拟右上角 X：先弹确认框。
        cx.update(|cx| {
            let confirm = app
                .read_with(cx, |app, _| app.close_guard())
                .expect("有未保存的改动时，退出前必须先问");
            let weak = app.downgrade();
            let _ = cx.update_window(handle, |_, window, cx| {
                crate::app::open_confirm_dialog(window, cx, weak, confirm);
            });
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
        })
        .expect("render the quit dialog");

        // 点「放弃并退出」。
        cx.update_window(handle, |_, window, cx| {
            let bounds = window.find("confirm-discard").bounds();
            let at = point(bounds.origin.x + px(8.0), bounds.origin.y + px(8.0));
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        })
        .expect("click discard and quit");

        let mut still_open = false;
        cx.update(|cx| {
            let _ = handle.update(cx, |_root, _window, _| still_open = true);
        });
        assert!(
            !still_open,
            "「放弃并退出」必须先把窗口关掉：窗口还活着的话，原生窗口的销毁会拖到进程退出那一刻"
        );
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
            crate::ui::Screen::Guide,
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
            assert!(
                (f32::from(card.origin.x) - f32::from(title.origin.x)).abs() <= 1.0,
                "Queue 列表卡片左缘应与标题对齐：card={card:?} title={title:?}"
            );
        })
        .expect("measure queue list spine");
    }

    #[gpui_kit::test]
    fn queue_header_aligns_with_body_at_extra_wide(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let dir = pin_data_root();
        let media = dir.join("queue-wide.wav");
        std::fs::write(&media, b"stub").ok();
        clear_rows(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                app.add_paths(vec![media], cx);
            });
        });
        // 全屏（1920）下标题行不能被 1440 限宽居中夹在中间：队列正文是全宽的，
        // 标题左缘与卡片左缘、开始按钮右缘与正文右缘都必须对齐。
        let handle = open_sized_window(cx, &app, 1920.0, 1080.0);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let title = window.find("page-title").bounds();
            let card = window.find("queue-list-card").bounds();
            assert!(
                (f32::from(card.origin.x) - f32::from(title.origin.x)).abs() <= 1.0,
                "全屏下标题应贴着正文左缘：card x={} title x={}",
                card.origin.x,
                title.origin.x
            );
            let start = window.find("start-all").bounds();
            let start_right = f32::from(start.origin.x) + f32::from(start.size.width);
            // 右缘对齐正文行右缘：窗口宽减去宽屏 gutter（S6=24）。
            let expected_right = f32::from(window.viewport_size().width) - 24.0;
            assert!(
                (start_right - expected_right).abs() <= 1.0,
                "全屏下开始按钮应贴着正文右缘：start_right={start_right} expected={expected_right}"
            );
        })
        .expect("measure queue header at extra wide");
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

        let wide_title = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let title = window.find("page-title").bounds();
                let section = window.find("queue-empty-title").bounds();
                assert_eq!(
                    title.size.height, section.size.height,
                    "页面标题必须与章节标题同级（fs::SECTION），不能是大标题 fs::PAGE"
                );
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
            assert!(
                compact_title.size.height < wide_title.size.height,
                "紧凑标题应缩到卡片标题级：compact={compact_title:?}, wide={wide_title:?}"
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
                    app.update_settings(cx, |s| s.ui_language = ui_lang.to_owned());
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

    #[gpui_kit::test]
    fn queue_row_keeps_only_primary_controls_and_one_more_menu(cx: &mut TestAppContext) {
        use crate::i18n::{L, t};
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let dir = pin_data_root();
        let media = dir.join("row-controls.wav");
        std::fs::write(&media, b"stub").ok();
        clear_rows(cx, &app);
        pin_row_controls_settings(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                app.add_paths(vec![media], cx);
            });
        });
        let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.queue.find_task_mut(&id).expect("row").language = "zh".to_owned();
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 1600.0, 900.0);

        cx.update_window(handle, |_, window, cx| {
            window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
            window.render_frame(cx);

            assert_eq!(
                window.find_all(format!("run-row-{id}")).len(),
                1,
                "开始/停止要常驻"
            );
            assert_eq!(window.find_all(format!("lang-{id}")).len(), 1, "语言要常驻");
            let more = window.find(format!("more-{id}"));
            assert_eq!(more.label(), Some(t(L::TASK_MORE)), "「…」必须有可读的名字");

            window.right_click(format!("row-{id}"), cx);
        })
        .expect("right click the row");
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("popup-menu").is_some(), "右键应该打开菜单");
            for label in [
                t(L::TASK_START),
                t(L::QUEUE_HOTWORDS),
                t(L::SCRIPT_ATTACH),
                t(L::TASK_OPEN_DIR),
                t(L::TASK_REMOVE),
            ] {
                assert!(
                    window
                        .within("popup-menu")
                        .try_find_by_label(label)
                        .is_some(),
                    "右键菜单里缺少 {label}"
                );
            }
            window.within("popup-menu").press("escape", cx);
        })
        .expect("inspect the context menu");
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("popup-menu").is_none(),
                "Esc 要能关掉右键菜单"
            );

            window.click(format!("more-{id}"), cx);
        })
        .expect("open the more menu");
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for label in [
                t(L::QUEUE_HOTWORDS),
                t(L::SCRIPT_ATTACH),
                t(L::TASK_OPEN_DIR),
                t(L::TASK_REMOVE),
            ] {
                assert!(
                    window
                        .within("popup-menu")
                        .try_find_by_label(label)
                        .is_some(),
                    "「…」菜单里缺少 {label}"
                );
            }
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(t(L::TASK_START))
                    .is_none(),
                "「…」菜单不该重复已常驻的开始按钮"
            );
            window.within("popup-menu").press("escape", cx);
        })
        .expect("inspect the more menu");
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let row = window.within(format!("row-{id}"));
            for gone in [
                format!("hw-{id}"),
                format!("tr-{id}"),
                format!("open-{id}"),
                format!("remove-{id}"),
            ] {
                assert!(
                    row.try_find(gone.clone()).is_none(),
                    "{gone} 不该再常驻在行上"
                );
            }
        })
        .expect("check the row controls");
    }

    #[gpui_kit::test]
    fn failed_row_shows_the_full_error_with_copy_and_retry(cx: &mut TestAppContext) {
        use crate::app::task::TaskStatus;
        use crate::i18n::{L, t};
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let dir = pin_data_root();
        let media = dir.join("failed-row.wav");
        std::fs::write(&media, b"stub").ok();
        clear_rows(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                app.add_paths(vec![media], cx);
            });
        });
        let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
        let message = "解码失败：ffmpeg 退出码 1（D:/tmp/broken.wav）".to_owned();
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                let task = app.queue.find_task_mut(&id).expect("row");
                task.status = TaskStatus::Error;
                task.error = Some(message.clone());
                app.select(&id, cx);
            });
        });
        let handle = open_sized_window(cx, &app, 1600.0, 900.0);

        let read = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, cx| {
                window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
                window.render_frame(cx);
                (
                    window
                        .try_find(format!("err-text-{id}"))
                        .and_then(|snapshot| snapshot.label().map(str::to_owned)),
                    window.try_find(format!("err-copy-{id}")).is_some(),
                    window.try_find(format!("err-retry-{id}")).is_some(),
                )
            })
            .expect("render detail panel")
        };

        let (text, copy, retry) = read(cx);
        assert_eq!(text.as_deref(), Some(message.as_str()), "原文要完整展示");
        assert!(copy, "失败块要有复制按钮");
        assert!(retry, "失败块要有重试按钮");
        cx.update_window(handle, |_, window, _| {
            assert_eq!(
                window.find(format!("err-retry-{id}")).label(),
                Some(t(L::QUEUE_ERROR_RETRY)),
                "失败（非中断）的行的动作叫「重试」，不是「开始」"
            );
            assert_eq!(
                window
                    .within(format!("row-{id}"))
                    .find(format!("run-row-{id}"))
                    .label(),
                Some(t(L::QUEUE_ERROR_RETRY)),
                "行上的按钮与详情面板必须同一个动词"
            );
        })
        .expect("read the retry verbs");

        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.queue.find_task_mut(&id).expect("row").interrupted = true;
                cx.notify();
            });
        });
        let (text, copy, retry) = read(cx);
        assert_eq!(text, None, "中断的任务不该显示错误块");
        assert!(!copy && !retry);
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
    fn right_clicking_a_row_selects_it_before_the_menu_opens(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let dir = pin_data_root();
        let first = dir.join("right-click-a.wav");
        let second = dir.join("right-click-b.wav");
        std::fs::write(&first, b"stub").ok();
        std::fs::write(&second, b"stub").ok();
        clear_rows(cx, &app);
        pin_row_controls_settings(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                app.add_paths(vec![first, second], cx);
            });
        });
        let ids: Vec<String> = cx.update(|cx| {
            app.read(cx)
                .tasks()
                .iter()
                .map(|task| task.id.clone())
                .collect()
        });
        assert_eq!(ids.len(), 2, "两行才看得出「点哪行选哪行」");
        cx.update(|cx| app.update(cx, |app, cx| app.select(&ids[0], cx)));

        let handle = open_sized_window(cx, &app, 1600.0, 900.0);
        cx.update_window(handle, |_, window, cx| {
            window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
            window.render_frame(cx);
        })
        .expect("render the queue");

        cx.update_window(handle, |_, window, cx| {
            window.right_click(format!("row-{}", ids[1]), cx);
        })
        .expect("right click the second row");
        cx.run_until_parked();

        cx.update(|cx| {
            assert_eq!(
                app.read(cx).selected_id(),
                Some(ids[1].as_str()),
                "右键必须先选中被点的那一行，再开菜单"
            );
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("popup-menu").is_some(),
                "右键仍要能打开菜单（选中不能把事件吞掉）"
            );
            window.within("popup-menu").press("escape", cx);
        })
        .expect("inspect the context menu");
    }

    #[gpui_kit::test]
    fn row_menu_carries_retry_copy_error_and_the_output_folder(cx: &mut TestAppContext) {
        use crate::app::task::TaskStatus;
        use crate::i18n::{L, t};
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let dir = pin_data_root();
        let media = dir.join("menu-items.wav");
        std::fs::write(&media, b"stub").ok();
        clear_rows(cx, &app);
        pin_row_controls_settings(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                app.add_paths(vec![media], cx);
            });
        });
        let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
        let message = "解码失败：ffmpeg 退出码 1".to_owned();
        let output = dir.join("menu-items.srt");
        std::fs::write(&output, b"1\n").ok();
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                let task = app.queue.find_task_mut(&id).expect("row");
                task.status = TaskStatus::Error;
                task.error = Some(message.clone());
                cx.notify();
            });
        });

        let handle = open_sized_window(cx, &app, 1600.0, 900.0);
        let open_menu = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, cx| {
                window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
                window.render_frame(cx);
                window.click(format!("more-{id}"), cx);
            })
            .expect("open the more menu");
            cx.run_until_parked();
        };

        open_menu(cx);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for label in [t(L::COPY_ERROR), t(L::TASK_OPEN_DIR)] {
                assert!(
                    window
                        .within("popup-menu")
                        .try_find_by_label(label)
                        .is_some(),
                    "失败行菜单里缺少 {label}"
                );
            }
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(t(L::QUEUE_ERROR_RETRY))
                    .is_none(),
                "失败行的「…」菜单不该重复已常驻的重试按钮"
            );
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(t(L::TASK_OPEN_OUTPUT_DIR))
                    .is_none(),
                "还没有输出文件，不该出现「打开输出所在文件夹」"
            );
            window.within("popup-menu").press("escape", cx);
        })
        .expect("inspect the failed row menu");
        cx.run_until_parked();

        open_menu(cx);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            click_menu_label(window, cx, t(L::COPY_ERROR));
        })
        .expect("click copy error");
        cx.run_until_parked();
        let (copied, notice) = cx.update(|cx| {
            (
                cx.read_from_clipboard().and_then(|item| item.text()),
                app.read(cx).notice.as_ref().map(|n| n.text.clone()),
            )
        });
        assert_eq!(
            copied.as_deref(),
            Some(message.as_str()),
            "菜单里的复制必须给出错误原文"
        );
        assert_eq!(
            notice.as_deref(),
            Some(t(L::ERROR_COPIED)),
            "复制之后要给一条确认"
        );

        cx.update(|cx| {
            app.update(cx, |app, cx| {
                let task = app.queue.find_task_mut(&id).expect("row");
                task.status = TaskStatus::Done;
                task.error = None;
                task.output_file = Some(output);
                cx.notify();
            });
        });
        open_menu(cx);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(t(L::TASK_OPEN_OUTPUT_DIR))
                    .is_some(),
                "已完成且有输出文件时必须能定位它"
            );
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(t(L::COPY_ERROR))
                    .is_none(),
                "已完成的行不再有「复制错误信息」"
            );
            window.within("popup-menu").press("escape", cx);
        })
        .expect("inspect the done row menu");
    }

    #[gpui_kit::test]
    fn the_row_shows_a_quiet_hotword_tag_only_when_a_group_is_bound(cx: &mut TestAppContext) {
        use crate::i18n::{L, t};
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let dir = pin_data_root();
        let media = dir.join("hotword-tag.wav");
        std::fs::write(&media, b"stub").ok();
        clear_rows(cx, &app);
        pin_row_controls_settings(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                app.add_paths(vec![media], cx);
            });
        });
        let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
        // 存储默认不再自带词组，本测试需要一个可绑定的组，先建一个。
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                if app.hotword_store().groups.is_empty() {
                    app.add_hotword_group(cx);
                }
            });
        });
        let group_id = cx.update(|cx| {
            app.read(cx)
                .hotword_store()
                .groups
                .first()
                .map(|group| group.id.clone())
                .expect("至少有一个热词组")
        });
        let group_name = cx.update(|cx| {
            app.read(cx)
                .hotword_store()
                .group(&group_id)
                .map(|group| group.name.clone())
                .expect("group exists")
        });
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.queue.find_task_mut(&id).expect("row").language = "zh".to_owned();
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 1600.0, 900.0);

        let read_tag = |cx: &mut TestAppContext, width: f32, height: f32| {
            cx.update_window(handle, |_, window, cx| {
                window.resize(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)));
                window.render_frame(cx);
                window
                    .try_find(format!("hw-tag-{id}"))
                    .and_then(|tag| tag.label().map(str::to_owned))
            })
            .expect("render the queue row")
        };

        assert_eq!(
            read_tag(cx, 1600.0, 900.0),
            None,
            "没绑热词组的行不许乱加东西"
        );

        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.queue.find_task_mut(&id).expect("row").hotword_group = Some(group_id.clone());
                cx.notify();
            });
        });
        let label = read_tag(cx, 1600.0, 900.0).expect("绑了热词组就要在行上看得到");
        assert!(
            label.starts_with(t(L::QUEUE_HOTWORDS)),
            "标记要说清自己是热词组：{label}"
        );

        read_tag(cx, 880.0, 560.0);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let row = window.find(format!("row-{id}")).bounds();
            let tag = window.find(format!("hw-tag-{id}")).bounds();
            let left = f32::from(row.origin.x);
            let right = left + f32::from(row.size.width);
            assert!(
                f32::from(tag.origin.x) >= left - 0.5
                    && f32::from(tag.origin.x) + f32::from(tag.size.width) <= right + 0.5,
                "880px 下行里的热词组标记越界：tag={tag:?} row={row:?}"
            );
        })
        .expect("measure the tag on a narrow row");

        // 当前任务面板里同样能看到、能切换热词组（不只是行上那个小标记）。
        cx.update_window(handle, |_, window, cx| {
            window.resize(gpui_kit::size(gpui_kit::px(1600.0), gpui_kit::px(900.0)));
            window.render_frame(cx);
            // 先点选行，右侧面板才进所选任务的详情（没选时是空态面板）。
            window.click(format!("row-{id}"), cx);
            window.render_frame(cx);
            window.click(format!("task-detail-hotwords-{id}"), cx);
        })
        .expect("open the detail hotword picker");
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for label in [t(L::HW_CHIP_NONE), group_name.as_str()] {
                assert!(
                    window
                        .within("popup-menu")
                        .try_find_by_label(label)
                        .is_some(),
                    "面板热词菜单里缺少 {label}"
                );
            }
            click_menu_label(window, cx, t(L::HW_CHIP_NONE));
        })
        .expect("clear the group from the detail panel");
        cx.run_until_parked();
        assert_eq!(
            read_tag(cx, 1600.0, 900.0),
            None,
            "面板切到无热词后行标记应消失"
        );

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click(format!("task-detail-hotwords-{id}"), cx);
        })
        .expect("reopen the detail hotword picker");
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            click_menu_label(window, cx, group_name.as_str());
        })
        .expect("reselect the group from the detail panel");
        cx.run_until_parked();
        assert!(
            read_tag(cx, 1600.0, 900.0).is_some(),
            "面板选回组后行标记应回来"
        );
    }

    #[gpui_kit::test]
    fn segmented_controls_use_arrows_and_a_single_tab_stop(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Settings;
                app.update_settings(cx, |s| s.backend = "auto".to_owned());
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 1280.0, 720.0);
        let executor = cx.executor();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("backend-0", cx);
        })
        .expect("click the first backend cell");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("backend-0").focused(),
                Some(true),
                "鼠标点中的那一格要拿到焦点"
            );
        })
        .expect("check focus after click");

        cx.update_window(handle, |_, window, cx| window.press("right", cx))
            .expect("press right");
        cx.update(|cx| {
            assert_eq!(
                app.read(cx).settings().backend,
                "gpu",
                "右方向键必须把选中项移到下一格"
            );
        });
        executor.advance_clock(crate::design::motion::DUR_POPOVER * 2);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("backend-1").focused(),
                Some(true),
                "焦点跟随选中"
            );
            assert_eq!(window.find("backend-0").focused(), Some(false));
            let cell = window.find("backend-1").bounds();
            let thumb = window.find("seg-thumb-backend").bounds();
            assert!(
                (f32::from(thumb.origin.x) - f32::from(cell.origin.x)).abs() <= 0.5,
                "选中块必须停在第二格上"
            );
        })
        .expect("render after the arrow key");

        cx.update_window(handle, |_, window, cx| window.press("tab", cx))
            .expect("press tab");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for id in ["backend-0", "backend-1", "backend-2"] {
                assert_ne!(
                    window.find(id).focused(),
                    Some(true),
                    "Tab 不该停在组里的 {id} 上：整组只有一个停靠点"
                );
            }
        })
        .expect("check tab stop after leaving the group");

        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.update_settings(cx, |s| s.backend = "auto".to_owned());
            });
        });
    }
    #[gpui_kit::test]
    fn queue_blank_area_menu_acts_on_the_whole_queue(cx: &mut TestAppContext) {
        use crate::i18n::{L, t};
        use crate::ui::Screen;
        use gpui_kit::test::TestWindowExt as _;
        use gpui_kit::{point, px};

        let app = fresh_app(cx);
        let dir = pin_data_root();
        let media = dir.join("blank-area.wav");
        std::fs::write(&media, b"stub").ok();
        clear_rows(cx, &app);
        pin_row_controls_settings(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = Screen::Queue;
                app.add_paths(vec![media], cx);
            });
        });
        let id = cx.update(|cx| app.read(cx).tasks()[0].id.clone());
        let handle = open_sized_window(cx, &app, 1600.0, 900.0);

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let wrap = window.find("queue-list-wrap").bounds();
            let offset = point(wrap.size.width / 2.0, wrap.size.height - px(12.0));
            right_click_at(window, "queue-list-wrap", offset, cx);
        })
        .expect("right click the blank area");
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("popup-menu").is_some(),
                "列表空白处右键要能打开菜单"
            );
            for label in [
                t(L::QUEUE_ADD_MEDIA),
                t(L::QUEUE_START_ALL),
                t(L::QUEUE_CLEAR),
            ] {
                assert!(
                    window
                        .within("popup-menu")
                        .try_find_by_label(label)
                        .is_some(),
                    "空白区菜单里缺少 {label}"
                );
            }
            assert_eq!(
                window
                    .within("popup-menu")
                    .find_by_label(t(L::QUEUE_START_ALL))
                    .disabled(),
                window.within("oneasr-root").find("start-all").disabled(),
                "空白区菜单的「全部开始」与工具栏按钮必须同一套禁用条件"
            );
            window.within("popup-menu").press("escape", cx);
        })
        .expect("inspect the blank area menu");
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("popup-menu").is_none(),
                "Esc 要能关掉空白区菜单"
            );
            window.right_click(format!("row-{id}"), cx);
        })
        .expect("right click the row");
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(t(L::SCRIPT_ATTACH))
                    .is_some(),
                "行的右键菜单必须仍然是行命令"
            );
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(t(L::QUEUE_ADD_MEDIA))
                    .is_none(),
                "行的右键不能落到空白区菜单上（最近的那一层先开）"
            );
            window.within("popup-menu").press("escape", cx);
        })
        .expect("inspect the row menu");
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
    fn history_row_menu_targets_the_row_it_was_opened_on(cx: &mut TestAppContext) {
        use crate::i18n::{L, t};
        use crate::ui::Screen;
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let history = cx.update(|cx| app.read(cx).history_view().clone());
        let dir = pin_data_root();
        let entry = |id: &str| crate::history::HistoryEntry {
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
        };
        let (first, second) = ("menu-target-a", "menu-target-b");
        cx.update(|cx| {
            history.update(cx, |view, cx| {
                view.push_entry(entry(first), cx);
                view.push_entry(entry(second), cx);
                view.on_toggle_row_checked(first, true, cx);
            });
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = Screen::History;
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 1600.0, 900.0);

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(format!("hist-row-{second}"), cx);
        })
        .expect("right click the second history row");
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("popup-menu").is_some(),
                "历史行右键应开菜单"
            );
            for label in [
                t(L::HISTORY_EXPORT_ONE),
                t(L::TASK_OPEN_OUTPUT_DIR),
                t(L::S_COPY_PATH),
                t(L::HISTORY_DELETE),
            ] {
                assert!(
                    window
                        .within("popup-menu")
                        .try_find_by_label(label)
                        .is_some(),
                    "历史行菜单里缺少 {label}"
                );
            }
            click_menu_label(window, cx, t(L::HISTORY_EXPORT_ONE));
        })
        .expect("click export this one");
        cx.run_until_parked();

        cx.update(|cx| {
            let view = history.read(cx);
            let export = view.state().export().expect("导出浮层应打开");
            assert_eq!(
                export.ids,
                vec![second.to_owned()],
                "导出必须只作用于右键那一行"
            );
            assert!(
                view.state().checked().contains(first),
                "右键不能改动勾选集合"
            );
            assert!(
                !view.state().checked().contains(second),
                "被右键的那一行也不该被勾上：菜单自带目标"
            );
        });
    }

    #[gpui_kit::test]
    fn history_row_clicks_toggle_checked_from_anywhere_on_the_row(cx: &mut TestAppContext) {
        use crate::ui::Screen;
        use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
        use gpui_kit::{MouseButton, point, px};

        let app = fresh_app(cx);
        let history = cx.update(|cx| app.read(cx).history_view().clone());
        let dir = pin_data_root();
        let entry = |id: &str| crate::history::HistoryEntry {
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
        };
        let id = "row-click-target";
        cx.update(|cx| {
            history.update(cx, |view, cx| view.push_entry(entry(id), cx));
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = Screen::History;
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 1600.0, 900.0);

        // 点行中间空白处（避开复选框与右侧按钮）：整行就是开关。
        let click_row_blank = |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
            window.render_frame(cx);
            let bounds = window.find(format!("hist-row-{id}")).bounds();
            let at = point(bounds.origin.x + px(300.0), bounds.origin.y + px(10.0));
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        };
        cx.update_window(handle, |_, window, cx| click_row_blank(window, cx))
            .expect("点行空白处");
        cx.run_until_parked();
        assert!(
            cx.update(|cx| history.read(cx).state().checked().contains(id)),
            "点行空白处应勾上这一行"
        );

        cx.update_window(handle, |_, window, cx| click_row_blank(window, cx))
            .expect("再点行空白处");
        cx.run_until_parked();
        assert!(
            !cx.update(|cx| history.read(cx).state().checked().contains(id)),
            "再点一次行空白处应取消勾选"
        );

        // 点复选框本身：只切一次。行点击与复选框自己的点击若叠加，会互相抵消。
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click(format!("hist-check-{id}"), cx);
        })
        .expect("点复选框");
        cx.run_until_parked();
        assert!(
            cx.update(|cx| history.read(cx).state().checked().contains(id)),
            "点复选框应勾上（且仅一次）"
        );

        // 点导出按钮：导出浮层打开，勾选不变——按钮的点击不许冒泡到行。
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click(format!("hist-export-{id}"), cx);
        })
        .expect("点导出按钮");
        cx.run_until_parked();
        cx.update(|cx| {
            let view = history.read(cx);
            let export = view.state().export().expect("点导出按钮应打开导出浮层");
            assert_eq!(export.ids, vec![id.to_owned()], "导出只作用于点中的那一行");
            assert!(
                view.state().checked().contains(id),
                "点导出按钮不许把行勾选切掉（点击不得冒泡）"
            );
        });
    }

    #[gpui_kit::test]
    fn history_rows_do_not_overlap_their_list_slots(cx: &mut TestAppContext) {
        use crate::ui::Screen;
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let history = cx.update(|cx| app.read(cx).history_view().clone());
        let dir = pin_data_root();
        let entry = |id: &str| crate::history::HistoryEntry {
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
        };
        cx.update(|cx| {
            history.update(cx, |view, cx| {
                view.push_entry(entry("slot-a"), cx);
                view.push_entry(entry("slot-b"), cx);
            });
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = Screen::History;
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 1600.0, 900.0);

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let a = window.find("hist-row-slot-a").bounds();
            let b = window.find("hist-row-slot-b").bounds();
            // 条目按新→旧排，先 push 的在下面；按上下取，先看上行压不压下行。
            let (top, bottom) = if a.origin.y <= b.origin.y { (a, b) } else { (b, a) };
            let advance = f32::from(bottom.origin.y) - f32::from(top.origin.y);
            let height = f32::from(top.size.height);
            assert!(
                height <= advance + 0.5,
                "行框比列表槽位高（{height}px 高、槽位前进 {advance}px）会溢出压住下一行，边界处两行同时命中 hover"
            );
        })
        .expect("量两行的行框");
    }

    #[gpui_kit::test]
    fn history_right_click_marks_the_menu_target_row(cx: &mut TestAppContext) {
        use crate::i18n::{L, t};
        use crate::ui::Screen;
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let history = cx.update(|cx| app.read(cx).history_view().clone());
        let dir = pin_data_root();
        let entry = |id: &str| crate::history::HistoryEntry {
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
        };
        let id = "menu-target-row";
        cx.update(|cx| {
            history.update(cx, |view, cx| view.push_entry(entry(id), cx));
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = Screen::History;
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 1600.0, 900.0);

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(format!("hist-row-{id}"), cx);
        })
        .expect("右键行");
        cx.run_until_parked();

        // 菜单打开期间，目标行靠常驻底色保持「被指着」的样子（菜单的屏障层
        // 会让 hover 路径丢失，行会变回白底、看起来像没选中）。
        cx.update(|cx| {
            let view = history.read(cx);
            assert_eq!(
                view.menu_target(),
                Some(id),
                "右键按下应记下菜单目标行，行底色靠它常驻"
            );
            assert!(
                !view.state().checked().contains(id),
                "右键只开菜单，不许顺带切换勾选"
            );
        });

        // 选了菜单项，目标行高亮随菜单关闭一并收起。
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            click_menu_label(window, cx, t(L::HISTORY_EXPORT_ONE));
        })
        .expect("点菜单里的导出这一行");
        cx.run_until_parked();
        cx.update(|cx| {
            let view = history.read(cx);
            assert_eq!(view.menu_target(), None, "菜单项点击后目标行标记必须清除");
            assert!(view.state().export().is_some(), "导出浮层应已打开");
        });
    }

    #[gpui_kit::test]
    fn history_export_popover_opens_at_the_row_button_and_stays_compact(cx: &mut TestAppContext) {
        use crate::ui::Screen;
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let history = cx.update(|cx| app.read(cx).history_view().clone());
        let dir = pin_data_root();
        let entry = |id: &str| crate::history::HistoryEntry {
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
        };
        let id = "export-anchor-target";
        cx.update(|cx| {
            history.update(cx, |view, cx| view.push_entry(entry(id), cx));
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
    }

    #[gpui_kit::test]
    fn hotword_chip_and_tab_menus_keep_their_own_target(cx: &mut TestAppContext) {
        use crate::i18n::{L, t};
        use crate::ui::Screen;
        use gpui_kit::component::WindowExt as _;
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let keep = "菜单保留词";
        let drop = "菜单删除词";
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                while app.hotword_store().groups.len() < 2 {
                    app.add_hotword_group(cx);
                }
                let effects = app.hotwords.add_words(&format!("{keep},{drop}"));
                app.apply_effects(effects, cx);
                app.screen = Screen::Hotwords;
                cx.notify();
            });
        });
        let group = cx.update(|cx| app.read(cx).hotword_current().expect("a current group"));
        let handle = open_sized_window(cx, &app, 1200.0, 800.0);

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(format!("word-{drop}"), cx);
        })
        .expect("right click the word chip");
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for label in [t(L::HW_COPY_WORD), t(L::HW_REMOVE_WORD)] {
                assert!(
                    window
                        .within("popup-menu")
                        .try_find_by_label(label)
                        .is_some(),
                    "词芯片菜单里缺少 {label}"
                );
            }
            click_menu_label(window, cx, t(L::HW_REMOVE_WORD));
        })
        .expect("click remove word");
        cx.run_until_parked();

        let words = cx.update(|cx| {
            let app = app.read(cx);
            let id = app.hotwords.current_id();
            app.hotwords
                .store()
                .groups
                .iter()
                .find(|group| Some(&group.id) == id.as_ref())
                .map(|group| group.words.clone())
                .unwrap_or_default()
        });
        assert!(
            words.contains(keep) && !words.contains(drop),
            "删词只该删被右键的那一个词：{words}"
        );

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(format!("hw-tab-{group}"), cx);
        })
        .expect("right click the group tab");
        cx.run_until_parked();

        let is_default = cx.update(|cx| {
            app.read(cx).hotword_store().default_group.as_deref() == Some(group.as_str())
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for label in [t(L::HW_RENAME), t(L::HW_DELETE_GROUP)] {
                assert!(
                    window
                        .within("popup-menu")
                        .try_find_by_label(label)
                        .is_some(),
                    "词组标签页菜单里缺少 {label}"
                );
            }
            let default_item = if is_default {
                t(L::HW_DEFAULT_CLEAR)
            } else {
                t(L::HW_DEFAULT_SET)
            };
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label(default_item)
                    .is_some(),
                "默认组那一条的动词要跟着当前状态变：{default_item}"
            );
            click_menu_label(window, cx, t(L::HW_DELETE_GROUP));
        })
        .expect("click delete group");
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx), "删组必须先弹确认，不能直接删");
            window.close_dialog(cx);
        })
        .expect("close the confirm dialog");
        cx.run_until_parked();

        assert!(
            cx.update(|cx| app.read(cx).hotword_store().groups.len()) >= 2,
            "取消确认之后词组还在"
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
            assert_eq!(snapshot.role(), Some(Role::Button), "整张卡是可点的按钮");
            assert_eq!(
                snapshot.label(),
                Some(
                    crate::i18n::models_card_action(
                        oneasr_core::i18n::ui_lang(),
                        ModelId::Qwen3Asr17B.label(oneasr_core::i18n::ui_lang()),
                        false,
                    )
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
    fn go_dirty_target_navigates_away_from_current_dirty_screen(cx: &mut TestAppContext) {
        use crate::ui::Screen;
        use oneasr_core::i18n::UiLang;

        let app = fresh_app(cx);
        let handle = open_sized_window(cx, &app, 1280.0, 800.0);
        cx.update_window(handle, |_, window, cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.go_screen(Screen::Settings, window, cx);
                app.settings.mutate(|s| s.sound = !s.sound);
                app.hotwords.add_group("测试组");

                let hint = app.dirty_hint_text(UiLang::Zh);
                assert_eq!(
                    hint,
                    Some(crate::i18n::dirty_count_in(UiLang::Zh, 2)),
                    "两处未保存时底栏必须报条数而不是单报设置"
                );
                app.go_dirty_target(window, cx);
                assert_eq!(
                    app.screen,
                    Screen::Hotwords,
                    "已在设置页时点「去处理」必须跳到另一处未保存的热词页，不能原地空转"
                );
            });
        })
        .expect("check dirty target navigation");
    }

    #[gpui_kit::test]
    fn hotword_rail_keeps_many_groups_inside_bounds_without_clipping(cx: &mut TestAppContext) {
        use crate::ui::Screen;
        use gpui_kit::test::TestWindowExt as _;
        use gpui_kit::{ElementId, px};

        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                for _ in 0..16 {
                    app.add_hotword_group(cx);
                }
                app.screen = Screen::Hotwords;
                cx.notify();
            });
        });
        let handle = open_sized_window(cx, &app, 960.0, 620.0);

        for (viewport, height, rail_w, label) in [
            (960.0, 620.0, 188.0, "Compact"),
            (1180.0, 700.0, 212.0, "Medium"),
            (1360.0, 760.0, 240.0, "Wide"),
        ] {
            cx.simulate_window_resize(handle, gpui_kit::size(px(viewport), px(height)));
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);

                let rail = window.find("hotword-rail").bounds();
                let editor = window.find("hotword-editor").bounds();
                assert_eq!(
                    rail.size.width,
                    px(rail_w),
                    "{label}：左轨宽度必须由响应式档位钉住，不能让溢出内容把它撑宽"
                );
                assert!(
                    rail.right() <= editor.left(),
                    "左轨右边缘必须在编辑器左边缘之前：rail={rail:?}, editor={editor:?}"
                );

                let add = window.find("hotwords-add-group").bounds();
                assert!(
                    add.left() >= rail.left() && add.right() <= rail.right(),
                    "新建词组按钮必须留在左轨内：add={add:?}, rail={rail:?}"
                );

                let groups = app.read(cx).hotword_store().groups.clone();
                let gutter = px(crate::design::tokens::size::SCROLLBAR_GUTTER);
                for group in groups {
                    let row = window
                        .find(ElementId::Name(format!("hw-tab-{}", group.id).into()))
                        .bounds();
                    assert!(
                        row.left() >= rail.left() && row.right() <= rail.right(),
                        "词组行必须在左轨内：group={}, row={row:?}, rail={rail:?}",
                        group.id
                    );
                    assert!(
                        row.right() <= rail.right() - gutter,
                        "词组行右侧必须为悬浮滚动条留出 {gutter:?} 通道，避免遮挡词数：group={}, row={row:?}, rail={rail:?}",
                        group.id
                    );
                }
            })
            .expect("measure hotword rail at responsive width");
        }
    }

    #[gpui_kit::test]
    fn queue_toolbar_puts_primary_start_rightmost_and_separates_clear(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let dir = pin_data_root();
        let media = dir.join("toolbar-order.wav");
        std::fs::write(&media, b"stub").ok();
        clear_rows(cx, &app);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Queue;
                app.add_paths(vec![media], cx);
            });
        });
        let handle = open_sized_window(cx, &app, 1000.0, 700.0);

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let clear = window.find("clear-all").bounds();
            let add = window.find("add-media").bounds();
            let start = window.find("start-all").bounds();
            assert!(
                clear.left() < add.left(),
                "清空必须在添加之前：clear={clear:?} add={add:?}"
            );
            assert!(
                add.left() < start.left(),
                "全部开始必须在最右：add={add:?} start={start:?}"
            );
        })
        .expect("measure queue toolbar order");
    }

    #[gpui_kit::test]
    fn history_toolbar_caps_search_width_and_keeps_count_on_compact_and_wide(
        cx: &mut TestAppContext,
    ) {
        use crate::i18n::{history_day_count, history_selected};
        use gpui_kit::px;
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        let history = cx.update(|cx| app.read(cx).history_view().clone());
        let dir = pin_data_root();
        cx.update(|cx| {
            history.update(cx, |view, cx| {
                view.push_entry(
                    crate::history::HistoryEntry {
                        id: "toolbar-history".into(),
                        created_at: "2026-11-25 12:00:00".into(),
                        day: "2026-11-25".into(),
                        name: "toolbar-history.wav".into(),
                        stem: "toolbar-history".into(),
                        source: dir.join("toolbar-history.wav"),
                        language: "zh".into(),
                        media_sec: 12.0,
                        process_sec: 2.0,
                        formats: ["srt".to_owned()].into_iter().collect(),
                        dir: dir.join("history").join("toolbar-history"),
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
                    },
                    cx,
                );
                view.on_toggle_row_checked("toolbar-history", true, cx);
            });
        });
        let app_for_window = app.clone();
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                gpui_kit::WindowOptions {
                    window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds {
                        origin: Default::default(),
                        size: gpui_kit::size(gpui_kit::px(960.0), gpui_kit::px(620.0)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    app_for_window.update(cx, |app, cx| {
                        app.setup = None;
                        app.screen = crate::ui::Screen::History;
                        app.ensure_history_search(window, cx);
                        cx.notify();
                    });
                    app_for_window.clone()
                },
            )
        });
        cx.run_until_parked();
        let handle = ready(opening).expect("open history test window").0;
        let expected = format!("{} · {}", history_day_count(1), history_selected(1));

        for (viewport, height) in [(960.0, 620.0), (1360.0, 760.0)] {
            cx.simulate_window_resize(handle, gpui_kit::size(px(viewport), px(height)));
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let toolbar = window.find("history-toolbar").bounds();
                let search = window.find("history-search").bounds();
                assert!(
                    f32::from(search.size.width) <= 360.0,
                    "搜索框被拉到 {}px 宽：{search:?}",
                    search.size.width
                );
                assert!(
                    search.left() >= toolbar.left() && search.right() <= toolbar.right(),
                    "搜索框越出工具条：search={search:?} toolbar={toolbar:?}"
                );
                let summary = window.find("history-summary");
                assert_eq!(summary.label().map(str::to_owned), Some(expected.clone()));
                let bounds = summary.bounds();
                assert!(bounds.size.height > px(0.0), "计数不可见：{bounds:?}");
                assert!(
                    bounds.left() >= toolbar.left() && bounds.right() <= toolbar.right(),
                    "计数越出工具条：summary={bounds:?} toolbar={toolbar:?}"
                );
                // 计数就贴在搜索框右边（不是被 justify_between 推到最右端）。
                assert!(
                    bounds.left() >= search.right() - px(1.0)
                        && bounds.left() <= search.right() + px(24.0),
                    "计数应紧跟搜索框：summary={bounds:?} search={search:?}"
                );
                // 整页有 gutter 边距：搜索框左缘距侧栏右缘恰一个 gutter，
                // 不贴边（宽窗口下计数也不会被顶到窗口最右裁掉）。
                let sidebar = window.find("sidebar").bounds();
                let gutter = crate::design::tokens::layout::Width::from_px(viewport).gutter();
                let inset = f32::from(search.origin.x)
                    - (f32::from(sidebar.origin.x) + f32::from(sidebar.size.width));
                assert!(
                    (inset - gutter).abs() <= 1.0,
                    "搜索框应距侧栏一个 gutter：inset={inset} gutter={gutter} search={search:?}"
                );
            })
            .expect("measure history toolbar");
        }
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
            cx.update(|cx| app.read(cx).selected_id().map(str::to_owned)),
            Some(id),
            "点空状态里的任务行必须直接选中它"
        );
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
    fn settings_enabled_formats_counts_json_and_theme_cards_switch_theme(cx: &mut TestAppContext) {
        use gpui_kit::component::Theme;
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.update_settings(cx, |s| {
                    s.ui_language = "zh".to_owned();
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
                    app.update_settings(cx, |s| s.ui_language = ui_lang.to_owned());
                });
            });

            // 单栏 Medium 宽度充裕：这里量到的就是五枚色卡的自然宽度，作为「没被压窄」的基准。
            cx.simulate_window_resize(handle, gpui_kit::size(px(1180.0), px(760.0)));
            let natural = cx
                .update_window(handle, |_, window, cx| {
                    window.render_frame(cx);
                    IDS.map(|id| {
                        f32::from(window.find(format!("theme-pick-{id}")).bounds().size.width)
                    })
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

    #[gpui_kit::test]
    fn page_level_scrollbars_stay_outside_the_content_cards_with_transparent_track(
        cx: &mut TestAppContext,
    ) {
        use gpui_kit::component::Theme;
        use gpui_kit::px;
        use gpui_kit::test::TestWindowExt as _;

        let app = fresh_app(cx);
        cx.update(|cx| {
            assert_eq!(
                Theme::global(cx).scrollbar.a,
                0.0,
                "悬浮滚动条轨道必须透明，避免画不透明色带切掉卡片边框与数字"
            );
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Settings;
                cx.notify();
            });
        });

        let handle = open_sized_window(cx, &app, 880.0, 560.0);
        let gutter = crate::design::tokens::size::SCROLLBAR_GUTTER;
        for (w, h, label) in [(880.0, 560.0, "Compact 880"), (1360.0, 760.0, "Wide 1360")] {
            cx.simulate_window_resize(handle, gpui_kit::size(px(w), px(h)));
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let scroll = window.find("settings-scroll").bounds();
                let card = window.find("settings-block-system").bounds();
                assert!(
                    f32::from(scroll.right()) - f32::from(card.right()) >= gutter - 0.5,
                    "{label}：设置页卡片右侧必须给窗口边缘滚动条留出 ≥{gutter}px：scroll={scroll:?}, card={card:?}"
                );
            })
            .expect("measure settings scrollbar clearance");
        }
    }
}
