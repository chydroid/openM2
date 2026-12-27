# 安全审计报告（P7-T04，2026-12-27）

范围：`cargo audit` 依赖漏洞、管理 API 鉴权（HTTP + legacy 行协议）、
监听地址校验、SQL/命令注入面、敏感字段脱敏。

## 1. 依赖审计（`cargo audit`）

扫描 `Cargo.lock` 351 个 crate，检出 **0 高危 / 0 严重**，2 项中危（上游未修复）：

| ID | Crate | 严重度 | 说明 | 处置 |
|---|---|---|---|---|
| RUSTSEC-2026-0459 | `libsqlite3-sys` 0.30.1 | 6.8 medium | 经 C SQLite CVE-2026-119375 | 需升级 `libsqlite3-sys >= 0.39.0`（sqlx 0.8 尚未跟进），跟踪上游 |
| RUSTSEC-2023-0071 | `rsa` 0.9.10 | 5.9 medium | Marvin 时序侧信道 | 间接依赖，OpenM2 自身不调用 RSA 加解密；跟踪上游升级 |

结论：高危清零（验收项达成）；两项中危为传递依赖，记录为已知风险并跟踪。

## 2. 管理 API 鉴权审计与修复

| 面 | 审计结论 | 修复 |
|---|---|---|
| HTTP Bearer（`crates/admin-api/src/lib.rs::authorized`） | 原用 `==` 比较 token，存在时序侧信道 | 新增 `constant_time_eq`（`subtle::ConstantTimeEq`），Bearer 与 legacy AUTH 统一使用 |
| legacy 行协议 AUTH（`crates/admin-api/src/legacy.rs::handle_line`） | 原用 `*given == t` | 改用 `crate::constant_time_eq`；未鉴权时所有非 AUTH 命令仍返回 `-ERR auth` |
| 非回环监听校验（`crates/admin-api/src/main.rs`） | 原用 `starts_with("127.0.0.1")`/`starts_with("localhost")`，可被 `127.0.0.1.evil.com:8080` 绕过，无 token 即对外暴露管理接口 | 新增 `is_loopback_listen`：按 `:` 分离 host，精确匹配 `localhost` 或 `IpAddr::is_loopback()`；`--listen` 与 `--legacy-listen` 均走此校验，并补 9 组正反例单测 |
| 账号视图脱敏（`AccountView`） | 不暴露 `pass_hash`/`l2_password`/密保答案，契约测试锁定键集 | 无需修改 |

## 3. 注入面审计

| 面 | 证据 | 结论 |
|---|---|---|
| SQL 查询 | `crates/db/src/*.rs` 全部业务查询使用 `sqlx::query(...).bind(...)` 参数化；动态片段仅白名单常量：`character.rs::top` 的 `RankKind::{Level,Exp}` → 固定 ORDER BY 字符串，`std_tables.rs::counts` 的 4 个固定表名数组 | 无 SQL 注入面 |
| 进程拉起 | `crates/center/src/supervisor.rs::supervise` 使用 `Command::new(&spec.program).args(&spec.args)`，无 shell 调用；`ServiceSpec` 由本地 `center.json` 配置提供 | 无命令注入面 |
| 日志库路径 | `admin-api/src/main.rs` 的 `sqlite://{path}` 由本地 CLI 参数提供，非远程输入 | 无远程注入面 |
| legacy 行协议 | 单行上限 4 KiB，命令白名单分派，参数经 `AccountStore` 参数化查询；`LIST` 输出仅账号名与封禁时间 | 无注入面；账号名含空白时按 `split_whitespace` 截断（协议限制，非安全问题） |
| 脚本宿主 | `F9.12` Rhai 宿主 + API 白名单注入、WASM wasmi fuel 限额 | 已有隔离 |

## 4. 验证

- `cargo test -p openm2-admin-api`：lib 10 项 + main 1 项全绿（含新增 `loopback_listen_guard_rejects_spoofed_hosts`）。
- `cargo clippy -p openm2-admin-api --all-targets -- -D warnings`：干净。
- `cargo audit`：0 高危 / 2 中危（见 §1）。

## 5. 遗留风险与建议

1. 跟踪 `sqlx` 上游升级以带入已修复的 `libsqlite3-sys >= 0.39.0`。
2. 生产部署必须显式配置 `--token` 并绑定回环或受控内网；无 token 时仅允许回环监听。
3. `rsa` 为传递依赖，若未来启用相关功能需复核版本。
