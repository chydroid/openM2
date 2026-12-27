# OpenM2 文档站

OpenM2 全部文档的索引入口。按「新手开区 → 运维 → 协议 → 脚本 → 架构决策」的路径组织，
新手按本页顺序阅读，可在 1 小时内完成首个开区。

## 新手开区路径（按顺序）

1. **[README](../README.md)** — 项目概览、构建、目录、跨平台承诺
2. **[部署指南](ops/deploy.md)** — 示例开区包生成、Linux systemd、一键部署脚本
3. **[登录协议](protocol/login.md)** — 登录链路帧格式、6-bit 编解码、握手
4. **[选角协议 SelGate](protocol/selgate.md)** — SelGate 选角消息族与实机证据
5. **[M2 引擎协议](protocol/m2.md)** — 游戏引擎消息、RunGate 兼容握手
6. **[远程管理协议](protocol/remote-admin.md)** — 管理 API / 远程账号管理兼容层
7. **[脚本命令矩阵](script/commands.md)** — Rhai 脚本命令全量清单（1062 行）

## 运维

| 文档 | 内容 |
|---|---|
| [deploy.md](ops/deploy.md) | 示例开区包、systemd 单元、一键部署 |
| [security-audit.md](ops/security-audit.md) | 依赖审计、鉴权、注入面（P7-T04） |
| [security-baseline.md](ops/security-baseline.md) | 安全基线、密钥管理、周期审计（BK-03） |
| [observability.md](ops/observability.md) | 指标、告警规则、日志保留、Grafana 面板（BK-04） |
| [db-migration.md](ops/db-migration.md) | SQLite 单后端迁移、升级备份/回滚、脱敏测试夹具（BK-05） |
| [proto-fuzz.md](ops/proto-fuzz.md) | proto 确定性模糊测试（P7-T01） |
| [soak.md](ops/soak.md) | 500 bot soak 压测与内存采样（P7-T02） |
| [bench.md](ops/bench.md) | 性能基准基线：引擎吞吐 + headless 渲染帧耗时（P7-T03） |
| [features-report.md](ops/features-report.md) | FEATURES 矩阵清零报告 |
| [gate0-report.md](ops/gate0-report.md) | Gate-0 三平台冒烟与风险记录 |
| [review.md](ops/review.md) | P7-T08 复盘与超越 LFM2 的增强项 backlog（BK-01~08） |
| [record-instructions.md](ops/record-instructions.md) | 黄金回放录制指引 |

## 协议规格

| 文档 | 内容 |
|---|---|
| [login.md](protocol/login.md) | 登录链路（帧定界、头布局、greeting、握手） |
| [selgate.md](protocol/selgate.md) | SelGate 选角（CM/SM ident、网关转发） |
| [m2.md](protocol/m2.md) | M2 引擎消息与 RunGate 兼容握手 |
| [remote-admin.md](protocol/remote-admin.md) | 远程管理兼容层（等价协议 v0） |
| [remote-script.md](protocol/remote-script.md) | 远程脚本下发 |
| [db.md](protocol/db.md) | 数据库 schema 与导入 |
| [combat.md](protocol/combat.md) | 战斗消息 |
| [castle.md](protocol/castle.md) | 攻城/行会消息 |
| [item.md](protocol/item.md) | 物品消息 |
| [hero.md](protocol/hero.md) | 角色消息 |
| [gold.md](protocol/gold.md) | 金币/经济消息 |
| [span.md](protocol/span.md) | 地图分片 |
| [update.md](protocol/update.md) | 资源更新 |
| [log.md](protocol/log.md) | 日志服务 |
| [listsrv.md](protocol/listsrv.md) | 列表服务 |
| [launchgen.md](protocol/launchgen.md) | 开区配置生成 |
| [merge-zone.md](protocol/merge-zone.md) | 合区 |
| [convert-dbc.md](protocol/convert-dbc.md) | DBC 转换 |
| [ipdb.md](protocol/ipdb.md) | IP 库 |
| [weapon-sound.md](protocol/weapon-sound.md) | 武器声效 |
| [asset-tools.md](protocol/asset-tools.md) | 资源工具 |

## 脚本

| 文档 | 内容 |
|---|---|
| [commands.md](script/commands.md) | Rhai 脚本命令矩阵（F9.1 全量命令） |
| [plugins.md](script/plugins.md) | WASM 插件 ABI 版本化、热加载规范、市场索引（BK-06） |

## 架构决策记录（ADR）

| 文档 | 内容 |
|---|---|
| [0001-clean-room-boundary.md](adr/0001-clean-room-boundary.md) | 净室边界（不内置出厂口令等） |
| [0002-concurrency-model.md](adr/0002-concurrency-model.md) | 并发模型 |
| [0003-storage-strategy.md](adr/0003-storage-strategy.md) | 存储策略 |
| [0004-cross-platform-strategy.md](adr/0004-cross-platform-strategy.md) | 跨平台策略 |
| [0004-map-sharding-deferred.md](adr/0004-map-sharding-deferred.md) | 地图分片延后决策 |
| [0005-assets-strategy.md](adr/0005-assets-strategy.md) | 资源策略 |
| [0006-audio-strategy.md](adr/0006-audio-strategy.md) | 音频策略 |
| [0007-render-perf.md](adr/0007-render-perf.md) | 渲染性能 |

## 校验

文档变更若涉及 FEATURES 矩阵或脚本命令，需通过：

```bash
cargo run -p xtask -- features-check       # FEATURES 格式/已验收必须有测试
cargo run -p xtask -- script-matrix-check  # 脚本命令矩阵
cargo run -p xtask -- script-coverage      # 命令长尾覆盖率 ≥95%
```
