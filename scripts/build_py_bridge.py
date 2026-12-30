#!/usr/bin/env python3
"""构建 jhora-py-bridge 并复制到 python/jhora_rust_compat/ 下供 Python 直接导入。

默认仅编译纯 Rust `backend-open`（零 C 代码、零 `swe-sys`）。
传入 `--backend-swe` 可选编译 Swiss Ephemeris 2.10.03 C 参考后端用于黄金对拍。
"""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

RUST_ROOT = Path(__file__).resolve().parents[1]
TARGET_DIR = RUST_ROOT / "target" / "release"
DEST_DIR = RUST_ROOT / "python" / "jhora_rust_compat"


def _install_bridge(src: Path, dst: Path) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    # macOS 会缓存已加载动态库的签名。原地覆盖可能让下次导入被系统终止。
    with TemporaryDirectory(dir=dst.parent) as staging:
        staged = Path(staging) / dst.name
        shutil.copy2(src, staged)
        staged.replace(dst)


def main() -> int:
    parser = argparse.ArgumentParser(description="Build and install jhora-py-bridge")
    parser.add_argument(
        "--backend-swe",
        action="store_true",
        help="使用可选的 Swiss Ephemeris C 参考后端（仅限本地黄金对拍验证）",
    )
    args = parser.parse_args()

    cmd = ["cargo", "build", "--release", "-p", "jhora-py-bridge"]
    if args.backend_swe:
        cmd.extend(["--no-default-features", "--features", "backend-swe"])

    subprocess.run(cmd, cwd=RUST_ROOT, check=True)
    if sys.platform == "darwin":
        src = TARGET_DIR / "libjhora_py_bridge.dylib"
        dst = DEST_DIR / "jhora_py_bridge.so"
    elif sys.platform == "win32":
        src = TARGET_DIR / "jhora_py_bridge.dll"
        dst = DEST_DIR / "jhora_py_bridge.pyd"
    else:
        src = TARGET_DIR / "libjhora_py_bridge.so"
        dst = DEST_DIR / "jhora_py_bridge.so"
    _install_bridge(src, dst)
    backend_label = "backend-swe" if args.backend_swe else "backend-open (纯 Rust)"
    print(f"已安装桥接模块 [{backend_label}]: {dst}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
