# 沙巴克城堡战规格 v0（P6-T01，F6）

净室声明：本规格仅引用脱壳副本的符号/配置键名作为**功能存在性证据**，
规则与数值全部自定，不翻译原版实现逻辑。证据源：
`.sinocode/dump_M2Server/M2Server_unpacked.exe`（原始 EXE 未改动）。

## 1. 证据（文件偏移，ASCII 符号/键名）

| 偏移 | 字符串 | 含义推断 |
|---|---|---|
| 0x427402 | `TUserCastle` | 城堡对象 |
| 0x4276b6 | `TCastleManager2` | 城堡管理器（多城堡列表 `m_CastleList` 0x4275b1） |
| 0x427734 / 0x42776e | `LoadCastleList` / `SaveCastleList` | 城堡状态持久化 |
| 0x426d1f / 0x426d6a | `CanGetCastle` / `GetCastle` | 占领判定与执行 |
| 0x4279f2 | `IsCastleMember` | 占领行会成员判定（税收优惠） |
| 0x426ae5 | `InCastleWarArea` | 攻城区域判定 |
| 0x427a44 / 0x427a96 | `IsCastlePalaceEnvir` / `IsCastleEnvir` | 皇宫/城堡地图区域 |
| 0x9af095 / 0x9af0bc | `nStartCastleWarDays` / `nStartCastlewarTime` | 申请后 N 天开战、开战时刻 |
| 0x9af110 / 0x9af133 | `dwCastleWarTime` / `dwGetCastleTime` | 战争时长 / 占领判定时长 |
| 0x9b69cb | `nCastleTaxRate` | 税率 |
| 0x9b6a56 / 0x9b6a78 | `nCastleGoldMax` / `nCastleOneDayGold` | 金库上限 / 每日收入 |
| 0x9b6ae5 | `nCastleMemberPriceRate` | 占领行会成员购物折扣率 |
| 0x9b6921–0x9b69a7 | `sCastleHomeMap` / `nCastleHomeX/Y` / `nCastleWarRangeX/Y` | 城堡地图与战争范围 |
| 0x426570 | `m_dwStartCastleWarTick` | 开战 tick |
| 0x41d759 / 0x41d902 | `TCastleDoor2` / `TCastleDoorH` | 城门对象 |
| 0x3213 行（strings_interesting.txt） | 「城堡初始化守卫失败」 | 守卫怪物来自怪物数据库 |

## 2. 净室规则（OpenM2 自定）

状态机：`Peace → Applied(war_at) → AtWar(until) → Peace`，确定性 tick 驱动（无墙钟）。

- **申请**：仅会长可代表行会申请；申请费从行会仓库金币扣除（自定 100_000）；
  同一时刻只允许一个待战申请；占领者行会不可申请自己的城。
- **开战**：`now >= war_at`（申请时 `now + war_delay_ticks`，自定 3 天=3×86400 tick，
  测试用可配置小值）自动进入 AtWar，持续 `war_duration_ticks`（自定 2 小时=7200 tick）。
- **占领**：AtWar 期间，申请行会会长进入皇宫区域并**连续驻留** `capture_ticks`
  （自定 600 tick）即占领成功；离开皇宫清零驻留计数。战争结束时未占领则申请失败。
- **税收**：AtWar 之外（和平期），城堡金库每日 +`daily_income`（自定 200_000，封顶
  `gold_max` 自定 10_000_000）；NPC 购物抽税 `tax_rate`%（自定 5%）入城堡金库。
- **成员优惠**：占领行会成员 NPC 购物价 ×`member_price_rate`%（自定 80%）。
- **提现**：仅占领行会会长可提金库金币到行会仓库。
- **持久化**：城堡状态（占领行会/金库/战争日程）可序列化为键值文本（LF，ASCII 键）。

## 3. 验收（自动化）

- 申请扣费/权限/重复申请拒绝；日程推进 Peace→AtWar→Peace；
- 驻留占领成功/离开清零/战争超时失败；税收封顶/每日收入/成员折扣；提现权限。
- 多 bot 攻城演练：bot v3 场景以确定性 tick 驱动完整「申请→开战→占领→收税」链。

## 4. 待实机复核（deferred）

原版开战日程按真实星期/时刻计算；OpenM2 用 tick 日程替代，实机对照延后（用户无人工窗口）。