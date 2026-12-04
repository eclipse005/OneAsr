#!/usr/bin/env python3
"""动效规范门禁：常量与文档对齐，且业务层**真的接了**动效。

为什么需要它
------------
`design/motion.rs` 里 7 档时长、3 条曲线、3 个弹簧都写好了，单测也全绿，
但 2.0.0 评审时发现：业务代码一次都没引用过它们 —— UI 全是瞬时切换，
规范成了纸面文章。单测守的是"常量自身合法"，守不住"有没有被用"。

三道检查：
  1. motion.rs 的 DUR_* / DELAY_* 与 docs/design/motion.md §2.1 / §2.2 表格逐行同名同值；
  2. UI 层不许裸写 Duration::from_millis / ease_in( / cubic_bezier( 字面量
     （时长与曲线只能来自 motion.rs，否则两处真相迟早分叉）；
  3. UI 层必须至少两个文件引用 motion::，且真的出现 with_animation / motion::enter
     （把"规范与实现脱节"变成红灯，而不是靠人记得）。

用法
----
    python3 scripts/verify-motion.py

标准输出只打印通过与否，诊断走 stderr；读不到文件按失败处理。
自测见 scripts/test_verify_motion.py，CI 每次提交都跑。
"""

from __future__ import annotations

import pathlib
import re
import sys

from _verify_common import utf8_when_redirected

ROOT = pathlib.Path(__file__).resolve().parent.parent
MOTION_RS = ROOT / "crates" / "oneasr" / "src" / "design" / "motion.rs"
MOTION_MD = ROOT / "docs" / "design" / "motion.md"
UI_DIR = ROOT / "crates" / "oneasr" / "src" / "ui"

DUR_RE = re.compile(r"pub const ((?:DUR|DELAY)_\w+): Duration = Duration::from_millis\((\d+)\);")
EASE_RE = re.compile(r"pub const (EASE_\w+): \(f32, f32, f32, f32\) = \(([^)]+)\);")
SPRING_RE = re.compile(r"pub const (SPRING_\w+): \(f32, f32, f32\) = \(([^)]+)\);")
MD_DUR_RE = re.compile(r"\|\s*`((?:DUR|DELAY)_\w+)`\s*\|\s*\*{0,2}(\d+)\s*ms\*{0,2}\s*\|")
BARE_MS_RE = re.compile(r"Duration::from_millis\(")
BARE_CURVE_RE = re.compile(r"\b(?:ease_in|cubic_bezier)\(")


def _read(path: pathlib.Path, problems: list[str]) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except OSError as err:
        problems.append(f"读不到 {path.name}：{err}")
        return ""


def scan(motion_rs: pathlib.Path, motion_md: pathlib.Path, ui_dir: pathlib.Path) -> list[str]:
    """返回诊断列表；空列表 = 通过。路径可注入，便于自测搭临时夹具。"""
    problems: list[str] = []
    rs = _read(motion_rs, problems)
    md = _read(motion_md, problems)

    # 1. 常量 ↔ 文档：双向都要对得上（多一个常量、少一行文档都算失败）。
    # 时长与延迟是两类 token，但都是 Duration::from_millis 常量、都要在文档表里
    # 有同名同值的一行，所以共用一套正则；上限（≤300 ms）只对 DUR_* 成立，
    # 那条断言在 motion.rs 的单测里，不在这个门禁里。
    code_dur = {name: int(ms) for name, ms in DUR_RE.findall(rs)}
    doc_dur = {name: int(ms) for name, ms in MD_DUR_RE.findall(md)}
    for name, ms in sorted(code_dur.items()):
        if name not in doc_dur:
            problems.append(f"{name} 在 motion.md 的常量表里没有对应行")
        elif doc_dur[name] != ms:
            problems.append(f"{name}：代码 {ms}ms，文档 {doc_dur[name]}ms")
    for name in sorted(set(doc_dur) - set(code_dur)):
        problems.append(f"motion.md 的常量表里写了 {name}，代码里没有")
    if not code_dur:
        problems.append("motion.rs 里没解析到任何 DUR_* / DELAY_* 常量（正则或文件结构变了？）")

    # 曲线与弹簧：文档里至少要有同名条目，值由 motion.rs 的单测守。
    md_names = set(re.findall(r"`((?:EASE|SPRING)_\w+)`", md))
    for name in [n for n, _ in EASE_RE.findall(rs)] + [n for n, _ in SPRING_RE.findall(rs)]:
        if name not in md_names:
            problems.append(f"{name} 在 motion.md §2 里没有对应条目")

    # 2. UI 层不许自带时长/曲线字面量。
    ui_files = sorted(ui_dir.rglob("*.rs")) if ui_dir.is_dir() else []
    if not ui_files:
        problems.append(f"UI 目录不存在或没有 .rs：{ui_dir}")
    sources = {p: _read(p, problems) for p in ui_files}
    for path, src in sources.items():
        for i, line in enumerate(src.splitlines(), 1):
            if BARE_MS_RE.search(line) or BARE_CURVE_RE.search(line):
                problems.append(f"{path.name}:{i} 业务层裸写了时长/曲线字面量：{line.strip()}")

    # 3. 规范必须真的接进 UI（2.0.0 的教训）。
    wired = [p for p, src in sources.items() if "motion::" in src]
    with_anim = any("with_animation(" in src for src in sources.values())
    uses_enter = any("motion::enter(" in src for src in sources.values())
    if len(wired) < 2:
        problems.append(f"只有 {len(wired)} 个 UI 文件引用 motion::，动效规范疑似又脱节了")
    if not with_anim:
        problems.append("UI 层没有 with_animation，动效没有真正播放")
    if not uses_enter:
        problems.append("UI 层没有 motion::enter，时长与曲线没有走规范常量")
    return problems


def main() -> int:
    # 输出被管道/CI 捕获时切 UTF-8：成功那句里的 `↔` 在 cp936 下会抛
    # UnicodeEncodeError，把一条绿门禁变成红（退出码 1），与别的校验脚本一致。
    utf8_when_redirected()
    problems = scan(MOTION_RS, MOTION_MD, UI_DIR)
    if problems:
        print("动效门禁未通过：", file=sys.stderr)
        for line in problems:
            print(f"  - {line}", file=sys.stderr)
        print("动效规范校验失败", file=sys.stdout)
        return 1
    print("动效规范校验通过（常量与文档对齐、业务层无裸字面量、动画已接线）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
