# 远程账号管理协议规格 v0（P3-T08，F2.16）

状态：**等价协议 v0**。原版控制端口的 wire 字节格式未确证（见 §4 待确认），
本规格先固化**已确证的操作语义与端口拓扑**，OpenM2 以实现等价文本协议交付，
原工具实连验收延后（用户无人工时间；自动化等价测试替代）。

净室声明：本文只记录行为规格与证据地址；实现引用本文，不翻译反编译代码。

## 1. 端口拓扑（已确证）

证据均来自脱壳副本 `.sinocode/dump_LoginSrv/LoginSrv_fullmem.bin`（文件偏移）：

| 项 | 证据偏移 | 内容 |
|---|---|---|
| 客户端口 | 0x1580d4 | `5500`（ServerPort，登录/注册，见 login.md） |
| 服务端口 | 0x1580e4 | `5600`（网关/M2 互联） |
| 控制端口默认 | 0x1580f4 | `3000` |
| 控制端口编辑框 | 0x1562ed | `edtControlPort` |
| 控制 Socket | 0x15a1b3 / 0x1c34f4 | `ServerSocketControl`（Accept/ClientRead/ClientError 事件 0x15a2be–0x15a4c0） |
| 监控 Socket | 0x159acd | `MonSocket`（EditMonPort 0x1be77e，独立监控通道） |

结论：远程账号管理走**独立控制端口**（默认 3000），与 5500 客户端分发
（ident 2000–2010/3014，login.md §3）分离。5500 dispatcher 无管理 ident。

## 2. 操作语义（已确证，SqliteAccountDB.pas 命名 SQL）

证据：`LoginSrv_fullmem.bin` 内 Delphi 命名 SQL 字符串（源路径串
`F:\GeeM2FullSource\GameOfGeeM2\LoginSrv\SqliteAccountDB.pas` @0xf5eb8，仅记录不复制）：

| 操作名 | 证据偏移 | SQL（原文摘要） | OpenM2 映射 |
|---|---|---|---|
| select_Account | 0xf3a48 | select Account, Disable, Password, UserName, IDCard, … | `get_by_name`（脱敏视图） |
| find_Account | 0xf3b74 | 同上（按名查找） | `get_by_name` |
| new_Account | 0xf3c9c | insert into Account(Account, Password, …) | `create`（argon2id） |
| exists_Account | 0xf3d98 | select 1 from Account where Account = ? | `create` 冲突→AlreadyExists |
| update_Account_1 | 0xf3de8 | update Account set L2Password=?, LoginDate=?, LoginMac=?, LoginIP=?, … | `record_login`/`set_l2_password` |
| update_Account_2 | 0xf3ea4 | update Account set Password=?, UserName=?, … | `change_password` |
| unlock_Account | 0xf3f9c | update Account set LastActionTick=0, ErrorCount=0 where Account=? | `unlock`（清 error_count；无 LastActionTick 列） |
| get_all_Account | 0xf4008 | select Account, Disable from Account | `list_brief`（Disable→ban_until） |
| enabled_Account | 0xf4050 | update Account set Disable = ? where Account = ? | `set_ban`（0=启用） |

另有 MySQL 后端同名操作（MySqlAccountDB.pas @0xfcebc）——双后端语义一致，
与 ADR-0003 / P3-T01 对齐。

UI 侧佐证：`TFrmMain.ChangePassword`（0x15f2f1）、`TFrmBatchEditAccountInfo`
（0x13e03e）、`CheckBoxAutoUnLockAccount`/`SpinEditUnLockAccountTime`（0x1563fd，
自动解锁定时）、`Kick: `/`Close: `（0x15a850/0x15a9d4，监控页操作）。

## 3. OpenM2 等价协议 v0（本实现交付）

传输：TCP 行协议（UTF-8/ASCII，`\n` 结尾；服务端逐行应答）。
监听：`openm2-admin-api --legacy-listen <addr>`（建议 127.0.0.1:3000，对齐原默认端口）。
鉴权：配置 token 时首行必须 `AUTH <token>`，否则后续命令一律 `-ERR auth`。

| 命令 | 语义（§2 映射） | 成功应答 | 失败应答 |
|---|---|---|---|
| `GET <name>` | find_Account | `+OK <name> <ban_until> <error_count> <reg_time> <last_login_ip> <last_login_time>` | `-ERR notfound` |
| `ADD <name> <pw>` | new_Account | `+OK` | `-ERR exists` / `-ERR invalid` |
| `DEL <name>` | 管理删除 | `+OK` | `-ERR notfound` |
| `CHG <name> <newpw>` | update_Account_2 | `+OK` | `-ERR notfound` |
| `LOCK <name> <until>` | enabled_Account(Disable=1) | `+OK` | `-ERR notfound` / `-ERR invalid` |
| `UNLOCK <name>` | enabled_Account(0)+unlock_Account | `+OK` | `-ERR notfound` |
| `LIST` | get_all_Account | `+OK <n>` + n 行 `<name> <ban_until>` + `+END` | — |
| `COUNT` | 计数 | `+OK <n>` | — |

约束：命令大小写不敏感；名字/口令不得含空白；GET/LIST 不回传哈希与密保
（脱敏基线同 admin-api HTTP）；未知命令 `-ERR unknown`。

## 4. 待确认（延后项）

- 原控制端口 wire 格式（是否 6-bit 头帧/文本行/分隔符）：需对
  `ServerSocketControlClientRead` 处理函数做 REA 反编译（入口可从
  Delphi 事件表 0x15a4c0 附近定位），或原账号管理工具实连抓包。
- 原工具实连验收（F2.16 验收词「原工具可连」）：延后，待用户有时间；
  当前以 `admin_api_legacy_account_tests` 自动化等价测试 + 本规格交付。
- `Kick:`/`Close:` 属监控通道（MonSocket），不在本兼容层范围（P3-T05 center 已覆盖等价能力）。