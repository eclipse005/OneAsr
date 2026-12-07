# 后台点验工具（backstage）

给「不抢用户鼠标键盘」这一硬约束用的最小工具集：窗口能看见，但**不被激活、不置顶、不接管输入**。
只用于本机点验，不参与构建与 CI。

## 铁律

- 只用 `PostMessage` 投递消息；**禁止** `SetCursorPos` / `mouse_event` / `SendKeys` / `SetForegroundWindow`。
- 截图只用 `PrintWindow`；不抓全屏、不移动焦点。
- 文件对话框是系统模态，后台无法代选文件；只验「能打开 / 取消能归位」，选文件请人工走一遍。

## 用法

先构建（被占用时先 taskkill）：

```powershell
cargo build -p oneasr --release --offline
```

后台启动（窗口出现但不抢焦点，且压在最底层）：

```powershell
pwsh -NoProfile -File scripts/backstage/start-bg.ps1 -AppArgs "--screen stats"
```

列 UIA 树 / 按名字点 / 发按键 / 点完截图：

```powershell
pwsh -NoProfile -File scripts/backstage/click-bg.ps1 -List
pwsh -NoProfile -File scripts/backstage/click-bg.ps1 -Name "全部开始" -Out target\after.png
pwsh -NoProfile -File scripts/backstage/click-bg.ps1 -Keys "ESC,TAB,ENTER"
pwsh -NoProfile -File scripts/backstage/click-bg.ps1 -X 220 -Y 96 -Out target\row.png
```

单独截图 / 让后台窗口重绘：

```powershell
pwsh -NoProfile -File scripts/backstage/shot-bg.ps1 -Out target\shot.png
pwsh -NoProfile -File scripts/backstage/wake-bg.ps1
```

## 已知限制

- `shot-bg.ps1` 输出应为 `printwindow=True 1196x768`。出现 `160x28` 说明窗口是最小化状态。
- 窗口压到底层后，GPUI 会继续更新 UIA 树，但 DWM 画面可能停在最后一帧：**树是新的、图是旧的**。
  要抓某屏画面，用 `start-bg.ps1 -AppArgs "--screen <name>"` 起新实例抓初始帧，或先 `wake-bg.ps1`。
- UIA 的 ref 每次动作后都会变：先重新 `-List`，再按名字/坐标点。用旧坐标可能点到别的控件。
- `main.rs` 已有 `--background`：窗口 `focus: !background`，且只有前台启动才
  `cx.activate(true)`。配合 `start-bg.ps1 -AppArgs "--background --screen <name>"`
  即可全程零打扰；早期记的「没有这个开关」已过时。
