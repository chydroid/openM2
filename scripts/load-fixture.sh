#!/usr/bin/env bash
# 加载净室脱敏 SQLite 测试夹具（来源：D:\MirServer 表结构，行数据为合成样本）。
#
# 用法：
#   bash scripts/load-fixture.sh <fixture.db> <target.db>
#   bash scripts/load-fixture.sh --list
#
# 目标库已存在时拒绝覆盖（避免误伤真实数据）；使用 sqlite3 .backup 或 cp 复制。
set -euo pipefail

FIXTURE_DIR="$(cd "$(dirname "$0")/../tests/fixtures/sqlite" && pwd)"

if [ "${1:-}" = "--list" ]; then
  ls -1 "$FIXTURE_DIR"/*.db
  exit 0
fi

src="${1:?用法: load-fixture.sh <fixture.db> <target.db>}"
dst="${2:?用法: load-fixture.sh <fixture.db> <target.db>}"
[ -f "$src" ] || { echo "夹具不存在: $src" >&2; exit 1; }
[ -e "$dst" ] && { echo "目标库已存在，拒绝覆盖: $dst" >&2; exit 1; }
mkdir -p "$(dirname "$dst")"

if command -v sqlite3 >/dev/null 2>&1; then
  sqlite3 "$src" ".backup '$dst'"
else
  cp "$src" "$dst"
fi
echo "loaded: $src -> $dst"
