use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;

use super::shared::*;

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

    let is_default = cx
        .update(|cx| app.read(cx).hotword_store().default_group.as_deref() == Some(group.as_str()));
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
            // 全局统一：工作区外边距归零、面板贴边直角。左轨左缘贴画布左缘
            // （画布左缘即侧边栏右缘）、编辑区右缘贴画布右缘（即 canvas-wrap 右缘），
            // 两栏之间无沟槽——只许一条 1px 分隔线，即轨右缘与编辑区左缘相接
            //（旧布局这里有 gutter 边距 + 16px 间隙）。
            let sidebar = window.find("sidebar").bounds();
            let canvas_wrap = window.find("canvas-wrap").bounds();
            assert!(
                (f32::from(rail.origin.x) - f32::from(sidebar.right())).abs() <= 0.5,
                "{label}：左轨左缘必须贴画布左缘（外边距归零）：rail={rail:?}, sidebar={sidebar:?}"
            );
            assert!(
                (f32::from(editor.right()) - f32::from(canvas_wrap.right())).abs() <= 0.5,
                "{label}：编辑区右缘必须贴画布右缘：editor={editor:?}, canvas_wrap={canvas_wrap:?}"
            );
            assert!(
                (f32::from(editor.origin.x) - f32::from(rail.right())).abs() <= 0.5,
                "{label}：两栏必须直接相接、不留沟槽：rail={rail:?}, editor={editor:?}"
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
fn hotword_group_name_enter_starts_rename_once(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_hotword_group(cx);
            app.screen = Screen::Hotwords;
            cx.notify();
        });
    });
    let group = cx.update(|cx| app.read(cx).hotword_current().expect("a current group"));
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);
    let id = format!("hotword-group-name-{group}");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let mut found = false;
        for _ in 0..80 {
            window.focus_next(cx);
            window.render_frame(cx);
            if window.try_find(id.clone()).and_then(|el| el.focused()) == Some(true) {
                found = true;
                break;
            }
        }
        assert!(found, "组名必须能被 Tab 到");
        crate::app::activation_probe::reset();
        window.press("enter", cx);
    })
    .expect("rename the group from the keyboard");
    cx.update(|cx| {
        assert_eq!(
            crate::app::activation_probe::get(),
            1,
            "Enter 只能开始一次改名"
        );
        assert!(app.read(cx).hotword_rename.is_some(), "Enter 应进入改名");
    });
}

#[gpui_kit::test]
fn hotword_escape_cancels_rename_and_ctrl_s_commits_it(cx: &mut TestAppContext) {
    use crate::app::NoticeKind;
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_hotword_group(cx);
            app.screen = Screen::Hotwords;
            cx.notify();
        });
    });
    let group = cx.update(|cx| app.read(cx).hotword_current().expect("current group"));
    let old_name = cx.update(|cx| {
        app.read(cx)
            .hotword_store()
            .group(&group)
            .map(|g| g.name.clone())
            .unwrap_or_default()
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);

    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.begin_rename_hotword_group(&group, window, cx)
        });
        let state = app
            .read(cx)
            .hotword_rename
            .as_ref()
            .expect("rename open")
            .1
            .clone();
        state.update(cx, |input, cx| input.set_value("临时改名", window, cx));
        app.update(cx, |app, cx| app.dismiss_overlays(window, cx));
        window.render_frame(cx);
        assert!(app.read(cx).hotword_rename.is_none(), "Esc 必须取消重命名");
        let name = app
            .read(cx)
            .hotword_store()
            .group(&group)
            .map(|g| g.name.clone())
            .unwrap_or_default();
        assert_eq!(name, old_name, "Esc 是取消，不能把新名字提交进去");
        assert_eq!(
            window
                .try_find(format!("hw-tab-{group}"))
                .and_then(|el| el.focused()),
            Some(true),
            "取消后焦点回到左轨对应词组行（标题栏按钮获得 Enter/Esc 易触发重开或假输入框观感）"
        );
    })
    .unwrap();

    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.begin_rename_hotword_group(&group, window, cx)
        });
        let state = app
            .read(cx)
            .hotword_rename
            .as_ref()
            .expect("rename open")
            .1
            .clone();
        state.update(cx, |input, cx| input.set_value("保存后的名字", window, cx));
        app.update(cx, |app, cx| app.save_shortcut_in(window, cx));
        window.render_frame(cx);
        assert!(
            app.read(cx).hotword_rename.is_none(),
            "Ctrl+S 应提交行内重命名"
        );
        let name = app
            .read(cx)
            .hotword_store()
            .group(&group)
            .map(|g| g.name.clone())
            .unwrap_or_default();
        assert_eq!(name, "保存后的名字", "Ctrl+S 要保存刚敲的新组名");
        assert!(!app.read(cx).hotword_dirty(), "保存后不应还脏");
        assert_eq!(
            app.read(cx).notice.as_ref().map(|n| n.kind),
            Some(NoticeKind::Ok),
            "应给出保存成功提示"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn hotword_add_group_gets_a_unique_name_and_enters_focused_selected_row_rename(
    cx: &mut TestAppContext,
) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Hotwords;
            // 放足够多词组让左轨溢出，验证新行会滚入视口。
            for _ in 0..24 {
                app.add_hotword_group(cx);
            }
            // 占掉「组 1」这个默认名，逼新建词组取下一个唯一默认名。
            let default1 = crate::i18n::hotword_default_group(1);
            let first_id = app.hotwords.store().groups[0].id.clone();
            let _ = app.hotwords.commit_rename(&first_id, &default1);
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 960.0, 620.0);
    let old_group = cx.update(|cx| app.read(cx).hotword_current().expect("current group"));
    let old_row_height = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            f32::from(
                window
                    .find(format!("hw-tab-{old_group}"))
                    .bounds()
                    .size
                    .height,
            )
        })
        .unwrap();

    cx.update_window(handle, |_, window, cx| {
        // 先开旧组的改名并留下未提交草稿。
        app.update(cx, |app, cx| {
            app.begin_rename_hotword_group(&old_group, window, cx)
        });
        let old_state = app
            .read(cx)
            .hotword_rename
            .as_ref()
            .expect("old rename open")
            .1
            .clone();
        old_state.update(cx, |input, cx| input.set_value("另一组名", window, cx));

        // 通过真实「新建词组」按钮入口。
        window.click("hotwords-add-group", cx);
        window.render_frame(cx);

        let (new_id, new_name, state, default1) = {
            let app_ref = app.read(cx);
            let cur = app_ref.hotword_current().expect("new current group");
            let (rid, st) = app_ref
                .hotword_rename
                .as_ref()
                .expect("新建后只允许新组持有改名状态");
            assert_eq!(rid, &cur, "改名状态只能挂在新组上，不能残留旧组");
            let name = app_ref
                .hotword_store()
                .group(&cur)
                .map(|g| g.name.clone())
                .unwrap_or_default();
            (cur, name, st.clone(), crate::i18n::hotword_default_group(1))
        };
        assert_ne!(new_id, old_group);
        assert_ne!(new_name, default1, "组 1 已占用，默认名必须唯一避让");
        assert_ne!(new_name, "另一组名");
        let names: Vec<String> = app
            .read(cx)
            .hotword_store()
            .groups
            .iter()
            .map(|g| g.name.clone())
            .collect();
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "组名必须唯一：{names:?}");
        assert!(names.iter().any(|n| n == "另一组名"), "上一组改名先提交");

        // 输入框挂在新行内且全局只挂一个；旧组行不再是改名态。
        assert!(
            window
                .try_find(format!("hotword-rename-input-{old_group}"))
                .is_none(),
            "旧组不得再保留改名输入框"
        );
        let input_el = window.find(format!("hotword-rename-input-{new_id}"));
        assert_eq!(input_el.focused(), Some(true), "新行改名输入框必须获得焦点");
        assert_eq!(
            state.read(cx).value().to_string(),
            new_name,
            "输入框内容就是新组默认名"
        );
        assert_eq!(
            state.read(cx).selected_text().to_string(),
            new_name,
            "默认名称必须处于全选状态，键入即整体替换"
        );

        // 左侧新行滚入列表视口内，行高不被改名态撑变。
        let list_bounds = window.find("hotword-group-list").bounds();
        let row_bounds = window.find(format!("hw-tab-{new_id}")).bounds();
        assert!(
            f32::from(row_bounds.top()) >= f32::from(list_bounds.top()) - 1.0
                && f32::from(row_bounds.bottom()) <= f32::from(list_bounds.bottom()) + 1.0,
            "新行必须滚入左列表视口：row={row_bounds:?} list={list_bounds:?}"
        );
        assert!(
            (f32::from(row_bounds.size.height) - old_row_height).abs() < 0.5,
            "行内改名不得改变词组行高：{} vs {old_row_height}",
            f32::from(row_bounds.size.height)
        );
        // 新手焦点在组名输入框而不是词流输入框：此刻直接输入不会变成热词。
        assert!(
            window
                .try_find("hotwords-add-word-confirm")
                .map(|b| b.disabled() == Some(true))
                .unwrap_or(true)
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn new_hotword_group_rename_enter_blur_esc_and_ctrl_s_keep_manual_save(cx: &mut TestAppContext) {
    use crate::app::NoticeKind;
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    let dir = pin_data_root();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Hotwords;
            app.set_ui_language("zh", cx);
            app.add_hotword_group(cx);
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);

    // 隐藏测试窗口默认未激活，GPUI 仅为活动窗口派发焦点路径变化。
    cx.update_window(handle, |_, w, _| w.activate_window())
        .unwrap();
    cx.run_until_parked();

    // 1) Esc：放弃输入草稿，保留新建时的唯一默认名；组本身仍脏（不自动保存）。
    cx.update_window(handle, |_, window, cx| {
        window.click("hotwords-add-group", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let (esc_id, esc_default) = cx.update(|cx| {
        let a = app.read(cx);
        let id = a.hotword_current().unwrap();
        let name = a.hotword_store().group(&id).unwrap().name.clone();
        (id, name)
    });
    cx.update_window(handle, |_, window, cx| {
        window.input("TypedButEscape", cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx)
                .hotword_rename
                .as_ref()
                .map(|(_, s)| s.read(cx).value().to_string())
                .as_deref(),
            Some("TypedButEscape")
        );
        window.press("escape", cx);
        window.render_frame(cx);
        let a = app.read(cx);
        assert!(a.hotword_rename.is_none(), "Esc 必须退出改名态");
        assert_eq!(
            a.hotword_store().group(&esc_id).map(|g| g.name.as_str()),
            Some(esc_default.as_str()),
            "Esc 必须保留唯一默认名，不能提交半途草稿"
        );
        assert!(a.hotword_dirty(), "Esc 不自动保存也不清掉新建组的脏标记");
        assert!(!dir.join("hotword.json").exists(), "未手动保存不得落盘");
    })
    .unwrap();

    // 2) Enter：提交输入的组名到内存 store 与脏状态，但不自动写盘。
    cx.update_window(handle, |_, window, cx| {
        window.click("hotwords-add-group", cx);
        window.render_frame(cx);
        window.input("EnterName", cx);
    })
    .unwrap();
    cx.simulate_keystrokes(handle, "enter");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let a = app.read(cx);
        assert!(a.hotword_rename.is_none(), "Enter 提交后退出改名态");
        assert_eq!(
            a.hotword_store()
                .groups
                .iter()
                .filter(|g| g.name == "EnterName")
                .count(),
            1,
            "Enter 提交的组名必须生效且只落在一个组上"
        );
        assert!(a.hotword_dirty(), "Enter 只提交改名，不自动保存");
        assert!(!dir.join("hotword.json").exists(), "Enter 后仍未手动保存");
    })
    .unwrap();

    // 3) Blur：点击另一个词组行触发失焦提交；新名生效且焦点不被抢回旧组标题。
    let other_group = cx.update(|cx| {
        let groups = &app.read(cx).hotword_store().groups;
        groups
            .iter()
            .find(|g| g.name != "EnterName")
            .map(|g| g.id.clone())
            .expect("another group")
    });
    cx.update_window(handle, |_, window, cx| {
        window.click(format!("hw-tab-{other_group}"), cx);
        window.render_frame(cx);
        app.update(cx, |app, cx| {
            app.begin_rename_hotword_group(&other_group, window, cx)
        });
        window.render_frame(cx);
        window.input("BlurName", cx);
        // 焦点移开前先跑空队列确保 on_focus_out 订阅完成激活（gpui defer(activate)）。
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let plain_focus = cx.update(|cx| cx.focus_handle());
    cx.update_window(handle, |_, window, cx| {
        window.focus(&plain_focus, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        {
            let a = app.read(cx);
            assert!(a.hotword_rename.is_none(), "Blur 单独必须提交并关闭改名态");
            assert!(
                a.hotword_store()
                    .groups
                    .iter()
                    .any(|g| g.name == "BlurName")
            );
            assert!(a.hotword_dirty(), "Blur 只提交到内存，不得自动保存");
            assert!(!dir.join("hotword.json").exists(), "Blur 不得自动写盘");
        }
        // 随后再显式点击保存按钮手动落盘。
        window.click("hotwords-save", cx);
        window.render_frame(cx);
        let a = app.read(cx);
        assert!(!a.hotword_dirty(), "手动点击保存按钮后热词不脏");
        assert_eq!(
            a.notice.as_ref().map(|n| n.kind),
            Some(NoticeKind::Ok),
            "手动保存成功给 Ok 提示"
        );
    })
    .unwrap();
    assert!(
        dir.join("hotword.json").is_file(),
        "手动保存后写盘到测试数据根"
    );

    // 4) Ctrl+S：先完成当前有效改名再保存热词。
    cx.update_window(handle, |_, window, cx| {
        window.click("hotwords-add-group", cx);
        window.render_frame(cx);
        window.input("CtrlSNewName", cx);
        app.update(cx, |app, cx| app.save_shortcut_in(window, cx));
        window.render_frame(cx);
        let a = app.read(cx);
        assert!(a.hotword_rename.is_none(), "Ctrl+S 先完成改名");
        assert!(
            a.hotword_store()
                .groups
                .iter()
                .any(|g| g.name == "CtrlSNewName")
        );
        assert!(!a.hotword_dirty(), "Ctrl+S 保存后热词不脏");
        let saved_text = std::fs::read_to_string(dir.join("hotword.json")).unwrap();
        assert!(
            saved_text.contains("CtrlSNewName"),
            "Ctrl+S 磁盘里必须有新组名"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn hotword_save_failure_keeps_dirty_and_store_and_delete_confirm_survives(cx: &mut TestAppContext) {
    use crate::app::NoticeKind;
    use crate::ui::Screen;
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::test::TestWindowExt as _;

    struct ScratchGuard(std::path::PathBuf);
    impl Drop for ScratchGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let scratch = ScratchGuard(
        std::env::temp_dir().join(format!("oneasr-hw-savefail-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&scratch.0);
    std::fs::create_dir_all(&scratch.0).unwrap();
    let blocked = scratch.0.join("not-a-dir");
    std::fs::write(&blocked, b"file").unwrap();

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Hotwords;
            app.add_hotword_group(cx);
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);
    cx.update_window(handle, |_, window, cx| {
        window.click("hotwords-add-group", cx);
        window.render_frame(cx);
        window.input("保存失败也不丢的名字", cx);

        oneasr_core::paths::run_with_scoped_data_root(Some(blocked.clone()), || {
            app.update(cx, |app, cx| app.save_shortcut_in(window, cx));
        });
        window.render_frame(cx);
        let cur = {
            let a = app.read(cx);
            assert!(a.hotword_dirty(), "保存失败必须保留热词脏状态");
            assert_eq!(
                a.notice.as_ref().map(|n| n.kind),
                Some(NoticeKind::Error),
                "保存失败必须给出错误提示"
            );
            assert!(
                a.hotword_store()
                    .groups
                    .iter()
                    .any(|g| g.name == "保存失败也不丢的名字"),
                "保存失败保留已提交的名称输入"
            );
            a.hotword_current().unwrap()
        };

        // 新组改名期间请求删除：必须先确认，取消后组与改名态都还在。
        app.update(cx, |app, cx| app.cancel_rename_hotword_group(window, cx));
        app.update(cx, |app, cx| {
            app.begin_rename_hotword_group(&cur, window, cx)
        });
        app.update(cx, |app, cx| {
            app.request_remove_hotword_group_of(&cur, window, cx)
        });
        assert!(window.has_active_dialog(cx), "删除词组必须弹确认");
        window.close_dialog(cx);
        window.render_frame(cx);
        assert!(app.read(cx).hotword_store().group(&cur).is_some());
        assert!(
            app.read(cx).hotword_rename.is_some(),
            "取消删除不能弄丢本组改名"
        );
        app.update(cx, |app, cx| app.remove_hotword_group_now(&cur, cx));
        window.render_frame(cx);
        assert!(app.read(cx).hotword_store().group(&cur).is_none());
        assert!(
            app.read(cx).hotword_rename.is_none(),
            "删掉本组后才清本组改名"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn hotword_capability_banner_ui_tracks_model_language_sv_and_default_group(
    cx: &mut TestAppContext,
) {
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;
    use oneasr_core::ModelId;

    struct SvDirGuard(std::path::PathBuf);
    impl Drop for SvDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let sv_dir =
        SvDirGuard(std::env::temp_dir().join(format!("oneasr-hw-svdir-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&sv_dir.0);
    std::fs::create_dir_all(&sv_dir.0).unwrap();
    for file in oneasr_core::model::model_required_files(ModelId::SenseVoiceSmall) {
        std::fs::write(sv_dir.0.join(file), b"fixture").unwrap();
    }

    let app = fresh_app(cx);
    let dir = pin_data_root();
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Hotwords;
            app.add_hotword_group(cx);
            let gid = app.hotword_current().unwrap();
            app.toggle_default_hotword_group_of(&gid, cx);
            let sv_path = sv_dir.0.clone();
            app.update_settings(cx, |s| {
                s.ui_language = "zh".to_owned();
                s.asr_model = ModelId::Qwen3Asr06B.as_str().to_owned();
                s.language = "zh".to_owned();
                s.sensevoice_model_dir = sv_path;
            });
            oneasr_core::i18n::set_ui_lang(oneasr_core::i18n::UiLang::Zh);
        });
    });
    let handle = open_sized_window(cx, &app, 1360.0, 760.0);

    let banner_text = |cx: &mut TestAppContext| -> String {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window
                .find("hotword-model-banner-text")
                .label()
                .unwrap_or_default()
                .to_owned()
        })
        .unwrap()
    };

    // Qwen + zh + SV 就绪 + 默认组
    assert!(
        cx.update(|cx| app.read(cx).sensevoice_status().ready),
        "夹具 SV 目录应判就绪"
    );
    let text = banner_text(cx);
    assert!(
        text.contains("可使用热词") && text.contains("已就绪"),
        "{text}"
    );
    assert!(
        text.contains("新任务默认使用『") && text.contains("不会重绑队列中已有任务"),
        "{text}"
    );
    cx.update_window(handle, |_, window, _cx| {
        assert!(
            window.try_find("hotword-model-download").is_none(),
            "SV 就绪不显示下载按钮"
        );
    })
    .unwrap();

    // Qwen + auto
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| s.language = "auto".to_owned());
        });
    });
    let auto_text = banner_text(cx);
    assert!(
        auto_text.contains("自动检测") && auto_text.contains("暂不启用热词"),
        "{auto_text}"
    );

    // Qwen + en
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| s.language = "en".to_owned());
        });
    });
    let en_text = banner_text(cx);
    assert!(
        en_text.contains("当前识别语言不使用热词。选择中文后可启用。"),
        "{en_text}"
    );

    // 非 Qwen 模型（Cohere Nano 不支持热词）
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.update_settings(cx, |s| {
                s.asr_model = ModelId::CohereTranscribeNano.as_str().to_owned();
                s.language = "zh".to_owned();
            });
        });
    });
    let other_model_text = banner_text(cx);
    assert!(
        other_model_text.contains("当前转写模型不支持热词"),
        "{other_model_text}"
    );

    // SV 缺失：重新给 Qwen + zh，横幅注明召回辅助用途并给出下载入口。
    let missing_sv = dir.join("missing-sv");
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            let miss = missing_sv.clone();
            app.update_settings(cx, |s| {
                s.asr_model = ModelId::Qwen3Asr06B.as_str().to_owned();
                s.language = "zh".to_owned();
                s.sensevoice_model_dir = miss;
            });
        });
    });
    assert!(!cx.update(|cx| app.read(cx).sensevoice_status().ready));
    let missing_text = banner_text(cx);
    assert!(
        missing_text.contains("本地热词召回辅助") && missing_text.contains("未就绪"),
        "{missing_text}"
    );
    cx.update_window(handle, |_, window, _cx| {
        assert!(
            window.try_find("hotword-model-download").is_some(),
            "SV 缺失显示下载入口"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn removing_a_group_only_clears_its_own_rename_after_confirmation(cx: &mut TestAppContext) {
    use crate::ui::Screen;
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_hotword_group(cx);
            app.add_hotword_group(cx);
            app.screen = Screen::Hotwords;
            cx.notify();
        });
    });
    let groups: Vec<String> = cx.update(|cx| {
        app.read(cx)
            .hotword_store()
            .groups
            .iter()
            .map(|g| g.id.clone())
            .collect()
    });
    let (a, b) = (groups[0].clone(), groups[1].clone());
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.begin_rename_hotword_group(&a, window, cx));
        app.update(cx, |app, cx| {
            app.request_remove_hotword_group_of(&b, window, cx)
        });
        assert!(window.has_active_dialog(cx));
        assert_eq!(
            app.read(cx)
                .hotword_rename
                .as_ref()
                .map(|(id, _)| id.as_str()),
            Some(a.as_str()),
            "删别的组不能清掉本组正在进行的重命名"
        );
        window.close_dialog(cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx)
                .hotword_rename
                .as_ref()
                .map(|(id, _)| id.as_str()),
            Some(a.as_str()),
            "取消删除不能清掉重命名"
        );

        app.update(cx, |app, cx| app.remove_hotword_group_now(&b, cx));
        assert_eq!(
            app.read(cx)
                .hotword_rename
                .as_ref()
                .map(|(id, _)| id.as_str()),
            Some(a.as_str()),
            "确认删除别的组也不能清掉重命名"
        );

        app.update(cx, |app, cx| {
            app.request_remove_hotword_group_of(&a, window, cx)
        });
        assert!(window.has_active_dialog(cx));
        assert_eq!(
            app.read(cx)
                .hotword_rename
                .as_ref()
                .map(|(id, _)| id.as_str()),
            Some(a.as_str()),
            "刚弹确认框、还没确认时不能提前清掉重命名"
        );
        window.close_dialog(cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx)
                .hotword_rename
                .as_ref()
                .map(|(id, _)| id.as_str()),
            Some(a.as_str()),
            "取消确认不能清掉重命名"
        );
        app.update(cx, |app, cx| app.remove_hotword_group_now(&a, cx));
        assert!(
            app.read(cx).hotword_rename.is_none(),
            "确认删掉正在改名的那组后才清重命名状态"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn hotword_word_input_keeps_draft_on_zero_added_and_reports_mixed_paste(cx: &mut TestAppContext) {
    use crate::app::NoticeKind;
    use crate::ui::Screen;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.add_hotword_group(cx);
            let _ = app.hotwords.add_words("旧词");
            app.screen = Screen::Hotwords;
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);
    cx.update_window(handle, |_, window, cx| {
        app.update(cx, |app, cx| app.ensure_hotword_input(window, cx));
        window.render_frame(cx);
        assert_eq!(
            window.find("hotwords-add-word-confirm").disabled(),
            Some(true),
            "空输入时添加按钮应禁用"
        );
        let state = app.read(cx).hotword_new_word.clone().expect("word input");
        state.update(cx, |input, cx| input.set_value("旧词", window, cx));
        app.update(cx, |app, cx| app.commit_new_hotword_word(window, cx));
        assert_eq!(
            state.read(cx).value(),
            "旧词",
            "一个都没加进去时不能清掉输入草稿"
        );
        assert_eq!(
            app.read(cx).notice.as_ref().map(|n| n.kind),
            Some(NoticeKind::Warn),
            "全是重复词时要提示重复"
        );

        app.update(cx, |app, _| app.notice = None);
        state.update(cx, |input, cx| {
            input.set_value("新词,旧词,新词", window, cx)
        });
        app.update(cx, |app, cx| app.commit_new_hotword_word(window, cx));
        assert_eq!(state.read(cx).value(), "", "有新增时清掉输入");
        let notice = app.read(cx).notice.clone().expect("mixed paste notice");
        assert_eq!(notice.kind, NoticeKind::Info);
        assert_eq!(
            notice.text,
            crate::i18n::hotword_words_added(1, 2),
            "混合粘贴要同时报新增数和跳过的重复数"
        );

        app.update(cx, |app, _| app.notice = None);
        state.update(cx, |input, cx| input.set_value("   ", window, cx));
        app.update(cx, |app, cx| app.commit_new_hotword_word(window, cx));
        assert!(
            app.read(cx).notice.is_none(),
            "空输入不能把占位文案当提示发出去"
        );
        assert_eq!(state.read(cx).value(), "   ");
    })
    .unwrap();
}

#[gpui_kit::test]
fn hotword_flight_suppresses_placeholder_then_shows_typing_and_hands_off_cleanly(
    cx: &mut TestAppContext,
) {
    use crate::design::motion;
    use crate::i18n::{L, t};
    use crate::ui::Screen;
    use gpui_kit::Focusable as _;
    use gpui_kit::test::TestWindowExt as _;
    use std::time::Duration;

    let app = fresh_app(cx);
    cx.update(|cx| cx.set_reduce_motion(false));
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Hotwords;
            app.add_hotword_group(cx);
            let _ = app.hotwords.add_words("初始词");
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1200.0, 800.0);

    cx.update_window(handle, |_, window, cx| {
        for _ in 0..3 {
            window.render_frame(cx);
        }
        app.update(cx, |app, cx| app.ensure_hotword_input(window, cx));
        let word_input_handle = app
            .read(cx)
            .hotword_new_word
            .as_ref()
            .expect("word input")
            .read(cx)
            .focus_handle(cx);
        window.focus(&word_input_handle, cx);
        window.render_frame(cx);
        let normal_placeholder = t(L::HW_ADD_WORD_PLACEHOLDER).to_owned();
        assert_eq!(
            window.find("hotword-word-input").placeholder(),
            Some(normal_placeholder.as_str()),
            "平时空输入框正常显示 placeholder"
        );

        // 输入并回车提交（回车按键分发在闭包外模拟以冲刷 PressEnter effect）。
        window.input("飞入词甲", cx);
    })
    .unwrap();
    cx.simulate_keystrokes(handle, "enter");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let normal_placeholder = t(L::HW_ADD_WORD_PLACEHOLDER).to_owned();
        let word_state = app.read(cx).hotword_new_word.clone().expect("word input");
        assert_eq!(word_state.read(cx).value(), "", "提交后输入框值清空");
        assert!(
            word_state.read(cx).presentation().placeholder().is_empty(),
            "提交后待飞/起飞期视觉 placeholder 源必须为空"
        );
        let input_el = window.find("hotword-word-input");
        assert_eq!(input_el.placeholder(), None, "无障碍 placeholder 同步抑制");
        assert_eq!(
            input_el.label(),
            Some(normal_placeholder.as_str()),
            "抑制视觉 placeholder 时无障碍名称必须保留"
        );
        assert!(
            window.try_find("hotword-fly-1").is_some(),
            "第一枚新词应有在飞 ghost"
        );

        // 飞行尚未结束时用户继续输入新文字：立即恢复正常显示，不被飞行 UI 影响。
        window.input("接着输入", cx);
        window.render_frame(cx);
        assert_eq!(
            word_state.read(cx).value(),
            "接着输入",
            "继续输入立即显示在输入框"
        );
        assert!(
            !word_state.read(cx).presentation().placeholder().is_empty(),
            "用户输入文字时 placeholder 状态恢复正常"
        );

        // 清掉草稿以便观察纯 placeholder 恢复，随后推进时钟到飞行结束。
        word_state.update(cx, |input, cx| input.set_value("", window, cx));
        window.render_frame(cx);
        assert!(
            window.try_find("hotword-fly-1").is_some(),
            "仍在飞行中 ghost 在"
        );
    })
    .unwrap();

    cx.executor().advance_clock(motion::DUR_FLY * 2);
    cx.update_window(handle, |_, window, cx| {
        let normal_placeholder = t(L::HW_ADD_WORD_PLACEHOLDER).to_owned();
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("hotword-fly-1").is_none(),
            "飞行结束后 ghost 不得残留（无重影）"
        );
        let real_chip = window.find("word-飞入词甲").bounds();
        assert!(real_chip.size.width > gpui_kit::px(0.0));
        assert_eq!(
            window.find("hotword-word-input").placeholder(),
            Some(normal_placeholder.as_str()),
            "飞行结束真牌接管后 placeholder 正常恢复"
        );

        // 再发一条，验证交接前最后一刻位置紧贴真牌、交接当帧 ghost 与真牌不共存。
        app.update(cx, |app, cx| {
            app.hotword_new_word
                .as_ref()
                .expect("input")
                .update(cx, |input, cx| input.set_value("交接验证词", window, cx));
            app.commit_new_hotword_word(window, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("hotword-fly-2").is_some(),
            "第二条飞行 ghost id=2"
        );
    })
    .unwrap();

    cx.executor()
        .advance_clock(motion::DUR_FLY - Duration::from_millis(20));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        if let Some(ghost) = window.try_find("hotword-fly-2") {
            let chip = window.find("word-交接验证词").bounds();
            let dx = (f32::from(ghost.bounds().origin.x) - f32::from(chip.origin.x)).abs();
            let dy = (f32::from(ghost.bounds().origin.y) - f32::from(chip.origin.y)).abs();
            assert!(
                dx < 8.0 && dy < 8.0,
                "落点前最后一帧应紧贴真牌：dx={dx} dy={dy}"
            );
        }
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_millis(40));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find("hotword-fly-2").is_none()
                && window.find("word-交接验证词").bounds().size.width > gpui_kit::px(0.0),
            "跨过终点那一帧 ghost 撤下、真牌在位"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn hotword_flight_stops_on_real_scroll_resize_and_reduce_motion_switch(cx: &mut TestAppContext) {
    use crate::i18n::{L, t};
    use crate::ui::Screen;
    use gpui_kit::Focusable as _;
    use gpui_kit::test::TestWindowExt as _;

    let app = fresh_app(cx);
    cx.update(|cx| cx.set_reduce_motion(false));
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Hotwords;
            app.add_hotword_group(cx);
            // 长词组确保折行后的总高度显著超出 368px 视口，真实滚轮滚动必然发生。
            let bulk: Vec<String> = (0..60).map(|i| format!("较长的热词条目编号{i}")).collect();
            let _ = app.hotwords.add_words(&bulk.join(","));
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1100.0, 620.0);

    cx.update_window(handle, |_, window, cx| {
        for _ in 0..3 {
            window.render_frame(cx);
        }
        app.update(cx, |app, cx| app.ensure_hotword_input(window, cx));
        let word_input_handle = app
            .read(cx)
            .hotword_new_word
            .as_ref()
            .expect("word input")
            .read(cx)
            .focus_handle(cx);
        window.focus(&word_input_handle, cx);
        window.render_frame(cx);

        // 1) 真实滚轮滚动 chip_area：剩余飞行终止，真牌与 placeholder 恢复。
        window.input("滚动词", cx);
    })
    .unwrap();
    cx.simulate_keystrokes(handle, "enter");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("hotword-fly-1").is_some(), "滚动前飞行在飞");
        window.scroll(
            "hotword-chips",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(-240.0))),
            cx,
        );
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("hotword-fly-1").is_none(),
            "实际滚动后 ghost 立即终止，真牌接管"
        );
        assert!(window.try_find("word-滚动词").is_some());
        assert_eq!(
            window.find("hotword-word-input").placeholder(),
            Some(t(L::HW_ADD_WORD_PLACEHOLDER)),
            "滚动中止后 placeholder 立即恢复"
        );

        // 2) reduce_motion 切换当帧清理待飞与在飞，真牌直接显示。
        window.input("减动效词", cx);
    })
    .unwrap();
    cx.simulate_keystrokes(handle, "enter");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("hotword-fly-2").is_some(),
            "第二条飞行已起飞或排队"
        );
        cx.set_reduce_motion(true);
        window.render_frame(cx);
        assert!(
            window.try_find("hotword-fly-2").is_none(),
            "reduce_motion 开启当帧 ghost 必须消失"
        );
        assert!(
            window.try_find("word-减动效词").is_some(),
            "真牌当帧就在列表里"
        );
        assert_eq!(
            window.find("hotword-word-input").placeholder(),
            Some(t(L::HW_ADD_WORD_PLACEHOLDER)),
            "reduce_motion 当帧 placeholder 恢复"
        );
        cx.set_reduce_motion(false);
        window.render_frame(cx);

        // 3) 窗口尺寸变化引起重排失效：终止剩余飞行，真牌接管。
        window.input("改宽词", cx);
    })
    .unwrap();
    cx.simulate_keystrokes(handle, "enter");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("hotword-fly-3").is_some());
    })
    .unwrap();
    cx.simulate_window_resize(
        handle,
        gpui_kit::size(gpui_kit::px(960.0), gpui_kit::px(680.0)),
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("hotword-fly-3").is_none(),
            "视口尺寸变化后旧轨迹失效终止，真牌立显"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn hotword_flight_lands_on_real_chip_at_nonzero_scroll_offset(cx: &mut TestAppContext) {
    use crate::design::motion;
    use crate::ui::Screen;
    use gpui_kit::Focusable as _;
    use gpui_kit::test::TestWindowExt as _;
    use std::time::Duration;

    let app = fresh_app(cx);
    cx.update(|cx| cx.set_reduce_motion(false));
    cx.update(|cx| {
        app.update(cx, |app, cx| {
            app.setup = None;
            app.screen = Screen::Hotwords;
            app.add_hotword_group(cx);
            let bulk: Vec<String> = (0..60).map(|i| format!("滚动词组条目{i}abcdef")).collect();
            let _ = app.hotwords.add_words(&bulk.join(","));
            cx.notify();
        });
    });
    let handle = open_sized_window(cx, &app, 1100.0, 620.0);
    cx.update_window(handle, |_, window, cx| {
        for _ in 0..3 {
            window.render_frame(cx);
        }
        app.update(cx, |app, cx| app.ensure_hotword_input(window, cx));
        let handle = app
            .read(cx)
            .hotword_new_word
            .as_ref()
            .unwrap()
            .read(cx)
            .focus_handle(cx);
        window.focus(&handle, cx);
        window.render_frame(cx);
    })
    .unwrap();

    let before_y = cx
        .update_window(handle, |_, window, _cx| {
            f32::from(window.find("word-滚动词组条目0abcdef").bounds().origin.y)
        })
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.scroll(
            "hotword-chips",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(-200.0))),
            cx,
        );
        window.render_frame(cx);
        window.render_frame(cx);
    })
    .unwrap();
    let after_y = cx
        .update_window(handle, |_, window, _cx| {
            f32::from(window.find("word-滚动词组条目0abcdef").bounds().origin.y)
        })
        .unwrap();
    assert!(
        (before_y - after_y).abs() > 20.0,
        "前提：列表已真实滚动（{before_y} -> {after_y}）"
    );

    // 列表已滚动、滚动位置不再变化时添加新词：不应被误判为滚动而取消飞行，终点精确对接。
    cx.update_window(handle, |_, window, cx| {
        window.input("已滚动新词", cx);
    })
    .unwrap();
    cx.simulate_keystrokes(handle, "enter");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(
            window.try_find("hotword-fly-1").is_some(),
            "非零滚动偏移下新词正常起飞"
        );
    })
    .unwrap();

    cx.executor()
        .advance_clock(motion::DUR_FLY - Duration::from_millis(15));
    let mut compared = false;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        if let Some(ghost) = window.try_find("hotword-fly-1") {
            compared = true;
            let chip = window.find("word-已滚动新词").bounds();
            let dx = (f32::from(ghost.bounds().origin.x) - f32::from(chip.origin.x)).abs();
            let dy = (f32::from(ghost.bounds().origin.y) - f32::from(chip.origin.y)).abs();
            assert!(
                dx < 10.0 && dy < 10.0,
                "非零滚动下 ghost 终点须落在真实词牌处：dx={dx} dy={dy}"
            );
        }
    })
    .unwrap();
    assert!(compared, "t 接近 DUR_FLY 时 ghost 应在屏可比对");

    cx.executor().advance_clock(Duration::from_millis(30));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("hotword-fly-1").is_none());
        assert!(window.find("word-已滚动新词").bounds().size.width > gpui_kit::px(0.0));
    })
    .unwrap();
}
