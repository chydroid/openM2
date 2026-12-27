# ADR-0003：存储策略（SQLite-only）

- **状态**：已确认（用户决策：本项目数据库仅支持 SQLite；测试数据全部采用 SQLite）
- **日期**：2026-12-25（2026-12-27 修订为 SQLite-only）
- **任务**：P0-T08
- **决策者**：用户（最终确认）

---

## 背景

LFM2 的持久化由 DBServer.exe 承担（M2 经 :6000、LoginSrv 经 :16300 访问），
实测支持 SQLite/MySQL 双后端（M2 `!Setup.txt SqliteDBFile`、Dbsrc.ini），
并配套数据转换工具（人物数据 SQLite↔MySQL、DBC2000 导入）。
账号认证在 LoginSrv、角色数据在 DBServer、日志在 LogDataServer，
三者职责分离（路线规划 §1 F2/F7/F8）。DBServer 采用缓冲写（存盘队列），
角色数据以内存为权威、周期落库。

OpenM2 的存储层需要：

1. 对齐上述职责分离与 SQLite 持久化路径，支撑绞杀者迁移期与 LFM2 组件混部；
2. 跨平台（SQLite 文件路径在 Win-GNU/macOS/Linux 一致可用）；
3. 现代化密码安全——LFM2 旧密码哈希不符合当前安全标准；
4. 崩溃一致性——kill -9 后数据一致是 P2-T08 的硬验收。

## 决策

### D1. sqlx + SQLite（唯一后端，WAL）

- 数据访问统一用 **sqlx**（运行时查询 API，异步，天然契合 tokio）。
- **仅支持 SQLite，启用 WAL 模式**；不实现 MySQL 后端、不维护 MySQL 方言迁移
  （用户决策 2026-12-27：本项目数据库仅支持 SQLite）。
- **同一套迁移**：`crates/db/migrations/` 单一来源（6 个文件），
  验收要求「迁移可重放」（P1-T04）、「SQLite 文件库全套件全绿」。
- 配套 `openm2-db convert` / `checksum`：SQLite 库间复制与规范化校验和比对
  （P3-T07/P6，详细规划 §5.3）；`openm2-tools convert-dbc` 将 DBC2000 导入 SQLite。
- **测试数据纪律**：全部测试夹具与脚本采用 SQLite；可从 `D:\MirServer` 的
  SQLite 库提取结构/样本，但须净室脱敏（不得入库明文口令、身份证等隐私字段）。

### D2. 库职责分离

- **账号库与角色库分离**（对齐 LoginSrv/DBServer 职责边界）；
- **日志独立库/文件**（对齐 LogDataServer）：log_* 表结构化存储
  登录/交易/聊天/物品流转/元宝日志，供查询 API（P3，详细规划 §5.2）。
- 核心表按阶段演进：account（P1，含 argon2 pass_hash/salt/二级密码/
  密保/实名/防沉迷/封禁等）→ character（P1 骨架/P2 填充）→
  item_instance、std_*（P2/P5）→ guild/castle/friend 等（P5/P6）。

### D3. 内存权威 + 周期批量落库 + 关键事件即时写

- **角色数据以内存为权威**（M2 actor 持有），与 ADR-0002 的单线程
  消息泵一致：逻辑读写不等待数据库。
- **周期批量落库**：默认 **10 分钟**，可配置；db 侧批量写合并
  （存盘队列，对齐 DBServer 缓冲写）。
- **关键事件即时写**：交易/元宝/删角等不可丢事件绕过周期，立即落库
  （详细规划 §5.1）。
- 退出时落库（P2-T08「存盘队列 + 退出落库」）。

### D4. 密码哈希：argon2，旧库迁移强制首登改密

- 密码哈希采用 **argon2**（account.pass_hash + salt）。
- **不兼容 LFM2 旧哈希**：不实现、不内置旧哈希算法。
- 提供 **`openm2-db import-accounts`** 迁移旧 SQLite 账号库：迁移后
  **强制首次登录改密**，以此完成向 argon2 的过渡（详细规划 §5.2
  明确要求本 ADR 记录该决策）。

### D5. 崩溃恢复：WAL + 周期 checkpoint

- SQLite WAL 模式 + 周期 checkpoint；崩溃后回放 WAL 恢复
  （详细规划 §3.2、§5.1）。
- 验收：崩溃恢复测试——kill -9 后数据一致（P2-T08）；
  内存权威 + 周期落库意味着崩溃最多丢失一个落库周期内的**非关键**
  变更，关键事件因即时写不受此窗口影响。

## 理由

1. **对齐 LFM2 的 SQLite 路径与迁移路径**：库分离 + 缓冲写与原版
   一致，绞杀者迁移期 OpenM2 db 可与 LFM2 SQLite 组件互换；
   `import-accounts` 与 `convert-dbc` 覆盖旧库/静态表导入。
2. **sqlx 的工程收益**：异步无阻塞、参数化查询、内嵌迁移可重放，
   单一后端使测试与运维显著简化。
3. **性能**：内存权威避免每次属性变更打 DB；批量写合并把随机小写
   聚合成批事务，SQLite WAL 下读写不互斥。
4. **安全**：argon2 抗 GPU/ASIC 暴力破解；不引入旧弱哈希实现，
   缩小攻击面与净室负担；强制首登改密使旧库明文/弱哈希风险
   一次性出清。
5. **可验收**：崩溃一致性、迁移可重放、SQLite 全套件全绿都是机械
   可检查的 DoD，不依赖口头承诺。

## 后果与风险

- **正面**：SQLite 零运维即可开区；日志独立便于检索与归档；
  密码安全达到现代标准；跨平台部署与测试一致。
- **成本与风险**：
  - **旧账号迁移体验**：强制首登改密对老玩家有一次性打扰。缓解：
    import-accounts 输出迁移报告；改密流程走 login 服务既有开关
    （P1-T05 密码策略）。
  - **崩溃丢失窗口**：默认 10 分钟内的非关键变更可能丢失。缓解：
    周期可配（运营可调小）；关键事件即时写兜底；文档明确声明
    该语义（与 LFM2 缓冲写行为一致）。
  - **单后端容量上限**：SQLite 写入串行，超大规模并发写入场景不适用。
    缓解：内存权威 + 批量写合并降低写频率；若未来确有需求，另立 ADR
    评估，不在当前范围。
  - **WAL 文件管理**：checkpoint 不及时导致 WAL 膨胀。缓解：
    周期 checkpoint 纳入 db 服务定时任务；`openm2-tools doctor`
    体检覆盖数据完整性（详细规划 §11）。

## 替代方案（未采纳）

1. **SQLite/MySQL 双后端**：原 P3-T01 方案，可对齐 LFM2 双后端生态，
   但维护双方言迁移与双库测试成本高。用户 2026-12-27 决策仅保留
   SQLite，已移除 MySQL 后端、方言迁移与 MySQL CI。否决。
2. **ORM（diesel/sea-orm）**：异步与 SQLite 组合下复杂度高于收益；
   sqlx 参数化查询已覆盖主要安全需求。暂不引入。
3. **每次变更同步写库（无内存权威）**：一致性最强，但吞吐不可接受，
   且偏离 LFM2 缓冲写行为语义。否决。
4. **兼容 LFM2 旧密码哈希**：可免改密迁移，但需净室还原弱哈希并
   长期保留弱算法，安全与净室成本双高。否决，改用强制首登改密。
5. **自研 WAL/存储引擎**：与「不重复造轮子」相悖，SQLite WAL 已
   满足崩溃恢复需求。否决。

## 参考

- 《OpenM2_详细开发规划.md》§5.1（存储策略：sqlx/SQLite WAL/
  库分离/存盘策略）、§5.2（核心表、argon2 与 import-accounts、
  强制首登改密）、§5.3（convert-db/convert-dbc/merge-zone）、
  §3.2（DB 请求-响应+批量写合并、WAL+checkpoint）、
  §2.5（UTF-8 内部编码）、§11（doctor 体检）、
  §9 P1-T04/P2-T08/P3-T01/P3-T07（存储相关任务与验收）
- 《OpenM2_路线规划.md》§1 F7（DBServer SQLite 证据）/F8（日志）、
  §2（sqlx 选型理由）、§4 P1/P3（存储 DoD）
- 关联 ADR：ADR-0002（并发模型：内存权威与 actor 的关系）
- 证据：Dbsrc.ini、M2 `!Setup.txt SqliteDBFile`（实测配置，
  详细规划 §12.1/§12.2）；`D:\MirServer` SQLite 样本库
