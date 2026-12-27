# 性能基准基线（P7-T03）

## 1. 运行方式

```bash
cargo run -p xtask -- bench --json dist/bench.json
```

产物：`dist/bench.json`（机器可读）与同目录 `bench.md`（Markdown 表）。

## 2. 基准口径

| 基准 | 场景 | 说明 |
|---|---|---|
| engine | 100 entities × 200 rounds | `openm2_m2::Engine` 单 actor 混合消息泵（走 / 聊天 / Tick），与 `bench_single_actor_100_entities` 同口径（P6-T10） |
| engine | 500 entities × 20 rounds | 在线实体数上限的 CPU 侧吞吐基线 |
| render | 1080p headless 100 actors | `openm2_client` Rune 运行时 headless 布局/绘制指令生成帧耗时（ADR 0007，60fps 预算 16.6ms） |

- 不设跨机器硬阈值（CI 机器差异大）：`xtask bench` 只记录实测值，不因机器抖动失败。
- 既有回归断言仍由 `render_perf_baseline_1080p_60fps_budget`（2x 余量 33.3ms）
  与 `bench_single_actor_100_entities`（<30s）承担。

## 3. 本地基线（2026-12-27，Windows GNU debug）

| 基准 | 场景 | 实测 | 吞吐 | 单次耗时 |
|---|---|---|---|---|
| engine | 100 entities × 200 rounds | 1019.81 ms | 21769 msg/s | 45.94 µs |
| engine | 500 entities × 20 rounds | 103.67 ms | 106295 msg/s | 9.41 µs |
| render | 1080p headless 100 actors | 0.027 ms/帧 | 37389 帧/s | 26.75 µs |

> debug 构建数字仅作相对回归基线；release 构建与三平台上机数字由 CI 产物
> `bench-<os>.json` 归档后补充。

## 4. 延期项（done-with-deferrals）

- **LFM2 同机在线数/延迟对标**：需要原版 LFM2 二进制 + 同硬件窗口 + 真实客户端连接，
  待用户窗口；当前已交付可复跑的 `xtask bench` 基线口径与机器可读产物。
- **实机 GPU 帧率**：headless 只测布局/绘制指令生成，图集/精灵批处理待三平台真机冒烟。
