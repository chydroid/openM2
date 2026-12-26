# DBC2000→SQLite 转换规格 v0（P6-T06，F12.7/F12.11/F12.12）

净室声明：仅引用脱壳副本符号作为功能存在性证据；**文件格式事实**来自对
授权测试样本（`数据库/{StdItems,Magic,Monster}.DB`，用户授权仅作测试用途）
的字节级观测，解析器为独立实现，不翻译原版代码，不入库任何原版数据。
证据源：`.sinocode/dump_DBC2000数据库转换Sqlite库工具/…_unpacked.exe`。

## 1. 证据（文件偏移，ASCII）

| 偏移 | 字符串 | 含义 |
|---|---|---|
| 0xf9e10–0xf9e70 | `StdItems.DB/Magic.DB/Monster.DB` | 三张标准表 |
| 0x8a85f / 0x73128 | `TParadoxDataSet` / `ftParadoxOle` | Paradox(BDE) 格式 |
| 0x12df06 | `BDE2Sqlite` | 转换方向 |
| 0xf811c | `TASQLite3DB.DBConnect` | SQLite 目标 |
| 0x8b3b0 | `"%S" - is not .DB data file` | 格式校验 |

## 2. 格式事实（字节级观测，三样本一致）

- 头：`rec_sz u16LE@0`、`hdr_sz u16LE@2`（=0x800）、`nrec u32LE@6`、
  `nfields u8@0x21`；字段描述符 `(type u8, size u8)×nf @0x78`。
- 类型：`1`=alpha（GBK，size 字节，尾部 0 截断）；`3`=i16；`4`=i32。
  数值编码：**大端 + 符号位翻转**（`BE ^ 0x8000…`）。
- 名字表：头内变偏移（StdItems@0x247、Magic@0x295、Monster@0x205），
  nf 个 NUL 结尾 ASCII 名；定位法=自 0xba 起扫描首个能连续解出 nf 个
  合法标识符的位置。
- 数据块：自 hdr_sz 起每 0x800 一块；块头 6 字节（跳过），
  每块 ⌊(0x800-6)/rec_sz⌋ 条记录，共 nrec 条。
  验证：StdItems 13×18=234 ✓；descsum==rec_sz ✓（三表）。
- 首字段：StdItems=`Idx`、Magic=`MagID`、Monster=`Name`（无 Idx）。

## 3. 净室规则（自定）

- **idx-sort**（F12.11）：存在 `Idx`/`MagID` 整型首列时按其升序稳定排序；
  无则保持原序（Monster）。
- **need-level**（F12.12）：StdItems 派生列 `EffNeedLevel`：
  `Need==0 → NeedLevel`，其他 Need 类型（职业/性别等）→ 0。
- **SQL 生成**：`CREATE TABLE "<stem>"(col TEXT|INTEGER…)` + 参数化 INSERT；
  文本单引号转义；表名/列名双引号包裹。
- **SQLite 写入**：sqlx WAL（与 db crate 一致），事务批量插入。
- 不支持的字段类型 → 明确报错（不静默丢列）。

## 4. 验收（自动化）

合成 Paradox 字节夹具往返（块边界 13 条/块）；BE 翻转边界值（i16/i32 极值）；
idx-sort/need-level；SQL 转义；真实三样本 CLI 冒烟（本地，不入库数据）。