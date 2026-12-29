# OpenM2 复盘与增强项 Backlog（P7-T08）

- 日期：2026-12-27
- 范围：P0–P7 主线复盘 + 超越 LFM2 的增强项立项
- 依据：`OpenM2_详细开发规划.md` 任务状态、`FEATURES.md` 矩阵、`docs/ops/*` 报告、CI 记录

---

## 1. 复盘总览

OpenM2 是 LFM2（传奇服务端全家桶）的**净室 Rust 重写**。本轮（P0–P7）完成了从地基到
1.0 发布工程的主线，服务端功能矩阵实质清零，工程化与安全加固显著超越原闭源单体。

### 1.1 阶段状态

| 阶段 | 主题 | 状态 | 关键交付 | 主要延后 |
|---|---|---|---|---|
| P0 | 地基与验证门 | done-with-deferrals | workspace 脚手架、三 OS CI 矩阵、Gate-0 冒烟、回放器 | 远端 CI 实跑、ADR/login.md 评审 |
| P1 | 垂直切片：登录到库 | done-with-deferrals | proto/net/db/login/gate/center 雏形、bot v1 | P1-T09 实机验收（bot 替代） |
| P2 | 进入游戏世界 | done-with-deferrals | m2 actor、选角/移动/聊天、bot v2、UI 两页 | M2 ident 表、T02/T10 混合互通、T12 实机 |
| P3 | 数据与日志完备 | done-with-deferrals | SQLite 单后端、moderation、离线挂机、log 服务、center v1 | `.nlf` 落盘解析/导入（`log::nlf`）与原版在线 UDP 报文解析/接收（`log::lfm2_udp`）已实现；实机 M2 联调与远程查询（F8.4）仍延后 |
| P4 | 脚本引擎与 NPC | done-with-deferrals | 命令矩阵 100%、DSL/VM、Rhai、WASM 插件 | 脚本生态实机验收 |
| P5 | 战斗与周边服务 | done-with-deferrals | 战斗/物品/社交/行会、update/listsrv/launchgen | 微端/登录器实机联调 |
| P6 | 高级功能与工具链 | 基本完成 | 城堡/跨服/英雄/元宝/合区/convert-dbc、FEATURES 冲刺 | F13 客户端 C 轨已 20/20 验收（实机冒烟待用户窗口） |
| P7 | 加固与 1.0 发布 | 进行中 | proto fuzz、安全审计、文档站、发布工程 | soak、性能对标、真实开区、本复盘 |

### 1.2 服务端 FEATURES 矩阵

- **179 / 182 已验收（98.4%）**，`features-check` 绿。
- 剩余 3 项均为**实机延后类**，不依赖代码缺口：
  - F5.13 混合部署互通（需原版 LFM2 M2 实机）
  - F10.6 GameLogin.exe 实机加载（需原版客户端 + Config.txt 键名复核）
  - F11.7 客户端实机资源更新（需真实客户端）
- F13（客户端 C 轨 20 项）已全部回填验收（20/20）；C-T01–C-T14 状态已回填规划表（实机类 done-with-deferrals）。

### 1.3 本轮（P7）已交付

- **P7-T01 proto 模糊测试**：`xtask fuzz-proto` 确定性 PRNG，覆盖全部解析入口，
  50000 样本无 panic、往返一致、同 seed 可复现；CI 三 OS 接入；报告 `proto-fuzz.md`。
- **P7-T04 安全审计**：cargo audit 0 高危；修复 Bearer/AUTH token 常量时间比较、
  回环监听校验绕过；SQL 全参数化、无命令注入面；报告 `security-audit.md`。
- **P7-T05 文档站**：`docs/README.md` 统一入口 + 新手开区路径 + 全量导航。
- **P7-T06 发布工程**：`xtask release-pack` 服务端示例开区包 + systemd 单元 +
  一键部署脚本 + 确定性 manifest；部署文档 `deploy.md`。
- **P7-T02 soak 工具**：`soak_100_bots_30min` 支持 `OPENM2_SOAK_BOTS`（默认 100，
  上限 500）与 RSS 内存采样（`openm2_platform::memory_rss_kb`：Linux `/proc/self/status`、
  macOS `ps`、Windows `GetProcessMemoryInfo`）；结束断言内存平稳（≤ max(2x, +128MiB)），
  10s 冒烟（100 bot / 41800 轮 / 事件守恒 / 落库一致 / RSS 14324→15100 KiB）通过；
  报告 `soak.md`；72h 长跑待长时窗口。
- **P7-T03 性能基准**：新增 `xtask bench --json <path>`（m2 100/500 实体消息泵 +
  client 1080p headless 渲染帧耗时；不设跨机器硬阈值，记录实测值并生成 JSON + `bench.md`）；
  本地 debug 基线 21769/106295 msg/s、render 0.027 ms/帧；CI 三 OS 接入并归档
  `bench-<os>.json`；报告 `docs/ops/bench.md`；LFM2 同机对标与实机 GPU 帧率待用户窗口。
- **P7-T08 复盘与 backlog**：本文档。

---

## 2. 延后项归类与解除条件

延后项集中三类，均**非代码缺陷**，按解除条件分批验收即可闭环。

### A. 实机验收类（需原版客户端/服务端同机窗口）

| 项 | 现状替代 | 解除条件 |
|---|---|---|
| P1-T09 真实客户端登录 | bot 100 并发 100% | 用户窗口，原版客户端登录回放 |
| P2-T12 端到端录像 | bot v2 全链路事件守恒 | 用户窗口，登录→选角→进图→移动→聊天→存盘录像 |
| P4-T11 脚本生态实机 | 10 场景净室脚本测试 | 用户窗口，真实客户端跑任务/商店/活动 |
| P5-T11 微端/登录器联调 | update/listsrv/launchgen 回环测试 | 用户窗口，真实微端/登录器全链路 |
| F5.13 混合部署互通 | 黄金回放 + 同库 e2e | 需原版 LFM2 M2 实机 + sel/run 线 REA 证据 |
| F10.6 GameLogin 加载 | 交叉加载验证 + GBK 回读 | 用户窗口 + Config.txt 键名复核 |
| F11.7 客户端资源更新 | 线路分配/粘性/缓存回环测试 | 用户窗口，真实客户端更新 |

**建议**：用户给出一个集中测试窗口（原版客户端 + 服务端同机），按
`docs/ops/record-instructions.md` 录制回放语料后一次性验收上述 7 项。

### B. REA 证据类（需逆向工具/大堆）

| 项 | 现状 | 解除条件 |
|---|---|---|
| P2-T01 M2 CM_/SM_ ident 表 | Ghidra 堆 OOM 延后，重试路径见 m2.md §4 | Ghidra 大堆或分段 decompile ProcessUserMessage |
| P2-T02/T10 混合互通 | 依赖 ident 证据 | ident 表落地后补 sel/run 线互通 |

### C. 远端/评审类

| 项 | 现状 | 解除条件 |
|---|---|---|
| P0 远端三 OS CI 实跑 | 本地 Win-GNU + Linux WSL 实测覆盖 | GitHub 仓库连通后 CI 实跑（macOS 冒烟） |
| ADR-0001~0004、login.md v0 评审 | 草案/v0 已入库 | 用户评审 |

---

## 3. 超越 LFM2 的增强项 Backlog（立项）

OpenM2 净室重写，在**跨平台、工程化、安全、可观测、自动化**五个维度形成对 LFM2
（闭源 Windows 单体）的结构性增强。以下为可继续推进的增强项立项，均**净室可实现、
不依赖实机窗口**，按优先级排序。

### BK-01 确定性质量保障体系（已部分落地，扩展覆盖）

- **目标**：把「正确性」从人工抽查升级为可机械验证的确定性体系。
- **现状**：黄金回放（login/sel/run/log）、`xtask fuzz-proto`、`features-check`、
  `portability-check`、`script-coverage` 已落地。
  **BK-01 部分落地（2026-12-27）**：`xtask fuzz-script`（Mir DSL `parse`/
  `parse_label`/`parse_var`/`Program::compile` 确定性模糊，5 万样本冒烟无 panic，
  含确定性单测）；`xtask fuzz-net`（TokenBucket/IpLimiter 限流入口，2 万样本
  冒烟无 panic）；`xtask fuzz-db`（NameFilter/DenyLists/Moderation/verify_password
  解析入口，5 千样本冒烟无 panic）；`xtask fuzz-m2`（`Map::parse` 地图头/行宽/瓦片
  与 `Deal::parse_line` 元宝流水，2 万样本冒烟无 panic，合法地图逐格语义校验 +
  流水往返一致）；`xtask fuzz-svc`（listsrv/update/tools/center/assets/log/launchgen/gate/plugin-sdk 解析与配置生成入口，含 openwzl/openpak 容器、OWSD 声效表、filter_edit/doctor/import_bytes/ipdb 辅助、import_user_pak 展开、Topology 拓扑 JSON 往返、LoginConfig INI 与客户端 Settings JSON 解析、core 物品/方向代数与注册策略校验，2 万样本冒烟无
  panic，**发现并修复 `convert_dbc::parse` 头截断越界 panic**）；另新增 `xtask fuzz-log`
  （`.nlf` 二进制记录/流式分帧 + UDP 裸 GBK 日志报文 + JSON-lines）；CI `nightly-fuzz`
  任务（schedule 触发：fuzz-proto 100 万样本往返校验 + fuzz-script 20 万 +
  fuzz-net 10 万 + fuzz-db 2 万 + fuzz-m2 2 万 + fuzz-svc 2 万 + fuzz-log 2 万）；
  PR/push 三 OS `build-test` 新增 `Fuzz smoke (BK-01)`（6 个入口各 2000 样本 +
  fuzz-proto 20000 样本）。
- **剩余**：回放语料扩展到 combat/item/castle/span 全消息族（依赖实机录制窗口）。
- **估时**：2 pd。**验收**：fuzz 覆盖入口清单扩充且无 crash（proto/script/net/db/
  m2/svc/log 已达成）；全消息族回放 diff=0（待实机窗口）。

### BK-02 跨平台三 OS 服务端与客户端

- **目标**：服务端 Win-GNU/macOS/Linux 三平台，客户端三平台可玩。
- **现状**：服务端三平台编译+CI 矩阵就绪；客户端 C 轨（F13）20 项已全部验收（20/20），
  C-T01–C-T14 状态已回填规划表（实机类 done-with-deferrals，待用户窗口）。
  **三 OS 服务端运行时冒烟已落地（2026-12-27）**：`openm2-center --check` 预检模式
  （配置解析+拓扑自检+端口探测，通过退出 0 不拉活）；CI 三 OS 矩阵在 release-pack
  后对打包产物 center 二进制加载真实开区配置执行预检（Server runtime smoke），
  断言 `topology OK`/`check OK`；部署文档同步 `--check` 用法。
- **剩余**：客户端三平台实机可玩验证（依赖用户窗口/素材决策）；macOS 服务端实机部署。
- **估时**：8 pd（不含实机）。**验收**：三 OS CI 全绿；客户端 headless 渲染三平台通过。

### BK-03 现代化安全加固

- **目标**：净室实现的鉴权、注入防护、密钥管理。
- **现状**：常量时间 token 比较、回环监听校验、SQL 全参数化、动态片段白名单、
  cargo audit 0 高危。**BK-03 剩余项已落地（2026-12-27）**：`scripts/audit.sh` +
  `.cargo/audit.toml`（已知中危忽略清单，仅登记已评估项）进 CI `security-audit`
  job（PR/push + 每日 schedule）；安全基线与密钥管理规范落盘
  `docs/ops/security-baseline.md`（监听/内网隔离/mTLS 建议、密钥来源与轮换、
  部署检查清单）。
- **剩余**：无（BK-03 完成）。
- **估时**：0 pd。**验收**：已达成（安全基线文档 + 审计脚本进 CI）。

### BK-04 可观测性（结构化日志 + Prometheus）

- **目标**：生产级监控与排障。
- **现状**：tracing 结构化日志、center Prometheus exposition、/metrics HTTP 路由。
  **BK-04 剩余项已落地（2026-12-27）**：告警规则 `docs/ops/alerts.yml`
  （ServiceDown/RestartLoop/PidMissing）；日志保留策略 `LogStore::purge_before`
  （含 `purge_before_retention` 单测）+ `docs/ops/observability.md`（指标/告警/
  保留轮转/演练）；Grafana 示例面板 `docs/ops/grafana-dashboard.json`。
  **队列积压独立指标已落地（2026-12-27）**：`ServiceStatus::queue_backlog`
  （`#[serde(default)]` 兼容旧快照）+ `openm2_service_queue_backlog{service}` gauge
  + `OpenM2QueueBacklog` 告警（>1000 持续 5m）+ Grafana 面板第 5 面板。
  **按类别差异化保留期已落地（2026-12-27）**：`RetentionPolicy { default_days,
  per_category }` + `LogStore::purge_with_retention(now_ts, &policy)`（每类按
  `cutoff = now_ts - days*86400` 删除，负数按 0 处理），2 项新测试绿，文档同步。
- **剩余**：无（BK-04 完成）。
- **估时**：0 pd。**验收**：已达成（告警规则 + 示例面板入库，kill 演练步骤文档化）。

### BK-05 SQLite 单后端存储与迁移工具

- **目标**：SQLite 单后端（用户决策 2026-12-27），迁移/备份/回滚与脱敏测试夹具齐备。
- **现状**：`AccountStore::open` 运行 `crates/db/migrations/` 6 个内嵌迁移；
  `openm2-db convert`/`checksum` 做 SQLite 库间复制与规范化校验和比对。
  **BK-05 调整落地（2026-12-27）**：按用户决策移除 MySQL 后端、
  `migrations_mysql/`、`tests/mysql_backend.rs`、CI `mysql-backend` 任务与
  `scripts/db-rollback.sh` 的 MySQL 分支；`docs/ops/db-migration.md` 改为
  SQLite-only 并补充 `D:\MirServer` 脱敏 SQLite 夹具与加载脚本说明。
- **剩余**：无（BK-05 完成，SQLite-only）。
- **估时**：0 pd。**验收**：SQLite 全套件全绿，无 MySQL 足迹。

### BK-06 脚本与插件生态

- **目标**：Mir DSL + Rhai + WASM 插件三层运行时。
- **现状**：命令矩阵 100%、DSL/VM、Rhai 限额、WASM 插件 SDK + 示例。
  **BK-06 剩余项已落地（2026-12-27）**：插件 ABI 版本化（`MIN_ABI_VERSION`/
  `is_compatible` 兼容窗口 + `abi_version_window`/`abi_mismatch_rejected` 测试，
  宿主采用 `is_compatible` 校验）；`docs/script/plugins.md`（ABI v1 契约、
  版本化流程、热加载/卸载规范、market.json 市场索引、官方脚本场景）；
  官方脚本场景已在 `tests/scripts/` + `scenarios.rs` 锁定。
  **热重载/卸载运行时已落地（2026-12-27）**：`openm2_script::PluginRegistry`
  （load/reload/unload/dispatch/dispatch_all/sync_dir，原子替换 + 失败回退 +
  ABI 门禁 + 目录同步，`plugin_registry::tests` 8 项绿）；**m2 事件循环接入
  已落地（2026-12-27）**：`openm2_m2::plugin_bridge`（`Mob(Died)` → `EVENT_KILL`，
  `Engine::handle` 分发 + `take_effects`，`plugin_bridge::tests` 4 项 +
  `kill_event_dispatches_to_plugin` 绿）。**管理 API `reload` 下发已落地
  （2026-12-27）**：admin-api `/api/plugins`（列目录 + `WasmPlugin::new` 校验）
  与 `/api/plugins/reload`（写 `reload.requested` 标记，m2 轮询 `sync_dir`），
  未配 `--plugins-dir` 返 503，2 项新测试绿。
- **剩余**：无（BK-06 完成）。
- **估时**：1 pd。**验收**：ABI 版本化与热加载/市场规范入库，ABI 兼容窗口与
  热重载测试绿（已达成）。

### BK-07 确定性发布工程

- **目标**：一键可复现的开区包与部署。
- **现状**：`xtask release-pack` 示例开区包 + systemd 单元 + 一键部署脚本 +
  确定性 manifest；**签名校验已落地（2026-12-27）**：manifest 记录每文件 SHA256
  `checksums`，`release-pack --sign-key <key>` 对 manifest 生成 HMAC-SHA256
  `manifest.sig`，`release-verify <dir> [--sign-key <key>]` 逐文件校验和 + 签名校验
  （篡改检出，3 组单测绿）。**跨版本升级/回滚脚本已落地**：包内附带
  `deploy/upgrade.sh`（备份旧版 → 安装新版 → 重启，启动失败自动回滚）与
  `deploy/rollback.sh [stamp]`（从备份恢复 bin/config 并重启），均由
  `OPENM2_DEST`/`OPENM2_BACKUP_DIR` 参数化，`bash -n` 通过。**多区批量开区已落地**：
  `release-pack --zones N`（N=1..=9）生成多区 `topology.json`/`center.json`（区 i 端口
  偏移 i*1000，全局唯一，单区输出与常量一致），`manifest.json` 记录 `zones`。
- **剩余**：无（BK-07 完成）。
- **估时**：0 pd。**验收**：已达成（签名校验 + 升级/回滚 + 多区批量开区）。

### BK-08 净室资源格式解析

- **目标**：WZL/PAK 净室解析，不含版权素材。
- **现状**：asset_tools openwzl 往返/PNG 导出/pak.txt 解析。
- **剩余**：原版加密 WZL 支持——**deferred（2026-12-27 复核）**：解密需原版壳密钥，
  属净室禁止项（`crates/assets/src/container.rs` 模块注释、asset-tools.md §1）；
  净室纪律下仅可做格式兼容且需实机加密样本复核，无样本/密钥前不可开发。
  开放格式 openwzl 往返/PNG 导出/pak.txt 解析已覆盖全部可净室实现的范围。
- **估时**：3 pd。**验收**：加密样本兼容测试（若样本可用）。

---

## 4. 风险与建议

1. **实机窗口是当前唯一硬阻塞**：7 项实机验收集中在用户窗口。建议集中一次测试
   窗口，按 `record-instructions.md` 录制语料后批量验收，避免零散阻塞。
2. **M2 ident 表是混合互通前置**：P2-T02/T10 依赖 ident 证据。建议优先安排 Ghidra
   大堆反编译，解锁混合部署互通这一标志性能力。
3. **Backlog 优先级建议**：BK-01（质量保障）与 BK-03（安全）为最高优先，是发布
   可信度的基石；BK-04/05/07 提升生产可用性；BK-02/06/08 为能力扩展。
4. **评审闭环**：ADR-0001~0004 与 login.md v0 尚未经用户评审，建议在下次窗口一并
   评审，消除「草案未决」项。
