# openm2-sample-v1（C-T07，C1 DoD 可玩素材集）

全部像素由 `generate.py` 确定性产出：**自制素材，CC0-1.0 发布**（ADR 0005）。
不含任何版权素材；重跑脚本逐字节一致（已验证）。

## 内容（11 张，裸 RGBA8 行主序）

| 名字 | 文件 | 尺寸 | 用途 |
| --- | --- | --- | --- |
| tiles/grass | grass.rgba | 32×32 | 草地（与 v0 逐字节一致） |
| tiles/water | water.rgba | 32×32 | 水面（障碍地形） |
| hum/walk-0/1 | hero-walk-*.rgba | 32×48 | 英雄行走 2 帧（与 v0 一致） |
| hum/attack-0/1 | hero-attack-*.rgba | 48×48 | 英雄攻击 2 帧（挥剑） |
| mon/walk-0/1 | mob-walk-*.rgba | 32×32 | 怪物行走 2 帧（史莱姆） |
| npc/stand | npc-stand.rgba | 32×48 | NPC 站立（黄袍） |
| item/potion | item-potion.rgba | 16×16 | 红药水图标 |
| item/sword | item-sword.rgba | 16×16 | 铁剑图标 |

## 使用

- 内嵌：`openm2_assets::SamplePack::sample_v1()`（客户端无需文件系统）。
- 目录：`SamplePack::load("assets/sample-v1")`。
- 可玩完备性：`pack.playable_complete()`（C1 DoD 自动校验）。
- 重新生成：`python assets/sample-v1/generate.py`（仓库根目录）。

版权 WZL/PAK 由用户自备本地导入（`import_user_pak`），不入库不分发。