# OpenM2

OpenM2 是 Rust 实现的传奇服务端全家桶
（网关/登录/数据库/游戏引擎/脚本/日志/总控/微端/工具链）+ Rune 管理 UI + 跨平台游戏客户端（F13）。

- 需求唯一来源：[FEATURES.md](FEATURES.md)（F1–F13 功能矩阵，`xtask features-check` 机械校验）。
- 规划文档：上级目录 `OpenM2_路线规划.md`（战略）与 `OpenM2_详细开发规划.md`（执行，任务 ID 权威）。
- 净室纪律：只复刻协议/行为/功能，不包含 LFM2 二进制、壳密钥、版权素材与脚本原文。
- 磁盘预算：本项目目录上限 **80 GiB**（用户决策）；`python3 scripts/clean-target-deps.py --check` 机械校验，超限用 `--prune` 清理 `target/debug/deps` 中每个 crate 的历史哈希产物（仅保留最新一份）。
- 发布门禁：正式发布前必须通过 GitHub Actions `CI` 全绿检查（`ubuntu/macos/windows` 三平台 + `security-audit`）；统一入口 `bash scripts/release.sh` 或 `cargo run -p xtask -- release-gate`（详见 [docs/ops/deploy.md](docs/ops/deploy.md) §0）。
- 许可证：AGPL-3.0-only（见 [LICENSE](LICENSE)）。

## 构建

前置：Rust stable（`rust-toolchain.toml` 按宿主解析）。

### Windows（统一 GNU，不用 MSVC）

```bash
rustup set default-host x86_64-pc-windows-gnu   # 一次性
# 需要 MinGW-w64 binutils（dlltool/as/gcc）在 PATH：WinLibs UCRT 或 MSYS2：
#   pacman -S --noconfirm mingw-w64-ucrt-x86_64-binutils
cargo build
```

### macOS

Xcode Command Line Tools（`xcode-select --install`）+ rustup stable，`cargo build` 即可。

### Linux

gcc + rustup stable，`cargo build` 即可；正式部署平台见
[docs/ops/deploy.md](docs/ops/deploy.md)（systemd 单元 + 一键部署脚本）。

## 校验（PR 门槛，三 OS CI 同套命令）

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p xtask -- features-check       # FEATURES 矩阵格式/已验收必须有测试
cargo run -p xtask -- portability-check    # Windows-only API/反斜杠路径/大小写冲突/非 UTF-8
python3 scripts/clean-target-deps.py --check  # 项目目录 ≤80 GiB 磁盘预算门禁
```

## 目录

- `crates/`：19 个 crate（依赖方向 core ← proto ← net ← 各服务 ← admin-api ← ui，见详细规划 §3.3）
- `docs/`：文档站（统一入口 [docs/README.md](docs/README.md)），含 `protocol`/`script`/`data`/`adr`/`ops` 子目录
- `tests/replay/`：黄金回放集（脱敏）；`benches/`：criterion 基准
- `xtask/`：自动化（features-check / portability-check / record / replay / bundle / release-pack / fuzz-proto）
- `docs/ops/deploy.md`：示例开区包、Linux systemd 与一键部署

## 跨平台承诺

服务端 Windows(GNU)/macOS/Linux 三平台编译+运行；游戏客户端三平台可玩（C 轨）。
OS 特定 API 只允许在 `crates/platform`；GBK↔UTF-8 转换只在 proto/import-ini 边界；
路径用 `std::path` 拼接；换行/大小写纪律由 `.gitattributes` 与 xtask 机械保障。

## 特别声明

暂时还处于开发中，目标明确，但过程会比较曲折。希望得到同行的大力支持！
