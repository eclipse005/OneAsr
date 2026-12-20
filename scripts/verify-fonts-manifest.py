#!/usr/bin/env python3
"""校验/安装随产物分发的开源字幕字体（SIL OFL 1.1）。

背景
----
字幕预览和 ffmpeg libass 烧录要用同一批字体。字体二进制不进 Git（体积大，
也没必要），来源与哈希只声明在 `scripts/fonts-checksums.txt`。本脚本是
打包与 CI 读这份清单的唯一入口。

三种用法：

  默认                         下载每一条（缓存优先），核对下载 sha256，
                               zip 再核对 `# extract` 成员 sha256。CI 跑它。
  --check-local <dir>          离线：目录里每个目标文件的最终 sha256 必须
                               与清单一致。不联网。
  --install <dest>             幂等安装。dest 或 --cache 里已有且哈希相符的
                               文件直接复用，否则下载，校验通过才写入 dest。
                               `--licenses-dir` 同时拷贝 OFL 文本与署名。

代理：urllib 的 getproxies() 会读 HTTP_PROXY / HTTPS_PROXY / ALL_PROXY，
Windows 上没有这些环境变量时再读系统代理。都没有就直连（CI 就是这条）。

只依赖标准库。
"""

from __future__ import annotations

import argparse
import hashlib
import os
import pathlib
import sys
import tempfile
import urllib.error
import urllib.request
import zipfile
from dataclasses import dataclass

from _verify_common import utf8_when_redirected

MANIFEST = pathlib.Path(__file__).resolve().with_name("fonts-checksums.txt")
ROOT = pathlib.Path(__file__).resolve().parents[1]
LICENSE_FILES = ("FONTS-OFL-1.1.txt", "FONTS-NOTICE.txt")


@dataclass(frozen=True)
class FontEntry:
    font_id: str
    url: str
    file_name: str
    download_name: str
    download_sha256: str
    member: str | None
    member_sha256: str | None

    @property
    def final_sha256(self) -> str:
        return self.member_sha256 or self.download_sha256


def _is_sha256(text: str) -> bool:
    return len(text) == 64 and all(c in "0123456789abcdef" for c in text)


def _safe_name(kind: str, name: str, where: str) -> str:
    if (
        not name
        or name in {".", ".."}
        or "/" in name
        or "\\" in name
        or name.startswith(".")
    ):
        raise SystemExit(f"{where}: {kind} 不是安全的单个文件名：{name!r}")
    return name


def parse_manifest(path: pathlib.Path) -> list[FontEntry]:
    """读清单。注释与空行忽略；`# font` 开始一条新字体。"""
    entries: list[FontEntry] = []
    current: dict[str, str] | None = None
    seen: set[str] = set()

    def finish(where: str) -> None:
        nonlocal current
        if current is None:
            return
        missing = [key for key in ("id", "url", "file", "download", "download_sha") if key not in current]
        if missing:
            raise SystemExit(f"{where}: 字体条目不完整，缺 {missing}：{current.get('id', '?')}")
        member = current.get("member")
        member_sha = current.get("member_sha")
        if (member is None) != (member_sha is None):
            raise SystemExit(f"{where}: `# extract` 必须同时有成员路径和 sha256")
        entry = FontEntry(
            font_id=current["id"],
            url=current["url"],
            file_name=current["file"],
            download_name=current["download"],
            download_sha256=current["download_sha"],
            member=member,
            member_sha256=member_sha,
        )
        if entry.font_id in seen:
            raise SystemExit(f"{where}: 字体 id 重复：{entry.font_id}")
        seen.add(entry.font_id)
        if not entry.url.startswith("https://"):
            raise SystemExit(f"{where}: 字体 URL 必须是 https：{entry.url}")
        entries.append(entry)
        current = None

    for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.strip()
        if not line:
            continue
        where = f"{path}:{lineno}"
        if line.startswith("#"):
            parts = line.split()
            if len(parts) >= 2 and parts[1] == "font":
                if len(parts) != 3:
                    raise SystemExit(f"{where}: '# font <id>' 必须独占一行")
                finish(where)
                current = {"id": _safe_name("id", parts[2], where)}
                continue
            if current is None:
                continue
            if len(parts) == 3 and parts[1] == "url":
                current["url"] = parts[2]
                continue
            if len(parts) == 3 and parts[1] == "file":
                current["file"] = _safe_name("file", parts[2], where)
                continue
            if len(parts) == 4 and parts[1] == "extract":
                member, digest = parts[2], parts[3].lower()
                if not _is_sha256(digest):
                    raise SystemExit(f"{where}: 不是合法的 sha256：{digest!r}")
                _safe_name("extract", pathlib.PurePosixPath(member).name, where)
                if "/" in member or "\\" in member or member in {".", ".."}:
                    raise SystemExit(f"{where}: extract 成员必须是 zip 根上的单个文件名：{member!r}")
                current["member"] = member
                current["member_sha"] = digest
                continue
            if parts[1] in {"font", "url", "file", "extract"}:
                raise SystemExit(f"{where}: '{line}' 字段数量不对")
            continue
        parts = line.split()
        if len(parts) != 2:
            raise SystemExit(f"{where}: 期望 `<sha256>  <下载文件名>`，实际是 {raw!r}")
        digest, name = parts[0].lower(), parts[1]
        if not _is_sha256(digest):
            raise SystemExit(f"{where}: 不是合法的 sha256：{digest!r}")
        if current is None:
            raise SystemExit(f"{where}: 哈希行出现在 `# font` 之前")
        if "download_sha" in current:
            raise SystemExit(f"{where}: 一条字体只能有一行下载哈希")
        current["download_sha"] = digest
        current["download"] = _safe_name("download", name, where)
    finish(f"{path}:eof")
    if not entries:
        raise SystemExit(f"{path}: 清单里没有字体条目")
    return entries


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def extract_member(archive: bytes, member: str) -> bytes:
    """从 zip 字节里取出唯一指定成员。路径不对或不是文件就失败。"""
    import io

    try:
        with zipfile.ZipFile(io.BytesIO(archive)) as zf:
            try:
                info = zf.getinfo(member)
            except KeyError:
                names = ", ".join(zf.namelist())
                raise SystemExit(f"{member}: zip 里没有这个成员（有：{names}）")
            if info.is_dir():
                raise SystemExit(f"{member}: 是目录，不是字体文件")
            return zf.read(member)
    except zipfile.BadZipFile as err:
        raise SystemExit(f"不是合法的 zip：{err}") from err


def _opener() -> urllib.request.OpenerDirector:
    # getproxies()：环境变量优先，Windows 上再读系统代理；空字典就是直连。
    return urllib.request.build_opener(urllib.request.ProxyHandler(urllib.request.getproxies()))


def download(url: str, dest: pathlib.Path) -> None:
    print(f"  下载 {url}", file=sys.stderr)
    dest.parent.mkdir(parents=True, exist_ok=True)
    partial = dest.with_name(dest.name + ".partial")
    req = urllib.request.Request(url, headers={"User-Agent": "oneasr-verify-fonts-manifest"})
    try:
        with _opener().open(req, timeout=120) as resp, partial.open("wb") as out:
            while True:
                chunk = resp.read(1 << 20)
                if not chunk:
                    break
                out.write(chunk)
    except urllib.error.HTTPError as err:
        partial.unlink(missing_ok=True)
        raise SystemExit(f"{url} 返回 {err.code} {err.reason}") from err
    except urllib.error.URLError as err:
        partial.unlink(missing_ok=True)
        raise SystemExit(f"连不上 {url}：{err.reason}") from err
    os.replace(partial, dest)


def _require_sha(path: pathlib.Path, want: str, label: str) -> None:
    got = sha256_file(path)
    if got != want:
        raise SystemExit(f"{label}: 内容变了！\n    清单: {want}\n    实际: {got}")


def materialize(entry: FontEntry, dest_dir: pathlib.Path, cache_dir: pathlib.Path) -> pathlib.Path:
    """把一条字体装进 dest_dir。已校验过的 dest / cache 直接复用。"""
    dest_dir.mkdir(parents=True, exist_ok=True)
    cache_dir.mkdir(parents=True, exist_ok=True)
    final_path = dest_dir / entry.file_name
    if final_path.is_file() and sha256_file(final_path) == entry.final_sha256:
        print(f"  已在目标目录 {final_path.name}")
        return final_path

    artifact = cache_dir / entry.download_name
    if not (artifact.is_file() and sha256_file(artifact) == entry.download_sha256):
        download(entry.url, artifact)
        _require_sha(artifact, entry.download_sha256, artifact.name)

    if entry.member is None:
        payload = artifact.read_bytes()
    else:
        payload = extract_member(artifact.read_bytes(), entry.member)
        got = sha256_bytes(payload)
        if got != entry.member_sha256:
            raise SystemExit(
                f"{entry.member}: 内容变了！\n    清单: {entry.member_sha256}\n    实际: {got}"
            )
    partial = final_path.with_name(final_path.name + ".partial")
    partial.write_bytes(payload)
    os.replace(partial, final_path)
    _require_sha(final_path, entry.final_sha256, final_path.name)
    print(f"  ok  {final_path.name}  {entry.final_sha256}")
    return final_path


def check_local(entries: list[FontEntry], directory: pathlib.Path) -> int:
    if not directory.is_dir():
        print(f"{directory}: 不是目录", file=sys.stderr)
        return 1
    failed = False
    for entry in entries:
        path = directory / entry.file_name
        if not path.is_file():
            print(f"{entry.file_name}: 不在 {directory}", file=sys.stderr)
            failed = True
            continue
        got = sha256_file(path)
        if got != entry.final_sha256:
            print(
                f"{entry.file_name}: 内容变了！\n    清单: {entry.final_sha256}\n    实际: {got}",
                file=sys.stderr,
            )
            failed = True
            continue
        print(f"  ok  {entry.file_name}  {got}")
    if failed:
        return 1
    print(f"\n  {len(entries)} 个字体文件全部通过。")
    return 0


def verify_downloads(entries: list[FontEntry], cache: pathlib.Path | None) -> int:
    if cache is None:
        cache = pathlib.Path(tempfile.mkdtemp(prefix="oneasr-fonts-"))
    else:
        cache.mkdir(parents=True, exist_ok=True)
    for entry in entries:
        artifact = cache / entry.download_name
        if artifact.is_file() and sha256_file(artifact) == entry.download_sha256:
            print(f"  缓存命中 {artifact.name}（仍会校验哈希）", file=sys.stderr)
        else:
            download(entry.url, artifact)
        _require_sha(artifact, entry.download_sha256, artifact.name)
        print(f"  ok  {artifact.name}  {entry.download_sha256}")
        if entry.member is not None:
            payload = extract_member(artifact.read_bytes(), entry.member)
            got = sha256_bytes(payload)
            if got != entry.member_sha256:
                print(
                    f"{entry.member}: 内容变了！\n    清单: {entry.member_sha256}\n    实际: {got}",
                    file=sys.stderr,
                )
                return 1
            print(f"  ok  {entry.member}  {got}")
    print(f"\n  {len(entries)} 个字体全部通过。")
    return 0


def copy_licenses(dest: pathlib.Path) -> None:
    dest.mkdir(parents=True, exist_ok=True)
    for name in LICENSE_FILES:
        src = ROOT / "licenses" / name
        if not src.is_file():
            raise SystemExit(f"缺少许可文本：{src}")
        target = dest / name
        data = src.read_bytes()
        if target.is_file() and target.read_bytes() == data:
            continue
        target.write_bytes(data)
    print(f"  许可文本 -> {dest}")


def main() -> int:
    utf8_when_redirected()
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--manifest", type=pathlib.Path, default=MANIFEST, help="清单文件（默认同目录）")
    ap.add_argument("--cache", type=pathlib.Path, default=None, help="下载缓存目录")
    ap.add_argument("--check-local", type=pathlib.Path, default=None, help="离线核对这个目录里的字体")
    ap.add_argument("--install", type=pathlib.Path, default=None, help="把校验过的字体装进这个目录")
    ap.add_argument(
        "--licenses-dir",
        type=pathlib.Path,
        default=None,
        help="与 --install 合用：拷贝 OFL 文本与署名",
    )
    args = ap.parse_args()
    if args.check_local and args.install:
        raise SystemExit("--check-local 与 --install 不能同时用")
    if args.licenses_dir and not args.install:
        raise SystemExit("--licenses-dir 只能和 --install 一起用")

    entries = parse_manifest(args.manifest)
    if args.check_local:
        return check_local(entries, args.check_local)
    if args.install:
        cache = args.cache or pathlib.Path(tempfile.mkdtemp(prefix="oneasr-fonts-"))
        for entry in entries:
            materialize(entry, args.install, cache)
        if args.licenses_dir:
            copy_licenses(args.licenses_dir)
        print(f"\n  已安装 {len(entries)} 个字体到 {args.install}")
        return 0
    return verify_downloads(entries, args.cache)


if __name__ == "__main__":
    sys.exit(main())
