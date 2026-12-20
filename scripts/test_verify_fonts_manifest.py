#!/usr/bin/env python3
"""`scripts/verify-fonts-manifest.py` 的自测。不联网。

放行错的比没有更危险：这里用临时目录证明

  1. 清单能解析出直链与 zip 两种条目；
  2. `--check-local` 在文件哈希正确时退出码 0；
  3. 文件被改过（sha256 对不上）必须退出码 1；
  4. zip 成员能按清单解出，成员哈希不对必须失败；
  5. `--install` 会复用缓存里已经校验过的归档，不访问网络。
"""

from __future__ import annotations

import hashlib
import importlib.util
import pathlib
import subprocess
import sys
import tempfile
import zipfile

HERE = pathlib.Path(__file__).resolve().parent
VERIFIER = HERE / "verify-fonts-manifest.py"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def load_module():
    if str(HERE) not in sys.path:
        sys.path.insert(0, str(HERE))
    spec = importlib.util.spec_from_file_location("verify_fonts_manifest", VERIFIER)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"无法加载 {VERIFIER}")
    module = importlib.util.module_from_spec(spec)
    # dataclass 在执行类体时会回查 sys.modules；没先登记就会在 3.13 上炸掉。
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def write_manifest(path: pathlib.Path, direct: bytes, archive: bytes, member_name: str, member: bytes) -> None:
    path.write_text(
        "\n".join(
            [
                "# font direct-face",
                "# url https://example.invalid/direct.otf",
                "# file Direct.otf",
                f"{sha256(direct)}  direct.otf",
                "",
                "# font zipped-face",
                "# url https://example.invalid/face.zip",
                "# file Zipped.ttf",
                f"{sha256(archive)}  face.zip",
                f"# extract {member_name} {sha256(member)}",
                "",
            ]
        ),
        encoding="utf-8",
    )


def run(args: list[str]) -> tuple[int, str]:
    proc = subprocess.run(
        [sys.executable, str(VERIFIER), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    return proc.returncode, proc.stdout + proc.stderr


def main() -> int:
    failures: list[str] = []
    mod = load_module()
    member_name = "Zipped.ttf"
    member = b"zip-font-bytes"
    direct = b"direct-font-bytes"
    with tempfile.TemporaryDirectory(prefix="oneasr-fonts-selftest-") as tmp:
        tmpdir = pathlib.Path(tmp)
        archive_path = tmpdir / "face.zip"
        with zipfile.ZipFile(archive_path, "w") as zf:
            zf.writestr(member_name, member)
            zf.writestr("ignore.txt", b"not-the-font")
        archive = archive_path.read_bytes()
        manifest = tmpdir / "fonts-checksums.txt"
        write_manifest(manifest, direct, archive, member_name, member)

        entries = mod.parse_manifest(manifest)
        if len(entries) != 2:
            failures.append(f"应当解析出 2 条，实际 {len(entries)}")
        elif entries[0].final_sha256 != sha256(direct) or entries[1].member != member_name:
            failures.append(f"解析结果不对：{entries}")
        else:
            got = mod.extract_member(archive, member_name)
            if got != member:
                failures.append("zip 成员解出来的字节不对")
            try:
                mod.extract_member(archive, "missing.ttf")
                failures.append("不存在的 zip 成员应当失败")
            except SystemExit:
                pass
            try:
                mod.extract_member(b"not-a-zip", member_name)
                failures.append("坏 zip 应当失败")
            except SystemExit:
                pass

        local = tmpdir / "fonts"
        local.mkdir()
        (local / "Direct.otf").write_bytes(direct)
        (local / "Zipped.ttf").write_bytes(member)
        code, out = run(["--manifest", str(manifest), "--check-local", str(local)])
        if code != 0 or "全部通过" not in out:
            failures.append(f"正确的本地字体应当通过，实际 {code}：\n{out}")

        (local / "Zipped.ttf").write_bytes(b"tampered")
        code, out = run(["--manifest", str(manifest), "--check-local", str(local)])
        if code == 0 or "内容变了" not in out:
            failures.append(f"被改过的字体应当被拒绝：\n{out}")

        cache = tmpdir / "cache"
        cache.mkdir()
        (cache / "direct.otf").write_bytes(direct)
        (cache / "face.zip").write_bytes(archive)
        dest = tmpdir / "dest"
        code, out = run(
            [
                "--manifest",
                str(manifest),
                "--install",
                str(dest),
                "--cache",
                str(cache),
            ]
        )
        if code != 0:
            failures.append(f"缓存齐全时安装不该联网失败，实际 {code}：\n{out}")
        elif (dest / "Direct.otf").read_bytes() != direct or (dest / "Zipped.ttf").read_bytes() != member:
            failures.append("安装没有把校验过的字体放到目标目录")
        else:
            code, out = run(
                [
                    "--manifest",
                    str(manifest),
                    "--install",
                    str(dest),
                    "--cache",
                    str(cache),
                ]
            )
            if code != 0 or "已在目标目录" not in out:
                failures.append(f"第二次安装应当复用目标目录里的文件：\n{out}")

        (dest / "Direct.otf").write_bytes(b"tampered-dest")
        code, out = run(
            ["--manifest", str(manifest), "--install", str(dest), "--cache", str(cache)]
        )
        if code != 0 or (dest / "Direct.otf").read_bytes() != direct:
            failures.append(f"目标文件被改过应当用缓存里的正本换回来：\n{out}")

    if failures:
        for item in failures:
            print(f"FAIL  {item}", file=sys.stderr)
        return 1
    print("ok  5/5")
    return 0


if __name__ == "__main__":
    sys.exit(main())
