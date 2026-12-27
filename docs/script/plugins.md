# OpenM2 插件规范（BK-06）

范围：WASM 插件 ABI v1 契约、ABI 版本化策略、热加载与卸载约定、插件市场索引格式。
实现：`crates/plugin-sdk`（插件侧，无第三方依赖）、`crates/script/src/wasm_host.rs`
（wasmi 纯 Rust 宿主，三平台无 JIT 依赖）。

## 1. ABI v1 契约

### 1.1 插件导出（wasm32）

| 导出 | 签名 | 说明 |
|---|---|---|
| `openm2_abi_version` | `() -> i32` | 必须落在宿主兼容窗口 `MIN_ABI_VERSION..=ABI_VERSION`（当前 `1..=1`） |
| `openm2_subscriptions` | `() -> i32` | 事件订阅位掩码 |
| `openm2_alloc` | `(i32) -> i32` | 在插件线性内存分配 payload 缓冲区，返回指针 |
| `openm2_on_event` | `(kind: i32, ptr: i32, len: i32) -> i32` | 1=已处理，0=忽略 |

### 1.2 宿主导入（模块名 `openm2`）

| 导入 | 签名 | 说明 |
|---|---|---|
| `query` | `(ptr, len) -> i64` | 只读查询（Rhai 宿主同构） |
| `add_gold` | `(i64)` | 加金币（记录为 Effect，由 m2 统一应用） |
| `give_item` | `(ptr, len, count) -> i32` | 发物品 |
| `send_msg` | `(channel, ptr, len)` | 发消息 |
| `log` | `(ptr, len)` | 记录日志（Effect::Custom） |

### 1.3 事件与订阅位

| 事件 | kind | 订阅位 | payload 字段（`\t` 分隔，UTF-8） |
|---|---|---|---|
| `login` | 1 | `SUB_LOGIN = 1<<0` | 名字 / 等级 / 金币 |
| `levelup` | 2 | `SUB_LEVELUP = 1<<1` | 名字 / 等级 |
| `kill` | 3 | `SUB_KILL = 1<<2` | 击杀者 / 目标 / 地图 |
| `trade` | 4 | `SUB_TRADE = 1<<3` | 角色 / 物品 / 数量 |

`SUB_ALL` 为全部事件位；未订阅事件由宿主直接跳过，不调用 `openm2_on_event`。
payload 编解码见 `openm2_plugin_sdk::encode_payload` / `parse_payload`
（`\t` 分隔，空串解析为空切片）。

### 1.4 资源限额

- `fuel_per_event`（默认 `1_000_000`）：单次事件分发指令预算，死循环插件会被
  wasmi fuel 机制终止并返回 `PluginError::LimitExceeded`。
- `max_payload`（默认 64 KiB）：超限 payload 拒绝分发。
- 宿主状态 `HostState` 与 Rhai 宿主同构，副作用只记 `Effect`，由 m2 统一应用。

## 2. ABI 版本化策略

- **版本号语义**：`openm2_abi_version` 返回整数主版本。v1 内只做向后兼容的追加
  （新增事件类型、新增导入、新增订阅位），**不得**修改已有导出/导入签名或 payload
  字段语义。
- **兼容窗口**：`MIN_ABI_VERSION..=ABI_VERSION`（当前 `1..=1`），由
  `openm2_plugin_sdk::is_compatible` 判定；宿主加载时校验，不匹配返回
  `PluginError::AbiMismatch { found }`（不执行任何插件代码路径）。
- **破坏性变更流程**：修改已有语义/删除导出 → `ABI_VERSION += 1`，`MIN_ABI_VERSION`
  至少保留上一主版本一个发布周期（若需兼容旧插件），并在本文件更新契约表；
  同步更新 `wasm_host` 测试中的 ABI mismatch 用例。
- **发布检查清单**（改 ABI 时逐项确认）：
  1. `openm2_plugin_sdk::ABI_VERSION` 与宿主 `wasm_host` 常量一致；
  2. 契约表（本文件 §1）与 SDK 常量/注释一致；
  3. `cargo test -p openm2-plugin-sdk -p openm2-script` 全绿；
  4. 新版插件示例以 `openm2_abi_version` 返回新版本号。

## 3. 插件热加载规范

当前运行时为**进程内加载**：`WasmPlugin::new(wasm_bytes, limits)` 一次性编译并
校验导出/ABI；副作用通过 `Effect` 队列交 m2 应用。热加载的目标约定：

- **重载触发**：监听插件目录（`plugins/*.wasm`）变更事件或管理 API 下发
  `reload`；以「新实例完整加载并校验通过」为前置条件，失败保留旧实例
  （原子替换，失败回退）。
- **排空**：旧实例在替换前先完成在途事件分发（`dispatch` 结束后），期间新事件
  走新实例；不得并发调用同一 `Store`。
- **卸载**：移除订阅位并丢弃实例，已记录未应用的 `Effect` 仍由 m2 统一应用。
- **版本门禁**：重载同样执行 `is_compatible` 校验，ABI 不匹配的插件拒绝加载并
  保留旧实例。
- **可观测**：加载/重载/失败/拒绝写入结构化日志与 `/metrics`（当前
  `openm2_service_*` 指标不覆盖插件，重载指标列为后续扩展）。
- **运行时实现（BK-06，2026-12-27）**：`openm2_script::PluginRegistry`
  （`crates/script/src/plugin_registry.rs`）按本节契约落地：
  - `load(name, wasm)`：首次加载，同名已存在拒绝（防误覆盖）；
  - `reload(name, wasm)`：原子替换——新实例完整加载并校验（含 ABI 门禁）
    通过后才替换，失败保留旧实例；未注册名字等价首次加载；
  - `unload(name)`：移除并返回旧实例，未应用 Effect 由 m2 统一应用；
  - `dispatch(name, kind, payload)`：按名字分发，未注册/未订阅返回 Ok(None)；
  - `sync_dir(dir)`：目录同步——扫描 `dir/*.wasm`（文件名为插件名），
    未注册 → load、已注册 → reload（原子替换，失败保留旧实例并记入
    `SyncReport.failed`）；不自动卸载已消失文件的插件（需显式 `unload`）。
  注册表由宿主单线程事件循环持有（与 wasmi Store 不得并发调用一致），
  「排空」语义由顺序调用保证：在途 dispatch 结束后才执行 reload/unload。
  测试：`plugin_registry::tests` 8 项（加载/分发/卸载、重复加载拒绝、
  新版本生效、坏插件回退、ABI 不匹配拒绝保留旧实例、未注册重载、
  目录同步加载/重载/失败回退、目录缺失报错）。
  - `dispatch_all(kind, payload)`：向所有已注册插件广播（按名字排序，确定性
    收集 Effect；单个插件错误跳过不中断其他插件）。
  **m2 事件循环接入（2026-12-27）**：`openm2_m2::plugin_bridge` 把
  `EngineEvent::Mob(MobEvent::Died)` 映射为 `EVENT_KILL`（payload：击杀者 /
  目标 / 地图），`Engine::handle` 在事件产生后分发并把 Effect 收集到
  `pending_effects`，IO 层用 `Engine::take_effects()` 取走统一应用；
  `Engine::with_plugins` / `plugins_mut` 注入注册表。测试：
  `plugin_bridge::tests` 4 项 + `engine::tests::kill_event_dispatches_to_plugin`。
  **管理 API `reload` 下发已落地（2026-12-27）**：admin-api 新增
  `GET /api/plugins`（列 `plugins_dir/*.wasm` 并逐一按 `WasmPlugin::new`
  校验 ABI/导出，返回 `PluginView{name,bytes,loadable,error}`）与
  `POST /api/plugins/reload`（写 `reload.requested` 标记文件，供 m2 轮询后
  调用 `PluginRegistry::sync_dir`；`--plugins-dir` 未配置时两族端点均 503）。
  测试：`plugins_endpoint_503_without_dir`、`plugins_list_and_reload_marker`。

## 4. 插件市场索引格式（`market.json`）

```json
{
  "schema": 1,
  "plugins": [
    {
      "id": "demo-levelup-bonus",
      "name": "升级奖励",
      "version": "1.0.0",
      "abi": 1,
      "events": ["levelup"],
      "sha256": "<wasm 文件 hex SHA256>",
      "url": "https://example.invalid/plugins/demo-levelup-bonus-1.0.0.wasm",
      "description": "升级时加金币/发物品（官方示例）"
    }
  ]
}
```

- `id` 唯一且稳定；`version` 语义化版本；`abi` 必须满足宿主兼容窗口；
  `sha256` 校验下载产物后方可加载；`events` 取自 §1.3 事件名。
- 市场索引为可选增强：离线部署可直接把 `.wasm` 放入 `plugins/` 目录。

## 5. 官方脚本场景（等价脚本集）

`tests/scripts/` 下的净室自建场景（`crates/script/src/scenarios.rs` 逐项断言）：

| 脚本 | 场景 |
|---|---|
| `mowangling.txt` | 魔王岭（等级门槛/传送/奖励） |
| `tavern.txt` | 酒馆（对话/任务分支） |
| `personal_shop.txt` | 个人商店（买卖/价格） |
| `quest.txt` | 任务链（进度/交付） |
| `hero_service.txt` | 英雄服务（英雄相关指令） |

更多官方场景（插件版登录礼包/升级/击杀/交易）在示例插件
`demo-levelup-bonus` 中给出，行为与 Rhai 宿主 `demo` 等价
（`wasm_host::tests::demo_levelup_bonus_equiv` 锁定）。
