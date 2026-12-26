# 战斗/技能协议与公式规格 v0（P5-T01，F6 战斗/F10）

> 净室声明：本规格引用 LFM2 脱壳副本的**字符串/配置证据地址**与公开传奇公式资料，
> 公式实现为 OpenM2 自研（参数可配），不逐行翻译反编译代码。
> 证据提取脚本：`.sinocode/combat_evidence.py`（只读，输出 `combat_evidence_out.txt`）。

## 1. 证据（dump_M2Server/M2Server_unpacked.exe，image_base=0）

| 证据 | VA | 结论 |
|---|---|---|
| `[Exception] TPlayObject.ServerSendStruck, ErrorCode=`（UTF-16） | 0x852a14 | 受击下发独立函数，带错误码日志 |
| `[Exception] TPlayObject.ServerSendMagicshieldStruck, ErrorCode=`（UTF-16） | 0x853960 | 魔法盾受击单独路径（盾吸收先于 HP 扣减） |
| `TMagicServerConfig` / `TMagicClientConfig` | 0x34c063 / 0x307372 | 魔法配置分服务端/客户端两套下发 |
| `SendCustomMagicConfig` | 0x7a4e1a | 自定义魔法配置下发（CRC 校验 `sCustomMagicConfigCRC`） |
| `SendAllRungateMagicList` | 0x99e9e5 | 魔法列表经 RunGate 广播 |
| `TMagicCallMonConfig` | 0x34be63 | 召唤类魔法（骷髅/神兽）独立配置 |
| `MagPassThroughMagic` | 0x8e1b2d | 穿透类魔法开关（刺杀/疾光电影穿目标） |
| `nWeaponHitSpeedAddRate` | 0x9b151d | 武器攻速加成比率（万分比风格命名） |
| `m_dwDefenceUpAddRate` / `m_dwMagDefenceUpAddRate` | 0x8da2f7 / 0x8da31b | 防御/魔御成长加成比率 |
| `ClientAttackConfigs` / `AttackConfig` | 0x306ec3 / 0x3064e1 | 攻击参数客户端/服务端成对配置 |
| UTF-16 技能/召唤名表 | 0x9c4f1c 起 | 火球术/治愈术/流星火雨/倚天辟地/变异骷髅/神兽/圣兽/月灵 连续排列 |
| GBK 英雄技能消息 | 0x6d0274 起 | 「您的英雄已经领悟 %d 级烈火剑法/灭天火/灵魂火符」（英雄系统 P6-T03 证据） |

## 2. 属性模型（OpenM2 自研，对齐公开传奇语义）

- 攻击三族：DC（战士物理）、MC（法师魔法）、SC（道士道术），各为 `[lo, hi]` 区间。
- 防御两族：AC（物理防御）、MAC（魔法防御），`[lo, hi]`。
- 命中/敏捷：Hit（准确）、Speed（敏捷）；幸运 Luck（0..9）、诅咒 Curse。
- 伤害期望在 `[lo, hi]` 均匀取值（确定性 LCG，与 mob 模块同风格，回放可复现）。

## 3. 公式（参数全部可配，`CombatConfig`）

```text
物理命中判定：hit_roll = rand(Hit*2+等级) vs dodge_roll = rand(Speed*2+等级)
  hit_roll > dodge_roll → 命中；否则 MISS
物理伤害：dmg = max(0, rand(DC) - rand(AC))；幸运加成：rand(100) < Luck*5 → 取 DC.hi
魔法伤害：dmg = max(0, magic_power(技能,等级) + rand(MC/SC) - rand(MAC))
魔法盾：先扣盾量 shield -= dmg * shield_rate；溢出部分扣 HP（对应 ServerSendMagicshieldStruck 独立路径）
攻速：attack_interval_ms = base_interval * 10000 / (10000 + nWeaponHitSpeedAddRate)
```

- `magic_power` 表驱动（MagicDef：name/effect/每级 power 基值+成长），初版覆盖
  火球术/雷电术/攻杀剑术/刺杀剑术/半月弯刀/烈火剑法/治愈术/施毒术/魔法盾/召唤骷髅。
- 技能等级 0..3；熟练度按使用次数累积（可配阈值）。
- 死亡：HP≤0 → 掉落判定（见 item.md §4）+ 回城复活。

## 4. 消息（OpenM2 内部 actor 消息，wire 编码延后至 D-PROTO）

- `Hit{attacker, target, kind: Physical|Magic(magic_id), dir}` → 引擎裁决 → `Struck{target, dmg, source}` 广播 AOI。
- `MagicShieldStruck` 独立事件（盾吸收量/剩余盾量）。
- `Spell{caster, magic_id, target/point}`：MP 扣减、冷却、熟练度。

## 5. 测试验收（P5-T02）

- 公式单测：命中边界、伤害下限 0、幸运取上限、盾吸收溢出、确定性种子复现。
- proptest：任意属性组合 dmg ≥ 0 且 ≤ DC.hi + magic_power 上界。
- bot 击杀流程复用 P4-T04 engine 测试路径，扩展魔法/盾场景。
- 与 LFM2 实机回放 diff 延后（D-PROTO：M2 ident 表未逆向，Ghidra OOM）。