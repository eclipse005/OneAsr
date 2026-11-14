# OneAsr 2.0.0 交接说明（HANDOFF）

> **给接手的 AI**：先看「0 接手第一步」，再看「3 下一步做什么」，从 3.A 的第一条 ⬜ 开始。
> 「4 已完成的」不要重做。
>
> 最后更新：2026-11-14 ｜ 代码基线：本文件提交前的 HEAD `a0cf652`（最新以 `git log -1` 为准）
> 工作树干净 ｜ 八条门禁全绿（731 passed / 2 ignored）
> **仅本地提交，未打 tag / 未发版（按用户要求不推送）。**

## 0.8 2026-11-14 热词脏标记按内容算 + 热词只服务中文 + 侧栏去掉分组标题

用户当天提了三件事，一次做完：

1. **热词「未保存」要按内容算**。旧实现是裸布尔：任何一次 mutation 都置脏，只有保存才清。
   于是「加两个词 → 再删掉」这种净改动为零的操作，也会让状态栏一直挂「有未保存的改动」、
   「保存热词」常亮（真机复现过）。现在 `hotword_dirty` 由
   `hotwords_need_save(saved, current)`（= 当前库与最近一次成功落盘的那份比较）得出，
   所有 mutation 走同一个 `refresh_hotword_dirty()`，保存成功后同步快照。
2. **热词只服务中文**。判据本来就只有一个（`lang::supports_hotwords`），把它从 `zh | en`
   收成 `zh`；`new_task_group` / `resolve_run` / `menu_options_for_source` /
   `reconcile_hotword_group` 四道口都按它拦。UI 侧：**「适用语言」整组控件已删除**
   （只有中文就没有可选的第二档），组元信息只剩「设为默认组 / 新任务默认用热词」；
   队列里只有中文行出现热词组 chip。core 的 `HotwordGroup.language` 字段保留作数据兼容
   （老的 `en` / `zh` 都按「不限」读回），但已没有界面入口。
3. **侧栏删掉「工作台 / 偏好」两个分组标题**：它们把同一列导航切成两段、各多一行灰字，
   分组间隔改由那条 1px 分隔线承担。

**真机验证**（`scripts/backstage` + UIA，不抢键鼠）：中文行有「这一行用哪个热词组」，
切到 English 后该按钮消失；hotwords 屏只剩「设为默认组 / 新任务默认用热词」，语言档已消失；
侧栏 UIA 里已无「工作台 / 偏好」。

**断骨**：① `hotwords_need_save` 改成恒 `true` → 脏标记用例红；② `supports_hotwords`
放回 `"zh" | "en"` → `hotwords_are_limited_to_chinese` 与
`group_language_and_the_chinese_only_gate` 红；③ 去掉 `reconcile_hotword_group` 的语言门禁
→ 「英文行不该保留任何热词绑定」红。

验证：`cargo check / clippy -D warnings / fmt --check` 全绿、0 警告；`cargo test` 731 passed / 2 ignored；
`verify-i18n / verify-version --tag v2.0.0 / verify-motion` 与两个门禁自测、
`git diff --check` 全绿。

## 0.7 2026-11-13 更新检查（只检查、不下载）

用户定的口径：**不做在线更新**，只做「有没有新版本」的检测，发现就引导用户去 GitHub 的
release 页面，下载与安装仍旧手动。界面按用户要求合并成**一个按钮**：检查 / 检查中 / 重新检查 /
下载 vX / 重试 五种状态换文案与动作，旁边一行灰字给结果。

**做了什么**：

- `crates/oneasr-core/src/update.rs`（新）：`compare_versions`（`v` 前缀、缺段补 0、大数字按数值比、
  预发布低于同号正式版）与 `check_latest`（一次 GET `releases/latest`，8 秒超时，取 `tag_name`）。
  失败是**分类**的 `UpdateError`（Network / RateLimited / Http(code) / BadResponse），
  `Display` 只给日志用的英文短语。
- 壳：`Msg::UpdateChecked` + `UpdateState` 状态机；按钮在 `设置 → 系统 → 版本与更新`；
  打开页面走 `shell::open_url`（Windows `explorer <url>`、macOS `open`、Linux `xdg-open`）。
- 失败文案在 `i18n::update_failed(err, lang)` 里翻译成人话，**不把 reqwest 原始报错贴到界面**
  （第一版试过，长且读不懂，还会把布局撑坏）。
- 只在点按钮时联网：启动不查、不缓存、不落盘。

**真机点验**（`--background` + UIA 点击，不抢键鼠）：

| 状态 | 结果 | 证据 |
|---|---|---|
| 未检查 | 灰字「当前版本 v2.0.0」+ ghost「检查更新」 | `target/091-update-idle2.png` |
| 已是最新 | 真请求成功：灰字「已是最新 · v2.0.0」+「重新检查」 | `target/091-update-after.png` |
| 有新版本 | 灰字「发现新版本 v2.0.4」+ **主按钮**「下载 v2.0.4」 | `target/091-update-available.png` |
| 失败 | 坏代理（`HTTPS_PROXY=http://127.0.0.1:9`）：橙字「无法检查更新：网络不可用或超时」+「重试」 | `target/091-update-failed3.png` |

**一个必须记住的事实**：线上 `releases/latest` 是 **v1.4.2（Electron 线）**，本地这条线是 2.0.0，
所以真实点一次得到的结论正确但是「已是最新」。「有新版本」那个分支是**临时把远端 tag 固定成
v2.0.4** 截的图，截完已改回（`git diff` 干净可查）。

验证：`cargo check / clippy -D warnings / fmt --check` 全绿（0 警告）；`cargo test` 730 passed / 2 ignored；
`verify-i18n / verify-version --tag v2.0.0 / verify-motion` 与两个门禁自测、`git diff --check` 全绿。
断骨两处：`compare_versions` 的 `a.cmp(&b)` 改成反向（3 条红）、失败文案改回贴原始错误（1 条红）。

**未验**：点「下载 v2.0.4」是否真的拉起浏览器（会在用户桌面弹窗口，没擅自点）；
GitHub 限流那一条只有单测（没真把自己查到 403）；macOS / Linux 的 `open` / `xdg-open` 分支本地无环境。

## 0.6 2026-11-12 issue #22：文稿参考线 + 美化吃掉分号

GitHub 上只剩一个开放式 issue（#22），里面两条都做了；用户补充的口径：**分号也吃掉**（用户
选 A）、参考线**不持久化**，且**长度要跟设置里的「字幕长度」关联**，拖动**按整字吸附**（线不能
插在字中间；标点、字母也是一个单位）。

**做了什么**：

- `crates/oneasr-core/src/subtitle/polish.rs`：中文语境下 `；` / `;` 与 `，` 同一条规则收成
  一个空格（纯英文行仍一字不动，`needs_polish` 已经先把它们挡在外面）。
  **网址里的 `;` 保留**：那是查询串分隔符（`x=1;y=2`、`;jsessionid=…`），吃掉会把链接拆开；
  复用 `?` 那套「往回扫到空白/汉字、见到 `.` / `/` 就算在链接里」的判据（`inside_url`）。
- `crates/oneasr-core/src/sentence_boundary/preset.rs`：新增公开的
  `subtitle_line_budget(preset_id, language) -> SubtitleLineBudget`。数字直接读语言 profile 的
  `source_limit` / `source_char_limit`（中日韩 16/22/28 字，拉丁 12/16/20 词 ×5.5），
  **壳不另写一份预算**。
- `crates/oneasr/src/ui/transcript.rs`：正文列画 1px 竖参考线；默认位置 = 上述预算换算的像素；
  按住线 ±6px 拖动，**按整字吸附**（`guide_unit`：中日韩 1em、拉丁 0.5em，与默认位置同一个步长）；
  下限 3 字、上限 160 字夹取；只存内存，不写 settings.json。
- 命中判定不走线的 hitbox：滚动层的命中层压在它后面，线自己挂 `on_mouse_down` 收不到事件
  （实测日志：只有外层容器收到）。改成容器 `on_mouse_down` 按「指针与线的距离」判定，
  并在行的点击里忽略这条带上的一次点击。

**真机点验**（release 重编，`--background` + 合成鼠标消息，不抢键鼠）：

| 项 | 结果 | 证据 |
|---|---|---|
| 默认位置跟设置 | 中文 standard（22 字 × 14px）= 308px；截图里线在客户端 x=492（容器左沿 120 + 序号列 64 + 308） | `target/issue22-guide-base.png` |
| 拖动 | 按住线拖到客户端 548 → 线停在 548，偏移 364 = **26 × 14** | `target/issue22-guide-dragged2.png` |
| 整字吸附 | 拖到 555（半格）→ 线跳到 562 = **27 × 14**，不落在字中间 | `target/issue22-guide-snap.png` |
| 点行不被当成拖动 | 线 ±6px 外的行点击照旧进入行内编辑 | `target/issue22-click-row.png` |
| 拉丁语言（真机） | 行语言 = English（`settings.json` 给 `"language":"en"`，媒体与文稿取自 `D:/mini_asr_data` 的 FLEURS en 样本 + 它的 reference 文本）：默认线在客户端 **x=800 = 184 + 88×7**（16 词 × 5.5 = 88 显示字符，每格 0.5em）；拖到 830 落在 **828 = 184 + 92×7**，与默认同一套网格 | `target/091-guide-latin2.png` / `target/091-guide-latin-drag2.png` |
| 分号 | 中文行里 `；` / `;` 变空格；**网址里的 `;` 保留**；纯英文行一字不动 | 单测 `semicolons_collapse_to_one_space_in_chinese_lines` / `semicolons_inside_urls_survive` + 新编的 CLI：`第一句；第二句` → `第一句 第二句`、`见https://a.co/x;y=1。` → `见 https://a.co/x;y=1`、`Hello, world; keep it.` 原样 |

验证：`cargo check / clippy -D warnings / fmt --check / test`（723 passed / 2 ignored、0 警告）、
`verify-i18n / verify-version --tag v2.0.0 / verify-motion` 与两个门禁自测、`git diff --check` 全绿。
四处断骨都验过：`snapped_guide_offset` 的 `round`→`floor`、`guide_offset` 的 em 乘错、
`subtitle_line_budget` 的 22→23、分号的 `inside_url` 守卫，均使对应单测变红。

**修过一处不一致**：拖动吸附原先用字体实测的 `'n'` 字宽（8px），而默认位置按 0.5em（7px）算，
两套步长不同源——拖一下就发现线在 8 的网格上、默认值在 7 的网格上。现在统一走
`guide_unit`（中日韩 1em / 拉丁 0.5em），默认与吸附同一个步长，并补了单测锁住。

**拉丁语怎么验的**（不需要跑 ASR、不需要模型）：参考线的换算只取决于 `task.language`。
给临时数据目录写一份 `{"language":"en"}` 的 `settings.json`，用 `D:/mini_asr_data` 里的一条
FLEURS en 音频 + 它的 reference 文本当同名 `.txt`，`--background` 启动后进文稿屏量像素即可。

**未验**：参考线拖动的**鼠标指针形状**（`col-resize`）在无 hitbox 后不再显示；键盘无法拖线。

**已知取舍**：一行里只要出现汉字，整行都按中文规则美化——所以「纯英文 后面接英文句;子」这类
中英混排行的英文分号也会变空格。这与逗号一直以来的口径一致（同一行同一套规则），不是新行为。

**踩过的坑（写进 §10 了）**：`target/release/oneasr-cli.exe` 不会跟着 `cargo build -p oneasr` 重编，
拿旧二进制验 CLI 行为会得出反向结论——这次差点把「CLI 已经修好」写成没验过的结论。

## 0.5 2026-11-12 关窗到托盘改为 Windows 真隐藏（用户拍板）

用户确认 #72 不是可以留着的降级：设置里的 `close_to_tray` 开关开 = 关窗收进托盘、任务继续；
关 = 直接退出。明确**只做 Windows**（macOS / Linux 保持最小化），并放行应用层直接调
OS API（不 fork、不改 vendor）。人声分离仍是产品移除，不回填。

**做了什么**：`crates/oneasr/src/shell.rs` 加 `close_action(bool)` 纯函数（单测 + 断骨）；
Windows 用原版 `Window: HasWindowHandle` 取 HWND，调 `ShowWindowAsync(SW_HIDE / SW_SHOW /
SW_RESTORE)`；`main.rs` 关窗回调按 `close_action` 分派，`tray.rs` 的「显示窗口」改走
`restore_window`（先恢复可见性再激活）。非 Windows 保持 `minimize_window()` /
`activate_window()`。`Cargo.toml` 把 `raw-window-handle 0.6` 加成 Windows 直接依赖
（已在 `Cargo.lock`，零新下载）。设置文案改回「关闭时隐藏到托盘」并如实标注平台差异。

**真机点验**（release 重编 1m34s；`--background` 启动 + Win32 消息，全程不抢鼠标键盘；
实例只按自己的 PID 收尾）：

| 项 | 结果 | 证据 |
|---|---|---|
| 开关可用 | 设置屏「关闭时隐藏到托盘」灰 → 青，状态栏出现「未保存」；关窗回调读的正是这份内存值 | `target/091-tray-switch-before.png` → `target/091-tray-switch-after.png` |
| 开 = 真隐藏 | WM_CLOSE（Windows 上等价点 × / Alt+F4）后 `IsWindowVisible=False`、`IsIconic=False`（不是最小化）；进程仍活，UIA 树仍 23 个元素（事件循环没停） | Win32 状态查询 + 进程查询 |
| 关 = 退出 | 另一实例保持默认关闭态，WM_CLOSE 后进程 GONE、HWND 不存在 | 进程 / HWND 查询 |
| 唤回可用 | 用与 `restore_window` 相同的 `ShowWindowAsync(SW_SHOW)` 恢复后 `visible=True`，界面正常重绘 | `target/091-tray-restored.png` |
| 日志 | `oneasr-error.log` 时间戳仍是 11-11 15:11，无新增 WARN / panic（托盘初始化失败会写 WARN） | 文件时间戳 |

验证：`cargo check / clippy / fmt / test`（717 passed / 2 ignored、0 警告）、
`verify-i18n.py` / `verify-version.py --tag v2.0.0` / `verify-motion.py` 与两个门禁自测、
`git diff --check` 全绿；断骨把 `close_action` 判断反转后单测变红
（`left: Quit / right: ToTray`），还原后全绿。

**未验**：托盘菜单「显示窗口 / 退出」的真实点击（系统托盘 shell surface 要抢前台，
违反「不抢输入」，理由见 §0.4）；隐藏期间跑一次真实转写（进程与事件循环存活是佐证，
不等于任务完成）；macOS / Linux 按用户决定不验。

下一步：§3.B 剩余按钮真机点验；托盘菜单唤回留给用户人工点一次。

## 0.4 2026-11-12 升级到 gpui-kit 0.9.1 后的真机冒烟

用户确认上一条提交 `b65126d` 的 review 后，要求补升级后的真机冒烟并更新交接记录，
明确只在本地提交、不推送。

**升级内容已在 `b65126d`**：`Cargo.toml` 钉 `=0.9.1`，`Cargo.lock` 里 25 个 `gpui-*`
crate 整批换版本与校验和（gpui-pre 0.3.11 → 0.3.12）；全仓文档的版本号、
`AGENTS.md` 的 vendor 描述、`transcript-alignment-design.md` 里「不做输入框」的理由
一起跟现状对齐，删掉无引用的 `docs/titlebar-handoff.md`。**没有改 .rs 源码**。

**本轮冒烟**：`cargo build -p oneasr --release --offline` 重编 3m13s（日志里
0.3.12 / 0.9.1 全部重编，退出码 0）；用 `--background` + `scripts/backstage/`
后台点验，全程不抢鼠标键盘，实例只按自己的 PID 收尾。

| 项 | 结果 | 证据 |
|---|---|---|
| 启动 / 七屏 | 队列 / 文稿 / 热词 / 统计 / 历史 / 设置 / 指南 都能开；侧栏切换后 UIA `canvas` 名字逐屏对应（统计屏 430 个元素） | `target/091-*-wide.png`、`target/091-*-compact.png` |
| 两个视口 | 默认窗口 1196×768 与紧凑 896×568 各七屏截图，空态 / 1 条历史 / 22 次统计等真实数据都无溢出 | 同上；`091-stats-wide.png`、`091-settings-compact.png`、`091-guide-wide.png` |
| 浮层定位 | 历史「全选 → 导出」Popover 挂在按钮下方，SRT / TXT / ASS 与取消 / 导出都在视口内（打开时 UIA 元素 29 → 35，Esc 后浮层元素消失） | `091-history-popover.png`、`091-history-esc.png` |
| 窗口动作 | minimize / maximize / restore 三条 `delivered_verified`；恢复后仍是 1196×768 | `091-window-restored.png` |
| 日志 | `oneasr-error.log` 时间戳仍是 11-11 15:11，冒烟期间无新增 panic / 错误 | 文件时间戳 |

验证：`cargo check --locked --offline --workspace --all-targets`（0 警告）、
`cargo clippy --locked --offline --workspace --all-targets -- -D warnings`、
`cargo fmt --all --check`、
`cargo test --locked --offline -p oneasr-core -p oneasr`（716 passed / 2 ignored）；
`verify-i18n.py` / `verify-version.py --tag v2.0.0` / `verify-motion.py` 与两个门禁自测、
`git diff --check` 全绿。

**未验**：自绘标题栏的拖动与三个 NC 按钮（后台 PostMessage 代按不了，UIA 树里也无可访问名）、
托盘图标与菜单（shell surface 要抢前台，违反「不抢输入」）、文件对话框实际选文件 / 目录、
动效 reduce-motion 三平台切换、§3.B 剩余按钮逐条点验、macOS / Linux。
**一次异常**：首个实例 PID 10156 在指南屏截图后消失，无崩溃日志、无 WER 事件；
重启后切到指南屏仍存活，未复现，原因未定，留真机观察。

下一步仍是 §3.B 手动点验（用户在场）；#78 的 7 步 tour 是否用三步指南替代仍需用户拍板。

## 0.3 2026-11-11 统计屏改版 + 全局动效接线（用户新指令）

用户看过导出的应用后提了两点：

1. 统计屏太丑，统计项的 UI/UX 动效要有；
2. 动效应该贯穿整个项目，并先查官方最佳实践。

先查了 **gpui-kit 官方 Animation Guide**（<https://gpui-kit.com/docs/animation>）：

- 三层动效：GPUI `AnimationExt::with_animation`（固定播放，自动尊重
  `App::reduce_motion`）；Base motion（可重定向的 `transition` / `spring` /
  `Presence` / `Keyframes`）；组件主题的 motion tokens；
- 选择依据是"谁拥有变化的值"：一次性进场用第一层，可被打断的选择器才用第二层；
- ID 稳定才保播放；换 ID 才重播；reduce-motion 下一次性的直接给终态。

**`247221a`（上一条）**：转写/对齐模型平铺（四档 + 两档），添加文件支持
TXT/SRT 并按文件名自动配对，宽屏设置状态栏贴右沿。

**`10e4c68`（统计屏 + 动效）**：

- 统计屏从"十二项指标铺两行的表格"改成仪表盘：hero 卡（总计 + 日均 + 三项速览）、
  三张分组指标卡（任务 / 产出 / 效率）、年度热力图 + 当年摘要（活跃 / 最长连续 /
  最忙一天）、近 30 天趋势（2/3）+ 本次会话（1/3）、三张分布卡（按月 12 根柱、
  按星期 7 根柱、语言堆叠条 + 图例）。月份/星期标签的悬停卡给精确值。
- 修掉年度低数据时 `.flex_1()` 在纵向 body 里吃掉空白、把"查看全年"下面撑出
  一大块灰色空区的问题；现在全年热力图常驻，不再需要展开按钮。
- 动效：`design/motion.rs` 新增 `STAGGER_STATS`（20ms）与 `enter_after(delay)`
  （把等待压进同一条缓动曲线，不另排定时器）。统计屏 5 个模块一次性淡入、
  最多错开 80ms（总 ≤260ms）；30 天/按月/按星期柱从 0 长到值；热力图整体淡入；
  内容屏切换与设置分区各 240ms 淡入（不位移）；全部走 `with_animation`，
  reduce-motion 直接终态；数字仍然不做滚动计数。
- 文档：`docs/design/motion.md` §3 + 新增 §3.1（数据进场的例外、官方来源、
  reduce-motion、数字不滚动）；`docs/design/visual.md` §3.5（统计卡片布局）；
  README 的统计/设置截图与 alt 同步。
- 真机截图：`target/stats-final-top.png`（1936 顶部）、`target/stats-final-bottom.png`
  （滚动后的趋势与三张分布卡）、`target/settings-final-1936.png`（模型平铺 + 右栏贴边）。

验证：`cargo test --locked --offline -p oneasr-core -p oneasr` = **716 passed / 2 ignored**；
`cargo fmt --all --check`、`cargo clippy --locked --offline -p oneasr-core -p oneasr
--all-targets -- -D warnings`、`verify-i18n.py`、`verify-motion.py`、`verify-version.py`
全绿。未验：系统文件对话框的实际多选（后台无法代选文件）；动效的 reduce-motion
三平台真机切换；统计屏在 896 宽以下的三列塌缩只做了代码路径，未截图。

下一步：80 条契约的手动 §3.B 点验（用户在场）；#78 的 7 步 tour 是否要用 3 步指南
替代仍需用户拍板；把同一套"内容屏淡入 + 数据一次性进场"推广到历史/文稿的列表。

## 0.2 2026-11-11 功能优先（用户新指令）

用户明确：**先把该实现的功能全部实现好，UI/UX 之后再用 gpui-kit 原生组件打磨**；
同时**去掉人声分离**（Demucs）、先补 #64。已提交：

- **`ba3205a` 壳层移除 + SenseVoice**：GUI/README/契约去掉人声分离
  （`Task.vocal_separation`、队列 chip、设置 Demucs 目录、`DirTarget::Demucs`、
  runner 的 `--vocal-separation`、统计 KPI、i18n 文案）；热词屏新增
  `DownloadTarget::SenseVoice` 与 48px 就绪条（下载 / 进度 / 取消），设置模型页也有
  下载行。
- **`57c5c55` core/CLI 也删干净**：`engine/local/demucs.rs`、
  `demucs-core` 依赖、`ModelId::HtdemucsFt` / `ModelKind::Demucs`、
  `Settings.vocal_separation` / `demucs_model_dir`、`AsrStage::Separating`、
  `--vocal-separation` / `--demucs-model-dir`、`status` 的 demucs slot 与 catalog 条目、
  统计 `sep` 字段、`deny.toml` 的 allow-git 条目、i18n 文案。产品与代码里不再有入口。
- **`0f44014` 更新队列截图**：README 不再展示已移除的「分离」chip。
- **`db1039b`（#64）**：`Settings::load_with_report()` / `HotwordStore::load()` 的报告不再
  丢弃 —— 读不了 / 解析不了时状态栏常驻一句「设置读取失败，已用默认值启动；详情见
  日志」，并把路径、`found`、`read_error` / `parse_error`、`repairs` 写进
  `oneasr-error.log`；normalize 的目录自愈与旧配置迁移只记日志，不报常驻错。
  真机验证：临时数据目录放 `{ bad json`，启动后底栏出现该提示，日志有
  `settings load report: ... parse_error=...`（截图 `target/after-load-report.png`）。
- **本条：补回旧壳能力**：设置模型页的 int8 量化开关（尺寸轮换保留量化状态）、
  热词屏的默认组 / 「新任务默认用热词」、完成行悬停的实时倍速、状态栏提示点击复制、
  托盘 tooltip 跟随阶段、Esc 关闭热词改名 / 历史导出 / 文稿行内编辑（改名按既有约定提交）。
  真机：`target/after-quant-on.png`（int8 选中、路径切到 int8、未保存）、
  `target/after-default-on.png`（默认组）、`target/esc-before2.png` → `esc-after2.png`、
  `target/after-copy-before.png` → `after-copy-after.png`。

- **本条（#39）**：`HotwordGroup` 增加 `language`（空 = 不限，`zh` / `en` 为标签，
  老 `hotword.json` 缺字段按不限读）；新任务默认组、行内热词菜单、`resolve_run`
  都按源语言过滤，组换语言时已绑定的不匹配行立即解绑；热词屏加“适用语言”
  三档（不限 / 中文 / English）；CLI 点名一个不匹配的组会报错退出 2，不静默忽略。
  真机截图 `target/after-group-language-zh.png`（中文选中、未保存）。

验证：`cargo test --locked --offline -p oneasr-core -p oneasr` = 713 passed / 2 ignored
（core 553 / CLI 47 / 壳 86 + 集成 27）；clippy `-D warnings`、`fmt --check`、
`cargo check --locked` 干净；`verify-i18n.py` 通过；真机截图
`target/after-remove-separation-queue.png`、`target/after-sensevoice-hotwords.png`、
`target/after-sensevoice-settings-models.png`、`target/after-load-report.png`、
`target/after-quant-on.png`、`target/after-default-on.png`、`target/esc-after2.png`、
`target/after-copy-after.png`、`target/after-group-language-zh.png`。

下一批：80 条逐条验收 → UI/UX 打磨（gpui-kit 原生组件）。

## 0.1 2026-11-11 同步自 master 的两个核心修复（已提交）

分叉点 `fdc8d08` 之后 master 只多了 3 个提交，其中两个和 UI 无关、gpui-kit 一直缺：

- `156fd9b` **文稿编码契约**（cherry-pick master `33cfc27`）：新增
  `crates/oneasr-core/src/text_decode.rs`，文稿「字节 → 文字」只走这一层，契约是
  **看不懂就失败**：BOM（UTF-8 / UTF-16 LE·BE，UTF-32 拒绝）→ 无 BOM 含 NUL 判非文本
  → 严格 UTF-8（截断拒绝）→ 最后 GB18030 兜底；`Transcript.encoding` 记录按哪种编码
  读的，`read_transcript` 返回 `TranscriptError`（文案按语言在展示时取）。
  依赖只把 `encoding_rs` 提成直接依赖（原本就在依赖图里）。
- `4805604` 壳侧跟上上一条：三处测试构造的 `Transcript` 补 `encoding: None`，两处
  `Notice::error` 改 `err.to_string()`。等价于 master `8de6789`，但按 gpui-kit 的文件重写。
- `94f6051` **字幕按首末字取时间**（取 master `0562756` 的 `sentence_boundary` 三件套）：
  `LineSpan` 从词下标改为字符下标、新增 `CharStream`，修掉「文稿每句按原文断句，
  但文本落后于声音」的累积偏移；master 实测 64/243 条延迟 >50ms、最大 +2.74s。
  master 那份提交里的版本号 / README / `docs/release-notes/v1.4.1.md` 属于 1.4.x
  线，**没有搬**。

当前门禁：八条全绿，测试 **713 passed / 2 ignored**（原 690 / 2；新增 47 条来自上面两个
提交的测试）。真机抽验：GBK 文稿 `transcript inspect --json` 输出
`"encoding":"gb18030"` 且正文正确，并给出「按 GB18030 读取」的提示行。

## 0.0 2026-11-07 接手后的变更（用户当面拍板，已提交）

**产品决策（覆盖旧契约）：**

- **队列不再有多选**：删掉「多选 / 开始所选 / 删除所选」。批量操作改由历史屏承担。
- **文稿屏不展示时间码**，也不再提示「原时间轴已丢弃」：它只是文本编辑 / 打轴输入，
  上传 SRT 也只取文本；`features.md` #30 已按这条修订。
- **热词不再要「导入词表」**：页面常驻一个输入框，中英文逗号 / 换行批量添加，
  Enter 或「添加」提交后清空、不收起；可直接粘贴一整列词。

**新增：历史屏（侧栏第 7 项）**

- `{app_root}/history/<时间>-<文件名>/`：`meta.json` + 当时真实产物（srt/txt/ass）
  + `timeline.json`；**只留成功任务**；已在 `.gitignore`。
- 界面删除条目 → 同步删目录（二次确认，不可撤销）。
- 搜索（文件名 / 源路径 / 日期）、全选 / 多选、按格式导出到手动选择的目录；
  同名自动加序号；缺 TXT 时从 SRT/ASS 派生，**不伪造时间轴**。
- 实现：`crates/oneasr/src/history.rs` + `ui/history.rs`；存储与导出都有单测。

**视觉统一（本轮一并做掉）：**

- 颜色不再跟随默认主题（shadcn neutral 的 `accent` 是浅灰）：`design::ink` 改为读
  `design/tokens::color`，青绿 accent + 三档灰 + 三档线，与 `visual.md` §1 一致。
- 队列 / 文稿 / 统计空态去掉整块灰底；统计热力矩阵铺满宽度、空格子变淡，
  悬停只加 accent 细环并显示当天明细（不再把空格子填成高热度色）。
- 统计 KPI 去掉竖分隔线，英雄数字不再重复「活跃 N 天」。

**验证边界：** 七条门禁全绿（683 passed / 2 ignored）；`--background` 真机跑通一次
转写并生成历史条目，历史屏勾选 / 导出面板 / 删除同步删目录点过。未验：macOS / Linux
真机；导出目录选择器实际选目录（系统模态，后台无法代选）。

**还没做的：** 80 条契约进度表仍未逐条回填；#39 热词组与语言绑定需要 core 增加字段
（未获批准）；欢迎 tour（旧契约 #78 的 7 步）未做；设置屏「大灰托盘」设计债仍在；
Esc 浮层栈与完整键盘导航未做。

## 0. 接手第一步（10 分钟）

**先读这四份，别跳：**

| 文件 | 为什么必须读 |
|---|---|
| 本文 | 现状、待办、坑、设计约束、真机操作方式 |
| `docs/design/features.md` | **80 条功能契约（§1）+ 12 条行为契约（§2），唯一判据** |
| `docs/design/visual.md`、`screens.md` | 改 UI 必须遵守的视觉与分屏规格 |
| `docs/design/motion.md` | 动效常量与文档由门禁绑定，改一边必须改另一边 |

**再跑这几条，确认起点是绿的**（`cd /d/OneAsr-gpui-kit`，`--offline` 必须带）：

```bash
cargo check  --locked --offline --workspace --all-targets          # 0 警告
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test   --locked --offline -p oneasr-core -p oneasr           # 690 passed / 2 ignored（壳 81 / 1）
python scripts/verify-i18n.py
python scripts/verify-version.py --tag v2.0.0
python scripts/verify-motion.py
cargo fmt --all --check
```

有一条红就先修到绿，不要带着红基线改 UI。

> ⚠️ **别去找"未提交的改动"**：`git status` 现在是空的。本文旧版写过"有一批未提交改动"，
> 那是 11-06 的状态，已提交，那段描述作废。

## 1. 一句话现状

OneAsr 已从 Electron / 旧 GPUI 壳重写成**纯 Rust + gpui-kit 0.9.1** 的单一桌面应用，版本 **2.0.0**。
七屏（队列 / 文稿 / 热词 / 统计 / 历史 / 设置 / 指南）全部接完、界面文案全双语、便携包 64.9 MB 能打包并跑通真实转写。
**UI 打磨与 P0–P2 评审项已完成；没完成的是「80 条功能契约逐条核对」和「剩余按钮真机点验」。**

## 2. 仓库与分支

| 项 | 值 |
|---|---|
| 工作目录 | `D:/OneAsr-gpui-kit`（git worktree，分支 `gpui-kit`，直接提交，不走 PR） |
| 主仓 | `D:/OneAsr`（`feat/electron-ui` 旧线，**绝对不要动**） |
| 版本 | `Cargo.toml` → `[workspace.package] version = "2.0.0"`（唯一出处） |
| 便携包 | `release/OneAsr_2.0.0_windows_portable.zip`（64.9 MB，11-07 09:22 重打） |
| 设计文档 | `docs/design/{README,visual,motion,screens,architecture,features}.md` |
| 发布说明 | `docs/release-notes/v2.0.0.md`（双语，已写好） |
| 引擎 | `crates/oneasr-core`（37k 行、609 tests；**一行都不要改**，壳只调用） |
| 壳 | `crates/oneasr`（`main.rs` / `app/` / `ui/` / `design/`；57 tests） |

最近的关键提交（交接文档的重写提交在它们之后；最新一条以 `git log -1` 为准）：

```
84c4da0 docs(handoff): 补热词屏与便携包解包开屏的点验记录
f482abf fix(hotwords): 空组提示不再让人以为只能导入，加词入口与词数左沿对齐
38e6a8c feat(ui): 按设计评审落地 P0–P2，统计屏重做并补回旧版功能
fafea2e fix(ui): 队列行可分辨、动作收敛、破坏性操作可撤销、语言直选与空态重做
6020878 docs: 交接说明 —— 状态、待办、门禁、坑，以及 80 条功能对齐契约
```

## 3. 下一步做什么（先把官方迁移收尾，再按顺序做这三件）

### 3.A 官方组件迁移（2026-11-07，进行中）

已完成：`Root` / `Theme` 投影 / `Scrollable` / `Popover`（历史导出）/
`AlertDialog`（历史删除）/ `Checkbox`（输出格式）/ `Progress`（下载）/
`ButtonGroup`（设置 Tab 与全部分段控件）/ `Slider`（分块时长）/
`DataTable`（历史列表，6ac46fb）。

**队列 `List` 试过但回退了**：把队列行放进官方虚拟 `List` 后，行内的
`DropdownMenu` / `Popover` 触发按钮（语言、热词组、更多）点不开——UI 树里
没有新的 popover root，`Button::dropdown_menu` 和 UIA press 都一样。同一套按钮
在非虚拟列表里正常。因此队列暂时保留自定义行 + `Scrollable`；不要在没解决
“虚拟列表内 popover 定位”之前再迁。历史 Table 没有这个问题（表格用固定行高，
没有行内 popover）。

### 3.A2 主线：80 条功能契约逐条核对（代码层 77 / 80；手动待）

**为什么这是主线**：UI 好看不能替代功能。判据不是印象，是 `docs/design/features.md`
§1.1–§1.10 的 80 条，每条都有「来源（G/E/C）」与「验收」两列。**80 条全绿才算 parity 完成。**

标签含义：**G** = 旧 GPUI 壳有 · **E** = Electron 线有 · **C** = core / CLI 提供。
标 G+E 的两边都有、语义必须一致；**只标 E 的是 Electron 补齐而旧壳没有的 —— 也要做**，
不许用"旧壳没有"当理由略过。

**怎么做一条：**

1. 读契约的「功能 / 来源 / 验收」三格，明确"行为等价"到底指什么。
2. 到代码里找实现（见 §5 文件地图）。有单测就跑；没有就补一个。
3. 验收写「手动」的，在真机窗口里点一遍（§7，全程后台，不抢鼠标键盘）。
4. 留证据：**单测名 / 截图路径 / 手动步骤与结果**，三者至少一项。**"看起来做了"不算过。**
5. 做完一条就记进下表（或 commit 正文），别攒到最后一次性补记录。

**进度表**（每核对完一条，把编号写进「已核对」，「发现的缺口」写缺什么）：

> **口径**：下表是 2026-11-11 的**源码 / 单测层**核对，证据在代码注释与测试名里；
> 验收列写「手动」的仍未全部真机点验（§3.B），所以不能当作“80 条全绿”。
> #9 / #18 已由用户取消；#72 Windows 已真隐藏（其它平台按用户 2026-11-12 的决定保持最小化）；
> #78 仍是部分实现。

| 节 | 编号 | 条数 | 已核对 | 发现的缺口 |
|---|---|---|---|---|
| §1.1 导入 | 1–6 | 6 | 6/6 | 无；#5 的并发闸门 = core `PROBE_WORKERS = 2` |
| §1.2 队列行 | 7–19 | 13 | 11/11（#9/#18 取消） | #9 人声分离 / #18 多选由用户取消；#19 视觉状态只到截图 |
| §1.3 运行 | 20–28 | 9 | 9/9 | 无；串行 / 取消 / 门禁 / 批量汇总都有单测 |
| §1.4 文稿 | 29–36 | 8 | 8/8 | #30 时间码列按用户取消；#34 行内编辑保存已补 |
| §1.5 热词 | 37–41 | 5 | 5/5 | #39 组语言、#41 SenseVoice 条已补 |
| §1.6 模型与下载 | 42–49 | 8 | 8/8 | 三角色（Demucs 移除）；SenseVoice 下载已补 |
| §1.7 设置 | 50–64 | 15 | 15/15 | #64 状态栏提示 + 日志已补；设置屏内“重试”面板未做 |
| §1.8 统计 | 65–69 | 5 | 5/5 | 无；趋势满格已写“≥1 小时” |
| §1.9 系统与壳 | 70–77 | 8 | 8/8 | #72 Windows 真隐藏到托盘（见 §0.5）；托盘「退出」不受开关影响；三端一致按用户决定不追 |
| §1.10 引导 | 78–80 | 3 | 2/3 | #78 只有三步指南，E 的 7 步 tour 未做 |
| **合计** | 1–80 | **80** | **77/80**（+2 取消，1 部分） | 手动验收仍待 §3.B |

> 核对前先看 §8 的「主仓功能对比」，那里已经点出了一批明确缺口，能少走弯路；
> 但那张表是 11-06 的只读盘点，**不能代替逐条核对**。

### 3.B 剩余按钮真机点验（用户最在意）

已经点过的见 §9，别重复。**还没点过的**（点一个划一个）：

- 队列：⬜ 停止转写 ⬜ 全部开始（多任务）⬜ 应用到全部 ⬜ 打开输出文件
- 文稿：⬜ 选择文稿 ⬜ 智能断句 ⬜ 美化 ⬜ 重新读取 ⬜ 移除文稿 ⬜ 上一条 / 下一条 ⬜ 返回队列
- 热词：⬜ 新建词组 ⬜ 导入词表 ⬜ 保存 ⬜ 改名（Enter 与失焦两种）⬜ 删词 ⬜ 删组 ⬜ 切组
- 设置：⬜ 五个分页 ⬜ 保存 ⬜ 放弃 ⬜ 恢复默认 ⬜ 复制路径 ⬜ 四个「选择目录」
  ⬜ 推理后端分段 ⬜ 输出格式互斥 ⬜ 模型行下载与取消
- 指南：⬜ 选择模型目录 ⬜ 去设置 ⬜ 设置输出 ⬜ 添加文件
- 托盘：✅ 勾上 `close_to_tray` 后关窗 → 窗口真隐藏、进程存活（§0.5，用 WM_CLOSE 代点 ×）；
  ⬜ 托盘菜单「显示窗口」/「退出」的真实点击（系统托盘要抢前台，需用户人工点一次）
- 键盘：⬜ Tab 顺序 ⬜ Esc 关浮层 / 取消改名 ⬜ Enter 提交 ⬜ 可点元素都有 accessible name

规则：

- 每个问题**当场修、修完再验**，不要最后一次性修一堆。
- 记录写进 §9，格式「按钮 → 预期 → 实际（通过 / 修了什么）」。
- 文件对话框（添加 / 加文稿 / 选目录）在后台**无法代选文件**（系统模态）：只验
  "能打开、取消能归位"，选文件本身请用户人工走一遍。**不要为了验它去抢鼠标键盘。**

### 3.C 已知功能缺口（只优化、只增加，绝不砍功能）

按优先级：

1. ✅ 每行热词组选择（已做；换到不支持热词的语言自动清绑定。**组本身的语言标签需要 core 字段，未做**）
2. ✅ 用时明细（完成行显示总用时，悬停看每阶段）
3. ✅ 文稿行内编辑并保存回文件（锁定态拒绝；SRT 保留原时间轴）
4. ✅ 任务日志：打开 / 清空 / 定位（设置 · 系统）
5. 🟡 Esc 浮层（热词改名 / 历史导出 / 文稿行内编辑）已接；队列 ↑/↓/Enter/Delete 已接；文稿行 / 热词 chip 可 Tab 聚焦；修饰键与完整 Tab 顺序仍待真机
6. ❌ 文稿时间码列 —— **用户 2026-11-07 明确取消**（文稿只关心文本）
7. ❌ 队列批量勾选 —— **用户明确取消**；历史屏已提供全选/多选导出；「全部停止」已补
8. ✅ 统计热力格 hover 明细（趋势柱同）
9. ✅ 设置屏改 280px 标签列 + 控件列的两栏表单；与其余屏的列表 + 1px 分隔线一致（`polish-settings-models2.png`；紧凑 896×568 `polish-settings-compact.png` 无溢出）

> ⑥ 的难点：core 的 `StagedTranscript` 只留文本，时间码要靠源文件重新解析。
> **`crates/oneasr-core` 是"不要改"的**：先在壳里想别的办法（例如读源 `.srt` / 调 CLI）；
> 确实必须动 core，**先问用户**，别擅自改。

**需要用户拍板、别自己定的三件事：**

1. `features.md` §6 的开放项：重复加入同一路径是否去重、是否加单实例锁、文件夹拖入递归深度。
2. 文稿时间码列如果必须动 `oneasr-core`（契约要求时间轴，而 core 现在只留文本）。
3. 任何"砍功能换简洁"的方案 —— 用户明确要求**只优化、只增加**。

## 4. 已完成的（别重做）

| # | 做了什么 | 关键点（别改回去） |
|---|---|---|
| 1 | 字号收敛三档 | `fs::{META 12, BODY 14, SECTION 20}` + 数字 `FIGURE 28`；`CELL` / `PILL` / `TITLE` 已删，别加回来 |
| 2 | 队列行三者可分辨 | 选中行 `accent_soft`；状态胶囊与「文稿 · N 行」按钮加 1px `ink.control`（从主题 `muted_foreground` 派生）；非选中行 hover 只降到 `ink.bg` |
| 3 | 行动作收敛 | 📁 / 🗑 收进行尾 `⋯`；行内只留 ▶/停止 + 状态 + 文稿入口；「加文稿」直接开文件对话框，不跳屏 |
| 4 | 破坏性操作可撤销 | 清空 / 删行 / 移除文稿 → 5 秒快照撤销；过期由 100ms 消息泵清；两个单测做过断骨 |
| 5 | 语言直选 | 11 种下拉、当前项打勾、可键盘操作；不再轮换 |
| 6 | 指南与空态 | 指南 = 一条列表 + 1px 分隔线 + 序号；空态去掉虚线框，改 `raised` 底 + 大号文字 |
| 7 | 统计屏重做 | 12 项 KPI、365 格热力（月份/星期刻度）、近 30 天趋势、按月/星期/语言、本次会话；全部来自账本已有字段，无假数据 |
| 8 | 只增不减补回 | 热词手动加词、设置常驻保存入口、应用到全部、打开输出文件、批量结束汇总 |
| 9 | 动效真的接线 | 行到达淡入 / 状态栏提示 / 撤销条；只引用 `design/motion.rs` 常量；`verify-motion.py` 会查 |
| 10 | 交接收尾 | 便携包重打、解包 `--run` 跑通；`deliverable_count` 按格式数条目（修掉 SRT 3 倍虚高） |

另外两处**容易再犯的坑**已经修了，别改回去：

- 六屏外面那层 wrapper 必须 **`.flex_1().min_h_0().w_full().flex()`** —— 漏 `.flex()` 会让子元素的
  `flex_1()` 全部失效，之前导致 5 个屏"看起来是空的"。
- 主题里 `raised` 与 `accent_soft` 都是 `t.secondary`，所以"把选中色改成 raised"是无效的；
  三者可分辨靠的是给胶囊加 `ink.control` 描边，不是换底色。

> 统计屏 hero 显示的是**媒体时长**（`media_sec`），KPI 里的「处理耗时」是墙钟时间，
> 两个数不相等是正常的（14 秒媒体跑了 59 秒），别当 bug 去"修"。

## 5. 文件地图（改哪找哪）

| 想改什么 | 去哪 |
|---|---|
| 启动参数 / 窗口 | `crates/oneasr/src/main.rs`（`--screen <name>`、`--run <media>`；142 行 `cx.activate(true)` 启动会激活一次窗口） |
| 应用状态 / 消息 / 撤销 / 提示 | `app/mod.rs`：`OneAsrApp`、`Msg`、`apply()`、`start_pump()`（100ms）、`UndoState`、`Notice`、`deliverable_count()` |
| 单任务状态机 / 行格式化 | `app/task.rs` |
| CLI 子进程 / 事件流 | `app/runner.rs` |
| 七屏 | `ui/{queue,transcript,hotwords,stats,history,settings,guide}.rs` |
| 外壳 / 侧栏 / 标题栏 / 状态栏 | `ui/chrome.rs`；屏幕枚举与六屏包装在 `ui/mod.rs` |
| 颜色 / 间距 / 字号 | `design/tokens.rs`（`ink`、`space`、`fs`、`radius`、`size`）+ `design/mod.rs` 的 `ink(cx)` |
| 动效 | `design/motion.rs`（UI 层只许引用常量，不许裸写毫秒/曲线） |
| 文案 | `i18n.rs`（`Str::new(zh, en)` + `t()`，带参数的写 helper） |
| 功能契约 | `docs/design/features.md` |
| 后台点验工具 | `scripts/backstage/`（启动 / 点击 / 截图 / 重绘，全程不抢焦点） |
| 门禁脚本 | `scripts/verify-{i18n,version,motion}.py` + 两个 `test_verify_*.py` 自测 |

## 6. 门禁（一条不能少）

```bash
cd /d/OneAsr-gpui-kit
cargo check --locked --offline --workspace --all-targets      # 0 警告
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --locked --offline -p oneasr-core -p oneasr        # 666 passed / 2 ignored（壳 57 / 1）
python scripts/verify-i18n.py                                 # 界面文案双语
python scripts/verify-version.py --tag v2.0.0
python scripts/verify-motion.py                               # 常量↔文档 + 业务层真的接线
python scripts/test_verify_motion.py                          # 动效门禁自己的断骨自测
python scripts/test_verify_i18n.py                            # 双语门禁自己的自测
cargo fmt --all --check
```

- `--offline` **必须带**：本机到 crates.io 的索引经常失败。
- **门禁要看真实退出码**：把输出管到 `tail` 会吞掉退出码，曾经因此打过一次假的「ALL GREEN」。
  要么不加管道，要么 `set -euo pipefail`。
- 改 UI 文案必须同步 `i18n.rs` 的双语表，否则 `verify-i18n.py` 会红。
- 改 `design/tokens.rs` 必须同步 `docs/design/visual.md`。
- 改 `design/motion.rs` 必须同步 `docs/design/motion.md` §2，且至少两个 UI 文件真的用上动画。
- 新增测试要**断骨验证**：把修复还原后测试必须变红，否则等于没写。

## 7. 真机操作手册（Windows）

**编译 / 运行**

```bash
cargo build -p oneasr --release --offline        # 约 50-60 秒
# 先杀进程，否则 exe 被占用会 "拒绝访问 (os error 5)"
for pid in $(tasklist //FI "IMAGENAME eq oneasr.exe" //FO CSV //NH | awk -F'","' '{print $2}'); do taskkill //PID $pid //F; done
./target/release/oneasr.exe --screen <queue|transcript|hotwords|stats|settings|guide> [媒体路径]
```

- `--run <媒体>`：启动即开跑。`--screen` 有时会被文件参数顶回队列屏，**每次截图确认屏别**。
- `models` 是指向 `D:/OneAsr/models` 的 junction（**不要提交**）；没有它会显示「模型缺失」。

**后台工具（已入库，`scripts/backstage/`，说明见该目录 README）**

```bash
# 后台启动：窗口可见但不激活、压在最底层
pwsh -NoProfile -File scripts/backstage/start-bg.ps1 -AppArgs "--screen stats"
# 列 UIA 树 / 按名字点 / 发按键 / 点完截图
pwsh -NoProfile -File scripts/backstage/click-bg.ps1 -List
pwsh -NoProfile -File scripts/backstage/click-bg.ps1 -Name "全部开始" -Out target\after.png
pwsh -NoProfile -File scripts/backstage/click-bg.ps1 -Keys "ESC,TAB,ENTER"
# 只截图 / 让后台窗口重绘
pwsh -NoProfile -File scripts/backstage/shot-bg.ps1 -Out target\shot-x.png
pwsh -NoProfile -File scripts/backstage/wake-bg.ps1
```

输出 `printwindow=True 1196x768` 才对；出现 `160x28` 说明抓到的是最小化窗口，
先 `ShowWindow(hwnd, 9)` 恢复再截。

**点按钮的两种方式**：`scripts/backstage/click-bg.ps1`（PostMessage，够快）；
或 UIA 工具链 `find_roots` → `observe_ui` → `search_ui`/`expand_ui` 拿 `@eN` →
`act_ui(stateId, actions:[{action:"press",ref:"@eN"}], expect:{text:"...", timeoutMs:5000})`。
**每次动作后 stateId / UIA 树都会变**，必须重新 observe；拿旧 ref 去按会按到别的东西
（踩过一次：把窗口最小化了）。

**测试素材**

- `target/会议录音 2026-11-05.wav`（7 秒）+ 同名 `.txt`（4 行）
- `C:/Users/ADMIN/Videos/Donald Trump & Volodymyr Zelensky’s explosive White House fight IN FULL.mp4`
  （48 MB / 3:59，用户实测用的就是这个）
- 账本在 `{app_root}/stats.jsonl`，`--run` 一次写一条，统计屏才有数据。

## 8. 主仓功能对比（2026-11-06 只读盘点 `D:/OneAsr`）

Electron 源码在主仓提交 `39ff26a`（工作树当前没有 `apps/`，从 git 对象库只读检索），
旧 GPUI 壳在 `crates/oneasr/`。**结论：不是所有功能都实现了。** 原则是只优化、只增加，
绝不拿"简化"当理由砍掉旧版能力。这张表是线索，不是验收记录（验收仍以 §3.A 为准）。

| 域 | 旧实现有 | 新壳状态 |
|---|---|---|
| 导入 | 多选/拖放/同批同名配对/单行换文稿/探针并发闸门 2/拖文稿到某行 | 前 4 项 ✅；并发闸门、拖到某行 ❌ |
| 队列行 | 应用到全部、输出到文件/所在目录、用时明细、批量勾选、热词组按语言绑定 | 应用到全部 ✅、打开输出 ✅、打开目录 ✅、文稿/语言/分离 ✅；用时明细、批量勾选、热词组选择器 ❌ |
| 运行 | 串行/顺序/取消/阶段进度/锁定/门禁/批量汇总/失败原因/崩溃恢复 | 全部 ✅（批量汇总已补）；「删除运行中先停后删」还差一步 |
| 文稿 | 逐行/时间码/字数/断句/重读/移除/行内编辑保存/美化/格式约束 | 逐行 + 字数 ✅；**时间码列 ❌**、行内编辑保存 ❌；移除文稿已补撤销 ✅ |
| 热词 | 组增删改/词表编辑/语言绑定/与设置同次提交/粗转降级 | 组增删改 ✅、手动加词 ✅、落盘 ✅；语言绑定 ❌、降级说明部分 |
| 模型 | 四角色/下载取消进度/打开模型文件夹/重置配置/尺寸与对齐器切换 | 下载取消进度 ✅、尺寸切换 ✅；打开模型文件夹、重置配置 ❌ |
| 设置 | 五分区/保存放弃恢复默认/复制路径/选目录/诊断日志打开清理 | 前四项 ✅；日志打开与清理 ❌ |
| 统计 | 8 卡 / 30 天折线 / 90 天热力 / 语言条形 / 本次会话 / 悬停明细 | 已增强：12 项指标、365 格热力、30 天趋势、三列分布、本次会话；hover card ❌ |
| 系统壳 | 标题栏/托盘/关窗到托盘/崩溃日志/任务日志/复制文本/Esc 浮层栈/快捷键 | 标题栏/托盘/关窗/崩溃日志/复制路径/任务日志 ✅；Esc 浮层（改名 / 导出 / 行内编辑）✅；队列行键盘 ✅；修饰键与完整 Tab 顺序部分 |
| 引导 | 7 步 tour / 使用说明 6 tab / 跳过与 welcome_done | 指南屏三步 ✅；tour、使用说明、welcome_done ❌ |

## 9. 点验记录（2026-11-06 ~ 11-07，全程后台）

**方式（用户明确要求：不抢鼠标键盘）**：`CreateProcessW + SW_SHOWNOACTIVATE` 启动窗口并放
`HWND_BOTTOM`；点击与按键一律 `PostMessage`（`WM_LBUTTONDOWN/UP`、`WM_KEYDOWN/UP`）；
状态读 UIA 无障碍树；截图用 `PrintWindow(PW_RENDERFULLCONTENT)`。
脚本已入库：`scripts/backstage/{start,click,shot,wake}-bg.ps1`（用法与限制见该目录 `README.md`）。

**坑**：窗口放到底层后 GPUI 仍更新 UIA 树，但 DWM 画面停在最后一帧（截图不变、树已变）。
要抓某屏画面，用 `--screen <name>` 启动新实例抓初始帧；另外 `PostMessage` 前补一条
`WM_ACTIVATE` / `WM_ACTIVATEAPP` 消息，后台窗口才会继续吃输入。

| 按钮 / 动作 | 预期 | 实际 |
|---|---|---|
| 语言 chip | 一次选中的 11 项菜单 | 11 项全列、当前项打勾；点 English 后变 `识别语言：English` ✓ |
| `⋯` 菜单 | 展开两个低频动作 | 「打开所在文件夹」「删除这一行」都在 UIA 树里 ✓ |
| 删除这一行 | 行消失 + 可撤销 | 状态栏 `已删除这一行，可以撤销` + [撤销] ✓ |
| 撤销（删行） | 行回来 | `sample.wav · 待处理` 回来，状态栏 `已撤销` ✓ |
| 清空 | 队列空 + 可撤销 | `已清空 1 个任务` + [撤销]，队列空态无虚线框 ✓ |
| 撤销（清空） | 队列恢复 | 任务与选中行一起回来 ✓ |
| 侧栏六屏 | 落到对应屏 | 统计 / 指南 / 文稿 / 设置屏截图确认 ✓（后台树会滞后，以截图为准） |
| 指南屏 | 一条列表、状态只说一次 | `target/shot-final-guide.png` ✓ |
| 队列 / 文稿空态 | 无虚线框、tone step + 大号文字 | `shot-34-clear-undo.png` / `shot-final-transcript.png` ✓ |
| `--run` 真实转写 | `.srt` + `.timeline.json` 落盘、行变「完成」 | `output/sample.srt`（`嗯。` 0.02–1.04s）、`output/sample.timeline.json`（VAD 0–7s + words）落盘；`stats.jsonl` 1→2 行；UIA 读到 `sample.wav · 完成` ✓ |
| 热词屏 | 空组有加词入口、提示不自相矛盾 | 提示为「这一组还没有词」，「+ 加词」与「N 个词」左沿对齐；有改动才出现「未保存」✓ |
| 便携包解包跑一次 | 解包后能独立转写 | `target/portable-check2/`（新 zip 解出 + 模型 junction）`--run` 后产出 `output/sample.srt` / `sample.timeline.json`，账本 `cues:1`（修复前同一条字幕写 3）✓ |
| 便携包解包开某屏 | 与开发构建一致 | 解包目录 `--screen hotwords` 截图与 `target/review-hotwords.png` **逐字节相同**（同 hash），说明 zip 里就是最新构建 ✓ |
| 队列去多选（2026-11-07） | 顶条只剩 全部开始 / 清空 / 添加 | `--background --screen queue` 截图确认，多选/开始所选/删除所选全部消失 ✓ |
| 文稿去时间码 | 列表只有序号 / 正文 / 字数，无“原时间轴已丢弃” | `--background --screen transcript` 截图确认 ✓ |
| 热词批量粘贴 | 常驻输入框；逗号/换行批量添加；无导入按钮 | `--screen hotwords` 截图确认；`merge_hotwords` 单测覆盖中英文逗号/换行/去重 ✓ |
| 历史生成 | 成功转写后 `history/<条目>/` 落 meta + srt + timeline | `--background --run target\sample.wav` 后目录与 `meta.json` 确认（formats=[srt]，has_timeline=true）✓ |
| 历史导出面板 | 勾选后「导出（1）」→ 面板出现格式与「选择文件夹并导出」 | UIA 点 checkbox → 导出，expect 通过 ✓；目录选择器实际选目录未验（系统模态） |
| 历史删除同步目录 | 点两次「删除（1）」后 `history/` 为空 | 后台两次 PostMessage 点击后 `ls history` 为空 ✓ |
| 配色/空态/统计 | 选中行为浅青绿；空态无灰块；热力图铺满、悬停加环不改数据色 | 队列/文稿/热词/统计截图确认；悬停明细分未真机点（避免抢鼠标） |

### 2026-11-11 功能复核（本轮提交）

| 按钮 / 动作 | 预期 | 实际 |
|---|---|---|
| int8 量化 | 打开后模型 id / 目录切到 int8，未保存 | `target/after-quant-on.png`：`Qwen3-ASR-0.6B-int8`、目录切换、`权重不在位`、保存点亮 ✓ |
| 默认热词组 | 点「设为默认组」变「默认组」，保存点亮 | `target/after-default-on.png` ✓ |
| 组语言 | 「适用语言」三档；选中文后未保存 | `target/after-group-language-zh.png` ✓ |
| Esc 热词改名 | 浮层关闭（按既有约定提交） | `target/esc-before2.png` → `esc-after2.png` ✓ |
| 状态栏复制 | 提示右侧复制按钮；点后回执「已复制」 | `target/after-copy-before.png` → `after-copy-after.png` ✓ |
| `--run` 真实转写（Demucs 删除后） | 行变完成、SRT 落盘、用时 | `target/after-run-sample.png`：`sample.wav · 完成 · 用时 30 s`；`output/sample.srt` 含 `嗯。` ✓ |
| 全部停止 | 运行行回「待处理」，状态栏「已取消」 | `target/after-run-before-stop.png`（分段规划 29%）→ `after-run-stopped.png`（待处理 / 已取消）✓ |
| 设置两栏 / 侧栏分组 | 280 标签列 + 控件列；工作台 / 偏好分组 | `target/polish-settings-models2.png`；紧凑 896×568 `polish-settings-compact.png` 路径/按钮不溢出 ✓ |
| 队列空态 / 主按钮 | 空态抬一档底色；空队列时「添加」是唯一实心主按钮，有任务时让给「全部开始」 | `target/polish-queue-empty.png` / `polish-queue-one.png` ✓ |
| 热词元信息 | 默认组 / 新任务默认 / 适用语言压成一行，词表区上移；896×568 仍单行不溢出 | `target/polish-hotwords-meta.png` / `polish-hotwords-compact.png` ✓ |
| 统计趋势 / 本次会话 | 近 30 天占 2/3，本次会话 1/3；稀疏数据不再独占整行 | `target/polish-stats-trend.png` / `polish-stats-compact.png` ✓ |
| 文稿 / 历史空态 | 两者与队列同用 raised 底；无任务 / 无历史时给「去队列」真动作；历史表格贴边对齐 | `target/polish-transcript-empty.png`；历史当前有 1 条真实记录（`polish-history-empty.png` 实为表格态，未清空用户历史）✓ |
| 历史紧凑表 | 窗口 <1000 时文件名列 480→360，语言/时长列不被挤出视口 | `target/polish-history-compact2.png`（896×568）✓ |
| 文稿内容 / 紧凑 | 4 行文稿在 896 宽自动换行，序号与字数右沿对齐；工具栏不溢出 | `target/polish-transcript-content.png` / `polish-transcript-compact.png` ✓ |
| 默认启动 / 全屏队列 | 空态 560 宽 + 唯一实心「添加」，顶条添加降 ghost | `target/default-queue2.png` / `full3-queue.png` ✓ |
| 全屏设置 | ≥1500 显示右栏（三引擎就绪 / 配置文件），表单限宽 1120 | `target/full2-settings.png`；1180 无右栏 `default-settings.png` ✓ |
| 全屏指南 | 「开始使用」标题 + 980 步进列 | `target/full2-guide.png` / `default-guide.png` ✓ |
| 全屏文稿 | 列表限宽 1100（约 72 字度量），右侧留白 | `target/full3-transcript.png` ✓ |
| 全屏历史 | 文件名列 1000，语言/时长不被挤出 | `target/full2-history.png` ✓ |
| 全屏统计 | 低数据行内联，趋势 2/3 + 本次会话 | `target/full2-stats.png` ✓ |
| 全屏热词 | 内容限宽 1100；输入框 520→随宽至 720；896 自适应不溢出 | `target/full4-hotwords.png` / `polish-hotwords-compact2.png` ✓ |
| 设置输出 / 推理 | 推理滑块铺满控件列，max token 步进器回到 280 左沿；输出页与右栏同宽 | `target/default-settings-inference.png` / `full-settings-inference2.png` / `full-settings-output.png` ✓ |
| 队列键盘 | ↑/↓ 回绕选中；Enter 开始/停止；Delete 删行；Ctrl+O 添加；Ctrl+Shift+A 全部开始 | `target/kbd-queue-down1.png` / `kbd-queue-start.png` ✓；修饰键与 Delete 未在后台按（脚本无映射） |
| 文稿行 / 热词 chip 焦点 | tab_index + focus_visible；背景 Tab 焦点环可见 | `target/kbd-transcript-tab.png` ✓；Enter 激活在后台未稳定复现，留真机 |
| 侧栏键盘 | 7 项 nav 可 Tab、焦点描边；Enter/Space 进入；队列 Enter 不再抢侧栏 | `target/kbd-nav2-tab.png` / `kbd-nav2-enter.png` ✓ |
| 可访问名补全 | 推理 ±、分块滑块、历史行勾选都有可访问名；文稿行 / 热词 chip / 侧栏本来就有 | UIA 树与代码核对 ✓ |

**仍未验**：文件对话框实际选文件/目录（系统模态，后台不能代选）、悬停浮层（倍速 / 时序卡）、
托盘图标文字与三个平台的标题栏、崩溃日志制造 panic、#78 的 7 步 tour（未实现）。

**没点到的**：见 §3.B 的清单。文件对话框在后台无法代选文件，只验到"能打开、取消能归位"，
真机上仍需人工走一遍。

## 10. 已经踩过的坑（别再踩）

| 坑 | 说明 |
|---|---|
| **`find /` 会挂死** | 从文件系统根扫全盘，卡了 3 小时。找 crate 用 `ls "$USERPROFILE/.cargo/registry/src/"*/gpui-kit-0.9.1`（组件在旁边的 `gpui-component-0.9.1` / `gpui-base-0.9.1` 里） |
| **`background_executor().spawn()` 必须 `.detach()`** | 丢进 `let _ =` 等于**取消**。`pick_files` 就这么坏的：对话框从没出现，`picking` 永久卡住 |
| **对话框开关要能归位** | `picking` 只在对话框返回时清；用户取消也必须回一条消息（`Msg::{DirPicked,TranscriptPicked}` 的 path 已是 `Option`） |
| **别扫目录给文稿配对** | 用户明确要求：只有**同一次拖入**里有同名媒体与文稿才配对，不许去目录里找 |
| **UIA ref 过期** | 每次动作后重新 observe；旧 ref 会命中别的控件 |
| **exe 被占用** | 重编前先 taskkill |
| **CLI 二进制是旧的** | `cargo build -p oneasr` 只重编 GUI，**不会**重编 `oneasr-cli.exe`。验 CLI 行为前先 `cargo build --release -p oneasr-core --bin oneasr-cli`，否则拿老二进制得出的结论是反的（2026-11-12 踩过：以为分号已修，实际是旧 exe 的旧行为） |
| **CRLF 资料** | 仓库 `.rs` / `.md` 工作树都是 CRLF；改文件时按原样写回 |
| **门禁假绿** | `cargo clippy ... \| tail` 吞退出码，打印了「ALL GREEN」其实红的。用 `set -euo pipefail` 或看真实退出码 |
| **六屏 wrapper 漏 `.flex()`** | 会导致该屏子元素全部塌成一条灰横幅；包装 div 必须 `flex_1 + min_h_0 + w_full + flex` |
| **后台窗口不重绘** | 窗口放底层后 UIA 树仍更新，DWM 画面停在最后一帧。抓某屏用 `--screen <name>` 启动新实例抓初始帧，或先跑 `scripts/backstage/wake-bg.ps1`；`PostMessage` 前补 `WM_ACTIVATE` / `WM_ACTIVATEAPP` 后台窗口才继续吃输入 |
| **后台启动要带 `--background`** | `main.rs` 已实现：`focus: !background`，且只有前台才 `cx.activate(true)`；配合 `start-bg.ps1`（SW_SHOWNOACTIVATE + HWND_BOTTOM）才能全程不抢焦点。早期记的「开关没做」已过时 |
| 改完只在 Windows 跑过 | CI 只在 ubuntu 跑 `cargo test`，跨平台断言用 `join` 构造路径 |

## 11. 设计约束（用户明确要过的，违反会被打回）

- 侧栏窄而密：中文 96px（图标 20 + 两字标签），英文按标签实算（`size::sidebar_width`），
  绝不放宽成一排无名字图标。
- 一屏只有一个实心主按钮；状态胶囊用「浅底 + 深墨」，不用实心色块。
- 键盘动作零动画；UI 动效 ≤300ms，只引用 `motion::` 常量。
- 页面标题不在画布重复（侧栏已高亮）；顶条只放「返回/切换 · 当前对象名 · 该屏动作」。
- 队列列表贴边（与操作区之间只一条 1px 分隔线），不要卡片框。
- 所有控件必须有 accessible name（也是能 UIA 点的前提）。
- 字号只许三档文本（12 / 14 / 20）+ 数字 28，不许再加 13 / 15 / 11 这种差 1px 的档。
- 用户不喜欢：输入框套灰底/阴影、删除按钮常驻、改动前就显示「未保存」/「已保存」、
  列表被卡片框住、空态用虚线框、同一个状态说三遍。

## 12. 发版（等用户点头再做）

代码在 `gpui-kit` 分支，`master` 还是旧 Electron 线。发版 = push 分支 → 合 master →
`git tag v2.0.0` → push tag（触发 `.github/workflows/release.yml` 出三平台产物 + 建 Release）。
本机没有 Inno Setup（`ISCC.exe`），**installer 只能由 CI 出**，本地只出便携包。
