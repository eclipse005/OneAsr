#!/usr/bin/env python3
"""核对产品时长、UI 字面量、动效接线、旧动画调用、裸 animate_keyframes 和系统偏好来源。"""

from __future__ import annotations

import pathlib
import re
import sys

from _verify_common import utf8_when_redirected

ROOT = pathlib.Path(__file__).resolve().parent.parent
MOTION_RS = ROOT / "crates" / "oneasr" / "src" / "design" / "motion.rs"
MOTION_MD = ROOT / "docs" / "design" / "motion.md"
UI_DIR = ROOT / "crates" / "oneasr" / "src" / "ui"

DUR_RE = re.compile(r"pub const ((?:DUR|DELAY|STAGGER|PULSE)_\w+): Duration = Duration::from_millis\((\d+)\);")
MD_DUR_RE = re.compile(r"\|\s*`((?:DUR|DELAY|STAGGER|PULSE)_\w+)`\s*\|\s*\*{0,2}(\d+)\s*ms\*{0,2}\s*\|")
BARE_RE = re.compile(r"\b(?:Duration::from_millis|ease_in|cubic_bezier|Animation::new)\s*\(")
LEGACY_RE = re.compile(r"\.\s*with_animation\s*\(")
KEYFRAMES_RE = re.compile(r"\banimate_keyframes\s*\(")
WIRED_RE = re.compile(
    r"\b(?:motion|Presence|Sequence|Stagger|MotionReveal|Timing)\s*::"
    r"|\bTransitionState\b"
    r"|\b(?:spring|transition|animate_keyframes)\s*\("
)
FORBIDDEN = (
    "REDUCE_MOTION", "motion_pref", "SPI_GETCLIENTAREAANIMATION",
    "accessibilityDisplayShouldReduceMotion", "org.gnome.desktop.interface", "enable-animations",
)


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
        problems.append("motion.rs 里没解析到任何产品时长常量")

    # 2–5. 行注释中的示例不计入调用。按文件统计接线，按调用位置报错。
    sources = {p: _read(p, problems) for p in sorted(ui_dir.rglob("*.rs"))}
    if not sources:
        problems.append(f"UI 目录不存在或没有 .rs：{ui_dir}")
    wired = 0
    for path, src in sources.items():
        code = re.sub(r"//[^\n]*", "", src)
        if WIRED_RE.search(code):
            wired += 1
        for pattern, message in (
            (BARE_RE, "业务层禁止裸写时长、曲线或旧动画"),
            (LEGACY_RE, "禁止 .with_animation，请使用 GPUI Kit 动效"),
            (KEYFRAMES_RE, "UI 禁止直接调用 animate_keyframes，请使用 design/motion.rs 门面"),
        ):
            for match in pattern.finditer(code):
                line = code.count("\n", 0, match.start()) + 1
                problems.append(f"{path.relative_to(ui_dir)}:{line} {message}：{match.group().strip()}")
    if wired < 2:
        problems.append(f"只有 {wired} 个 UI 文件使用动效，至少需要 2 个")

    # 6. 从注入的 UI 目录定位整个 src，包含启动和设计代码。
    src_dir = ui_dir.parent
    for path in sorted(src_dir.rglob("*.rs")):
        src = sources[path] if path in sources else _read(path, problems)
        for token in FORBIDDEN:
            if token in src or token == path.stem:
                problems.append(f"{path.relative_to(src_dir)} 禁止重复探测动效偏好：{token}，请用 cx.reduce_motion()")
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
    print("动效规范校验通过（常量与文档对齐、业务层无裸字面量、动画已接线、无旧动画调用、无裸 animate_keyframes、偏好来源唯一）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
