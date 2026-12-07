# OneAsr 隐式状态机清单与 TLA+ 形式化验证套件

本目录存放 OneAsr（`oneasr-core` + `oneasr` GUI）全库隐式状态机的 **TLA+ 数学验证模型**（Leslie Lamport, 1999），使用官方 **TLC** 模型检测器对并发交错、异步回调、取消/撤销、磁盘持久化与崩溃恢复路径进行穷举状态空间搜索。

## 验证模型一览

| 模型 | 覆盖代码 | 关键安全不变量 | `Mode = "buggy"`（修复前） | `Mode = "fixed"`（修复后） |
| :--- | :--- | :--- | :--- | :--- |
| `QueueRunnerSession.tla` | `app/{queue,runner,session,transcript,task}.rs` | 无僵尸 `Processing`、无空闲滞留 `Queued`、运行行不被覆写、行内编辑不悬空、失败不被绿色汇总覆盖、`index.json` 同步、重启不撞 ID | **违背（4 步反例）** | **0 错误（56,860 状态 / 8,845 独立状态 / 深度 14）** |
| `WorkStorePipeline.tla` | `oneasr-core/src/{asr,task,media,asr/model_check}.rs` | 半截 WAV 不复用、账本截断尾行修复不丢后续提交、坏 `manifest.json` 必清旧产物、热词粗筛按绝对下标对齐、VTT/JSON 输出门禁一致、模型校验缓存删目录后不假绿 | **违背（5 步反例）** | **0 错误（1,741 状态 / 240 独立状态 / 深度 10）** |
| `DownloadSettingsSetup.tla` | `oneasr-core/src/settings.rs`, `app/{download,settings,setup,mod}.rs`, `main.rs`, `tray.rs` | SenseVoice 自定义目录/重置不被 `normalize()` 反写、立即落盘失败必回滚、向导不悄悄提交设置草稿、下载中禁止改目录、重试/就绪清除旧错、多处脏态「去处理」不空转、无托盘不隐藏窗口、退出必清理托盘与下载 | **违背（4 步反例）** | **0 错误（4,804 状态 / 640 独立状态 / 深度 10）** |
| `HistoryMotionLifecycle.tla` | `app/history.rs`, `ui/{mod,chrome}.rs` | 单行删除确认取消不破坏原多选、连续任务切换进度补间不倒退、批次退出不闪现过期旧通知 | **违背（3 步反例）** | **0 错误（46 状态 / 18 独立状态 / 深度 6）** |

## 如何运行 TLC

需要 Java 17+ 与 `tla2tools.jar`（来自 [tlaplus/tlaplus](https://github.com/tlaplus/tlaplus/releases)）：

```bash
cd docs/tla
# 验证修复后模型（应当全部 0 错误）
java -XX:+UseParallelGC -cp /path/to/tla2tools.jar tlc2.TLC -deadlock -noGenerateSpecTE -workers auto -config QueueRunnerSession_Fixed.cfg QueueRunnerSession.tla
java -XX:+UseParallelGC -cp /path/to/tla2tools.jar tlc2.TLC -deadlock -noGenerateSpecTE -workers auto -config WorkStorePipeline_Fixed.cfg WorkStorePipeline.tla
java -XX:+UseParallelGC -cp /path/to/tla2tools.jar tlc2.TLC -deadlock -noGenerateSpecTE -workers auto -config DownloadSettingsSetup_Fixed.cfg DownloadSettingsSetup.tla
java -XX:+UseParallelGC -cp /path/to/tla2tools.jar tlc2.TLC -deadlock -noGenerateSpecTE -workers auto -config HistoryMotionLifecycle_Fixed.cfg HistoryMotionLifecycle.tla

# 复现修复前代码的最短反例（将 _Fixed.cfg 换成 _Buggy.cfg）
```
