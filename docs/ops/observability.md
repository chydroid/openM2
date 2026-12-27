# OpenM2 可观测性运维指南（BK-04）

指标来源：`openm2-admin-api` 的 `GET /metrics`（`center::metrics` Prometheus 文本
exposition，0.0.4），指标由 center 巡检刷新。

## 1. 指标清单

| 指标 | 类型 | 说明 |
|---|---|---|
| `openm2_service_up{service}` | gauge | 服务健康（1=健康，0=down） |
| `openm2_service_restarts{service}` | counter | 累计重启次数 |
| `openm2_service_pid{service}` | gauge | 当前 PID（0=未运行） |
| `openm2_service_queue_backlog{service}` | gauge | 待处理队列积压（0=无积压） |

`service` 标签与 `center.json` 服务名一致（`login-gate`、`login`、`log`、
`z0-db`、`z0-m2`、`z0-selgate`、`z0-rungate0` …），多区由 `release-pack --zones N`
生成后自动扩展。

## 2. 告警规则

规则文件：[alerts.yml](alerts.yml)（Prometheus rule file，可直接被
`rule_files` 加载）：

| 告警 | 表达式 | 级别 | 含义 |
|---|---|---|---|
| `OpenM2ServiceDown` | `openm2_service_up == 0` 持续 1m | critical | 服务宕机且拉活未恢复（检查端口冲突/二进制缺失） |
| `OpenM2ServiceRestartLoop` | `increase(openm2_service_restarts[5m]) > 5` 持续 2m | warning | 重启循环（端口占用/配置错误/崩溃） |
| `OpenM2ServicePidMissing` | `openm2_service_up == 1 and openm2_service_pid == 0` 持续 1m | warning | 探测健康但无 PID（外部进程占端口或状态陈旧） |
| `OpenM2QueueBacklog` | `openm2_service_queue_backlog > 1000` 持续 5m | warning | 队列积压过高（处理瓶颈/下游阻塞） |

**端口冲突**：center 启动前做占用探测并拒绝启动，同时服务会表现为 down /
重启循环，由上述告警覆盖；排障时查看 center stderr 的
`ports already in use` 输出。

**队列积压**：`openm2_service_queue_backlog{service}` 由 `ServiceStatus::queue_backlog`
（`openm2-center`，`#[serde(default)]` 兼容旧快照）暴露为 gauge；积压超过 1000 持续 5
分钟触发 `OpenM2QueueBacklog`，同时结合 `OpenM2ServiceRestartLoop` +
`OpenM2ServiceDown` 综合判断可观测缺口。

## 3. Gondana 示例面板

[grafana-dashboard.json](grafana-dashboard.json) 为可导入的 Grafana 面板
（服务健康数、服务总数、各服务 5 分钟重启增量、up 状态时间序列）：

```bash
# Grafana → Dashboards → Import → 上传 grafana-dashboard.json
# 或 curl 导入（替换 $GRAFANA 与 $TOKEN）
curl -X POST "$GRAFANA/api/dashboards/db" -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d "$(jq -n --slurpfile d docs/ops/grafana-dashboard.json '{dashboard: $d[0], overwrite: true}')"
```

数据源为 Prometheus（抓取 `openm2-admin-api` 的 `/metrics`）。

## 4. 日志保留与轮转策略

日志落 SQLite（`openm2-log.db`，WAL；`openm2-log [listen_addr] [db_path]`）。
保留策略由 `LogStore::purge_before(cutoff_ts)` 提供（删除 `ts < cutoff` 的记录，
返回删除条数；见 `crates/log/src/store.rs`，含单测 `purge_before_retention`）。

建议配置（保留 30 天，每日 03:30 清理）：

```bash
# 方式一：sqlite3 CLI（cutoff = now - 30d）
sqlite3 "$LOG_DB" "DELETE FROM log_record WHERE ts < strftime('%s','now','-30 days');"

# 方式二：crontab
30 3 * * * sqlite3 /opt/openm2/data/openm2-log.db "DELETE FROM log_record WHERE ts < strftime('%s','now','-30 days');"
```

- 清理走同一 SQLite WAL 库，无需停服；大表清理建议在低峰执行并先 `VACUUM` 回收空间。
- `log_record` 含 `category`/`ts` 索引约定（查询契约见 log.md）；**按类别差异化保留期**
  由 `LogStore::purge_with_retention(now_ts, &RetentionPolicy)` 提供：
  `RetentionPolicy { default_days, per_category }`，`per_category` 单列类别覆盖
  `default_days`（如 `chat` 7 天、`login` 90 天），`cutoff = now_ts - days*86400`
  （负数按 0 处理，`ts < cutoff` 删除），返回删除总条数（见 `crates/log/src/store.rs`，
  含 `purge_with_retention_per_category` / `retention_policy_cutoff` 单测）。
  运维侧仍可用上面的 sqlite3/crontab 方式，或调用该 API 的常驻清理任务。
- 日志导出用 `export_jsonl`（JSON-lines，与接收 schema 一致，可回灌）。
- 数据库文件本身的轮转/备份由运维层负责（`deploy/upgrade.sh` 已备份
  `bin/config/manifest.json`，数据目录 `data/` 需另行备份）。

## 5. 演练建议

1. 部署示例开区包并启动 `openm2-center`，抓取 `/metrics` 确认 3 个指标存在。
2. kill 一个受管子进程：`openm2_service_up` 先 0 → 拉活后恢复 1、
   `openm2_service_restarts` +1；若连续崩溃则 `OpenM2ServiceRestartLoop` 触发。
3. 人为占用一个拓扑端口再重启 center：center 拒绝启动，验证端口冲突排障路径。
