# 跨服 SpanRegion 规格 v0（P6-T02，F6）

净室声明：仅引用脱壳副本符号/配置键名作为**功能存在性证据**，协议与规则自定，
不翻译原版实现。证据源：`.sinocode/dump_M2Server/M2Server_unpacked.exe`（原始 EXE 未改动）。

## 1. 证据（文件偏移，ASCII 符号/键名）

| 偏移 | 字符串 | 含义推断 |
|---|---|---|
| 0x5fdd3a / 0x5fdb4d | `TSpanRegionServer` / `TSpanRegionServer2` | 跨服服务端 |
| 0x5fe131 | `TSpanRegionClient` | 跨服客户端（从区连主区） |
| 0x9c3090 / 0x9c30b4 | `boOpenSpanRegion` / `boSpanRegionMaster` | 开关 / 主从角色 |
| 0x9c30da / 0x9c3103 | `wSpanRegionMasterPort` / `sSpanRegionMasterAddr` | 主区地址端口（规划表 :7777） |
| 0xbbb498 / 0xbbb4b1 | `rdoSpanRegionSlave` / `mmoSpanRegionSlaveIPList` | 从区 IP 白名单 |
| 0x308681 / 0x308698 | `drtLoadSpanRegionHumam` / `drtLoadSpanRegionHero` | 人物/英雄跨服数据加载 |
| 0x5fd932 / 0x6044fe | `TSpanRegionHeroLoad` / `SpanRegionHeroLoad` | 英雄数据装载 |
| 0x79e8cc–0x79e90f | `m_OldSpanRegionMap` / `m_nOldSpanRegionX/Y` | 回迁原坐标 |
| 0x79e986 / 0x79e9d4 | `m_IsSpanRegionRelogin` / `m_dwSpanRegionReloginTick` | 跨服重登流程 |
| 0x6ae457 / 0x6ae47c | `m_nSpanRegionServerID` / `m_sSpanRegionServerName` | 区服标识 |
| 0x9c3157 | `sSpanRegionUserRename` | 跨服重名改名规则 |
| 0x9c312c / 0x6f1360 | `wSpanRegionSaveDataTime` / `IsSpanRegionAutoSave` | 跨服自动存盘周期 |
| 0x6ed823 | `m_ReloginSpanRegionUserList` | 待重登用户列表 |

## 2. 净室协议（OpenM2 自定，TCP :7777，行协议 LF）

主区（Master）监听 :7777；从区（Slave）主动连接。文本行协议（ASCII 命令 + 空格参数）：

| 方向 | 行 | 语义 |
|---|---|---|
| S→M | `HELLO <server_id> <name>` | 从区注册（IP 白名单校验） |
| M→S | `WELCOME <server_id>` / `DENY <reason>` | 注册结果 |
| S→M | `XFER-OUT <chr> <map> <x> <y> <payload_b64>` | 人物跨服转出（携带数据+回迁坐标） |
| M→S | `XFER-OK <new_name>` / `XFER-ERR <reason>` | 转入结果（重名按改名规则） |
| S→M | `XFER-BACK <chr>` | 回迁请求 |
| M→S | `BACK <chr> <map> <x> <y> <payload_b64>` / `BACK-ERR <reason>` | 回迁数据 |
| M→S | `PING` / S→M `PONG` | 保活（空连接超时踢除） |

规则（自定）：
- **白名单**：Master 仅接受配置列表内 IP 的 HELLO；未注册连接只允许 HELLO/PONG。
- **重名**：目标区已有同名 → 追加后缀 `_<server_id>`（再冲突追加序号 `_2`…）。
- **回迁**：转出时记录原 map/x/y；XFER-BACK 返回原坐标与最新 payload；回迁后记录清除。
- **重登**：跨服中掉线标记 relogin，重连后凭 chr 名恢复跨服会话（不丢回迁坐标）。
- **自动存盘**：Master 每 `save_interval_ticks` 产出快照事件（引擎接 SaveQueue）。
- **容量**：单从区在服跨服人数上限（自定 200）；总上限（自定 1000）。

## 3. 验收（自动化）

- 白名单拒绝/注册/重复注册；转出→改名→回迁全链路（坐标与 payload 一致）；
- 重名后缀链；容量上限；relogin 恢复；未注册命令拒绝；TCP :7777 回环双区联调。

## 4. 待实机复核（deferred）

原版行协议为二进制封包（未逆向到帧级）；OpenM2 用自定文本行协议，双区实机联调延后。