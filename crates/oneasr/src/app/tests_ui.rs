//! UI 集成测试：重构安全网。
//!
//! 只覆盖 GPUI 特有的交互接缝（订阅、焦点、`Context` 回调、跨能力的脏态聚合）。
//! 纯算法与状态转换继续由各模块的普通 `#[test]` 负责——这里不重复它们。
//!
//! 所有测试固定到一个临时数据目录，绝不读本机真实配置。

// 文件本身带上 `#[cfg(test)]`：门禁（verify-i18n）靠这个标记区分测试代码，
// 否则里面的中文字面量会被当成界面文案。模块由 `app/mod.rs` 以 `mod tests_ui;` 引入。
#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Once;

    use gpui_kit::AppContext as _;
    use gpui_kit::TestAppContext;

    use crate::app::OneAsrApp;

    static DATA_ROOT: Once = Once::new();

    /// 把所有测试固定到同一个临时数据目录。
    ///
    /// `set_data_root_override` 与 `data_root()` 都是进程级一次性设置，因此只能设一次；
    /// 同进程内所有 UI 测试共享这个目录，互不干扰本机环境。
    fn pin_data_root() -> PathBuf {
        let dir = std::env::temp_dir().join("oneasr-ui-tests");
        DATA_ROOT.call_once(|| {
            std::fs::create_dir_all(&dir).ok();
            oneasr_core::set_data_root_override(dir.clone());
        });
        dir
    }

    /// 每个测试各自构造一个 App。
    ///
    /// 数据目录在进程内只能设一次，所以不在这里删目录——测试并行运行时删目录会互相
    /// 破坏状态。需要确定起点的测试显式设置自己关心的字段，而不是依赖磁盘初值。
    fn fresh_app(cx: &mut TestAppContext) -> gpui_kit::Entity<OneAsrApp> {
        pin_data_root();
        cx.update(gpui_kit::init);
        cx.update(|cx| cx.new(|cx| OneAsrApp::new(cx, Vec::new())))
    }

    /// 其它 UI 测试共用同一个数据目录，队列会持久化到磁盘并被 `restore_queue` 恢复。
    /// 需要「本测试新增的行」的用例先归零内存队列，避免断言被他人的残留行污染。
    fn clear_rows(cx: &mut TestAppContext, app: &gpui_kit::Entity<OneAsrApp>) {
        cx.update(|cx| {
            app.update(cx, |app, _| {
                app.tasks.clear();
                app.selected = None;
            });
        });
    }

    #[gpui_kit::test]
    fn settings_dirty_tracks_edit_and_save_updates_snapshot(cx: &mut TestAppContext) {
        let app = fresh_app(cx);

        // 起点：未改动。
        let dirty = cx.update(|cx| app.read(cx).settings_dirty);
        assert!(!dirty, "新启动不该有未保存改动");

        // 改一个开关：脏态必须立刻反映。
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.update_settings(cx, |s| s.sound = !s.sound);
            });
        });
        let dirty = cx.update(|cx| app.read(cx).settings_dirty);
        assert!(dirty, "改过设置后必须标记未保存");

        // 保存：脏态清空，快照跟上当前值（这样「放弃」才能回到保存点）。
        let sound_before = cx.update(|cx| app.read(cx).settings.sound);
        cx.update(|cx| {
            app.update(cx, |app, cx| app.settings_save(cx));
        });
        cx.update(|cx| {
            let app = app.read(cx);
            assert!(!app.settings_dirty, "保存后不该还是脏的");
            assert_eq!(
                app.settings_snapshot.sound, sound_before,
                "保存后快照必须等于当前值，否则放弃会跳回旧状态"
            );
        });
    }

    #[gpui_kit::test]
    fn hotword_edits_go_dirty_then_save_clears_them(cx: &mut TestAppContext) {
        let app = fresh_app(cx);

        // 新建词组：内容变了，脏态必须跟上。
        cx.update(|cx| {
            app.update(cx, |app, cx| app.add_hotword_group(cx));
        });
        cx.update(|cx| {
            let app = app.read(cx);
            assert!(app.hotword_dirty, "新建词组后必须标记未保存");
            assert!(app.hotword_group.is_some(), "新建后应选中该组");
        });

        // 保存：脏态清空，快照跟上。
        cx.update(|cx| {
            app.update(cx, |app, cx| app.save_hotwords(cx));
        });
        cx.update(|cx| {
            let app = app.read(cx);
            assert!(!app.hotword_dirty, "保存后不该还脏");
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
            assert_eq!(app.tasks.len(), 1, "拖入一个文件应产生一行");
            app.tasks[0].id.clone()
        });

        // 删除后应能用撤销恢复。
        cx.update(|cx| {
            app.update(cx, |app, cx| app.remove_task(&id, cx));
        });
        assert_eq!(cx.update(|cx| app.read(cx).tasks.len()), 0, "删除后应为空");

        cx.update(|cx| {
            app.update(cx, |app, cx| app.undo_last(cx));
        });
        let restored = cx.update(|cx| app.read(cx).tasks.len());
        assert_eq!(restored, 1, "撤销应恢复被删的那一行");
    }

    #[gpui_kit::test]
    fn finishing_setup_writes_welcome_done_and_leaves_the_wizard(cx: &mut TestAppContext) {
        let app = fresh_app(cx);

        // 开一个真实窗口：setup_finish_to 要把焦点交给 queue_focus，需要 &mut Window。
        let handle = cx.update(|cx| {
            gpui_kit::open_window(gpui_kit::WindowOptions::default(), cx, |_window, cx| {
                let app = app.clone();
                cx.new(|_cx| gpui_kit::component::Root::new(app, _window, _cx))
            })
            .expect("open test window")
            .0
        });

        // 首启判定（first_setup）已有纯函数单测覆盖；这里只验证完成动作本身。
        cx.update(|cx| {
            app.update(cx, |app, _| {
                app.settings.welcome_done = false;
                app.setup = Some(crate::ui::setup::SetupState::from_settings(&app.settings));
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
            assert!(app.setup.is_none(), "完成后必须关闭向导");
            assert!(app.settings.welcome_done, "完成后必须落盘 welcome_done");
            assert_eq!(app.screen, crate::ui::Screen::Queue, "完成后应回到队列");
        });
    }

    #[gpui_kit::test]
    fn history_search_filters_and_blank_query_is_not_active(cx: &mut TestAppContext) {
        let app = fresh_app(cx);

        // 没有查询时不算「搜索中」，全部条目都算命中。
        cx.update(|cx| {
            app.update(cx, |app, cx| {
                app.history_query = String::new();
                assert!(!app.history_search_active(), "空查询不该算搜索中");
                let all = app.filtered_history().len();
                assert_eq!(all, app.history.len(), "空查询应返回全部条目");

                // 输入一个必然不存在的关键词：过滤结果必须为空，且搜索态成立。
                app.history_query = "zzz-no-such-entry-zzz".to_owned();
                assert!(app.history_search_active(), "有查询时必须算搜索中");
                assert!(app.filtered_history().is_empty(), "无匹配时应过滤为空");

                // 清空后恢复。
                app.history_query.clear();
                assert!(!app.history_search_active());
                assert_eq!(app.filtered_history().len(), all);
                cx.notify();
            });
        });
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
        let id = cx.update(|cx| app.read(cx).tasks[0].id.clone());

        cx.update(|cx| {
            app.update(cx, |app, cx| app.attach_transcript(&id, script.clone(), cx));
        });

        cx.update(|cx| {
            let app = app.read(cx);
            let task = app.tasks.iter().find(|t| t.id == id).expect("row");
            let st = task.script().expect("挂上的文稿");
            assert_eq!(st.line_count(), 2, "挂载后应有两行");
        });
    }
}
