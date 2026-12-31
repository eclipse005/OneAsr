use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;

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
fn settings_segmented_controls_slide(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};

    fn click_cell(handle: gpui_kit::AnyWindowHandle, cx: &mut TestAppContext, id: &'static str) {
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
        assert!(
            !app.read(cx).settings_dirty(),
            "改回与已保存值一致后，未保存标记必须自动清掉"
        );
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

/// 设置页：官网与 GitHub 并排、系统区可以重跑引导，不再有问号入口。
#[gpui_kit::test]
fn the_settings_page_links_home_and_explains_nonobvious_rows(cx: &mut TestAppContext) {
    check_settings_hints(cx, "zh");
}

#[gpui_kit::test]
fn english_settings_hints_fit_one_line(cx: &mut TestAppContext) {
    check_settings_hints(cx, "en");
}

fn check_settings_hints(cx: &mut TestAppContext, lang: &str) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            app.set_ui_language(lang, cx);
            cx.notify();
        });
    });

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for id in ["general", "engine", "output", "system"] {
            window.find(format!("settings-block-{id}"));
            assert!(
                window.try_find(format!("settings-manual-{id}")).is_none(),
                "分区 {id} 不该再有问号"
            );
        }
        assert!(window.try_find("settings-manual").is_none());
        assert!(window.try_find("nav-guide").is_none());
        window.find("update-homepage");
        window.find("update-github");
        window.find("settings-restart-setup");
        assert_eq!(
            window.find("update-homepage").label(),
            Some(crate::i18n::t(crate::i18n::L::S_HOMEPAGE))
        );
        for (id, hint) in [
            ("tray", crate::i18n::t(crate::i18n::L::S_HINT_TRAY)),
            (
                "alongside",
                crate::i18n::t(crate::i18n::L::S_HINT_ALONGSIDE),
            ),
            ("formats", crate::i18n::t(crate::i18n::L::S_HINT_FORMATS)),
            ("segment", crate::i18n::t(crate::i18n::L::S_HINT_SEGMENT)),
        ] {
            assert!(
                hint.chars().count() <= 40,
                "行内说明超过一行能读完的长度：{hint}"
            );
            assert_eq!(
                window.find(format!("settings-hint-{id}")).label(),
                Some(hint),
                "设置页没画出这句说明：{id} -> {hint}"
            );
        }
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

    cx.update_window(handle, |_, window, cx| {
        window.click("update-homepage", cx);
    })
    .expect("点击官网");
    assert_eq!(
        cx.update(|cx| app.read(cx).last_opened_url.clone()),
        Some(oneasr_core::update::HOMEPAGE.to_owned())
    );

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = crate::ui::Screen::Models;
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("models-manual").is_none());
    })
    .expect("渲染模型页");

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.screen = crate::ui::Screen::Queue;
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.find("queue-empty-add");
        assert!(window.try_find("queue-empty-guide").is_none());
    })
    .expect("渲染空队列");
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
fn cancelling_the_three_button_quit_dialog_keeps_the_window_and_the_edits(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, point, px};

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Queue;
            app.update_settings(cx, |s| s.sound = !s.sound);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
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
        for id in ["confirm-cancel", "confirm-discard", "confirm-commit"] {
            assert!(window.try_find(id).is_some(), "三按钮确认框缺少 {id}");
        }
        let cancel = window.find("confirm-cancel").bounds();
        let discard = window.find("confirm-discard").bounds();
        let commit = window.find("confirm-commit").bounds();
        assert!(
            f32::from(cancel.right()) <= f32::from(discard.origin.x) + 1.0
                && f32::from(discard.right()) <= f32::from(commit.origin.x) + 1.0,
            "页脚从左到右应是取消、放弃、提交：{cancel:?} {discard:?} {commit:?}"
        );
        assert!(
            (f32::from(cancel.origin.y) - f32::from(commit.origin.y)).abs() < 8.0,
            "三个按钮应在同一行，不能挤成两行：{cancel:?} {commit:?}"
        );
        let at = point(cancel.origin.x + px(8.0), cancel.origin.y + px(8.0));
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    })
    .expect("click keep editing");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("confirm-cancel").is_none());
        assert!(window.try_find("confirm-discard").is_none());
        assert!(window.try_find("confirm-commit").is_none());
    })
    .expect("dialog closed");

    let mut still_open = false;
    cx.update(|cx| {
        let _ = handle.update(cx, |_root, _window, _| still_open = true);
        let app = app.read(cx);
        assert!(still_open, "取消只关对话框，窗口还在");
        assert!(app.has_unsaved(), "取消不得放弃未保存的修改");
        assert!(app.close_guard().is_some(), "取消不得走保存并退出");
    });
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
fn settings_dirty_clears_when_toggled_back_and_save_leaves_hotwords_alone(cx: &mut TestAppContext) {
    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            let sound = app.settings().sound;
            app.update_settings(cx, |s| s.sound = !sound);
            assert!(app.settings_dirty());
            app.update_settings(cx, |s| s.sound = sound);
            assert!(!app.settings_dirty(), "改回原值必须清掉 dirty");
        });
    });

    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.hotwords.add_group("未保存热词组");
            app.update_settings(cx, |s| s.sound = !s.sound);
        });
    });
    assert!(cx.update(|cx| app.read(cx).hotwords.is_dirty()));
    cx.update(|cx| {
        app.update(cx, |app, cx| app.settings_save(cx));
    });
    cx.update(|cx| {
        let app = app.read(cx);
        assert!(!app.settings_dirty(), "设置自己应已保存");
        assert!(
            app.hotwords.is_dirty(),
            "设置页的保存不许越界把热词页的未保存改动一起落盘"
        );
        let notice = app.notice.clone().expect("保存应给通知");
        assert_eq!(
            notice.kind,
            crate::app::NoticeKind::Ok,
            "只存设置不该报半提交错误"
        );
    });
}

#[gpui_kit::test]
fn settings_browse_button_id_is_stable_across_ui_languages(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            app.set_ui_language("zh", cx);
            app.update_settings(cx, |s| s.save_next_to_source = false);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("pick-output").is_some(),
            "输出目录选钮必须有稳定 ID"
        );
        assert!(window.try_find("pick-输出目录").is_none());
    })
    .expect("zh browse id");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.set_ui_language("en", cx);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("pick-output").is_some(),
            "切成英文后选择按钮 ID 不能变"
        );
        assert!(window.try_find("pick-Output folder").is_none());
    })
    .expect("en browse id");
}

#[gpui_kit::test]
fn theme_swatches_are_a_focusable_radio_group(cx: &mut TestAppContext) {
    use gpui_kit::Role;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            cx.notify();
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("settings-theme-grid").role(),
            Some(Role::RadioGroup),
            "主题色卡要有单选组角色"
        );
        assert_eq!(
            window.find("theme-pick-celadon").role(),
            Some(Role::RadioButton)
        );
        window.click("theme-pick-celadon", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("theme-pick-celadon").focused(),
            Some(true),
            "色卡要能拿键盘焦点"
        );
        window.focus_next(cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("theme-pick-paper").focused(),
            Some(true),
            "Tab 应走到下一枚色卡"
        );
        window.press("enter", cx);
    })
    .expect("focus swatches");
    cx.update(|cx| {
        assert_eq!(
            app.read(cx).settings().selected_theme,
            "paper",
            "Enter 应选中当前聚焦的主题"
        );
    });
}

#[gpui_kit::test]
fn settings_output_formats_stay_on_one_row_at_1360(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    for lang in ["zh", "en"] {
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.setup = None;
                app.screen = crate::ui::Screen::Settings;
                app.set_ui_language(lang, cx);
            });
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let ys: Vec<f32> = ["fmt-srt", "fmt-txt", "fmt-vtt", "fmt-ass", "fmt-json"]
                .into_iter()
                .map(|id| f32::from(window.find(id).bounds().origin.y))
                .collect();
            let first = ys[0];
            assert!(
                ys.iter().all(|y| (y - first).abs() < 1.0),
                "{lang} 下 5 枚输出格式复选框必须在同一行，不能把 JSON 单独折行：{ys:?}"
            );
            let hint_y = f32::from(window.find("settings-hint-formats").bounds().origin.y);
            let row_bottom = first + f32::from(window.find("fmt-srt").bounds().size.height);
            assert!(
                hint_y >= row_bottom - 1.0,
                "{lang} 下说明文字应独占复选框下面一行（row_bottom={row_bottom}, hint_y={hint_y}）"
            );
        })
        .expect("check output formats row layout");
    }
}

#[gpui_kit::test]
fn shortcuts_settings_record_conflict_reset_and_capture_keys(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = crate::ui::Screen::Settings;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);
    let mod_key = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("settings-block-shortcuts").is_none(),
            "设置页不应再平铺整块快捷键列表"
        );
        window.find("settings-shortcuts-open");
        window.click("settings-shortcuts-open", cx);
        window.render_frame(cx);
        assert!(
            app.read(cx).shortcut_sheet_open,
            "点击设置页「管理快捷键」应弹出统一快捷键浮层"
        );
        window.find("shortcut-sheet");
        window.find("shortcut-tab-all");
        window.find("shortcut-tab-Playback");
        window.find("sc-record-play-toggle");
        window.find("sc-reset-all");
        window.find("shortcut-sheet-cancel");
        window.find("shortcut-sheet-save");
        assert!(!app.read(cx).shortcut_sheet_dirty());
        let all_bounds = window.find("shortcut-sheet").bounds();
        for tab in [
            "shortcut-tab-Playback",
            "shortcut-tab-TimingAndSplit",
            "shortcut-tab-Global",
            "shortcut-tab-mouse",
            "shortcut-tab-all",
        ] {
            window.click(tab, cx);
            window.render_frame(cx);
            let b = window.find("shortcut-sheet").bounds();
            assert!(
                (f32::from(b.size.width) - f32::from(all_bounds.size.width)).abs() <= 0.5
                    && (f32::from(b.size.height) - f32::from(all_bounds.size.height)).abs() <= 0.5
                    && (f32::from(b.origin.y) - f32::from(all_bounds.origin.y)).abs() <= 0.5,
                "切换标签 {tab} 时弹窗尺寸与位置必须保持固定：{all_bounds:?} vs {b:?}"
            );
        }

        window.find("shortcut-kb");
        // 点键盘上的已绑定键 S：反查过滤且弹窗尺寸不变。
        window.click("shortcut-kb-key-s", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).shortcut_sheet_key_filter.as_deref(), Some("s"));
        assert!(window.try_find("shortcut-row-split-at-playhead").is_some());
        assert!(window.try_find("shortcut-row-play-toggle").is_none());
        let filtered_bounds = window.find("shortcut-sheet").bounds();
        assert!(
            (f32::from(filtered_bounds.size.height) - f32::from(all_bounds.size.height)).abs()
                <= 0.5,
            "键位筛选时弹窗高度必须保持固定"
        );
        // 点空闲键 Q：展示空状态提示，点清除芯片恢复。
        window.click("shortcut-kb-key-q", cx);
        window.render_frame(cx);
        assert!(window.try_find("shortcut-sheet-empty").is_some());
        window.click("shortcut-kb-filter-clear", cx);
        window.render_frame(cx);
        assert!(app.read(cx).shortcut_sheet_key_filter.is_none());
        assert!(window.try_find("shortcut-row-play-toggle").is_some());

        // 录制态下直接点视觉键盘空闲键 Q 即可一步绑定到草稿。
        window.click("sc-record-play-toggle", cx);
        window.render_frame(cx);
        window.click("shortcut-kb-key-q", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, None);
        assert_eq!(
            app.read(cx)
                .shortcut_sheet_bindings()
                .get("play-toggle")
                .map(String::as_str),
            Some("q")
        );

        // 点击进入录制，再按单个字母：只写入弹窗草稿，不污染设置页脏状态。
        window.click("sc-record-play-toggle", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, Some("play-toggle"));
        window.press("p", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, None);
        assert_eq!(
            app.read(cx)
                .shortcut_sheet_bindings()
                .get("play-toggle")
                .map(String::as_str),
            Some("p")
        );
        assert_eq!(
            app.read(cx).settings().keybindings.get("play-toggle"),
            None,
            "点「保存」前不能写入正式设置"
        );
        assert!(!app.read(cx).settings_dirty(), "快捷键草稿不应把设置页标脏");
        assert!(app.read(cx).shortcut_sheet_dirty());
        assert_eq!(app.read(cx).shortcut_sheet_dirty_count(), 1);
        assert_eq!(
            window.find("sc-record-play-toggle").label(),
            Some("P"),
            "录制后按键按钮应显示草稿新键位"
        );

        // Esc 取消录制，不写入草稿。
        window.click("sc-record-seek-back", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, Some("seek-back"));
        window.press("escape", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, None);
        assert_eq!(
            app.read(cx).shortcut_sheet_bindings().get("seek-back"),
            None
        );

        // 冲突：seek-back 录成 p（与草稿里 play-toggle 的覆盖冲突），拒绝写入并保留录制。
        window.click("sc-record-seek-back", cx);
        window.render_frame(cx);
        window.press("p", cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).keybinding_recording,
            Some("seek-back"),
            "冲突后仍停在录制态，等用户重按或 Esc"
        );
        assert_eq!(
            app.read(cx).shortcut_sheet_bindings().get("seek-back"),
            None,
            "冲突键位不能写入草稿"
        );
        assert!(matches!(
            app.read(cx).keybinding_feedback,
            Some(crate::app::KeybindingFeedback::Conflict {
                with: "play-toggle",
                ..
            })
        ));
        assert!(
            window
                .find("sc-feedback-text")
                .label()
                .is_some_and(|text| !text.is_empty()),
            "冲突提示必须可见"
        );
        window.press("escape", cx);
        window.render_frame(cx);

        // 切到「校对」标签：允许在输入框内生效的命令（CueEditing）不能录成裸字母。
        window.click("shortcut-tab-Proofreading", cx);
        window.render_frame(cx);
        // 校对列表第六行在部分字体下会被底栏遮住，先像用户一样滚到列表底部。
        app.read(cx).shortcut_sheet_scroll.scroll_to_bottom();
        window.render_frame(cx);
        window.click("sc-record-cue-continue-next", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, Some("cue-continue-next"));
        window.press("k", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, Some("cue-continue-next"));
        assert!(matches!(
            app.read(cx).keybinding_feedback,
            Some(crate::app::KeybindingFeedback::Problem(
                crate::keymap::OverrideProblem::StealsTextInput
            ))
        ));
        assert_eq!(
            app.read(cx)
                .shortcut_sheet_bindings()
                .get("cue-continue-next"),
            None
        );

        // 录制态必须截获 F1：不能顺手关掉快捷键浮层；F1 是 shortcuts-toggle 的固定别名，判冲突。
        window.press("f1", cx);
        window.render_frame(cx);
        assert!(
            app.read(cx).shortcut_sheet_open,
            "录制时 F1 必须被录制器捕获，不能切换关闭快捷键浮层"
        );
        assert_eq!(app.read(cx).keybinding_recording, Some("cue-continue-next"));
        assert!(matches!(
            app.read(cx).keybinding_feedback,
            Some(crate::app::KeybindingFeedback::Conflict {
                with: "shortcuts-toggle",
                ..
            })
        ));
        window.press("escape", cx);
        window.render_frame(cx);

        // 切到「时间与拆分」：offset-panel 默认键位就是 Ctrl/Cmd+T，录回默认即从草稿移除。
        window.click("shortcut-tab-TimingAndSplit", cx);
        window.render_frame(cx);
        let ctrl_t = format!("{mod_key}-t");
        window.click("sc-record-offset-panel", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, Some("offset-panel"));
        window.press(&ctrl_t, cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, None);
        assert_eq!(
            app.read(cx).shortcut_sheet_bindings().get("offset-panel"),
            None
        );

        // 切回「播放」，再录一个非默认键位，验证单项重置与全部重置。
        window.click("shortcut-tab-Playback", cx);
        window.render_frame(cx);
        window.click("sc-record-seek-forward", cx);
        window.render_frame(cx);
        window.press("shift-y", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, None);
        assert_eq!(
            app.read(cx)
                .shortcut_sheet_bindings()
                .get("seek-forward")
                .map(String::as_str),
            Some("shift-y")
        );

        // 单条恢复默认。
        window.click("sc-reset-play-toggle", cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).shortcut_sheet_bindings().get("play-toggle"),
            None
        );
        assert!(
            app.read(cx)
                .shortcut_sheet_bindings()
                .contains_key("seek-forward")
        );

        // 恢复全部默认。
        window.click("sc-reset-all", cx);
        window.render_frame(cx);
        assert!(app.read(cx).shortcut_sheet_bindings().is_empty());
        assert_eq!(window.find("sc-record-play-toggle").label(), Some("Space"));

        // 录制态关闭时一并清理录制态与草稿；点「取消」丢弃草稿。
        window.click("sc-record-play-toggle", cx);
        window.render_frame(cx);
        window.press("p", cx);
        window.render_frame(cx);
        window.click("sc-record-seek-back", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).keybinding_recording, Some("seek-back"));
        window.click("shortcut-sheet-cancel", cx);
        window.render_frame(cx);
        assert!(!app.read(cx).shortcut_sheet_open);
        assert_eq!(app.read(cx).keybinding_recording, None);
        assert!(app.read(cx).shortcut_sheet_draft.is_none());
        assert!(
            app.read(cx).settings().keybindings.is_empty(),
            "取消弹窗必须丢弃草稿"
        );
    })
    .unwrap();

    // 等退场动画收尾，再测弹窗内「保存」单独落盘且不把设置页其它未保存改动一并保存。
    cx.executor()
        .advance_clock(crate::design::motion::DUR_EXIT * 2);
    cx.run_until_parked();
    let sound_before = cx.update(|cx| app.read(cx).settings_snapshot().sound);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| s.sound = !sound_before);
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(app.read(cx).settings_dirty());
        window.click("settings-shortcuts-open", cx);
        window.render_frame(cx);
        window.click("sc-record-play-toggle", cx);
        window.render_frame(cx);
        window.press("p", cx);
        window.render_frame(cx);
        window.click("shortcut-sheet-save", cx);
        window.render_frame(cx);
        assert!(
            !app.read(cx).shortcut_sheet_open,
            "点「保存」成功后应关闭弹窗"
        );
        assert_eq!(
            app.read(cx)
                .settings()
                .keybindings
                .get("play-toggle")
                .map(String::as_str),
            Some("p")
        );
        assert_eq!(
            app.read(cx)
                .settings_snapshot()
                .keybindings
                .get("play-toggle")
                .map(String::as_str),
            Some("p"),
            "弹窗保存必须直接更新快照并落盘"
        );
        assert_eq!(
            app.read(cx).settings_snapshot().sound,
            sound_before,
            "弹窗保存快捷键不能顺手把设置页的其它未保存改动落盘"
        );
        assert!(
            app.read(cx).settings_dirty(),
            "设置页原先未保存的 sound 改动仍应保持脏状态"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn x18_button_vs_link_roles_and_keyboard_access(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    cx.update(|cx| cx.set_reduce_motion(false));
    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Settings;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        // 外部资源是 Link，内部检查更新与复制诊断反馈保留命令 Button。
        assert_eq!(
            window.find("titlebar-logo").role(),
            Some(gpui_kit::Role::Link)
        );
        assert_eq!(
            window.find("update-homepage").role(),
            Some(gpui_kit::Role::Link)
        );
        assert_eq!(
            window.find("update-github").role(),
            Some(gpui_kit::Role::Link)
        );
        assert_eq!(
            window.find("update-action").role(),
            Some(gpui_kit::Role::Button)
        );
        // 有新版本时 update-action 打开外部发布页，语义切为 Link；回到最新后恢复 Button。
        app.update(cx, |app, cx| {
            app.settings
                .apply_update_result(Ok(oneasr_core::update::UpdateStatus::Newer {
                    tag: "v9.9.9".to_owned(),
                    url: oneasr_core::update::REPO_PAGE.to_owned(),
                }));
            cx.notify();
        });
        window.render_frame(cx);
        assert_eq!(
            window.find("update-action").role(),
            Some(gpui_kit::Role::Link)
        );
        app.update(cx, |app, cx| {
            app.settings
                .apply_update_result(Ok(oneasr_core::update::UpdateStatus::UpToDate(
                    "v2.3.0".to_owned(),
                )));
            cx.notify();
        });
        window.render_frame(cx);
        assert_eq!(
            window.find("update-action").role(),
            Some(gpui_kit::Role::Button)
        );
        assert_eq!(
            window.find("settings-feedback").role(),
            Some(gpui_kit::Role::Button)
        );

        // 外链按钮键盘可达：Tab 聚焦后 Enter 打开官网。
        let mut tabbed_home = false;
        for _ in 0..150 {
            if window.find("update-homepage").focused() == Some(true) {
                tabbed_home = true;
                break;
            }
            window.press("tab", cx);
        }
        assert!(tabbed_home, "Tab 必须能把焦点移到官网外链按钮");
        window.press("enter", cx);
        assert_eq!(
            app.read(cx).last_opened_url.as_deref(),
            Some(oneasr_core::update::HOMEPAGE),
            "键盘 Enter 激活官网 Link 应打开官网"
        );

        // 快捷键浮层里的筛选标签、键帽与清除 chip 均为 Button 且键盘可达。
        app.update(cx, |app, cx| app.open_shortcut_sheet(window, cx));
        window.render_frame(cx);
        assert!(app.read(cx).shortcut_sheet_open);
        assert_eq!(
            window.find("shortcut-tab-all").role(),
            Some(gpui_kit::Role::Button)
        );
        assert_eq!(window.find("shortcut-tab-all").selected(), Some(true));
        assert_eq!(
            window.find("shortcut-tab-Playback").role(),
            Some(gpui_kit::Role::Button)
        );
        let mut tab_group = false;
        for _ in 0..150 {
            if window.find("shortcut-tab-Playback").focused() == Some(true) {
                tab_group = true;
                break;
            }
            window.press("tab", cx);
        }
        assert!(tab_group, "Tab 必须能聚焦分组筛选按钮");
        window.press("enter", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("shortcut-tab-Playback").selected(),
            Some(true),
            "Enter 激活分组筛选应切换分组"
        );

        assert_eq!(
            window.find("shortcut-kb-key-s").role(),
            Some(gpui_kit::Role::Button)
        );
        let mut tab_key = false;
        for _ in 0..400 {
            if window.find("shortcut-kb-key-s").focused() == Some(true) {
                tab_key = true;
                break;
            }
            window.press("tab", cx);
        }
        assert!(tab_key, "Tab 必须能聚焦视觉键帽筛选键");
        window.press("enter", cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).shortcut_sheet_key_filter.as_deref(),
            Some("s"),
            "键盘 Enter 激活键帽应写入筛选键"
        );

        assert_eq!(
            window.find("shortcut-kb-filter-clear").role(),
            Some(gpui_kit::Role::Button)
        );
        let mut tab_chip = false;
        for _ in 0..400 {
            if window.find("shortcut-kb-filter-clear").focused() == Some(true) {
                tab_chip = true;
                break;
            }
            window.press("tab", cx);
        }
        assert!(tab_chip, "Tab 必须能聚焦清除筛选按钮");
        window.press("space", cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).shortcut_sheet_key_filter,
            None,
            "Space 激活清除筛选按钮应清空筛选"
        );
    })
    .unwrap();
}
