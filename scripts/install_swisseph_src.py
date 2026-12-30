#!/usr/bin/env python3
"""安装并校验锁定版本的 Swiss Ephemeris 2.10.03 C 源码。

Swiss Ephemeris 采用 AGPLv3 / 商业双重授权，因此 C 源码不随本 MIT 仓库提交，
由本脚本下载或从离线目录安装至 ``vendor/swisseph`` 并逐文件校验长度与 SHA-256。
"""

from __future__ import annotations

import argparse
import hashlib
import logging
import os
import shutil
import sys
import urllib.error
import urllib.request
from dataclasses import dataclass
from pathlib import Path

logger = logging.getLogger("install_swisseph_src")
RUST_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_TARGET = RUST_ROOT / "vendor" / "swisseph"
SWISSEPH_VERSION = "2.10.03"
SWISSEPH_COMMIT = "175e1fcb3108bcd5c0d146c803f51dcf23508012"


class SwissephInstallError(RuntimeError):
    """Swiss Ephemeris C 源码下载、复制或校验失败。"""


@dataclass(frozen=True)
class SourceFile:
    name: str
    size: int
    sha256: str

    @property
    def url(self) -> str:
        return (
            "https://raw.githubusercontent.com/aloistr/swisseph/"
            f"{SWISSEPH_COMMIT}/{self.name}"
        )


SOURCE_FILES = (
    SourceFile("LICENSE", 2371, "b6345743292c516d07799dfad46f1a641e5270da2160cc4d6bd54594d6faa991"),
    SourceFile("swedate.c", 20063, "6790e989a003cb6422080d9aecf3c6567a25030f5b5647fd749e5b16422cfac7"),
    SourceFile("swedate.h", 3191, "886b001815561f2c5f5e40418ce00d62377cb8962180c38062ac83bfdab77b38"),
    SourceFile("swedll.h", 17785, "cc33c8a26c28d7cba817012040f4ff68260b378d2149d66bf2c341cbb80549d1"),
    SourceFile("swehouse.c", 112151, "384c1d7b2a8bcef9f2cf16f7fbf02e7aa18f372bc11320874a5543b92aed95d9"),
    SourceFile("swehouse.h", 3702, "7a91a007a4de0900ed6d234d74da421b2372d245b09a2ba8b74d6e2e054a200c"),
    SourceFile("swejpl.c", 33480, "44014e260ae9ab2b1e8f413bb8a35fa270e369e3fb4907cd137ae103d2a8d0c2"),
    SourceFile("swejpl.h", 3995, "f61ae6173b150f456540afba68500989c642506822e0397cf99c2cb7f50aac0d"),
    SourceFile("swemmoon.c", 61388, "1d5f5ef9a95cf9a2f395b6334a58c63851ce0512d65bf08e49d3caf0a9fecb00"),
    SourceFile("swemplan.c", 27880, "d13502ca7b92e3e32317b67ba7f012d92fabd1d358c3394c094d5515a3567caa"),
    SourceFile("swemptab.h", 311984, "dc7595b81bd49e86a6204ed1e0a041c410a9de5c068fd1d90d350a82d604fb85"),
    SourceFile("swenut2000a.h", 68486, "83b0a2f569174b56c8e26971b00f85f5ae52265b34c1c53436c7122e0f1faad7"),
    SourceFile("sweodef.h", 10838, "a2ace0fc0ea81ffbf9eb0a7f9fc1c1446d98f07d3a170a2c54b8ef4908325462"),
    SourceFile("sweph.c", 290642, "80761ccfae7cd7207a33559d8898b9c5386cced609cfaebbbbf050f7a80ddc4f"),
    SourceFile("sweph.h", 34361, "8e44b9c00d23a0b583581f17fc6798ea376649d2517abbb556ee1b1aff6a138a"),
    SourceFile("swephexp.h", 40932, "dd8e74e2853915a316041397f31730219b7910333be6bba3934fd77130335f22"),
    SourceFile("swephlib.c", 164395, "d41eb2f396163fedd574749de02a25e8547b4e1e4c66783d47ccc0c7e4885a05"),
    SourceFile("swephlib.h", 7786, "29a151bb0c6adcb73fa73eff805b498c26bdffbb81e82d55e1b50f79218ea82a"),
    SourceFile("swecl.c", 225794, "ab46bdc303978523c69d814d236432541ff48cb410b756ef78cc1e8d2b2be303"),
    SourceFile("swehel.c", 123264, "7b4be28627afd22b059389abc4ef679b7259a0bcb9d0510e7ca3825901754b93"),
)


def _digest(path: Path) -> str:
    hasher = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def _validate(path: Path, spec: SourceFile) -> None:
    try:
        size = path.stat().st_size
    except OSError as exc:
        raise SwissephInstallError(f"找不到文件: {path}") from exc
    digest = _digest(path)
    if size != spec.size or digest != spec.sha256:
        raise SwissephInstallError(
            f"{spec.name} 校验失败: size={size} (expected {spec.size}), sha256={digest}"
        )


def _install_file(source: Path, target: Path, spec: SourceFile) -> None:
    _validate(source, spec)
    temporary = target / f".{spec.name}.tmp"
    destination = target / spec.name
    try:
        shutil.copyfile(source, temporary)
        _validate(temporary, spec)
        os.replace(temporary, destination)
    except (OSError, SwissephInstallError) as exc:
        temporary.unlink(missing_ok=True)
        if isinstance(exc, SwissephInstallError):
            raise
        raise SwissephInstallError(f"安装 {spec.name} 失败") from exc


def install_from_directory(source: Path, target: Path) -> None:
    source = Path(source).expanduser().resolve()
    target = Path(target).expanduser().resolve()
    target.mkdir(parents=True, exist_ok=True)
    for spec in SOURCE_FILES:
        _install_file(source / spec.name, target, spec)
    logger.info("已从离线目录校验并安装 %d 个 Swiss Ephemeris %s 源码文件", len(SOURCE_FILES), SWISSEPH_VERSION)


def install_from_network(target: Path) -> None:
    target = Path(target).expanduser().resolve()
    target.mkdir(parents=True, exist_ok=True)
    for spec in SOURCE_FILES:
        destination = target / spec.name
        if destination.is_file():
            try:
                _validate(destination, spec)
                continue
            except SwissephInstallError:
                pass
        download = target / f".{spec.name}.download"
        request = urllib.request.Request(
            spec.url,
            headers={"User-Agent": "jhora-rust-swisseph-installer/1.0"},
        )
        try:
            with urllib.request.urlopen(request, timeout=60) as response:
                with download.open("wb") as stream:
                    shutil.copyfileobj(response, stream)
            _install_file(download, target, spec)
        except (OSError, urllib.error.URLError) as exc:
            raise SwissephInstallError(f"下载 {spec.name} 失败: {exc}") from exc
        finally:
            download.unlink(missing_ok=True)
    logger.info("已下载并校验 %d 个 Swiss Ephemeris %s 源码文件", len(SOURCE_FILES), SWISSEPH_VERSION)


def verify_directory(target: Path) -> None:
    target = Path(target).expanduser().resolve()
    for spec in SOURCE_FILES:
        _validate(target / spec.name, spec)
    logger.info("校验通过: %s（共 %d 个文件）", target, len(SOURCE_FILES))


def main() -> int:
    logging.basicConfig(level=logging.INFO, format="%(levelname)s: %(message)s")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", type=Path, default=DEFAULT_TARGET)
    parser.add_argument("--source-dir", type=Path, help="离线源码目录")
    parser.add_argument("--verify-only", action="store_true", help="仅校验本地目录")
    args = parser.parse_args()
    try:
        if args.verify_only:
            verify_directory(args.target)
        elif args.source_dir is not None:
            install_from_directory(args.source_dir, args.target)
        else:
            install_from_network(args.target)
    except SwissephInstallError as exc:
        logger.error("%s", exc)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
