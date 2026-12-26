# 远程脚本服务协议 v0（P4-T09，F9.17/F9.18）

> 净室声明：本协议为 OpenM2 自研规格，仅引用 LFM2 组件的**外部可观察行为与配置证据**，
> 不翻译其反编译代码。原版线路格式未完整逆向（Delphi TServerSocket 私有分包），
> OpenM2 采用自定义行文本协议；与原版 M2 的实机联调列入延后项。

## 1. 证据

| 证据 | 地址/路径 | 结论 |
|---|---|---|
| 远程脚本开关 | `Mir200/系统插件.ini` `[setup] 远程脚本=0` | M2 侧以 0/1 开关启用远程脚本模式 |
| 使用说明 | `远程NPC脚本服务器/说明.txt` | 「将 系统插件.ini 远程脚本=0 改为 1」；服务器需指向 `Mir200\Envir`；除脚本文件外还支持 MapInfo.txt / MonGen.txt；建议设置允许 IP、M2 不保存用户名 |
| 服务器形态 | `.sinocode/dump_远程Npc脚本服务器/strings_interesting.txt`（TServerSocket/TServerClientThread/ServerSocketClientRead/Write） | Delphi 阻塞式 TCP 文件服务，每连接一线程 |
| 配置项 | 同上（`.\Config.ini`、ServerAddr/ServerPort/GeneralConfig/AllUserPass） | 监听地址/端口 + 全局口令 |
| IP 过滤 | 同上（ConnectIP.txt、IPaddrFilter、「过滤连接: %s」、动态/永久过滤列表） | 允许/拒绝 IP 列表，命中即断连 |
| 服务根 | 同上（`D:\MirServer\Mir200\Envir\`） | 以 Envir 为根提供文件 |

## 2. OpenM2 协议（行文本，UTF-8，`\n` 结尾）

请求（客户端 → 服务器）：

```text
AUTH <password>        ; 配置了口令时必须为首条命令
GET <relpath>          ; 取文件（脚本/MapInfo.txt/MonGen.txt 等）
LIST <reldir>          ; 列目录（空串=根）
QUIT
```

响应：

```text
OK                     ; AUTH 成功
OK <bytelen>\n<bytes>  ; GET：长度前缀 + 原始字节（UTF-8 文本）
OK <n>\n<name>\n...    ; LIST：n 行条目名
ERR <reason>           ; 失败（auth/forbidden/not-found/bad-request/…）
```

约束：
- 单行 ≤ 8 KiB；单文件 ≤ 1 MiB；超限 `ERR too-large`。
- 路径安全：拒绝 `..` 分量、绝对路径、盘符；仅允许根目录内相对路径（`ERR forbidden`）。
- IP 允许列表非空时，不在列表内的连接立即关闭（对应原版「过滤连接」）。
- 未 AUTH 前除 AUTH/QUIT 外一律 `ERR auth`。

## 3. 开关接入（F9.18）

- 兼容读取 `系统插件.ini` 的 `[setup] 远程脚本=0/1`（GBK 解码发生在 import-ini/proto
  边界，script crate 只接收已解码 UTF-8 文本，§2.5）。
- OpenM2 目标配置为 `script.toml`（规划 §576 映射表）；`RemoteConfig` 为运行时结构。
- `远程脚本=0` 时不启动服务/客户端，M2 走本地脚本（默认，安全）。

## 4. 实现与测试

- `crates/script/src/remote.rs`：`parse_switch_ini` / `RemoteConfig` /
  `RemoteScriptServer`（std::net 线程模型，与原版每连接一线程同构）/ 客户端 `fetch`/`list`。
- 测试：开关解析、GET/LIST 往返、口令认证、路径穿越拒绝、IP 过滤、禁用不启动、超大文件拒绝。
- 延后：与原版 M2 实机联调（需真实客户端/管理员权限，用户无人工时间）。