# SelGate / RunGate 网关规格 v0（P2-T03）

状态：草案（评审延后，按用户决策以自动化测试替代实机验收）。
净室声明：本文仅记录**行为规格与证据地址**；实现引用本文，不翻译反编译代码。
证据对象：`.sinocode/dump_SelGate/SelGate_unpacked.exe`（脱壳副本，sha256
`d81b231136e28d4588103bad8b139217ce07f745e1e501a5fd70f69fdaebdb45`）。
地址均为**文件偏移**（REA inspect-file-strings 窗口 0..600000，min-length 4，
evidence `ev_0a6dfe3098154e6d210f68634deb816c6f1bccea7766ec27422b37ca247d0b65`）。

## 1. 拓扑与角色

- SelGate：客户端选角阶段网关。监听 `GatePort`，向后端 `ServerAddr:ServerPort`
  转发（证据：`+0x79900 ServerAddr`、`+0x79914 ServerPort`、`+0x79928 GatePort`、
  `+0x7993c SelGate` 节名）。
- 支持多网关实例：`ServerAddr1/ServerPort1/GatePort1`（`+0x79d5c..0x79d84`），
  `Count`（`+0x79d34`）与 `SelGates_iocp`（`+0x798e8`）表明 IOCP 多实例管理。
- 后端连接管理：`TGameServerManager`（`+0x78a8d`）、`TIOCPServer`（`+0x789d9`）、
  `Connection GS`（`+0x77738`）、`Connect To Server Error`（`+0x7749c`）、
  `Recv Buffer From Server Error: %s`（`+0x77abc`）。
- 会话管理：`TUserManager`（`+0x834e1`）、`TSessionObj.UserLeave: %d %s`
  （`+0x833a4`）、`TUserManager::DeleteUser %d: %s`（`+0x852d4`）、
  `TSendQueue`（`+0x853dd`）。
- RunGate 与 SelGate 同构（P1 已录 LoginGate 同族证据，见 login.md §6）；
  本文反外挂基线对两者通用。

## 2. 配置文件（.\Config.ini，证据 +0x8089c）

[SelGate] / [RunGate] 节键（字符串证据）：

| 键 | 证据偏移 | 语义（推断自键名+UI 控件名） | OpenM2 gate 映射 |
|---|---|---|---|
| ServerAddr / ServerPort | +0x79900 / +0x79914 | 后端地址/端口 | `backend.addr/port` |
| GatePort | +0x79928 | 监听端口 | `listen` |
| MaxConnectOfIP | +0x797ac | 每 IP 最大连接数 | `max_conn_per_ip`（P1-T03 已有） |
| CheckNewIDOfIP | +0x797c4 | 每 IP 新账号/新会话速率检查 | `new_id_rate_per_ip` |
| MaxClientPacketCount | +0x797fc（UI 名 `MaxClientPacketCount2`，尾字符为 RTTI 长度字节） | 单位时间客户端包数上限（CC 判定） | `max_packet_rate` |
| CheckNullSession | +0x7982c | 空会话（连上不发数据）检测 | `null_session_timeout` |
| OverSpeedSendBack | +0x79848 | 超速时回退/退回包 | `overspeed_sendback` |
| KickOverSpeed | +0x7987c | 超速踢线开关 | `kick_over_speed` |
| KickOverPacketSize | +0x79894 | 超尺寸包踢线开关 | `kick_over_packet_size` |
| BlockIPMethod | +0x798b0 | 封 IP 方式（UI 单选：`rdAddBlockList` +0x7d626 / `rdDisConnect` +0x7d64f） | `block_ip_method = blocklist|disconnect` |

UI 佐证：`etMaxConnectOfIP`（+0x7d54e）、`cbCheckNullConnect`（+0x7d591）、
`etMaxClientMsgCount`（+0x7d5e0）、`cbKickOverPacketSize`（+0x7d662）、
`PacketRuleConfig`（+0x7dae7）。

## 3. IP 黑名单

- `.\BlockIPList.txt`（+0x7a054、+0x7a120 两处引用：读+写）。
- `.\BlockIPAreaList.txt`（+0x7a6c0、+0x7a790）：IP 段过滤。
- 日志：`Block IP: %s`（+0x8432c）、`Block IP Area: %s`（+0x84344）。
- 管理菜单：临时/永久黑名单互转（`APOPMENU_AllToTempBLOCKLIST` +0x7d2c9、
  `TPOPMENU_ALLTOBLOCKLIST` +0x7d2eb 等）→ OpenM2 以 admin-api 端点替代 GUI。
- `ForwardGate` 将黑名单分为两层：文件黑名单（`BlockIPList.txt` 精确 IP +
  `BlockIPAreaList.txt` 点分段前缀，如 `10.0.`）与动态封禁（`BlockIPMethod=1` 违规加入，
  仅驻内存）。文件黑名单按 mtime 每 2s 监视自动热加载，重载不覆盖动态封禁。
- admin-api 黑名单端点（Bearer 鉴权同其它 `/api/*`；需 `--blocklist <path>`，
  `--blockarea` 省略时默认同目录 `BlockIPAreaList.txt`；未配置返回 `503`）：
  - `GET /api/blocklist` → `{"exact":[...], "prefixes":[...]}`；
  - `POST /api/blocklist`：正文 `{"ip":"1.2.3.4"}` 或 `{"prefix":"10.0."}`（二选一，
    非法返回 `400`），去重追加写入对应 txt（保留注释，已存在返回 `changed=false`）；
  - `DELETE /api/blocklist/{entry}`：从对应 txt 删除精确匹配的非注释行并返回 `changed`。
  端点只写持久化 txt，运行中的网关通过上述 mtime 热加载在 2s 内生效；动态封禁不可经
  txt 端点清除（重启网关清空）。

## 4. 攻击判定与踢线（反外挂基线）

日志字符串（行为证据）：

| 日志 | 证据偏移 | 触发 |
|---|---|---|
| `CC Attack, Kick: ` | +0x82f8c | 包频率超 MaxClientPacketCount |
| `$ Attack, Kick: ` | +0x82fac | 封包尺寸/格式异常（前缀 `$` 为日志分类符） |
| `$ Attack2, Kick: ` | +0x82fc8 | 第二类封包攻击（超速/空会话） |
| `Client Connect Time Out: ` | +0x81d78 | 空会话超时（CheckNullSession） |

OpenM2 基线（P2-T03 验收项，逐项测试）：
1. 频率：令牌桶超限 → 断开（对应 CC Attack）。
2. 尺寸：单帧正文超上限 → 断开（KickOverPacketSize）。
3. 速度：移动包间隔低于阈值 → 先 SendBack 回退，累计超限踢线
   （OverSpeedSendBack + KickOverSpeed；引擎侧 P2-T06 联动）。
4. 每 IP 连接数：超 MaxConnectOfIP 拒绝 accept。
5. 空会话：握手超时断开。
6. 黑名单：BlockIPList 精确匹配 + AreaList 前缀匹配，命中即拒。
7. 新建会话速率（CheckNewIDOfIP）：`GateIniConfig::to_gate_config` 在开关开启时把
   `new_id_rate_per_ip` 映射到 `GateConfig::new_id_rate_per_ip`（关闭或值为 0 时不限制），
   `ForwardGate` 接入时用 `NewIdRateLimiter` 按 IP 统计 10s 滑动窗口内的连接尝试，超阈值直接拒绝接入。
   注：10s 窗口长度为 OpenM2 取值，原版窗口时长未由字符串直接确证；断开连接不扣减窗口记录以防快速重连绕过。
8. 违规处置方式（BlockIPMethod）：`0`（Disconnect，默认）命中 CC 令牌桶超限或超尺寸封包时仅关闭当前会话；
   `1`（Blocklist）在关闭会话的同时把来源 IP 动态加入独立的运行期 `dynamic_blocklist`（不持久化写回 txt、不被文件热加载覆盖），后续同 IP 连接在 accept 后立即拒绝。
   `openm2-gate --mode sel|run|login` 未显式指定 `--blocklist`/`--blockarea` 时，sel/run 模式自动加载 `--ini` 所在目录的
   `BlockIPList.txt` 与 `BlockIPAreaList.txt`（login 模式默认当前目录，对齐原版 `.\BlockIPList.txt` 约定），运行中支持 mtime 热加载。

## 5. 未知项（待补证据）

- 建角/删角/角色列表正文布局与 `STARTGAME` 进图消息尚未由实机回包差异确证；
  M2Server `ProcessUserMessage`（VA `0xb06920`）按 `WORD PTR [rax+0x8]` 上限 `0x4e20`
  分派，已提取 97 个常量（`0x2..0x149d`），具名映射待补。

## 6. 实机确证：选角消息族与网关帧封装（2026-12-27）

证据对象 `.sinocode/dump_SelGate/SelGate_unpacked.exe`（ImageBase `0x400000`，
CODE RVA `0x1000` ↔ 文件偏移 `0x400`，VA = 文件偏移 + `0x400c00`）：

| 证据 | 文件偏移 | VA | 语义 |
|---|---|---|---|
| `A%d/#1%s!$` | 0x83034 | 0x483c34 | 网关转发格式串（交叉引用 VA `0x483a88`） |
| `O%d/%s/%s$` | 0x83168 | 0x484168 | 建链格式串 |
| `X%d$` | 0x83388 | 0x484388 | 断开格式串 |
| `Ident:` | 0x83020 | 0x483c20 | 消息号日志（交叉引用 VA `0x482d85`） |

与 LoginGate 同族：16B 头 + 22 字符 MSB-first 6-bit 编码，无 on-connect greeting。

**SelGate:7100 实机探针**（`tests/replay/sel/0001_selgate_querychr.jsonl`，官方
`xtask record` 录制、`xtask replay` 连续 6 次 `ok=true, expected_len=24, masked_bytes=0`）：

| C→S ident | 语义 | S→C 响应（24B `#<22字符头>!`） |
|---|---|---|
| 100 | `CM_QUERYCHR` 查询角色 | `ident=527` (`SM_QUERYCHR`), `w_b=1` (`<<<<<<<<<<<K<\\<<<L<<<<`) |
| 103 | `CM_SELCHR` 选择角色 | `ident=528` (`SM_SELCHR`), `w_b=0` (`<<<<<<<<<<<L<\\<<<<<<<<`) |

响应与 `recog/param/w_a` 无关；同连接发 100 后 103 不再回包（需新连接）。
OpenM2 实现：`crates/proto/src/sel.rs`（`SelRequest`/`SelResponse`/`SelGatePeer`），
测试 `proto::sel::tests` 与 `crates/proto/tests/replay_sel.rs`。
`SelBackendHub`（`crates/proto/src/sel_backend.rs`）按会话跟踪 `query_chr_seen`：
同连接处理过 `100` 后忽略后续 `103`（不回包），收到 `%X` 断链或重新 `%O` 建链后重置。

## 7. SelGate ↔ M2 后端链路封包（0x481f0c / 0x483c34 / 0x483d68 取证）

网关 ↔ 后端 TCP 流以 `%` 起始、`$` 定界；上行三类（已在 `openm2-proto` 实现）：

- 数据：`%A<cid>/#1<22字符6bit头+6bit正文>!$`（`0x483c34` `A%d/#1%s!$`）。
- 建链：`%O<cid>/<ip>/<ip>$`（`0x483d68` `O%d/%s/%s$`，`0x483d15` 前缀拼接 `0x483d7c` `'%'`）。
- 断链：`%X<cid>$`（`0x483f88` `X%d$`）。

后端 → 网关由 `0x481f0c` 扫描 `%…$`，键经 `0x47b65c`（纯十进制解析）查会话表：

| 形式 | 语义 | OpenM2 处理 |
|---|---|---|
| `%<cid>/<body>$` | 从 `'/'` 后**原样字节**写入 `<cid>` 客户端（`ebx - key_len - 1` 长度） | `GatewayDownstream::Deliver` 原样路由 |
| `%+-<cid>$` | 找到会话后调用 `0x4772fc` 关闭对应客户端连接 | `GatewayDownstream::Kick` 关闭本地路由会话 |
| `%+…$` | 仅刷新后端连接活跃时间（`0xc01c0 = now`） | 忽略，不转发客户端 |
正文角色名/账号字段尚未确证，故模块不臆造正文布局。

## 8. 后端侧实现与端口拓扑复核（:5100）

- 拓扑复核：`SelGate/Config.ini` 的 `ServerPort=5100` 指向角色后端而非游戏主逻辑口；
  `DBServer` 脱壳镜像（`.sinocode/dump_DBServer/DBServer_unpacked.exe`）偏移 `0x1e1ce8`
  的对象默认字段序列含 `5100 (0x13ec)`（紧邻 `6000`、`5600`），与 DBServer 网关服务
  端口对应。因此「原版 SelGate ↔ OpenM2 后端 :5100」方向由后端侧模块直接承接。
- 后端侧实现：`crates/proto/src/sel_backend.rs`
  - `GatewayEnvelopeScanner`：按 `%` 起始、`$` 定界增量切分（上限 `MAX_FRAME_LEN`，垃圾前缀与超长段丢弃）；
  - `parse_gateway_upstream`：解析 `%O<cid>/<ip>/<ip>$`、`%A<cid>/#1…!$`（还原 `#…!` 并解 `ClientFrame`）、`%X<cid>$`；
  - 下行封装：`wrap_deliver`（`%<cid>/<body>$`）、`wrap_kick`（`%+-<cid>$`）、`wrap_heartbeat`（`%+<n>$`）；
  - `SelBackendHub`：维护网关连接会话表、超时踢线与选角裁决（复用 `SelGatePeer`，不臆造未确证角色正文布局）。
- TCP 服务循环（`crates/m2/src/sel_gate_backend.rs`）：心跳定时器（`heartbeat_interval`）与空闲会话清扫定时器（独立 `tokio::time::interval`）解耦，避免心跳或其它活跃会话的上行不断重置 `idle_timeout` 导致空闲会话永不被 `expire` 踢线（`%+-<cid>$`）。

