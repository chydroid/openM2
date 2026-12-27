#!/usr/bin/env python3
"""黄金回放前置清理：删除本地测试库中的指定测试账号行（仅标准库 sqlite3）。

用法: python tests/replay/tools/preflight_sql_delete.py <db_rel_path> <table> <col> <value>
默认参数对应 tests/replay/login/0003_register_login_select.jsonl。
仅允许路径落在项目根的 LoginSrv/DB 下，避免误删真实数据。
"""
import pathlib
import sqlite3
import sys

ROOT = pathlib.Path(__file__).resolve().parents[4]  # 项目根 D:/cq/LFM2[20250822]


def main() -> int:
    if len(sys.argv) >= 5:
        db_rel, table, col, value = sys.argv[1:5]
    else:
        db_rel, table, col, value = "LoginSrv/DB/ApexID.DB", "Account", "Account", "u770301"
    db_path = (ROOT / db_rel).resolve()
    allowed = (ROOT / "LoginSrv" / "DB").resolve()
    if db_path.parent != allowed:
        raise SystemExit(f"拒绝清理非测试库路径: {db_path}")
    if table != "Account" or col != "Account":
        raise SystemExit(f"拒绝清理非预期表/列: {table}.{col}")
    conn = sqlite3.connect(db_path)
    conn.execute(f'DELETE FROM "{table}" WHERE "{col}" = ?', (value,))
    conn.commit()
    conn.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
