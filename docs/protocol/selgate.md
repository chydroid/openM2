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

## 5. 未知项（待补证据）

- sel 协议消息标记（SELCHR/NEWCHR/DELCHR/STARTGAME 等）未出现在
  0..600000 字符串窗口；可能位于后续窗口或以编码常量存在。
  待 M2Server 分析（REA 进行中）与后续字符串窗口补齐。
- 帧封装是否与 LoginGate 相同（6-bit 头 + `#...!` 正文）待 sel 回放确证；
  P2 先按 login.md 同族假设实现，回放 diff 验证。