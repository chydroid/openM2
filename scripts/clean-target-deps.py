#!/usr/bin/env python3
"""OpenM2 磁盘预算约束：项目目录硬上限 80 GiB；清理 target/debug/deps 陈旧编译产物。

约束（用户决策 2026-12-27）：
  D:\\cq\\LFM2[20250822]\\openm2 目录增长最高不得超过 80 GiB。
  `target/debug/deps` 中每个 (crate, 扩展名) 只保留最新一份编译产物，
  其余历史哈希产物为可再生的冗余临时文件，优先清理。

用法：
  python3 scripts/clean-target-deps.py --check        # 仅检查预算与冗余，超限返回非零
  python3 scripts/clean-target-deps.py --prune        # 清理 deps 冗余并复查预算
  python3 scripts/clean-target-deps.py --prune --budget-gib 60
"""

from __future__ import annotations

import argparse
import os
import re
import sys
from collections import defaultdict
from pathlib import Path

DEFAULT_BUDGET_GIB = 80
# cargo 编译产物命名：<crate>-<16位哈希>.<ext>（含 lib*.dll.a）
FILE_RE = re.compile(r"^(.+)-([0-9a-f]{16})\.(dll\.a|exe|rlib|rmeta|dll|a|d)$")


def dir_size_bytes(root: Path) -> int:
    """统计目录总字节数（仅 stat，不读文件内容）。"""
    total = 0
    for dirpath, _dirnames, filenames in os.walk(root):
        for name in filenames:
            try:
                total += os.stat(os.path.join(dirpath, name)).st_size
            except OSError:
                pass
    return total


def gather_deps(deps: Path) -> tuple[dict[tuple[str, str], list[tuple[float, int, Path]]], list[Path]]:
    """按 (crate, 扩展名) 分组，返回 (分组, 不匹配命名规范的文件)。"""
    groups: dict[tuple[str, str], list[tuple[float, int, Path]]] = defaultdict(list)
    unmatched: list[Path] = []
    if not deps.is_dir():
        return dict(groups), unmatched
    for entry in deps.iterdir():
        if not entry.is_file():
            continue
        m = FILE_RE.match(entry.name)
        if not m:
            unmatched.append(entry)
            continue
        st = entry.stat()
        groups[(m.group(1), m.group(3))].append((st.st_mtime, st.st_size, entry))
    return groups, unmatched


def stale_files(groups: dict[tuple[str, str], list[tuple[float, int, Path]]]) -> list[Path]:
    """每组保留 mtime 最新一份，其余均为陈旧冗余产物。"""
    stale: list[Path] = []
    for items in groups.values():
        items.sort(key=lambda x: x[0], reverse=True)
        stale.extend(p for _, _, p in items[1:])
    return stale


def zero_byte_files(deps: Path) -> list[Path]:
    """0 字节产物为无效编译残留，直接清理。"""
    if not deps.is_dir():
        return []
    return [
        p for p in deps.iterdir()
        if p.is_file() and p.stat().st_size == 0
    ]


def prune(deps: Path, dry_run: bool) -> tuple[int, int]:
    if not deps.is_dir():
        return 0, 0
    groups, _ = gather_deps(deps)
    stale = stale_files(groups) + zero_byte_files(deps)
    freed = 0
    for path in stale:
        size = path.stat().st_size
        if not dry_run:
            path.unlink()
        freed += size
    return len(stale), freed


def main() -> int:
    ap = argparse.ArgumentParser(description="OpenM2 80G 磁盘预算约束与 deps 清理")
    ap.add_argument("--check", action="store_true", help="仅检查，不删除任何文件")
    ap.add_argument("--prune", action="store_true", help="清理 deps 陈旧产物并检查预算")
    ap.add_argument("--budget-gib", type=float, default=DEFAULT_BUDGET_GIB)
    args = ap.parse_args()
    # Windows CI 默认控制台编码为 cp1252，中文输出需强制 UTF-8 并容错
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    if not (args.check or args.prune):
        args.check = True

    root = Path(__file__).resolve().parent.parent
    deps = root / "target" / "debug" / "deps"
    budget = int(args.budget_gib * 1024**3)

    if args.prune:
        count, freed = prune(deps, dry_run=False)
        print(f"deps prune: 删除 {count} 个陈旧产物，释放 {freed / 1024**3:.2f} GiB")

    used = dir_size_bytes(root)
    pct = used / budget * 100
    groups, unmatched = gather_deps(deps) if deps.is_dir() else ({}, [])
    stale = stale_files(groups)
    zero = zero_byte_files(deps)
    stale_bytes = sum(p.stat().st_size for p in stale)
    print(
        f"disk-budget: 项目 {used / 1024**3:.2f} GiB / 上限 {args.budget_gib:g} GiB "
        f"({pct:.1f}%)；deps 可清理 {len(stale)} 文件 / {stale_bytes / 1024**3:.2f} GiB"
        f"；0 字节残留 {len(zero)} 文件"
    )
    if unmatched:
        print(f"disk-budget: 注意 deps 中有 {len(unmatched)} 个非标准命名文件（未清理）")

    if used > budget:
        print(
            "disk-budget: 超限！请运行 python3 scripts/clean-target-deps.py --prune；"
            "若仍超限，检查 target/release 与 dist 等可再生目录。",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
