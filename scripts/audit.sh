#!/usr/bin/env bash
# OpenM2 依赖安全审计（BK-03）：cargo audit + .cargo/audit.toml 已知中危忽略清单。
# 高危/严重或未登记漏洞 → 非零退出；CI 周期（schedule）与 PR 均运行。
set -euo pipefail
cd "$(dirname "$0")/.."
if ! command -v cargo-audit >/dev/null 2>&1; then
  echo "未安装 cargo-audit：cargo install cargo-audit --locked" >&2
  exit 2
fi
cargo audit
