# 英雄系统规格 v0（P6-T03，F6）

净室声明：仅引用脱壳副本符号/键名作为**功能存在性证据**，规则与数值自定，
不翻译原版实现。证据源：`.sinocode/dump_M2Server/M2Server_unpacked.exe`（原始 EXE 未改动）。

## 1. 证据（文件偏移，ASCII 符号/键名）

| 偏移 | 字符串 | 含义推断 |
|---|---|---|
| 0x60456f / 0x604636 | `CreateHero` / `DeleteHero` | 英雄创建/删除 |
| 0x60488e / 0x604773 | `HeroRename` / `AssessHero` | 改名 / 评定 |
| 0x304281 / 0x30429e | `sHeroName` / `sDeputyHeroName` | 主/副英雄 |
| 0x5fd9bc / 0x5fd9dc | `IsDeputyHero` / `DeputyHeroJob` | 副英雄职业 |
| 0x320947 | `boDisableCallHero` | 禁止召唤开关 |
| 0x6ae00d | `m_HeroMoveTick` | 英雄移动 tick（跟随） |
| 0x3200eb | `boSlaveNotAttackHero` | 宝宝不攻击英雄 |
| 0x320c28 | `boNoHeroProtect` | 英雄保护开关 |
| 0x34649f–0x3464e0 | `HeroLevelCheck` / `HeroHPCheck` / `HeroMPCheck` | 英雄魔法使用条件 |
| 0x60451f / 0x604556 | `SaveHeroData` / `DBSaveHero` | 英雄存盘 |
| 0x304239 | `boStorageHero` | 英雄寄存 |

合击（Combo）无直接符号命中（仅 VCL ComboBox 噪声）→ 合击规则完全净室自定，待实机复核。

## 2. 净室规则（OpenM2 自定）

- **创建**：一人一主英雄 + 一副英雄（职业 Warrior/Wizard/Taoist）；名字全局唯一
  （大小写规范化）；创建即满 HP。
- **召唤/收回**：`call_out` 需 HP>0 且未禁用召唤（地图级开关）；`dismiss` 随时可收。
  同一时刻主/副只能出战一个。
- **跟随**：出战英雄每 tick 向主人靠拢一步（切比雪夫距离 >1 时移动）；
  距离超过 `leash`（自定 12）自动收回。
- **攻击模式**：Peace（不反击）/ Defend（主人被击才反击）/ Attack（主动）；
  英雄受击 HP 扣减，HP=0 阵亡收回并进入复活冷却（自定 60 tick）。
- **合击**：主人在战 + 英雄在战 + 距离 ≤2 + 冷却就绪（自定 30 tick）→
  合击伤害 = (主人攻 + 英雄攻) × 2（自定倍率）；施放后进入冷却。
- **存盘**：英雄数据键值文本（LF，ASCII 键）往返一致。

## 3. 验收（自动化）

创建唯一性/副英雄槽；召唤禁用与阵亡拒召；跟随靠拢/超距收回；
三种攻击模式；合击条件链与冷却；存盘往返。

## 4. 待实机复核（deferred）

合击倍率/冷却、副英雄切换细节为自定值；实机对照延后（用户无人工窗口）。