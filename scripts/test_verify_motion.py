#!/usr/bin/env python3
"""verify-motion.py 自己的单测（含断骨验证）。

门禁写错正则会静默地永远放绿，比没有门禁更危险。每个用例都对着一条具体
承诺命名，并在写完后把被测行为还原跑过一遍，确认对应用例真的变红。

    python3 scripts/test_verify_motion.py

只依赖标准库，全程在临时目录搭夹具，不读写仓库里的真实文件。
"""

from __future__ import annotations

import importlib.util
import pathlib
import sys
import tempfile

SCRIPTS = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
from _verify_common import utf8_when_redirected  # noqa: E402
_spec = importlib.util.spec_from_file_location("verify_motion_under_test", SCRIPTS / "verify-motion.py")
assert _spec is not None and _spec.loader is not None, "读不到 verify-motion.py"
v = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(v)

TIMINGS = {"DUR_EXIT": 100, "DELAY_HOVER_OPEN": 400, "STAGGER_STATS": 20, "PULSE_PERIOD": 1200}
RS = "".join(
    f"pub const {name}: Duration = Duration::from_millis({ms});\n"
    for name, ms in TIMINGS.items()
)
MD = "".join(f"| `{name}` | {ms} ms |\n" for name, ms in TIMINGS.items())

UI_A = """fn row() {
    row.opacity(crate::design::motion::enter_progress("x", duration, window, cx))
}
"""
UI_B = """let d = crate::design::motion::DUR_EXIT;
"""


def scan(rs: str = RS, md: str = MD, ui_a: str = UI_A, ui_b: str = UI_B, missing_md: bool = False) -> list[str]:
    with tempfile.TemporaryDirectory() as td:
        root = pathlib.Path(td)
        rs_path = root / "design" / "motion.rs"
        rs_path.parent.mkdir()
        md_path = root / "motion.md"
        ui = root / "ui"
        ui.mkdir()
        rs_path.write_text(rs, encoding="utf-8")
        if not missing_md:
            md_path.write_text(md, encoding="utf-8")
        (ui / "a.rs").write_text(ui_a, encoding="utf-8")
        (ui / "b.rs").write_text(ui_b, encoding="utf-8")
        return v.scan(rs_path, md_path, ui)


def case(name: str, expect_problem: str | None, **kwargs) -> None:
    problems = scan(**kwargs)
    joined = " | ".join(problems)
    if expect_problem is None:
        assert not problems, f"{name}：期望通过，实际报错：{joined}"
    else:
        assert expect_problem in joined, f"{name}：期望含「{expect_problem}」，实际：{joined}"
    print(f"  ok  {name}")


def main() -> int:
    # 诊断里的「→」/中文在 cp936 管道下会抛 UnicodeEncodeError，用例明明过了却报红。
    utf8_when_redirected()
    case("文档一致，两个文件使用门面，无旧动画", None)
    for name, ms in TIMINGS.items():
        row = f"| `{name}` | {ms} ms |\n"
        case(f"{name} 缺行", f"{name} 在 motion.md", md=MD.replace(row, ""))
        case(f"{name} 错值", f"{name}：代码 {ms}ms，文档 999ms",
             md=MD.replace(row, f"| `{name}` | 999 ms |\n"))
        case(f"{name} 多行", f"{name}，代码里没有",
             rs="".join(line for line in RS.splitlines(True) if name not in line))
    case("文档缺失", "读不到 motion.md", missing_md=True)
    for call in ("Duration::from_millis(", "ease_in(", "cubic_bezier(", "Animation::new("):
        case(f"禁止 {call}", f"a.rs:4 业务层禁止裸写时长、曲线或旧动画：{call}",
             ui_a=UI_A + call + "42);")
    case("零文件接线", "只有 0 个", ui_a="", ui_b="")
    case("单文件多次调用，忽略行注释", "只有 1 个", ui_a=UI_A * 2,
         ui_b="// motion::enter_progress() Timing::new() spring() TransitionState")
    for api in ("spring()", "transition()", "Presence::new()", "Sequence::new()",
                "Stagger::new()", "MotionReveal::new()",
                "Timing::new()", "let state: TransitionState<f32>;"):
        case(f"纯 GPUI Kit 接线 {api}", None, ui_a=api, ui_b="Presence::new()")
    # animate_keyframes 只许由 design/motion.rs 门面调用，UI 目录（含 ui/motion/）一律禁裸调。
    case("UI 注释中的 animate_keyframes 示例放行", None,
         ui_b=UI_B + "// animate_keyframes(id, track, timing, w, cx);\n// row.animate_keyframes();")
    case("门面 design/motion.rs 内调用 animate_keyframes 放行", None,
         rs=RS + "\nfn eq() { animate_keyframes(id, track, timing, w, cx); }\n")
    case("UI 裸调 animate_keyframes 定位文件名与行号",
         "a.rs:4 UI 禁止直接调用 animate_keyframes",
         ui_a=UI_A + "animate_keyframes(id, track, timing, w, cx);")
    case("UI 跨行与空白裸调 animate_keyframes 必红",
         "b.rs:2 UI 禁止直接调用 animate_keyframes",
         ui_b=UI_B + "animate_keyframes\n (id, track);")
    case("UI 方法式 .animate_keyframes( 同样必红",
         "b.rs:2 UI 禁止直接调用 animate_keyframes",
         ui_b=UI_B + "row.animate_keyframes(id, track);")
    case("注释不算旧调用", None, ui_b=UI_B + "// row.with_animation();")
    for call in ("row.with_animation();", "row.with_animation\n();"):
        case(f"旧动画定位 {call!r}", "b.rs:2 禁止 .with_animation", ui_b=UI_B + call)
    for token in ("REDUCE_MOTION", "motion_pref", "SPI_GETCLIENTAREAANIMATION",
                  "accessibilityDisplayShouldReduceMotion", "org.gnome.desktop.interface", "enable-animations"):
        diagnostic = f"禁止重复探测动效偏好：{token}"
        case(f"设计层重复探测 {token}", diagnostic, rs=RS + token)
        case(f"UI 重复探测 {token}", diagnostic, ui_b=UI_B + token)
    print("verify-motion 自测全绿")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
