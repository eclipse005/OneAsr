# 字幕断句架构设计：硬边界、展示美化与时间补齐

> 2026-10-26 · 输入：issue #25 最后几楼（访谈中 `你们凌晨三点一起吃早饭？对。` 被并成一行；
> 作者确认「有标点的话应该换行」）。相关源码：`crates/oneasr-core/src/sentence_boundary/`、
> `crates/oneasr-core/src/timeline.rs`、`crates/oneasr-core/src/subtitle/{beautify,polish}.rs`。

## 0. 结论先写在这里

断句问题不是某一条“短句豁免”规则写宽了，而是**边界强度在流水线里被抹平**：
`semantic.rs` 产出的句末标点切点（`TerminalPunctuation`）到了 `watchability_merge.rs`
只剩一个普通 span 边界，短句回粘规则可以跨过它；`split_points_from_spans` 又从合并后的
spans 反推切点原因，硬边界会在反推中降级为 `SubtitleLayout`。

源头修法是给边界分级，让**强语义边界不可被后层撤销**：

1. 语义层产出硬边界（`semantic.rs`，已有上下文抑制）；
2. 排版层与可读性层只在硬边界段内工作；
3. 展示层（beautify / polish / 最小展示时长）只改字形或时间，不改断句、不发明边界。

## 1. 流水线分层与职责

```text
normalize（beautify no-op + digit glue）
  → semantic.rs：硬句界（TerminalPunctuation）
  → subtitle_layout.rs：硬段内 DP 长度排版（SubtitleLayout）
  → watchability_merge.rs：硬段内可读性合并
  → assembly.rs：cue / boundary 组装（原因不降级）
  → timeline::render：展示层 polish（可选）+ 最小展示时长（可选）
  → SRT / ASS 输出
```

| 层 | 可以做什么 | 绝对不可以做什么 |
|---|---|---|
| `semantic.rs` | 在真实句末标点处产出硬边界；用 Punkt / 缩写表 / 引号上下文 / 日语话轮规则抑制误判 | 凭停顿发明标点；把句中逗号当硬句界 |
| `subtitle_layout.rs` | 在单个硬段内按长度预算选 DP 切点 | 跨硬段合并或移动边界 |
| `watchability_merge.rs` | 在单个硬段内吸收 DP 切碎的孤儿残片、逗号引导语 | 跨硬句界回粘短句；用“时长短”当跨句理由 |
| `assembly.rs` | 把最终切点原样映射为 decision | 从 spans 反推、降级硬边界原因 |
| `timeline::render` | 应用展示策略（`beautify` → polish；`min_cue_duration_ms` → 时间补齐） | 改 cue 数、改断句、移动下一句的开始时间 |
| `polish.rs` | 逐 cue 改字形、字距、标点形态（Netflix 简体风格） | 插/合并/拆分字幕条；改时间；改文稿模式文本 |
| `beautify_words_for_subtitle` | 当前为 no-op；保留为“只删不增”的清理位 | 向 ASR 文本插入标点或改大小写（历史 `a307bf0` 的违规） |

## 2. 核心不变量

1. **硬边界不可撤销。** `semantic.rs` 产出的 `TerminalPunctuation` 切点必须原样出现在最终
   boundary 中；Layout / Merge 只能在相邻硬边界之间工作；组装阶段不得把硬原因降级成
   `SubtitleLayout` 或 `Merge`。
2. **硬边界是一组索引段。** 未来 speaker diarization / change detection 只新增一种硬边界
   来源，不改 Layout / Merge 的规则；接入时给同一组索引即可。
3. **短不是合并理由。** 时长短、字数少是展示问题，不是语义问题。句末标点结束的短句
   （`Okay.` / `Again.` / `Yes.` / `对。` / `真的吗？`）独立成句；短句闪现由
   `min_cue_duration_ms` 在展示层解决。
4. **展示层正交。** `beautify` / `polish` 只改字形与字距；`min_cue_duration_ms` 只改当前 cue
   的 `end_ms`；二者都不参与断句，也不互相依赖。
5. **时间忠于音频，除非显式 opted-in。** 默认没有任何最小时长补齐；开启后也只借当前 cue
   后方的空隙，不移动下一句。

## 3. 标点与短句契约

| 形态 | 边界强度 | 处理 |
|---|---|---|
| `你们凌晨三点一起吃早饭？` + `对。` | 硬×2 | 两条独立字幕；截图问题的目标行为 |
| `Really?` / `为什么？因为……` | 硬 | 问号后是话轮切换候选，不回粘 |
| `Okay.` / `Again.` | 硬 | 独立成句；废除旧测试里的跨句回粘预期 |
| `Okay,` / `Now,` / `The truth is,` | 软（引导语） | 保留向后吸附，不能单独闪现 |
| 引号内问号 `a "Why?" post` | 非边界 | `should_suppress_question_bang_split` 抑制，交给上下文 |
| 句中逗号 / 顿号 / 分号 | 软 | 交给 DP / 可读性层，绝不硬切 |

旧规则 `is_short_interjection` 中「CJK ≤6 字 + 任意句末标点即视为短感叹词」和
`afterthought`（右句 ≤4 字）是**跨硬边界回粘的两个豁免口**，必须删除；`is_closed_sentence_pair`
不再承担硬屏障职责，硬屏障由分段隔离保证。

## 4. 回归契约变更（必须写明，避免后人误读）

| 旧测试 | 旧预期 | 新预期 / 去向 |
|---|---|---|
| `tests.rs::step2_builds_same_response_shape_without_llm_settings` | `Hello world.` + `Again.` 合并为 1 条 | 改为 2 条；`Again.` 独立；验证边界原因为 `terminal_punctuation`，decision 为 `HardSplit` |
| `watchability_merge.rs::okay_interjection_glues_to_next_line` | `Okay.` 粘到下一句 | 改为 `Okay.` 独立；另增 `Okay,` 向后吸附测试，保护引导语体验 |
| `period_blocks_orphan_merge_unless_afterthought` | `.` 后 ≤2 词 right 可回粘 | 改名为 `period_blocks_orphan_merge`，传入真实硬边界 `hard=[7]`，断言两句不合并 |
| `timeline.rs::beautify_rewrites_cue_text_without_moving_times_or_adding_breaks` | 美化不改时间 | 保持；与新的 `min_cue_duration_ms` 测试并列，证明两件事正交 |

## 5. 展示层：最小展示时长

独立于 `beautify` 的新字段：

```text
RenderOptions::min_cue_duration_ms: Option<u64>   // 默认 None
```

规则（`0 < duration < min` 且存在下一 cue 时才生效）：

```text
new_end = min(start_ms + min_duration_ms, next.start_ms)
new_end = max(new_end, old_end)   // 绝不缩短
```

边界条件：

- `None` / `0`：no-op，输出与改动前逐字节一致；
- 零时长 cue（`end == start`）：跳过——它等价于“不显示”，保持既有不变量；
- 最后一句（无后继）：跳过——没有“后方空隙”可借，也不猜音频尾端；
- 只延长当前 cue 的 `end_ms`，不改 `start_ms`，不移动下一句；
- 文稿模式同样生效：只动时间，不动用户的字；
- 与 `beautify` 独立：beautify 开关不改变时间，最小展示时长不改变字形。

推荐落点：`timeline::render` 在 sentences 定稿之后、SRT / ASS 输出之前应用；
`enforce_monotonic` 在补长前后都要保持无重叠（补长以 `next.start_ms` 封顶，天然不重叠）。

## 6. 验证边界

- **断骨验证**：新写的中文对话 / `Okay.` 独立测试，在恢复旧短句豁免或移除硬段隔离后必须变红；
  `min_cue_duration_ms` 的防重叠与零时长测试，在去掉 `next.start_ms` 上限或零时长跳过后必须变红。
- **门禁**：`cargo fmt --all --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、
  `cargo test --locked -p oneasr-core -p oneasr`。
- **未验**：真实访谈音频的端到端听感（Issue #25 截图素材不在仓库里）；无标点抢话的重叠语音
  仍需未来 speaker diarization，本文不改变这一限制。

## 7. 本次落地记录（2026-10-26）

- 强边界以 `hard_indices` 集合传入 `watchability_merge`，Pass1 / Pass2 均不跨硬边界；
  `split_points_from_spans` 保留 `TerminalPunctuation` 原因；`assembly` 输出 `HardSplit`。
- `is_closed_sentence_pair` 删除 `afterthought` / `is_short_interjection` 短句豁免；
  `is_sentence_close_char` 只保留句末终结符，逗号/顿号/分号仍是硬段内软边界。
- `RenderOptions::min_cue_duration_ms: Option<u64>` 默认关闭；只借当前 cue 后方空隙、
  不移动下一句、不补零时长与末句，文稿模式生效且与 `beautify` 正交。
- 断骨验证：恢复旧短句豁免后 `chinese_short_question_does_not_glue_to_long_answer`
  变红（1≠2）；去掉 `next.start_ms` 上限后防重叠测试变红（500≠300）；删零时长跳过后
  零时长测试变红（500≠0）。三次均已恢复。
- 验证边界：真实访谈素材未入库，未做端到端听感；无标点抢话仍属 speaker diarization 的长期范围。

### 审查后修订（同日）

- `merge_watchability_spans` 改为按 `hard_indices` **物理分段**：每段独立跑 Pass1 与
  `absorb_flash`，三段连吸无法跨段；`absorb_flash` 不再携带硬边界参数。
- 删除 `is_closed_sentence_pair` / `is_sentence_close_char`：它们与 semantic 硬边界重复，
  且按末尾字符判断会误伤引号内问号、缩写与句中逗号等软残片。硬屏障只由物理分段提供。
- 新增两条硬边界隔离单测：无句末标点硬边界、`flash` 三段连吸（带“无硬界时确实连吸”的
  对照断言，防假绿）。
- `min_cue_duration` 测试开启 SRT / ASS 输出并断言时间码与 `Dialogue:`；
  `None` / `0` 的 no-op 测试先断言两条输出真的生成，避免 `None == None` 假绿；
  另增真实零时长词进 `render` 的端到端测试。
- `BoundaryDecisionKind::TerminalPunctuation` 的 decision 从 `Split` 变为 `HardSplit`；
  全仓消费方只有 sentence_boundary 内部，但这是 `pub use` 类型的序列化值变更，外部若有
  JSON 消费方需同步。
