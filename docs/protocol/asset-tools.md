# WZL/PAK 查看转换规格 v0（P6-T07，F12.8）

净室声明：不复制壳密钥、不入库任何版权素材。原版 WZL/PAK 样本经字节观测
为**加密容器**（0x44 后高熵，索引不可直读）；解密需原版密钥，属禁止项，
故本实现为**自定开放格式**（openwzl），验收口径=自产样本往返一致。

## 1. 证据（仅功能存在性与可观测结构）

| 来源 | 事实 |
|---|---|
| `dump_Wzl编辑器/strings_interesting.txt` | `OnBeforeHeaderExport/OnAfterHeaderExport`（头导出功能存在）；`选择登录器配置器下的【pak.txt】文件`（pak.txt 为文本配置） |
| `dump_Pak批量转换工具/strings_interesting.txt` | 同上 pak.txt 引用 |
| 样本 `AniTiles1.wzl` 头观测 | 标题 20 字节 ASCII（`www.shandagames.com\0`）；@0x30 候选计数 2280；@0x40 `30 00 20 00`=48×32（图块尺寸）；0x44 起高熵→加密 |

原版密钥字符串（如 PAK 默认口令）**不引用、不复制**。

## 2. openwzl 自定格式（净室）

- 头：`title[20]`（ASCII，0 填充，默认 `openm2-wzl`）+ `count u32LE`。
- 索引：紧随头，`count × u32LE` 绝对偏移，严格递增且在文件范围内。
- 图像记录：`w u16LE, h u16LE, px i16LE, py i16LE, fmt u8(0=RGBA32),
  reserved u8, data_len u32LE, data`；`data_len == w*h*4`。
- 校验：count>0、偏移单调、尺寸非零、长度一致；违规明确报错。

## 3. PNG 导出（纯 Rust 最小实现，无第三方依赖）

8-bit RGBA、filter 0、zlib stored 块（0x78 0x01 + LEN/NLEN + adler32）、
CRC32 分块；IHDR/IDAT/IEND。验收=签名+IHDR 尺寸+可被标准解码器读取。

## 4. pak.txt 解析

文本行 `路径|口令` 或 `路径`（口令可空）；`#`/`;` 注释与空行跳过。
报告中口令一律掩码 `***`（不落日志）。格式样本缺失→自定最小格式，
标注待实机复核。

## 5. CLI

- `openm2-tools wzl-info <file>`：标题/图数/尺寸摘要。
- `openm2-tools wzl-export <file> <idx> -o out.png`：导出单图 PNG。
- `openm2-tools pak-list <pak.txt>`：条目列表（口令掩码）。

## 6. 验收（自动化）

自产样本写→读往返像素一致；多图索引/偏移校验；PNG 签名与 IHDR；
pak.txt 解析与掩码；错误路径显式。原版加密素材不在验收范围（净室禁止）。