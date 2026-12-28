# log 协议规格 v0（P3-T04，F8）

> 净室声明：本规格记录 LFM2 LogDataServer 的**可观察格式**（配置文件键名、目录/文件命名、
> 记录样本结构），实现按本规格独立编写；不翻译反编译代码，不复制其日志数据。
> 证据来源：`D:\MirServer\LogServer\`（用户授权仅作格式参考）。

## 1. LFM2 观察证据

### 1.1 LogData.ini（配置格式）
```ini
[Setup]
ServerName=<GBK 文本>
Port=10000
BaseDir=<绝对路径，反斜杠>
ControlPort=0
```
- 接收端口默认 **10000**（TCP）；ControlPort=0 表示远程查询控制口关闭。
- OpenM2 对应配置：`log.listen`（默认 127.0.0.1:10000）、`log.db`（SQLite 路径）。

### 1.2 存储布局
```
BaseDir/YYYY-MM-DD/Log-HHhMMm.nlf
```
- 按日期目录 + 小时分钟滚动文件；扩展名 `.nlf`（二进制）。
- **二进制记录布局（已实证）**：文件无文件头、无记录数前缀，顺序追加记录；
  全部 6 个实机样本文件（共 158 条记录）按下列布局解析到 EOF 零剩余，并与落盘写入
  函数 `0x4ddec4` 的写入序列交叉核对一致：
  - 定长小端数值与字符串序列（字符串均为 `u32 字节长度 + GBK 字节`，落盘单串上限 200 字节）：
    `u32 field0, u32 field1, u32 ident, str(map), i32 x, i32 y, str(char), u8 tag, str(target), i64 v1, str(param), i64 v2, i64 v3, str(message), f64 TDateTime`。
  - 固定字段（含 4 个 `u32` 串长前缀与 `u8 tag`）共 73 字节；单条记录上限 873 字节。
  - `TDateTime` 为 Delphi 纪元（1899-12-30 00:00:00）起算的浮点天数；Unix 秒 = `(t - 25569) * 86400`（四舍五入）。
  - 样本观测到的 `ident` 为 53..57、71、72，`tag` 为 1、3；未逐条实机核实前不臆造 `ident` 名称。
- **实现边界（`openm2-log::nlf`）**：已提供 `parse_nlf`、`NlfRecord::from_bytes`/`to_bytes`（往返编码）、
  `NlfStreamDecoder`（任意切片增量解码）与 `import_nlf_into_store`（直接导入 SQLite `LogStore`）。
  以上覆盖 `.nlf` **落盘文件**离线兼容；`:10000` 线上是否直接发送原始 `.nlf` 流尚未取证，
  因此 OpenM2 原生 TCP 接收仍以 JSON-lines 为主（见 §2），`LogDataServer` 网络直连互通仍列为延后。

### 1.3 文本日志（GameCenter 侧，非 LogServer）
`D:\MirServer\Log\GameCenter_*.log` 为文本格式：
`[YYYY-MM-DD HH:MM:SS] [LEVEL] [file:line] message`。OpenM2 tracing 输出对齐此风格。

## 2. OpenM2 原生链路（本阶段实现）

M2/网关 → log 服务：**TCP :10000，JSON-lines**（每行一条 UTF-8 JSON，`\n` 结尾）。
选 JSON-lines 作为原生在线链路：跨平台、可回放（xtask replay 字节流 diff 兼容）、
净室（自有设计）；LFM2 `.nlf` 落盘格式已由 `nlf` 模块独立支持（解析/编码/流式解码/入库，见 §1.2）。

### 2.1 记录 schema（tracing 字段约定，F8.7）
```json
{"ts":1700000000,"category":"login","level":"info","account":"a1","char":"Hero","map":"0","conn_id":42,"message":"login ok","extra":{}}
```
- `ts`：Unix 秒（必填）；`category`：login/trade/chat/item/gold/other（必填，小写）。
- `level`：trace/debug/info/warn/error（默认 info）。
- `account`/`char`/`map`/`conn_id`：结构化检索字段（缺省空串/0）。
- `message`：人类可读文本；`extra`：任意 JSON 对象（默认 {}）。
- 单行上限 64 KiB；超限/非法 JSON 丢弃并计数（不中断连接）。

### 2.2 存储（F8.2）
SQLite 表 `log_record`（WAL，迁移 0001_log.sql）：分类列 + 检索字段列 + extra JSON 文本。
索引：category+ts、account+ts、char+ts。

### 2.3 查询 API（F8.3）
`LogQuery { category?, account?, char?, map?, from_ts?, to_ts?, limit }` → 按 ts 升序。
契约：多条件 AND；limit 默认 1000、上限 10000；时间区间闭开 [from, to)。

### 2.4 导出（F8.5）
`export_jsonl(query)`：查询结果逐行 JSON（与接收 schema 一致，可回放重灌）。

### 2.5 远程查询兼容（F8.4，延后）
LFM2 ServerList.txt 远程查询协议未逆向；以 admin-api HTTP 查询等价替代（P3-T06 UI），
原工具兼容待 REA 证据后补。

## 3. 验收映射
- F8.1：原生 JSON-lines 链路端到端测试（receiver→store）；`.nlf` 落盘二进制解析/编码/导入由 `log::nlf` 单测覆盖（§1.2），原 LogDataServer 网络直连互通仍延后。
- F8.2/F8.3/F8.5/F8.7：store/receiver 单测 + 契约测试。
- F8.4：deferred；F8.6：P3-T06。