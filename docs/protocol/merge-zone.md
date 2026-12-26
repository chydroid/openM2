# 合区工具规格 v0（P6-T05，F12.9/F12.10）

净室声明：仅引用脱壳副本符号作为**功能存在性证据**，冲突策略与格式自定，
不翻译原版实现。证据源：`.sinocode/dump_合区工具_x64/合区工具_x64_unpacked.exe`、
`.sinocode/dump_合区数据提取工具/合区数据提取工具_unpacked.exe`（原始 EXE 未改动）。

## 1. 证据（文件偏移）

| 源 | 偏移 | 字符串 | 含义推断 |
|---|---|---|---|
| 合区工具_x64 | 0x4eaa24 | `ltLoadRoleHumDB` | 角色库加载 |
| 合区工具_x64 | 0x34217b | `AccountDB` | 账号库 |
| 合区工具_x64 | 0x512d84 | `FGuildBaseDir` | 行会数据目录 |
| 合区工具_x64 | 0x80322d | `/角色/`（UTF-16） | 角色数据子目录 |
| 数据提取工具 | 0x289f49 | `edtAccountDB` | 账号库路径输入框 |

冲突处理策略（重名后缀/行会合并）无直接符号命中 → **净室自定**，待实机复核。

## 2. 净室规则（OpenM2 自定）

- **三源合并**：账号（name,gold）+ 角色（name,account,level）+ 行会（name,leader,gold,members）。
- **基准区保留原名**；并入区冲突名加后缀 `_<zoneid>`，仍冲突则追加序号 `_2/_3…`。
- **级联改名**：账号改名 → 其角色.account、行会 leader/members 同步改。
- **行会冲突策略可配**：`Rename`（加后缀独立保留）/ `Merge`（金库相加、成员并集、
  基准区会长保留）/ `Reject`（报错中止，零副作用）。
- **零丢失不变量**：合并前后 账号数/角色数/行会成员总数/金币总量 守恒
  （Merge 策略下行会数减少但成员与金币守恒）。
- **批量**：`batch_merge` 顺序折叠 N 区，每步审计。
- **交换格式**：行文本 `account|name|gold`、`char|name|account|level`、
  `guild|name|leader|gold|m1,m2`（自定，LF，UTF-8）。

## 3. 验收（自动化）

后缀与级联改名；三种行会策略；Reject 零副作用；LCG 随机 100 对区零丢失演练；
4 区批量；文本格式往返 + CLI 子命令 `merge-zone`。