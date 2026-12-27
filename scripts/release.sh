#!/usr/bin/env bash
# OpenM2 标准发布入口（BK-07 增强）：
# 1) release-gate：检查指定提交在 GitHub Actions 上的 CI 三平台 + security-audit 全绿；
# 2) 可选本地质量门禁（--local-check）；
# 3) release-pack 打包开区包并（可选）HMAC 签名；
# 4) release-verify 校验产物完整性与签名。
#
# 用法：
#   bash scripts/release.sh [--ref <sha>] [--repo <owner/repo>] [--zones N]
#                           [--sign-key <key>] [--out <dir>] [--local-check]
#                           [--from-json <gate-bundle.json>]
# 环境变量：GITHUB_TOKEN / GH_TOKEN（私有仓库或提高 API 限额时传给 release-gate）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

REF="HEAD"
REPO=""
ZONES="1"
SIGN_KEY=""
OUT=""
LOCAL_CHECK=0
FROM_JSON=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --ref) REF="${2:?--ref 缺少参数}"; shift 2 ;;
    --repo) REPO="${2:?--repo 缺少参数}"; shift 2 ;;
    --zones) ZONES="${2:?--zones 缺少参数}"; shift 2 ;;
    --sign-key) SIGN_KEY="${2:?--sign-key 缺少参数}"; shift 2 ;;
    --out) OUT="${2:?--out 缺少参数}"; shift 2 ;;
    --local-check) LOCAL_CHECK=1; shift ;;
    --from-json) FROM_JSON="${2:?--from-json 缺少参数}"; shift 2 ;;
    *) echo "release.sh: 未知参数 $1" >&2; exit 2 ;;
  esac
done

GATE_ARGS=(--ref "$REF" --workflow CI --wait)
if [[ -n "$REPO" ]]; then GATE_ARGS+=(--repo "$REPO"); fi
if [[ -n "$FROM_JSON" ]]; then
  GATE_ARGS=(--ref "$REF" --from-json "$FROM_JSON")
  if [[ -n "$REPO" ]]; then GATE_ARGS+=(--repo "$REPO"); fi
fi

echo "== [1/4] GitHub Actions CI 全绿门禁（release-gate） =="
cargo run -p xtask -- release-gate "${GATE_ARGS[@]}"

if [[ "$LOCAL_CHECK" -eq 1 ]]; then
  echo "== [1.5/4] 本地质量门禁 =="
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace -j 2
  cargo run -p xtask -- features-check
  cargo run -p xtask -- portability-check
  cargo run -p xtask -- sqlite-check
  python3 scripts/clean-target-deps.py --check 2>/dev/null || python scripts/clean-target-deps.py --check
fi

PACK_ARGS=(--zones "$ZONES")
if [[ -n "$OUT" ]]; then PACK_ARGS+=(--out "$OUT"); fi
if [[ -n "$SIGN_KEY" ]]; then PACK_ARGS+=(--sign-key "$SIGN_KEY"); fi

echo "== [2/4] 打包开区包（release-pack） =="
cargo run -p xtask -- release-pack "${PACK_ARGS[@]}"

echo "== [3/4] 校验产物（release-verify） =="
VERIFY_ARGS=()
shopt -s nullglob
PACK_DIRS=()
if [[ -n "$OUT" ]]; then
  for m in "$OUT"/*/manifest.json "$OUT"/*/*/manifest.json; do
    PACK_DIRS+=("$(dirname "$m")")
  done
else
  for m in dist/*/manifest.json dist/*/*/manifest.json; do
    PACK_DIRS+=("$(dirname "$m")")
  done
fi
if [[ ${#PACK_DIRS[@]} -eq 0 ]]; then
  echo "release.sh: 未找到生成的 manifest.json" >&2
  exit 1
fi
for d in "${PACK_DIRS[@]}"; do
  VARGS=("$d")
  if [[ -n "$SIGN_KEY" ]]; then VARGS+=(--sign-key "$SIGN_KEY"); fi
  cargo run -p xtask -- release-verify "${VARGS[@]}"
done

echo "== [4/4] 发布产物就绪 =="
printf '  %s\n' "${PACK_DIRS[@]}"
