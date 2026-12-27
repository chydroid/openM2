# OpenM2 数据库迁移与回滚（BK-05）

范围：SQLite（开发/单机）与 MySQL（生产）双后端的迁移执行、升级备份/回滚、
大表增量迁移指引，以及 MySQL 实库 CI。

## 1. 迁移机制

- 内嵌迁移（sqlx）：SQLite 方言 `crates/db/migrations/`、MySQL 方言
  `crates/db/migrations_mysql/`，各 6 个文件（account/character/moderation/
  std_tables/item_instance/social）。
- 启动时自动执行：`AccountStore::open`（SQLite）与 `AccountStore::open_mysql`
  分别运行 `MIGRATOR` / `MYSQL_MIGRATOR`；`openm2-db` 默认命令同样跑迁移并
  打印 `accounts=N`。
- 双后端互转：`openm2-db convert` / `checksum`（convert-db 工具），互转后
  `checksum` 一致是验收口径。

## 2. 升级备份与回滚

迁移不可逆（无 down 脚本），回滚策略为**升级前整库备份 + 失败时恢复备份**：

```bash
# SQLite：迁移前在线热备（含 WAL，无需停服）
bash scripts/db-rollback.sh backup /opt/openm2/data/account.db
# 输出备份路径，如 /opt/openm2/data/backup/account.db.20261227T030000Z.bak

# SQLite：迁移失败回滚（先停服）
bash scripts/db-rollback.sh restore <backup_file> /opt/openm2/data/account.db

# MySQL：迁移前逻辑备份 / 失败恢复
bash scripts/db-rollback.sh mysql-dump  mysql://user:pw@host:3306/openm2 /var/backups/openm2.sql
bash scripts/db-rollback.sh mysql-restore mysql://user:pw@host:3306/openm2 /var/backups/openm2.sql
```

- 恢复会覆盖目标库并清理 `-wal`/`-shm`，执行前必须停止 `openm2-db`/`openm2-m2`
  等写入方；`mysql-restore` 依赖 `mysql`/`mysqldump` 客户端。
- 开区包升级：`deploy/upgrade.sh` 已备份 `bin/config/manifest.json`，数据目录
  `data/` 的备份按本节执行（建议接入定时任务，保留最近 N 份）。

## 3. 大表增量迁移指引

对百万行级表（如 `std_item`、`character`、`account`）新增列/回填时避免长事务锁表：

- **分步**：先 `ALTER TABLE ... ADD COLUMN`（SQLite 支持 `ADD COLUMN`；MySQL 加列
  在线 DDL），再按主键分批回填：`UPDATE t SET c = ... WHERE id BETWEEN ? AND ?`，
  每批 1k–10k 行、批间让出锁（`LIMIT` + 循环，禁止单条全表 UPDATE）。
- **SQLite**：写事务保持短小；大表回填后执行 `ANALYZE`；WAL 模式下避免与备份
  热备并发写。
- **MySQL**：`UPDATE ... ORDER BY pk LIMIT n` 循环；`innodb_lock_wait_timeout`
  与复制延迟监控；必要时用影子表 + 切换（新建表→分批拷贝→原子 RENAME）。
- 每批提交后记录进度（如迁移表/日志），支持断点续跑与幂等重试。

## 4. MySQL 实库 CI（env-gated）

- 测试入口：`crates/db/tests/mysql_backend.rs`（`OPENM2_MYSQL_URL` 未设置时打印
  `SKIP` 并通过）；`crates/db/src/convert.rs` 的 `mysql_roundtrip` 同样门控。
- CI 任务 `mysql-backend`（`.github/workflows/ci.yml`）：`mysql:8` 服务容器，
  `OPENM2_MYSQL_URL=mysql://root:openm2@127.0.0.1:3306/openm2_test`，执行
  `cargo test -p openm2-db -- --nocapture`（含上述门控套件）。
- 本地验证（需自备 MySQL）：

```bash
OPENM2_MYSQL_URL='mysql://root:openm2@127.0.0.1:3306/openm2_test' \
  cargo test -p openm2-db --test mysql_backend -- --nocapture
```
