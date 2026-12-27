# Soak 压测报告（P7-T02）

- 日期：2026-12-27
- 目标：500 机器人 × 72h soak + 内存/泄漏分析（无崩溃；内存平稳）
- 状态：**工具与内存采样已就绪（done-with-deferrals）**；72h 长跑待长时窗口执行

## 1. 压测夹具

`tests/bot/src/world.rs` 的 `soak_100_bots_30min`（`#[ignore]`，长测默认不跑）：

- 进程内驱动 `openm2-m2` actor 全链路：建账号/建角 → 选角 → 进图 → 合规步频往返移动
  → 聊天 → 离图 → 存盘落库（SQLite 内存库），持续循环至 deadline。
- 环境变量：
  - `OPENM2_SOAK_SECS`：时长秒数（默认 1800 = 30min；72h = 259200）。
  - `OPENM2_SOAK_BOTS`：并发 bot 数（默认 100，clamp 1..=500；地图行数随 bot 数生成）。
- deadline 在 seeding（建号/建角）之后计算，建号耗时不计入 soak 窗口。
- 不变量断言：
  - 事件守恒：每轮 1 `Entered` / 10 `Moved` / 1 `Chat` / 1 `Left`，总数与 bot 完成轮数一致。
  - 落库一致：每 bot 最终位置与存盘一致（往返后回到 x=0，行号=bot 序号）。
  - 内存平稳（P7-T02）：`start`/`end` 采样 RSS（`openm2_platform::memory_rss_kb`），
    断言 `end <= max(2 * start, start + 128 MiB)`；每 60s 进度行打印 `rss_kb`。
- RSS 采样：`openm2_platform::memory_rss_kb() -> Option<u64>`（KiB）——
  Linux 读 `/proc/self/status` 的 `VmRSS`；macOS 调 `ps -o rss=`；
  Windows 调 `GetProcessMemoryInfo`（windows-sys 依赖仅允许在 platform crate，§2.5）。

## 2. 本地短时冒烟（2026-12-27，Windows GNU）

```bash
OPENM2_SOAK_SECS=10 OPENM2_SOAK_BOTS=100 \
  cargo test -p openm2-bot soak_100 -- --ignored --nocapture
```

结果：`soak done: 10s rounds=41800 entered=41800 moved=418000 chat=41800 left=41800`；
`soak memory: bots=100 start_kb=14324 end_kb=15100`（增长 776 KiB，远低于 128 MiB 阈值）；
事件守恒与落库一致断言全通过。

## 3. 72h 长跑执行方式（待长时窗口）

```bash
# 500 bot × 72h（259200s），每 60s 打印进度与 RSS
OPENM2_SOAK_SECS=259200 OPENM2_SOAK_BOTS=500 \
  cargo test --release -p openm2-bot soak_100 -- --ignored --nocapture \
  2>&1 | tee soak-500x72h.log
```

- 观察项：`soak progress` 行的 `rss_kb` 应平稳（不持续单调上升）；结束断言无崩溃/守恒/落库一致。
- 泄漏判定：若 `end` 超过阈值，按 `samples_kb` 序列定位上升阶段，优先排查
  actor 事件队列积压（`out` 未消费会 backpressure）、`SaveQueue` 未 flush、SQLite 连接增长。

## 4. 边界

- 当前 soak 为进程内 actor 全链路（无真实 TCP 客户端）；TCP 侧以
  `hundred_concurrent_logins`/`openm2-bot` CLI 与 100 并发世界会话测试覆盖。
- 72h 实跑依赖长时窗口（用户无人工测试窗口），报告待长跑后回填实测数据。
