# FEATURES 矩阵核对报告（P6-T09 冲刺·阶段快照）

- 日期：2026-12-26
- 校验：`cargo run -p xtask -- features-check` → OK
- 进度：**133 / 182 已验收（73.1%）**；F13（C 轨客户端 20 项）由 C 轨 DoD 独立清零，不计入本轮服务端冲刺。
- 剔除 F13 后服务端口径：**133 / 162 = 82.1%**。

## 分区覆盖

| 分区 | 项数 | 已验收 | 备注 |
|---|---|---|---|
| F1 总控/拓扑 | 10 | 10 | 清零 |
| F2 账号/登录服务 | 18 | 13 | 余 5：实名/防沉迷/40 开关矩阵/IDS/旧库迁移 |
| F3 登录网关 | 8 | 7 | 余 1：1k 压测 |
| F4 选角网关 | 5 | 3 | 余 2：多分组配置/[sel] 开关映射 |
| F5 游戏网关 | 13 | 10 | 余 3：[Switch] 逐项映射/连接池重连/混合部署实机 |
| F6 引擎/玩法 | 32 | 29 | 余 3：任务系统/bot 30min/端到端实机 |
| F7 存储 | 14 | 11 | 余 3：双链路/静态表/item_instance+社交表 |
| F8 日志/管理 API | 7 | 7 | 清零 |
| F9 脚本 | 20 | 18 | 余 2：英雄服务场景/生态实机 |
| F10 登录器生成 | 7 | 5 | 余 2：NewopUI 引用/实机加载 |
| F11 微端更新 | 8 | 6 | 余 2：微端 ini 导入/实机更新 |
| F12 工具链 | 20 | 15 | 余 5：Logsrv 导入/!Setup 自检/pak-convert/filter-edit/doctor |
| F13 客户端 C 轨 | 20 | 0 | 独立 DoD，未启动 |

## 剩余 49 项分类

### A. 可继续开发（净室可实现，22 项）

按建议顺序（小工具→存储表→配置映射→协议服务）：

1. F12.17 tools filter-edit（过滤词编辑，moderation 列表读写）
2. F12.18 tools doctor（端口/配置/数据完整性体检，复用 center::topology + db 自检）
3. F12.16 tools pak-convert/optimize（复用 asset_tools 净室格式）
4. F12.5 import-ini Logsrv.ini 40+ 开关（复用 import_ini Login 通道）
5. F12.6 import-ini !Setup.txt 端口差异自检（复用 listsrv::parse_setup + topology）
6. F11.6 微端 Config.ini/!serverinfo.txt 导入映射
7. F7.11 静态定义表 std_items/std_monsters/std_magic/std_maps（convert-dbc 产物落库）
8. F7.12 item_instance 表（极品 JSON/绑定/强化，core::item 已有内存形态）
9. F7.13 guild/castle/friend/master_apprentice 表（m2 内存态落库）
10. F9.11 英雄服务等价脚本场景（hero.rs 已有 6 测试，补 scenarios）
11. F6.16 任务系统 QManage/QFunction（script vm 扩展）
12. F2.9 防沉迷标记与开关（convert.rs 已有 anti_addiction 字段）
13. F2.15 import-accounts 旧库迁移（convert.rs 已有 must_change_pw 字段，补 CLI+首登强制改密）
14. F2.12 Logsrv.ini 前 40 开关逐项映射（login config 现 16 项，补齐矩阵测试）
15. F4.4 Config.ini [sel] 开关组映射
16. F4.3 多分组 SelGates_iocp 配置
17. F5.10 Config.ini [Switch] 逐项映射（gate config 补矩阵测试）
18. F5.11 网关↔M2 连接池与重连
19. F7.5 M2 :6000 / LoginSrv :16300 双链路服务
20. F2.14 IDS :5600 与 M2 联动
21. F10.5 NewopUI.Pak 界面配置引用（launchgen 扩展）
22. F2.8 实名认证 URL 对接（可插拔网关，同 gold 模式）

### B. 需实机/长时窗口（用户暂无人工测试窗口，延后 7 项）

- F3.8 1k 连接压测（可自动化，需长时运行窗口）
- F6.31 bot v2 100 并发 30min（同上）
- F5.13 混合部署互通（需原版 LFM2 M2 实机）
- F6.32 端到端实机（需原版客户端）
- F9.20 脚本生态实机验收
- F10.6 GameLogin.exe 实机加载
- F11.7 客户端实机资源更新

### C. F13 客户端 C 轨（20 项，独立 DoD）

F13.1–F13.20：Rune 客户端三平台路线，依赖 ADR-0004（跨平台）评审与素材策略
ADR（F13.5 法务审查）。服务端冲刺不阻塞于此；启动前需用户确认素材包来源。

## 本轮已结清的关键项

- F6.29 地图分片：ADR-0004（map-sharding-deferred）已接受——单 actor 基准
  372k msg/s（release，100 实体）足够，分片暂缓并写明重启条件。
- F5.2/F6.2/F7.7：本轮补实现（client_password_ok / teleport_ok / flush_one），
  测试绿后回填。
- 全部回填项的 tests 字段均映射到真实存在的测试名（features-check 校验通过），
  无占位符。

## 风险与建议

1. B 类 7 项集中在实机验收：建议用户给出一个集中测试窗口（原版客户端+服务端
   同机），按 docs/ops/record-instructions.md 录制回放语料后一次性验收。
2. A 类 22 项按上表顺序继续开发；存储表（F7.11–13）是 trade/guild 持久化的
   前置，优先级高于配置映射类。
3. F13 启动前需用户决策：素材策略（F13.5）与三平台打包优先级。