#!/usr/bin/env python3
"""从 D:\\MirServer 的 SQLite 库提取表结构，生成净室脱敏 SQLite 测试夹具。

纪律：只复制 CREATE TABLE 结构，不复制原版明文口令、身份证/手机号/密保答案
等隐私字段；所有行数据均为合成样本。输出确定性（固定种子/固定行）。

用法：
  python scripts/gen-sqlite-fixtures.py [--source D:/MirServer] [--out tests/fixtures/sqlite]
"""

from __future__ import annotations

import argparse
import os
import sqlite3
import urllib.parse
from pathlib import Path


def ro_connect(path: Path) -> sqlite3.Connection:
    uri = "file:" + urllib.parse.quote(path.as_posix()) + "?mode=ro"
    return sqlite3.connect(uri, uri=True)


def table_ddl(src: sqlite3.Connection, table: str) -> str:
    row = src.execute(
        "SELECT sql FROM sqlite_master WHERE type='table' AND name=?", (table,)
    ).fetchone()
    if row is None or not row[0]:
        raise RuntimeError(f"missing table {table}")
    return row[0]


def write_fixture(out: Path, ddl_statements: list[str], rows: dict[str, list[tuple]]) -> None:
    if out.exists():
        out.unlink()
    con = sqlite3.connect(out)
    for ddl in ddl_statements:
        con.execute(ddl)
    for table, data in rows.items():
        cols = [r[1] for r in con.execute(f'PRAGMA table_info("{table}")')]
        placeholders = ", ".join("?" for _ in cols)
        con.executemany(
            f'INSERT INTO "{table}" ({", ".join(chr(34) + c + chr(34) for c in cols)}) '
            f"VALUES ({placeholders})",
            data,
        )
    con.commit()
    con.close()


def gen_legacy_accounts(source: Path, out_dir: Path) -> Path:
    src = ro_connect(source / "LoginSrv" / "IDDB" / "Account.DB")
    ddl = [table_ddl(src, "Account"), table_ddl(src, "db_constant")]
    src.close()
    # 合成账号：口令为测试专用随机串，不含身份证/手机号/密保答案/IP 等真实字段。
    rows = {
        "Account": [
            ("fixture_a1", "fixture-pw-alpha-01", "Fixture One", 0, None, None,
             "", "", "", "", None, None, None, None,
             1700000000, 1700000100, None, 0, 0, None, ""),
            ("fixture_a2", "fixture-pw-beta-02", "Fixture Two", 0, None, None,
             "", "", "", "", None, None, None, None,
             1700000200, 1700000300, None, 0, 0, None, ""),
            ("fixture_banned", "fixture-pw-gamma-03", "Fixture Banned", 1, None, None,
             "", "", "", "", None, None, None, None,
             1700000400, 1700000500, None, 0, 0, None, ""),
        ],
        "db_constant": [("FixtureVersion", 1)],
    }
    out = out_dir / "legacy_accounts.db"
    write_fixture(out, ddl, rows)
    return out


def gen_std_tables(source: Path, out_dir: Path) -> Path:
    src = ro_connect(source / "Mud2" / "DB" / "GEEM2.db")
    ddl = [table_ddl(src, t) for t in ("Magic", "Monster", "StdItems")]
    ncols = {
        t: len([r for r in src.execute(f'PRAGMA table_info("{t}")')])
        for t in ("Magic", "Monster", "StdItems")
    }
    src.close()

    def pad(values: tuple, width: int) -> tuple:
        return values + (None,) * (width - len(values))

    magic = [
        pad((1, "FixtureFireball", 1, 1, 4, 8, 8, 1, 2, 2, 1, 7), ncols["Magic"]),
        pad((2, "FixtureHeal", 2, 2, 7, 14, 20, 0, 0, 0, 2, 7), ncols["Magic"]),
    ]
    monster = [
        pad(("FixtureChicken", 0, 0, 0, 1, 0, 0, 5, 25, 0, 0, 0, 1, 1), ncols["Monster"]),
        pad(("FixtureGuard", 11, 12, 0, 50, 0, 100, 100, 500, 0, 0, 0, 10, 10), ncols["Monster"]),
    ]
    items = [
        pad((1, "FixtureSword", 5, 0, 3, 0, 0, 0, 1, 10000, 0, 0, 0, 0, 2, 3), ncols["StdItems"]),
        pad((2, "FixturePotion", 40, 0, 1, 0, 0, 0, 2, 5000, 0, 0, 0, 0, 0, 0), ncols["StdItems"]),
    ]
    out = out_dir / "std_tables.db"
    write_fixture(out, ddl, {"Magic": magic, "Monster": monster, "StdItems": items})
    return out


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--source", default="D:/MirServer")
    ap.add_argument("--out", default="tests/fixtures/sqlite")
    args = ap.parse_args()
    source = Path(args.source)
    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    for fn in (gen_legacy_accounts, gen_std_tables):
        p = fn(source, out_dir)
        print(f"generated {p} ({p.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
