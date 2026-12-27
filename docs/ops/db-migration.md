# OpenM2 数据库迁移与回滚（BK-05；SQLite-only）

范围：SQLite 单后端的迁移执行、升级备份/回滚、大表增量迁移指引，
以及基于 `D:\MirServer` 的 SQLite 测试数据夹具与加载脚本。

## 1. 迁移机制

- 内嵌迁移（sqlx）：SQLite 方言 `crates/db/migrations/`，6 个文件
  （account/character/moderation/std_tables/item_instance/social）。
- 启动时自动执行：`AccountStore::open` 运行 `MIGRATOR`；
  `openm2-db` 默认命令同样跑迁移并打印 `accounts=N`。
- SQLite 库间复制与校验：`openm2-db convert` / `checksum`
  （convert-db 工具），复制后 `checksum` 一致是验收口径。

## 2. 升级备份与回滚

迁移不可逆（无 down 脚本），回滚策略为**升级前整库备份 + 失败时恢复备份**：

```bash
# SQLite：迁移前在线热备（含 WAL，无需停服）
bash scripts/db-rollback.sh backup /opt/openm2/data/account.db
# 输出备份路径，如 /opt/openm2/data/backup/account.db.20261227T030000Z.bak

# SQLite：迁移失败回滚（先停服）
bash scripts/db-rollback.sh restore <backup_file> /opt/openm2/data/account.db
```

- 恢复会覆盖目标库并清理 `-wal`/`-shm`，执行前必须停止 `openm2-db`/`openm2-m2`
  等写入方。
- 开区包升级：`deploy/upgrade.sh` 已备份 `bin/config/manifest.json`，数据目录
  `data/` 的备份按本节执行（建议接入定时任务，保留最近 N 份）。

## 3. 大表增量迁移指引

对百万行级表（如 `std_item`、`character`、`account`）新增列/回填时避免长事务锁表：

- **分步**：先 `ALTER TABLE ... ADD COLUMN`，再按主键分批回填：
  `UPDATE t SET c = ... WHERE id BETWEEN ? AND ?`，每批 1k–10k 行、
  批间让出锁（禁止单条全表 UPDATE）。
- **SQLite**：写事务保持短小；大表回填后执行 `ANALYZE`；WAL 模式下避免与备份
  热备并发写；必要时用影子表 + 切换（新建表→分批拷贝→原子 RENAME）。
- 每批提交后记录进度（如迁移表/日志），支持断点续跑与幂等重试。

## 4. SQLite 测试数据夹具（D:\MirServer 来源，净室脱敏）

- 来源：`D:\MirServer\LoginSrv\IDDB\Account.DB`（旧账号表结构）、
  `D:\MirServer\Mud2\DB\GEEM2.db`（Magic/Monster/StdItems 静态表结构）、
  `D:\MirServer\DBServer\FDB\RoleData.db`（Human/Hero/物品/魔法表结构）、
  `D:\MirServer\Mir200\M2Data\ApexM2Data.DB`（StorageEx 仓库表结构）。
- 纪律：**不入库原版明文口令、身份证/手机号/密保答案、仓库口令等隐私字段**；
  仅提取结构语义与脱敏后的合成样本，生成 4 份 SQLite 夹具
  `tests/fixtures/sqlite/`（`legacy_accounts.db`、`std_tables.db`、
  `character_data.db`、`storage_ex.db`）与加载脚本 `scripts/load-fixture.sh`。
- 重新生成：`python scripts/gen-sqlite-fixtures.py`（只读访问 `D:\MirServer`，
  输出确定性）。
- 加载示例：

```bash
bash scripts/load-fixture.sh tests/fixtures/sqlite/legacy_accounts.db /tmp/openm2_test.db
cargo test -p openm2-db -- --nocapture
```

- CI 三 OS 矩阵直接跑 `cargo test --workspace`，全部使用 SQLite 内存库或
  仓库内脱敏 SQLite 夹具，无外部数据库依赖。
