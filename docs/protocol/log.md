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
- 接收端口 `Port` 默认 **10000**，监听协议为 **UDP**（证据：窗体字段表 `+0x304` 字段名 `IdUDPServerLog`，
  类型 `TIdUDPServer`；启动定时器 `0x4dea14` 把 ini `Port` 经 `0x47236c` 写入该组件端口）。此前版本
  文档误写为 TCP，现更正；ControlPort=0 表示远程查询控制口关闭。
- OpenM2 对应配置：`log.listen`（原生 TCP 127.0.0.1:10000）、`log.db`（SQLite 路径）；
  原版 UDP 兼容监听通过 `openm2-log --lfm2-udp [udp_listen_addr]` 开启（TCP/UDP 同端口号不冲突）。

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
  覆盖 `.nlf` **落盘文件**离线兼容。线上直连兼容见 §1.3。

### 1.3 在线日志报文格式（已实证：UDP + GBK + `\t` 分隔，无包头）

证据（`LogDataServer.exe` 反汇编与 DFM 资源）：
- `IdUDPServerLog`（`TIdUDPServer`）的 `OnUDPRead` 事件绑定回调 `0x4ded78`（DFM 事件名
  `IdUDPServerLogUDPRead`）。该回调在 `+0x33c` 临界区内把收到的 `TStream` 原始字节按 `Size`
  原样读入字符串（`0x404d08` 按长度分配 ANSI 串、`TStream.Read`），随后直接 `Add` 进 `+0x334`
  字符串队列（`0x4dedfa`）。**报文载荷就是裸 GBK 字节串，无文件头/魔数/长度前缀/加密壳，服务端不回包。**
- 落盘消费端 `WriteLogFile`（`0x4ddec4`）取出字符串后连续 15 次调用 `0x47b264` 按 `\t`（`0x09`）
  切分：该函数**跳过前导连续 `\t` 提取下一个非空段**，并把剩余串写回工作串供下一次切分；没有更多
  token 时返回空串。因此空字段不产生空 token，后续字段会前移（发送方必须填占位符如 `0`）。
- 15 次切分得到的 token `t1..t15` 与 `.nlf` 字段的一一对应（已逐条核对 `0x4de437..0x4de6fd` 指令）：

| token | 落盘字段 | 转换规则（Delphi） |
| --- | --- | --- |
| `t1` | 不落盘 | 前缀段（如服务/来源标识），被 `WriteLogFile` 丢弃 |
| `t2` | `field0` | `StrToIntDef(t2, 0)`，落盘为 u32 |
| `t3` | `field1` | `StrToIntDef(t3, 0)`，落盘为 u32 |
| `t4` | `ident` | `StrToIntDef(t4, 0)`；**为 0 直接跳过整条**（`0x4de42f..0x4de431`） |
| `t5` | `map` | 字符串（落盘截断至 200 字节） |
| `t6` | `x` | `StrToIntDef(t6, -1)` |
| `t7` | `y` | `StrToIntDef(t7, -1)` |
| `t8` | `char_name` | 字符串 |
| `t9` | `tag` | `Byte(StrToIntDef(t9, 0))`，若结果 >6 则归 0（`0x4de57d..0x4de590`） |
| `t10` | `target` | 字符串 |
| `t11` | `value1` | `StrToInt64Def(t11, -1)` |
| `t12` | `param` | 字符串 |
| `t13` | `value2` | `StrToInt64Def(t13, -1)` |
| `t14` | `value3` | `StrToInt64Def(t14, -1)` |
| `t15` | `message` | 字符串（第 15 次切分前的余串） |

- `date_time` 不在线上报文里：服务端落盘时每条记录调用 `Now`（`0x40b1a0`）写入当前时间。
- **实现（`openm2-log::lfm2_udp`）**：`parse_lfm2_datagram` 按上述规则把单帧 UDP 报文解析为
  `NlfRecord`（复用 `to_log_record` 映射）；`Lfm2UdpReceiver` 提供异步 UDP 监听入库，
  `openm2-log --lfm2-udp` 开启。未实机抓取 M2 发包，仅完成协议解析/接收端净室兼容，
  不据此勾选需要实机互通的 `F5.13`。

### 1.4 文本日志（GameCenter 侧，非 LogServer）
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
- F8.1：原生 JSON-lines 链路端到端测试（receiver→store）；`.nlf` 落盘二进制解析/编码/导入由 `log::nlf` 单测覆盖（§1.2）；原版在线日志报文接收兼容（UDP + tab 分隔 GBK）由 `log::lfm2_udp` 单测覆盖（§1.3，协议解析端实现，未做实机 M2 发包联调）。
- F8.2/F8.3/F8.5/F8.7：store/receiver 单测 + 契约测试。
- F8.4：deferred；F8.6：P3-T06。