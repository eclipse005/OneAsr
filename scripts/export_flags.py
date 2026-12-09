#!/usr/bin/env python3
"""把语言旗子的 SVG 光栅化成 PNG（GPUI 的 SVG 只能画单色剪影，旗子要真彩色）。

产出
----
    crates/oneasr/assets/flags/png/<国家码>.png   include_bytes! 编进二进制

怎么跑
------
需要一个装了 resvg-py 的 Python（3.9+）。仓库本身不依赖它，所以这不是 CI 门禁，
是「改素材时手工跑一次」的工具：

    python -m pip install resvg-py && python scripts/export_flags.py

只想核对「仓库里那份 PNG 是不是这份脚本产出的」而不写盘：

    python scripts/export_flags.py --check     # 不一致就退出码 1、打印差在哪

为什么要有这一步
--------------
GPUI 的 SVG 走 `window.paint_svg`，画出来的是 **alpha 蒙版**，再按文字颜色整体
染色——所以国旗这种带颜色的图不能直接用 SVG 元素渲染（实测会被涂成一个纯色方块）。
旗子只能先光栅化成 PNG，再用 `img()` 元素显示。

素材来源
--------
`assets/flags/svg/` 下的国旗来自 country-flag-icons（MIT，许可证全文在同目录的
`LICENSE-country-flag-icons.txt`），3:2 比例；`GLOBE.svg` 是本仓库自己画的地球
（自动识别用）。SVG 是源，PNG 是产物——改旗子请改 SVG 再重跑本脚本。

尺寸
----
统一 48×32（3:2）。界面上显示 21×14，2 倍屏下正好 1:1 够用，再大只是白占体积。
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from _verify_common import utf8_when_redirected  # noqa: E402

REPO = Path(__file__).resolve().parent.parent
SRC_DIR = REPO / "crates/oneasr/assets/flags/svg"
OUT_DIR = REPO / "crates/oneasr/assets/flags/png"

PNG_W = 48
PNG_H = 32


def render(svg_path: Path) -> bytes:
    """光栅化一个 SVG，返回 PNG 字节。"""
    try:
        from resvg_py import svg_to_bytes
    except ImportError:
        print(
            "缺少 resvg-py：先跑 `python -m pip install resvg-py`\n"
            "（仓库本身不依赖它，所以这一步只在本机做）",
            file=sys.stderr,
        )
        raise SystemExit(2)

    return svg_to_bytes(
        svg_path=str(svg_path),
        width=PNG_W,
        height=PNG_H,
        background=None,
        skip_system_fonts=True,
    )


def main() -> int:
    utf8_when_redirected()
    parser = argparse.ArgumentParser(description="把旗子 SVG 光栅化成 PNG")
    parser.add_argument(
        "--check",
        action="store_true",
        help="只核对，不写盘；不一致就退出码 1",
    )
    args = parser.parse_args()

    if not SRC_DIR.is_dir():
        print(f"找不到素材目录：{SRC_DIR}", file=sys.stderr)
        return 1

    svgs = sorted(SRC_DIR.glob("*.svg"))
    if not svgs:
        print(f"{SRC_DIR} 里没有 SVG", file=sys.stderr)
        return 1

    if not args.check:
        OUT_DIR.mkdir(parents=True, exist_ok=True)

    stale: list[str] = []
    for svg in svgs:
        out = OUT_DIR / f"{svg.stem}.png"
        data = render(svg)
        if args.check:
            if not out.exists():
                stale.append(f"{out.name}: 缺文件")
                continue
            if out.read_bytes() != data:
                stale.append(f"{out.name}: 内容与重跑结果不一致")
            continue
        out.write_bytes(data)
        print(f"写出 {out.relative_to(REPO)}（{len(data)} 字节）")

    # 源里删掉的旗子，产物也不该留着。
    # 写入模式下删掉就算修好（exit 0），只有 --check 模式下这是一条对不上的记录。
    for png in sorted(OUT_DIR.glob("*.png")):
        if not (SRC_DIR / f"{png.stem}.svg").exists():
            if args.check:
                stale.append(f"{png.name}: 源里已经没有对应的 SVG")
            else:
                png.unlink()
                print(f"删掉 {png.relative_to(REPO)}")

    if stale:
        print("以下产物对不上（跑一次 `python scripts/export_flags.py` 修好）：")
        for line in stale:
            print(f"  {line}")
        return 1

    if args.check:
        print(f"旗子 PNG 与 SVG 对得上（{len(svgs)} 面，{PNG_W}×{PNG_H}）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
