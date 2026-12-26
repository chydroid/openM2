# 物品/装备/耐久/掉落规格 v0（P5-T01，F6 物品/F10）

> 净室声明：引用脱壳副本字符串证据地址 + 公开传奇物品语义；实现自研。
> 证据脚本：`.sinocode/combat_evidence.py`（只读）。core::item 已有 StdItem/ItemInstance
> 不变量（P1-T01），本规格为其扩展依据。

## 1. 证据（dump_M2Server/M2Server_unpacked.exe，image_base=0）

| 证据 | VA | 结论 |
|---|---|---|
| `SendUpdateItemDura` | 0x6b08ba | 耐久变化即时下发客户端 |
| `SendUpdateItemDuraMax` | 0x6b0935 | 耐久上限变化单独下发（修理/升级） |
| `UpdateStorageItemDura` | 0x5ea42e | 仓库物品耐久同步（仓库内也损耗/修理） |
| `FStatementUpdateItemDura` | 0xffc9e6 | 耐久落库为预编译 SQL 语句（高频写路径） |
| `UpdateStdItem` | 0x5a91a4 | StdItem 模板热更新（运营期改物品表） |
| `[@M2DropItem]` | 0x27d6440 | 掉落触发脚本标签（QFunction 族） |
| UTF-16 物品/货币名表 | 0x9c4e04 起 | 铜矿/黑铁矿/沃玛号角/祖玛头像/元宝/游戏点/金刚石/灵符/声望/秒卡点 连续排列 |

## 2. 物品模型（扩展 core::item）

- `StdItem`（模板）：name/std_mode/shape/weight/anicount/source（掉落源）/
  need_identify/price + 属性区间（DC/MC/SC/AC/MAC 各 lo..hi）/
  dura_max（基础耐久，千分制显示为 x/1000）/need_level/need（需求类型）/stock。
- `ItemInstance`（实例）：make_index（全局唯一递增）/std 引用/dura/dura_max/
  极品加成（added_attrs：每属性 0..N 点随机）/绑定标记。
- 装备槽：0..12（衣服/武器/项链/头盔/左右戒指/左右手镯/腰带/鞋/宝石/勋章/斗笠）。
- 耐久：使用（受击/攻击/施法）按概率 -1 千分点；dura=0 → 属性失效不消失；
  修理恢复 dura（普通修理降 dura_max，特修不降）。

## 3. 极品（added attrs）

- 生成时按 `superior_rate`（可配，默认 1/15）对 0..2 条属性各 +1..3 点；
- 确定性 LCG 生成（种子入掉落事件，回放可复现）。

## 4. 掉落

- 怪物死亡 → `DropRule{monster, item, chance(1/N), count}` 表驱动（MonItems 语义）；
- 地面物品 `GroundItem{make_index, pos, item, drop_tick}`：归属保护期（击杀者/队伍优先，
  可配 ms），超时公共可拾取；地面存活 TTL 后消失；
- 掉落触发 `[@M2DropItem]` 脚本钩子（script crate 事件订阅）。
- 金币掉落为区间随机；玩家死亡掉落按 PK 值/红名规则（可配开关，默认安全区不掉）。

## 5. 消息与测试验收（P5-T03）

- `PickUp{who, ground_id}` / `Drop{who, make_index}` / `Equip{who, make_index, slot}` /
  `TakeOff` / `Repair{who, make_index, special}`；耐久变化广播 `DuraChanged`。
- 单测：装备属性聚合、耐久损耗/修理、极品生成确定性、掉落概率边界（N=1 必掉/N 大数定律）、
  归属保护期、TTL 消失；proptest：任意装备组合聚合属性 ≥ 基础属性。
- 回放 trade/item 延后（D-PROTO：M2 ident 表未逆向）。