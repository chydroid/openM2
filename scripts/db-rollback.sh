#!/usr/bin/env bash
# OpenM2 数据库迁移备份 / 回滚（BK-05）。
#
# 用法：
#   db-rollback.sh backup <db.sqlite> [backup_dir]
#   db-rollback.sh restore <backup_file> <db.sqlite>
#   db-rollback.sh mysql-dump <mysql_url> <out.sql>
#   db-rollback.sh mysql-restore <mysql_url> <in.sql>
#
# 迁移由 sqlx 内嵌迁移在启动时执行（migrations/ 与 migrations_mysql/），
# 回滚策略为「升级前整库备份 + 失败时恢复备份」，脚本在恢复前要求停服。
set -euo pipefail

usage() {
  sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'
  exit 2
}

backup() {
  local db="${1:?用法: db-rollback.sh backup <db.sqlite> [backup_dir]}"
  local dir="${2:-$(dirname "$db")/backup}"
  mkdir -p "$dir"
  local stamp out
  stamp="$(date -u +%Y%m%dT%H%M%SZ)"
  out="$dir/$(basename "$db").$stamp.bak"
  if command -v sqlite3 >/dev/null 2>&1; then
    # 在线热备（含 WAL 内容），无需停服
    sqlite3 "$db" ".backup '$out'"
  else
    cp "$db" "$out"
    [ -f "$db-wal" ] && cp "$db-wal" "$out-wal"
    [ -f "$db-shm" ] && cp "$db-shm" "$out-shm"
  fi
  echo "$out"
}

restore() {
  local bak="${1:?用法: db-rollback.sh restore <backup_file> <db.sqlite>}"
  local db="${2:?用法: db-rollback.sh restore <backup_file> <db.sqlite>}"
  [ -f "$bak" ] || { echo "备份文件不存在: $bak" >&2; exit 1; }
  echo "恢复 $bak -> $db（请确认服务已停止）" >&2
  cp "$bak" "$db"
  rm -f "$db-wal" "$db-shm"
  echo "restored: $db"
}

mysql_dump() {
  local url="${1:?用法: db-rollback.sh mysql-dump <mysql_url> <out.sql>}"
  local out="${2:?用法: db-rollback.sh mysql-dump <mysql_url> <out.sql>}"
  command -v mysqldump >/dev/null 2>&1 || { echo "未安装 mysqldump" >&2; exit 2; }
  # 从 mysql://user:pw@host:3306/db 解析连接参数
  local rest="${url#mysql://}"
  local creds="${rest%%@*}" hostpart="${rest#*@}"
  local user="${creds%%:*}" pw="${creds#*:}"
  local hostport="${hostpart%%/*}" db="${hostpart#*/}"
  local host="${hostport%%:*}" port="${hostport#*:}"
  MYSQL_PWD="$pw" mysqldump -h"$host" -P"$port" -u"$user" --single-transaction --routines "$db" >"$out"
  echo "$out"
}

mysql_restore() {
  local url="${1:?用法: db-rollback.sh mysql-restore <mysql_url> <in.sql>}"
  local in="${2:?用法: db-rollback.sh mysql-restore <mysql_url> <in.sql>}"
  [ -f "$in" ] || { echo "备份文件不存在: $in" >&2; exit 1; }
  command -v mysql >/dev/null 2>&1 || { echo "未安装 mysql 客户端" >&2; exit 2; }
  local rest="${url#mysql://}"
  local creds="${rest%%@*}" hostpart="${rest#*@}"
  local user="${creds%%:*}" pw="${creds#*:}"
  local hostport="${hostpart%%/*}" db="${hostpart#*/}"
  local host="${hostport%%:*}" port="${hostport#*:}"
  MYSQL_PWD="$pw" mysql -h"$host" -P"$port" -u"$user" "$db" <"$in"
  echo "restored: $db"
}

case "${1:-}" in
  backup) backup "${2:-}" "${3:-}" ;;
  restore) restore "${2:-}" "${3:-}" ;;
  mysql-dump) mysql_dump "${2:-}" "${3:-}" ;;
  mysql-restore) mysql_restore "${2:-}" "${3:-}" ;;
  *) usage ;;
esac
