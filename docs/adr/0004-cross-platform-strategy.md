# ADR-0004：跨平台策略（GNU 工具链 / 三 OS / 双客户端路线）

- **状态**：草案（待用户评审）
- **日期**：2026-12-25
- **任务**：P0-T08
- **决策者**：用户（跨平台目标与弃用 MSVC 为用户决策，2026-12-25）；
  本文档为该决策的架构记录，草案待用户评审确认

---

## 背景

LFM2 全套组件为 Windows-only Delphi 程序（客户端 GameLogin.exe 亦然）。
用户于 2026-12-25 决策（路线规划 §0.4、详细规划 §12.4）：

- 服务端可在 **macOS 上编译与使用**、在 **Linux 上正式部署**
  （Windows/macOS/Linux 三平台）；
- 游戏客户端 **Win/macOS/Linux 三平台都能玩**；
- **不使用 MSVC**，Windows 开发统一 **GNU 工具链**。

同时，UI 框架 Rune（用户指定，anomalyco/rune，已核实：Rust 原生 GPU
UI 框架，MIT，pre-release）的 Windows 构建官方支持 GNU 路线
（需 MinGW-w64 binutils：dlltool/as；本机 WinLibs UCRT 已具备并实测
编译/运行/clippy/fmt 全绿，路线规划 §0.1）。旧 Windows 客户端无法
跨平台，必须与自研客户端两条路线并存。本 ADR 固化上述决策及其
机械保障手段。

## 决策

### D1. Windows 统一 GNU 工具链，弃用 MSVC

- 目标三元组：**stable-x86_64-pc-windows-gnu**；
  `rust-toolchain.toml` 用 `channel = "stable"`（按宿主解析，跨平台通用），
  开发机一次性 `rustup set default-host x86_64-pc-windows-gnu`
  （或目录级 `rustup override set stable-x86_64-pc-windows-gnu`，本机已设）。
- 依赖 **MinGW-w64 binutils（dlltool/as）在 PATH**：WinLibs UCRT 或
  MSYS2 `pacman -S mingw-w64-ucrt-x86_64-binutils`（详细规划 §2.1）。
- **不使用 MSVC**（用户决策）；Rune README 明确支持 GNU 路线
  （详细规划 §7.1）。

### D2. 三平台角色与工具链矩阵（详细规划 §12.4）

| 平台 | 角色 | 工具链 | CI runner |
|---|---|---|---|
| Windows x86_64 | 开发+部署+旧客户端兼容 | stable-x86_64-pc-windows-gnu + MinGW-w64 binutils（WinLibs UCRT 或 MSYS2 ucrt64） | windows-latest（显式装 gnu 工具链） |
| macOS arm64/x86_64 | 开发+使用（可编译使用） | stable-aarch64/x86_64-apple-darwin + Xcode CLT | macos-latest |
| Linux x86_64 | 正式部署 | stable-x86_64-unknown-linux-gnu + gcc | ubuntu-latest |

- Linux 交付 **systemd unit** 与部署文档（详细规划 §8.2 release、§11）；
  macOS 用 Metal 后端（Rune），Gate-0 冒烟验证。
- **三 OS CI 矩阵从 P0 起**（P0-T01）：PR 流水线 ubuntu/macos/windows-GNU
  × fmt → clippy(-D warnings) → 单元+协议回放 → UI headless（涉
  ui/client 时）→ FEATURES 矩阵校验 + portability-check。Windows runner
  显式 `rustup toolchain install stable-x86_64-pc-windows-gnu` + MSYS2
  安装 binutils 并把 `C:\msys64\ucrt64\bin` 加 PATH（详细规划 §8.2）。

### D3. OS 差异隔离与机械检查

- **OS 特定 API 只允许出现在 `platform` crate**（cfg 隔离）；其他
  crate 直接引 `windows`/`winapi` 或写 `#[cfg(windows)]` 系统调用
  = 违规（详细规划 §2.5）。
- **xtask `portability-check` 进 PR 流水线**：扫描 Windows-only 导入、
  反斜杠路径字面量、文件名大小写冲突、非 UTF-8 源文件。
- 并发/定时/随机用 std/tokio 跨平台原语；性能基线分平台记录（P7-T03）。

### D4. 编码、路径与换行纪律

- **GBK↔UTF-8 转换只在 `proto` / `import-ini` 边界**，用
  **encoding_rs**；内部一律 UTF-8，禁止依赖系统 locale 编码
  （LFM2 协议/配置为 GBK，详细规划 §2.5、§12.4）。
- 路径用 **std::path** 拼接，禁止硬编码 `\`；
- **资源文件名大小写规范化**（Linux/macOS 文件系统大小写敏感），
  xtask 扫描大小写冲突；
- 换行：`.gitattributes`（`* text=auto`、`*.sh text eol=lf`），
  **脚本一律 LF**。

### D5. 双客户端路线

- **旧客户端**：现有 GameLogin.exe（Windows-only Delphi）走
  **`HandshakeMode::Lfm2Compat` 兼容模式**（按逆向规格实现双向
  「不配套」版本校验 + ClientPassWord 口令，口令值由配置提供，
  见 ADR-0001），**仅 Windows**；灰度期主力，F10 登录器生成照常交付。
- **新客户端（F13，C 轨）**：OpenM2 自研跨平台客户端，Rune 渲染 +
  `proto` **Open 模式**（开放版本协商），**Win/macOS/Linux 三平台
  可玩**；复用 proto/core/assets crate；**C 轨在 P2 结束后启动**
  （前置 P1-T02 Open 握手与 P2 sel/run/move/chat 协议就绪），
  独立 DoD，不阻塞服务端主线（详细规划 §7.4、§9.5）。
- 两条路线**共用同一份协议规格（docs/protocol/）与回放集**、bot
  （路线规划 §3.5）。
- mac/Linux 玩家过渡期可用 Wine 跑旧客户端——**仅文档提示，
  非正式交付**（详细规划 §12.4）。
- 素材净室：新客户端不捆绑版权素材，开源示例素材包 + 用户自备
  WZL/PAK 导入（净室格式解析，见 ADR-0001）。

### D6. Rune 依赖治理与决策门

- `rune = { git = "https://github.com/anomalyco/rune", rev = "<pin>" }`，
  **pin dev rev，全 workspace 统一 rev**；`Cargo.lock` 入库；
  **升级 rev 走独立 PR** + headless UI 回归（详细规划 §2.1、§10.4）。
- 官方不收 PR → 适配问题走 issue/本地 patch；`ui` crate 薄封装
  （ui-adapter）隔离 API 变动（详细规划 §7.1）。
- **Gate-0（P0-T03/T04）**：pin rev → GNU 构建 examples/hello →
  服务状态面板 Demo headless 验收 → 三 OS CI 各跑一次 headless 冒烟。
- **D-UI 决策门**：Rune 构建/API 阻断且 1 周内无法解决 → 请示用户
  （备选 Tauri 2 / egui），不擅自替换。
- **D-CLIENT 决策门**：Rune 游戏级渲染（大图集/精灵批处理/帧率）
  阻断且 2 周无法解决 → 请示用户（备选 wgpu 自绘渲染层 + Rune UI
  覆盖层 / egui+pixels），不擅自替换（详细规划 §10.3）。

## 理由

1. **用户目标即需求**：macOS 编译使用、Linux 部署、三平台可玩是
   用户明确决策，F13 已入功能矩阵（唯一需求源）。
2. **GNU 统一降低矩阵复杂度**：Windows 只维护一条工具链；Rune
   官方支持 GNU 且本机已实测全绿，MSVC 路线无增量收益。
3. **机械保障优于自觉**：三 OS CI 从 P0 起 + portability-check
   进 PR，把跨平台回归拦截在合入前，而非发布前突击修复
   （详细规划 §10.4 风险台账「跨平台构建/运行差异」）。
4. **双客户端并存保护兼容承诺**：旧客户端兼容是灰度迁移的基础
   （绞杀者模式），新客户端满足跨平台目标；共用规格/回放集使
   两条路线的行为一致性可机械验证。
5. **pin rev + 决策门控制 Rune 风险**：pre-release 框架的 API
   变动被锁与薄封装吸收；阻断走显式决策门，杜绝默默烂尾。

## 后果与风险

- **正面**：三平台从第一天起被 CI 守护；Linux 部署有 systemd
  标准交付；旧玩家无感迁移，新平台玩家有可玩客户端。
- **成本**：CI 三倍矩阵时长与维护；所有 crate 三平台编译+测试
  通过的纪律约束；C 轨约 18 周 / 78 pd 额外投入（1–2 人并行）。
- **风险与缓解**：
  - GNU 工具链个别依赖不兼容 → Gate-0 首周实测暴露；本机已
    实测编译/运行/clippy/fmt 全绿（路线规划 §0.1）。
  - macOS/Linux Rune 后端成熟度未知 → Gate-0 三 OS headless
    冒烟，结论书面化；阻断触发 D-UI。
  - 游戏级渲染性能不达标 → C0/C1 先做性能基线，C-T11 帧率验收
    （目标入 ADR，如 1080p≥60fps）；阻断触发 D-CLIENT。
  - 大小写/路径/编码回归 → portability-check + 三 OS CI 双保险。
  - Rune API 变动 → pin 不动、升级独立 PR、headless diff 防回归。

## 替代方案（未采纳）

1. **Windows 用 MSVC**：生态默认，但用户明确决策弃用；且需额外
   维护 MSVC 构建环境，与 Rune GNU 实测路线重复。否决（用户决策）。
2. **仅支持 Windows，跨平台延后**：违背用户 2026-12-25 决策；
   后期补跨平台的返工成本远高于 P0 起 CI 矩阵。否决。
3. **移植/包装旧客户端跨平台（Wine 正式交付）**：Delphi 程序无法
   原生跨平台，Wine 体验与授权不可控，仅作过渡期文档提示。
   否决作为正式路线。
4. **新客户端另选框架（egui/wgpu 等）**：Rune 为用户指定且官方
   三平台支持、与管理 UI 同框架复用渲染；备选仅在 D-UI/D-CLIENT
   决策门触发并经用户确认后启用。不预先替换。
5. **只支持 Open 模式、放弃旧客户端**：净室与实现最简，但破坏
   灰度迁移与现有客户端兼容承诺；仅在 D-PROTO 触发且用户确认时
   才降级为此方案。否决作为默认。

## 参考

- 《OpenM2_详细开发规划.md》§2.1（工具链/GNU/Rune pin）、
  §2.5（跨平台编码纪律）、§7.1（Rune GNU 构建事实）、
  §7.3（Gate-0）、§7.4（F13 客户端与 D-CLIENT）、
  §8.2（三 OS CI 矩阵与 Windows runner 步骤）、
  §9.5（C 轨任务表，P2 后启动）、§10.3（D-UI/D-CLIENT 决策门）、
  §10.4（风险台账）、§11（发布物与部署）、
  §12.4（跨平台矩阵，用户决策 2026-12-25）
- 《OpenM2_路线规划.md》§0.1（Rune 核实与 GNU 实测）、
  §0.4（跨平台目标，用户决策）、§2（技术选型：跨平台纪律/CI）、
  §3.3/§3.5（双模式握手与双客户端路线）、§4 C 轨（C0–C4）、
  §7（跨平台风险与 D-CLIENT）
- 关联 ADR：ADR-0001（净室边界/口令不内置）、ADR-0002（跨平台
  并发原语）
- 证据：`.sinocode/rune_repo.json`、`.sinocode/rune_readme.md`、
  `.sinocode/rune_root.json`（Rune 实测元数据，2026-12-25）