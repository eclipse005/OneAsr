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

RS = """pub const DUR_KEYBOARD: Duration = Duration::from_millis(0);
pub const DUR_MICRO: Duration = Duration::from_millis(120);
pub const DUR_ROW_ENTER: Duration = Duration::from_millis(140);
pub const DELAY_HOVER_OPEN: Duration = Duration::from_millis(400);
pub const EASE_OUT: (f32, f32, f32, f32) = (0.23, 1.0, 0.32, 1.0);
pub const SPRING_NAV: (f32, f32, f32) = (520.0, 34.0, 1.0);
"""

MD = """| `DUR_KEYBOARD` | **0 ms** | 键盘 |
| `DUR_MICRO` | 120 ms | 悬停 |
| `DUR_ROW_ENTER` | 140 ms | 行到达 |
| `DELAY_HOVER_OPEN` | 400 ms | 悬停卡打开 |
| `EASE_OUT` | 曲线 | 进场 |
| `SPRING_NAV` | (520, 34, 1.0) | 指示器 |
"""

UI_A = """fn row() {
    row.with_animation("x", crate::design::motion::enter(crate::design::motion::DUR_ROW_ENTER), |d, p| d.opacity(p))
}
"""
UI_B = """let d = crate::design::motion::DUR_MICRO;
"""


def scan(rs: str = RS, md: str = MD, ui_a: str = UI_A, ui_b: str = UI_B, missing_md: bool = False) -> list[str]:
    with tempfile.TemporaryDirectory() as td:
        root = pathlib.Path(td)
        rs_path = root / "motion.rs"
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
    case("常量与文档一致 + 动画已接线 → 绿", None)
    case(
        "文档少一行 → 红",
        "DUR_MICRO 在 motion.md",
        md=MD.replace("| `DUR_MICRO` | 120 ms | 悬停 |\n", ""),
    )
    case("文档值写错 → 红", "代码 120ms，文档 200ms", md=MD.replace("120 ms", "200 ms"))
    # 延迟是第二张表（§2.2），同样要逐行对上：漏一行就等于新 token 没人对账。
    case(
        "延迟 token 少一行文档 → 红",
        "DELAY_HOVER_OPEN 在 motion.md",
        md=MD.replace("| `DELAY_HOVER_OPEN` | 400 ms | 悬停卡打开 |\n", ""),
    )
    case("延迟 token 值写错 → 红", "代码 400ms，文档 300ms", md=MD.replace("400 ms", "300 ms"))
    case("文档整个读不到 → 红（不静默放行）", "读不到 motion.md", missing_md=True)
    case(
        "业务层裸写毫秒 → 红",
        "业务层裸写了时长/曲线字面量",
        ui_a=UI_A + "\nlet x = Duration::from_millis(42);\n",
    )
    case(
        "业务层裸写曲线 → 红",
        "业务层裸写了时长/曲线字面量",
        ui_a=UI_A + "\nlet e = ease_in(0.5);\n",
    )
    case(
        "没有任何文件引用 motion:: → 红",
        "动效规范疑似又脱节",
        ui_a="fn row() {}\n",
        ui_b="fn bar() {}\n",
    )
    case("只有一个文件接线 → 红", "只有 1 个", ui_b="// motion::enter()\n")
    case("纯 GPUI Kit → 绿", None, ui_a="gpui_kit::base::motion::spring();", ui_b="Presence::new();")
    for api in ("spring()", "transition()", "Presence::new()", "Sequence::new()",
                "Stagger::new()", "animate_keyframes()", "MotionReveal::new()"):
        case(f"直接使用 {api} → 绿", None, ui_a=api)
    case("两个文件都用门面 → 绿", None, ui_a=UI_B)
    calls = "row.with_animation();" * 9
    other = calls + "row.with_animation();"
    case("跨文件累计 19 次 → 绿", None, ui_a=UI_B + calls, ui_b=UI_B + other)
    case("跨文件累计 20 次 → 红", ".with_animation 调用 20 次，超过上限 19",
         ui_a=UI_B + calls, ui_b=UI_B + other + "row.with_animation\n();")
    for token in ("REDUCE_MOTION", "motion_pref", "SPI_GETCLIENTAREAANIMATION",
                  "accessibilityDisplayShouldReduceMotion", "org.gnome.desktop.interface", "enable-animations"):
        case(f"设计层重复探测 {token} → 红", f"禁止重复探测动效偏好：{token}", rs=RS + token)
    case("UI 内重复探测 → 红", "禁止重复探测动效偏好：motion_pref", ui_b=UI_B + "mod motion_pref;")
    print("verify-motion 自测全绿")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
