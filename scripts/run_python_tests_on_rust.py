#!/usr/bin/env python3
"""在完全屏蔽原版 PyJHora 与 pyswisseph 的隔离模式下，用 Rust 引擎运行本仓库 pytest 测试套件。

默认运行 `--core` 模式（即整条 `generate_chart` 排盘链路完全由 Rust `jhora-core` 执行）；
传入 `--compat-only` 仅替换底层 `swisseph` 与 `PyJHora`（M0–M3 兼容模式）。
"""

from __future__ import annotations

import os
import sys
from pathlib import Path

RUST_PYTHON = Path(__file__).resolve().parents[1] / "python"


def _extract_python_repo(raw_args: list[str]) -> tuple[Path, list[str]]:
    repo_str = os.environ.get("JHORA_PYTHON_REPO")
    rest: list[str] = []
    idx = 0
    while idx < len(raw_args):
        arg = raw_args[idx]
        if arg == "--python-repo":
            if idx + 1 >= len(raw_args):
                raise SystemExit("--python-repo 需要指定 Python 仓库根目录路径")
            repo_str = raw_args[idx + 1]
            idx += 2
            continue
        if arg.startswith("--python-repo="):
            repo_str = arg.split("=", 1)[1]
            idx += 1
            continue
        rest.append(arg)
        idx += 1

    if not repo_str:
        raise SystemExit(
            "请通过 --python-repo <路径> 或环境变量 JHORA_PYTHON_REPO 指定原 Python 仓库（Jagannatha Hora）根目录。"
        )
    repo_root = Path(repo_str).expanduser().resolve()
    if not (repo_root / "jhora_replication").is_dir():
        raise SystemExit(f"目录 {repo_root} 下未找到 jhora_replication/。")
    return repo_root, rest


def main() -> int:
    raw_args = list(sys.argv[1:])
    repo_root, raw_args = _extract_python_repo(raw_args)
    for p in (str(RUST_PYTHON), str(repo_root)):
        if p not in sys.path:
            sys.path.insert(0, p)

    use_core = True
    if "--compat-only" in raw_args:
        raw_args.remove("--compat-only")
        use_core = False
    if "--core" in raw_args:
        raw_args.remove("--core")
        use_core = True

    import jhora_rust_compat

    if use_core:
        jhora_rust_compat.install_rust_core(block_original=True)
    else:
        jhora_rust_compat.install_all(block_original=True)

    import pytest

    args = raw_args or ["-q", "-ra", str(repo_root / "jhora_replication" / "tests")]
    return int(pytest.main(args))


if __name__ == "__main__":
    raise SystemExit(main())
