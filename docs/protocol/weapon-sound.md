# 武器声效数据拆分/合并规格（P6-T06，F12.15）

实现：`crates/tools/src/weapon_sound.rs`；CLI：`openm2-tools sound-split | sound-merge`。

## 证据来源与净室声明

原版「武器声效数据折分合并工具.exe」字符串证据（`.sinocode/dump_武器声效数据折分合并工具/strings_interesting.txt`）
全为 Delphi 运行时噪声（UpdateWindow/GetProcAddress/异常模板等），**无可观测格式事实**。
按净室纪律自定开放格式（OWSD 容器 + 文本交换格式），待实机样本到位后复核。
功能语义取自工具名：「拆分」（按武器 Idx 区间分片）与「合并」（多片归一 + 冲突校验）。

## 格式

### 文本交换格式（主用）

每行 `weapon=sound`（十进制 u32），`#` 注释与空行忽略；输出不含注释（语义往返一致）。

### OWSD 二进制容器

`"OWSD"(4) + count(u32LE) + count × (weapon u32LE, sound u32LE)`。
CLI 读取时按 magic 自动识别二进制/文本。

## 行为规格

| 项 | 规则 |
|---|---|
| 构建 | 按 weapon 升序排序；同武器同声效 → DuplicateWeapon；同武器不同声效 → Conflict |
| 拆分 | parts 等宽分片（ceil 宽度），闭区间连续覆盖 [min,max]；空片保留为空表；parts=0 → EmptyRange；空表拆出 parts 个空片 |
| 合并 | 全量排序去重（同武器同声效幂等）；同武器不同声效 → Conflict（显式报错，不静默取舍） |
| 往返 | split→merge 恢复原表（测试覆盖 parts=1/2/3/5/8）；text/binary 往返一致 |
| 错误 | Truncated/BadMagic/BadLine 显式报错，不猜测 |

## 测试与冒烟

`weapon_sound::tests`（6 个）：二进制/文本往返、拆分合并往返（含空表）、
合并去重与冲突、构建去重校验、显式错误。

CLI 冒烟：5 条样本拆 3 片（10..23 / 24..37 / 38..50）→ 合并 5 条，
去注释 diff 与原文一致（SOUND_ROUNDTRIP_OK）。

## 待实机复核

- 原版声效数据真实字段（可能含攻击/行走/施法多音效槽位）未取证；
  当前单 sound 槽位为最小语义，实机样本到位后扩展字段并保持文本格式向后兼容。