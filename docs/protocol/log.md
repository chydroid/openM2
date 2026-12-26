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
- 样本（2026-01-02/Log-12h00m.nlf 头部，GBK）：长度前缀字符串序列，
  可辨识字段含 GM 称号文本、账号名、数字 ID、IP `127.0.0.1`。
  **完整二进制布局未逆向**（需 REA 定点分析 LogDataServer.exe），P3 延后项。

### 1.3 文本日志（GameCenter 侧，非 LogServer）
`D:\MirServer\Log\GameCenter_*.log` 为文本格式：
`[YYYY-MM-DD HH:MM:SS] [LEVEL] [file:line] message`。OpenM2 tracing 输出对齐此风格。

## 2. OpenM2 原生链路（本阶段实现）

M2/网关 → log 服务：**TCP :10000，JSON-lines**（每行一条 UTF-8 JSON，`\n` 结尾）。
选 JSON-lines 而非 .nlf 二进制：跨平台、可回放（xtask replay 字节流 diff 兼容）、
净室（自有设计）；LFM2 兼容接收待 .nlf 布局逆向完成后以 feature 开关追加（F8.1 延后部分）。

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
- F8.1：原生 JSON-lines 链路端到端测试（receiver→store）；.nlf 兼容延后（§1.2）。
- F8.2/F8.3/F8.5/F8.7：store/receiver 单测 + 契约测试。
- F8.4：deferred；F8.6：P3-T06。