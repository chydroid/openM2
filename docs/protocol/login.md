# 登录协议规格 login.md（v0 草案）

- 状态：v0 草案（待对照黄金回放评审，P0-T06）
- 日期：2026-12-25
- 范围：客户端 ↔ LoginGate ↔ LoginSrv 的登录/注册/选服/认证链路。
- 净室声明：本文仅记录**协议行为规格**，所有结论附脱壳副本证据地址（VA，image base 0x400000）。
  实现 PR 必须引用本文而非二进制；不复制任何壳密钥、版权素材或原版脚本。
  逆向对象一律为 `.sinocode/dump_*/` 脱壳副本，未修改原始 EXE。

## 0. 证据来源

| 模块 | 脱壳副本 | SHA-256（前 16 位） |
|---|---|---|
| LoginGate | `.sinocode/dump_LoginGate/LoginGate_unpacked.exe` | `4174d85c9cc0ee29` |
| LoginSrv | `.sinocode/dump_LoginSrv/LoginSrv_unpacked.exe` | `11214bb3260908a8` |

反编译伪代码与字符串地址汇总：`.sinocode/login_evidence_digest.txt`（19615 行）。
关键函数伪代码：`.sinocode/rea_srv_*.c`、`.sinocode/rea_gate_session_proc.c`。
工具：REA 7.2.0 / Ghidra 12.2（`rea decompile <path> --procedure <VA>`）。

地址约定：下文 `镜像+0xVA` 均为虚拟地址（两镜像 ImageBase=0x400000）；
LoginGate/LoginSrv 代码节 VA↔文件偏移 = VA-0x400C00（VA<0x48E000 段，objdump 核对）。

## 1. 拓扑与端口（实测 + 字符串证据）

```
客户端 --TCP:7000--> LoginGate --TCP:127.0.0.1:5500--> LoginSrv
LoginSrv --TCP:5600--> M2(IDS)   LoginSrv --TCP:16300--> DBServer(账号库)
LoginSrv 监控/控制: 3000（ControlPassword 出厂值仅作证据记录，OpenM2 不内置）
```

- 客户端 → LoginGate：TCP，`GatePort=7000`（登录器 `Config.ini` / `列表格式.txt` 指向 127.0.0.1:7000）。
- LoginGate → LoginSrv：TCP，`ServerPort=5500`。
  证据：LoginGate 配置键字符串 `ServerAddr`@0x487a04、`ServerPort`@0x487a18（另 0x487de0/0x487df4）。
- LoginGate 其余配置键（字符串证据）：`GatePort/ClientSoftVer/CheckClientSoft/MaxConnectOfIP/CheckNewIDOfIP/NomClientPacketSize2/MaxClientPacketCount2/CheckNullSession/OverSpeedSendBack/DefenceCCPacket` 等。
- LoginSrv 自身：`ServerPort=5600`、`DBSPort=16300`（实测配置）。
- 出厂口令（如 ControlPassword/RunGatePassword）**不内置**于 OpenM2，仅由配置提供（ADR-0001）。

## 2. 帧定界（已确认）

客户端消息以 `#`(0x23) 起始、`!`(0x21) 结束。

- LoginGate 字面量：`'#'`@0x485ed4（xref 0x485c47）、`'!'`@0x485ee0（xref 0x485c60）；
  另一组 `'#'`@0x48cc20（xref 0x48caa2/0x48cb03）、`'!'`@0x48cc2c（xref 0x48cad5/0x48cb36）。
- LoginSrv 每会话收包解码 `FUN_0055ce00`（由定时泵 `FUN_0055c2c4`@0x55c2c4 遍历网关会话调用）：
  1. `FUN_004056e0("!", recvbuf)` 查找 `!` 终止符，未找到则退出等待更多字节；
  2. `FUN_00478b30(buf, 0x23, 0x21, &start, &len)` 按 `#`/`!` 提取帧；
  3. 去掉首字符后，要求剩余长度 `> 0x16`(22) 才派发；
  4. `FUN_0055d6ec(session, frame)` 进入消息分发。
  证据：`.sinocode/rea_srv_0x55ce00.c`（procedure 0x55ce00）。

> 推论：单帧 = `#` + 22 字符消息头 + 可选正文 + `!`。头长 22(0x16) 见 §3。
> **实测（黄金回放 0001）**：S→C 方向**不带** `#…!` 定界——服务端 on-connect greeting
> 为 27 字符纯 6-bit 文本（§3.4）。C→S 定界已实测被网关接受（连接保持至版本校验）。
> 网关↔服务端内部转发格式仍待双侧抓包确认（§7 Q1 残余）。

## 3. 消息头与分发（已确认结构，语义部分推定）

`FUN_0055d6ec`（ProcessUserMessage，procedure 0x55d700，伪代码 `.sinocode/rea_srv_processusermsg.c`）：

- `FUN_004055fc(msg, 1, 0x16, &head)`：取前 22 字符为头；
- `FUN_004055fc(msg, 0x17, len-0x16, &body)`：其余为正文；
- `FUN_00552da8(head, &rec)`：解码头为记录 `rec`，其中
  `ident = rec & 0xFFFF`（u16），`b2 = rec.byte2`，`b3 = rec.byte3`。
- 按 `ident` 分发（下表）。`b2 & 0x7F` 在部分分支用作 0..127 的服务器/网关索引。

| ident(hex/dec) | 处理函数 | 行为（据伪代码） | 响应 ident | 推定语义 |
|---|---|---|---|---|
| 0x68 / 104 | FUN_00560258 | 仅当 session[0xe]==0 | — | 心跳/保活（待确认） |
| 0x7d0 / 2000 | FUN_0055f300 | 版本校验（已确证 §3.3） | 501(0x1f5) 拒绝 / 502(0x1f6) 接受 | CM_PROTOCOL 版本握手 |
| 0x7d1 / 2001 | FUN_0055f520 / FUN_0055f3a4 | 未登录→greeting；已登录→踢重复会话；配置[0xafd]开启时先发公告 | 8889(0x22b9) | 连接问候/公告 |
| 0x7d2 / 2002 | FUN_0055e174 | 注册；配置[0x159]==0→拒绝；限频 3000ms(0xbb9) | 成功 504(0x1f8)/失败 505(0x1f9) | CM_ADDNEWUSER |
| 0x7d3 / 2003 | FUN_0055eb6c | 限频 3000ms；已登录则走 FUN_004050cc | — | CM_UPDATEUSER（待确认） |
| 0x7d4 / 2004 | FUN_00560558 | 限频 3000ms | — | 改密/找回（待确认） |
| 0x7d6 / 2006 | 内联 | 按索引 b2&0x7f 校验密码 FUN_0040c2a0；失败计数≥配置[0xb04]→断开(+1000ms) | 2012(0x7dc) param0 成功/param1 失败；超限 527(0x20f) | 密码校验/选服认证 |
| 0x7d7 / 2007 | FUN_00560f5c | 参数 b3==0 | — | CM_SELECTSERVER（待确认） |
| 0x7d8 / 2008 | FUN_005615d0 | 再次校验密码；成功发服务器地址/端口；错误<5→重试，≥5→失败 | 成功 529(0x211)；失败 2011(0x7db) code1 或 503(0x1f7) | 进入游戏认证 |
| 0x7d9 / 2009 | 内联+DB 队列 | 正文按 `/`(0x2f) 拆账号/密码；查账号/密码；错误计数+时间窗(配置[0x165]/[0x170]*60000)；投递 DB 工作项 FUN_0054bc90 | 2014(0x7de) code1..5 | CM_IDPASSWORD（账号密码登录） |
| 0x7da / 2010 | FUN_00560880 | 配置[0x15b]==0→拒绝；限频 3000ms | 拒绝 509(0x1fd) param-9 | CM_GETBACKPASSWORD |
| 0xbc6 / 3014 | FUN_0055d37c | 按索引 b2&0x7f，配置[0xafd+i] 开启才处理；限频 600ms；计数>配置[0xb08]→拒绝 | 拒绝 2012(0x7dc) code2 |  per-server 扩展动作（待确认） |

> 注：GeeM2 的 ident 数值与经典 Mir2 常量存在偏移（例如找回口令在此为 2010 而非经典值），
> 上表「推定语义」以**行为+响应码**为准，名称待黄金回放与字符串交叉确认后固化（§7 Q2）。

### 3.1 注册分支字段校验（FUN_0055e174，procedure 0x55e174）

证据：`.sinocode/login_evidence_digest.txt` 行 3511–3921。

- 正文先按首个 `/` 拆成两段（`FUN_00478514` 返回分隔位置），分别拷入账号缓冲（限 0x9f）与口令缓冲（限 0x65）。
- 校验失败码（负值，经 505 返回）：
  - 账号长度 < 4 → -2；口令长度 < 3 → -22(0x16)；
  - 口令==账号 → -4；密保答案==账号 → -5/-6（配置[0x15e]）；
  - 全同字符 → -18(0x12)（配置[0x161]）；纯数字 → -19(0x13)（配置[0x162]）；纯字母 → -20(0x14)（配置[0x163]）；
  - 命中禁用词列表 → -21(0x15)；
  - 其余字符集/字段合法性检查 → -7..-17（逐字段 FUN_0055d004/FUN_0055d08c）。
- 错误计数≥配置[0xb04] → 发 10278(0x2826) 并置断开(+1000ms)。
- 通过全部校验后写 DB 记录（312=0x138 字节结构），字段拷贝长度（字节）：
  账号 14、口令 10、密保问1 20、答1 18、问2 14、生日 40、答案2 20、电话 12、
  邮箱/扩展 20、推荐人 12、备注 13 等（`FUN_0040384c` 系列，详见伪代码）。
- 成功 → 504(0x1f8)；账号已存在 → 直接返回 0（不发成功）。

### 3.2 进入游戏认证（FUN_005615d0，procedure 0x5615d0）

证据：`.sinocode/rea_srv_0x5615d0.c`。

- 前置 session[6] > 0（已选服/已认证标记）。
- DB 取账号记录 FUN_0047b460；若需二级密码（local_6c[0]!=0）则比对正文口令 FUN_0040c2f4：
  - 不符：错误计数 < 5 → 2011(0x7db) code1；≥5 → 503(0x1f7) param-2，并清错误计数。
  - 符合：清错误计数，置 session[0x20]=1，发 529(0x211) 携带服务器信息
    （地址/端口经 FUN_004089ac / 虚表[0xaf0]+0x14 取得）。
- 无二级密码时直接走成功路径发 529。

### 3.3 版本校验（FUN_0055f300，procedure 0x55f300，已确证）

证据：`.sinocode/rea_srv_0x55f300.c`。

- 入参 param_2 来自消息头字段（dispatcher 以 local_2c 传入，头解码 FUN_00552da8 之后）；
- `param_2 < *(int*)PTR_DAT_0057b070`（全局最低客户端版本）→ 构造响应 **501(0x1f5)**；
- 否则 → 响应 **502(0x1f6)**，并 `session[0x10]=param_2`（记录版本）、`session[0x14]=1`（已握手标志）；
- 响应经 FUN_00552d5c（6-bit 头编码）→ FUN_00561958 发送（§3.4）。
- 实测：version=0 的 2000 帧发出后连接被重置且未收到 501 明文——疑似客户端帧须以
  会话密钥编码后才被网关/服务端接受（§7 Q7，D-PROTO 关注项）。

### 3.4 on-connect greeting / 会话密钥（已实测确证）

证据：`.sinocode/rea_srv_sendkey_0x561dc4.c`（FUN_00561dc4）、`rea_srv_send_0x561958.c`
（FUN_00561958，末参 `'\0'` 疑为「不加密」标志）；实测探针 `.sinocode/probe_nondet.py`、
`probe_full.py`（入库副本 `tests/replay/tools/`）。

- TCP 连接建立后服务端**立即主动下发 27 字符**（无 `#…!` 定界，纯 6-bit 文本）；
- 6-bit 解码 → 20 字节：**前 16 字节每连接随机**（会话密钥），第 17 字节 ∈ {0,4,8}
  （对应 Logsrv.ini `OtherWaveValue=4`/`LoginWaveValue=8`，波动/加密选择子），末 3 字节恒 0；
- 编码后字符 22..26 恒为 `<<<<<`（零尾），字符 0..21 随机；
- 多次连接逐字节比对：仅末 5 字符稳定（`probe_nondet.py` A/B 组实验）；
- 黄金回放 `tests/replay/login/0001_greeting.jsonl` 以白名单掩码 `{offset:0,len:22}`
  声明随机区，对 LFM2 实机回放 **diff=0**（masked_bytes=22，其余 5 字节逐字节一致）。

### 3.5 网关接入白名单（实测确证）

- LoginSrv 校验网关来源地址：不在 `!serveraddr.txt` 白名单 → 日志「非法地址连接:IP」
  并立即断开（LoginGate 每 4s 重连均被踢，客户端连接随之被网关中止）；
- 服务器列表 `!addrtable.txt`（格式：`名称 Title1 地址 地址 IP:端口`）与
  `!UserLimit.txt`（`名称 名称 上限`）缺失时启动弹警告框；`ServerName` 须非空；
- 测试环境按 D:\MirServer 成熟版**格式**自建 ASCII 内容文件（OpenM2Test），不复制其数据。

## 4. 头编码（已确认：6-bit，LSB-first）

调用链：头解码 `FUN_00552da8` → `FUN_00552c60`；头编码 `FUN_00552d5c` → `FUN_00552ba8`；
长度换算 `FUN_00552b74`(n) = ⌈n×8/6⌉（16 字节 → 22 字符）。
证据：`.sinocode/rea_srv_0x552da8.c`、`rea_srv_0x552d5c.c`、`rea_srv_0x552c60.c`、`rea_srv_0x552ba8.c`。

算法（从伪代码逐位推导，与经典 Mir2 EncodeMessage 同构）：

- 字母表：值 v∈0..63 → ASCII `v + 0x3C`（'<'..='{'）；解码时字符越界（<0x3C 或 >0x7B）则整帧清零丢弃
  （FUN_00552c60 行 25–28）。
- 位序：LSB-first。编码每字节取低 6 位发一字符，余 2 位并入下一字符低位；每 3 字节→ 4 字符；
  尾部余位补一字符（FUN_00552ba8 行 27–45）。解码对称（FUN_00552c60 行 30–38）。
- 实现：`crates/proto/src/lib.rs` `encode_6bit`/`decode_6bit`/`wrap_header_frame`，
  7 单测含全字节往返、16→22 长度、已知向量 `0xFF→"{?"`、越界拒绝。
- 字段排布：ident = 头前 2 字节小端（rec & 0xFFFF）；byte2/byte3 为 param 低/高字节；
  其余 12 字节（tag/series/recog 等）排布待回放确认（Q3 残余部分）。
- 登录链路未观察到额外加密层；D-PROTO 决策门暂不触发（若后续发现私有加密再评估）。

## 5. 账号存储（SQLite，字符串证据）

LoginSrv 内嵌 SQLite 账号库（`SqliteAccountDB.pas` 路径串@0x4f5eb8/0x4f6448）。关键 SQL：

- `select 1 from Account where Account = ?;`@0x4f3d98
- `update Account set L2Password=?, LoginDate=?, LoginMac=?, LoginIP=?, LastActionTick=?, ErrorCount=? …`@0x4f3de8
- `update Account set Password=?, UserName=?, IDCard=?, BirthDay=?, Questions1=?, Answers1=?, Questions2=?, Answers2=? …`@0x4f3ea4
- `update Account set LastActionTick=0, ErrorCount=0 where Account=?`@0x4f3f9c（解锁）
- `select Account, Disable from Account`@0x4f4008；`update Account set Disable=? where Account=?`@0x4f4050
- `ALTER TABLE "Account" ADD COLUMN Certificated INTEGER DEFAULT 0`@0x4f5890
- `select Account, Disable, Password, UserName, IDCard, BirthDay, Questions1, Answers1, Questions2, Answers2, Ph…`@0x4fc2bc

> OpenM2 存储策略见 ADR-0003（sqlx，SQLite WAL 默认 + MySQL 可选，argon2 不兼容旧哈希，
> import-accounts 强制首登改密）。本文仅记录旧引擎行为供协议对齐，不复制其数据。

## 6. 网关会话控制与转发（LoginGate，2026-12-25 补充确证）

证据：`.sinocode/rea_gate_session_proc.c`（0x4853f8）、`rea_gate_verify.c`（0x48acac）、
`rea_gate_fwd.c`（0x4864b0）；objdump 直读 0x47b100/0x47b130/0x485c30–0x485c98/0x486480。

### 6.1 会话控制（FUN_004853f8）

- session[0x30] 标志置位 → 清标志并关闭（一次性动作）。
- 配置[0x35c] < 0 → 记录日志（FUN_0048808c/0x48809c）并断开。
- 全局开关 DAT_00494f58==0 → 断开。
- IP 过滤/每 IP 连接数限制见字符串 `超过每IP连接[%d]: %s`@0x489f10、`CheckNewIDOfIP`@0x4878e0。

### 6.2 网关→LoginSrv 转发封包格式（已确证，解 Q1 大半）

- 格式串 **`A%d/#1%s!`**@0x485ee0（objdump -s 0x485ed0 段直读）：网关把客户端帧
  重新封装为 `A<连接号>/#1<6-bit 编码帧>!` 发往 LoginSrv；`#` 后的前缀字符 **`1`**
  正是 LoginSrv FUN_0055ce00 `Copy(s,2,len-1)` 剥掉的首字符（两侧证据闭环）。
- 构帧调用链（0x485c30–0x485c91）：MakeMsg(0x47b100) → Encode(0x47b130) →
  Format(0x404c44, "A%d/#1%s!") → 发送校验 FUN_0048acac → FUN_004864b0。
- **MakeMsg 头布局（0x47b100 汇编直读，16 字节）**：
  `[0..3]=recog(param_3)`、`[4..7]=param_4`、`[8..9]=ident(ax)`、`[0xa..0xb]=dx`、
  `[0xc..0xd]=cx`、`[0xe..0xf]=栈参 word`。与 LoginSrv dispatcher ident@8 一致（Q3 头布局确证）。
- 新连接通知：网关构造 **ident 8929(0x22e1)** 消息（0x485c3e `mov $0x22e1,%ax`）
  经上述封包发往 LoginSrv——即「客户端接入」事件，LoginSrv 据此建会话并下发 greeting。

### 6.3 C→S 数据排队机制（解释探针 alive-noresp）

- FUN_004864b0（`rea_gate_fwd.c`）：长度须 `0 < len < 0x2001`；先 FUN_00486480 在
  会话对象 +0x20b8 列表中查找发送上下文；**未找到（返回 0）时数据进 pending 队列
  （FUN_0041a524）而非立即转发**，找到后才拷贝进发送缓冲并触发写事件。
- 实测所有合法构帧探针（LSB/MSB × 16B/12B × 前缀 × recog=wave/key/0，
  `.sinocode/probe_v5/v6/v7.py`）均 alive-noresp：与该排队机制吻合——
  会话上下文未建立前 C→S 数据被网关扣住。下一步须 RE 列表 +0x20b8 的填充路径
  （疑由 LoginSrv 回发的会话确认消息驱动，FUN_00486c38 相关），或真实登录器抓包对照。

## 7. 未决问题（须黄金回放 P0-T05 确认）

- **Q1 网关↔服务端帧（部分已解）**：S→C greeting 无定界已实测（§3.4）；网关→LoginSrv
  内部转发是否原样 `#…!` 仍待 5500 侧抓包比对。
- **Q2 ident 名称固化**：上表推定语义需与客户端实际发送序列交叉确认（尤其 2001/2006/2007/3014；
  2000 已确证为版本校验 §3.3）。
- **Q3 头编码（部分已解）**：6-bit 字母表/位序/长度已确认（§4）；剩余：16 字节头中
  tag/series/recog 等字段排布与正文编解码（FUN_00552dd8/FUN_00552e78）待回放确认。
- **Q4 正文字段分隔**：注册/改密正文的多字段分隔符（已见 `/`，其余待确认）与字段顺序。
- **Q5 响应码全集**：504/505/503/509/527/529/2011/2012/2014/8889/10278 的完整语义与 param 含义。
- **Q6 二级密码**：local_6c 来源（DB L2Password 字段？）与设置/检测流程（字符串 `非法设置二级密码:`@0x485e9c）。
- **Q7 会话建立/密钥用法（D-PROTO 关注，2026-12-25 收窄）**：greeting 16 字节随机密钥
  如何参与后续编解码仍未解；但已排除「帧格式错误」主因——网关转发格式 `A%d/#1%s!`、
  16B 头 ident@8、6-bit LSB 均已两侧确证（§6.2）。探针无响应的直接原因收窄为
  **网关发送上下文未建立时 C→S 数据被扣在 pending 队列**（§6.3）。下一步（二选一）：
  ① RE 会话列表 +0x20b8 填充路径（LoginSrv→网关的会话确认消息，FUN_00486c38 方向）；
  ② 用 MakeGameLogin.exe 生成真实登录器，经录制代理抓真实登录序列（最短路径，需用户配合）。
  若确认为私有加密且无法净室还原 → 触发 D-PROTO 决策门。

## 8. IDS 链路（LoginSrv :5600 ↔ M2；F2.14 净室协议）

证据（方向与职责已确认，命令字无字面量）：

- M2 dump：`IDSocketConnect/IDSrvAddr/IDSrvPort/boIDSocketConnected/sIDSocketRecvText`
  → **M2 主动连 LoginSrv IDS 口**（样本 ServerPort=5600）；
- 逆向分析 §9.1：`TFrmIDSoc.SendOnlineHumCountMsg` 由引擎 Run 周期调用
  → **在线人数上报**；界面类 `TFRMIDSOC`；
- LoginSrv SQL：`update Account set ... Certificated = ? where Account = ?`
  → **认证标记**（登录成功后置位）。

双侧 dump 均无命令字字面量 → 净室 JSON-lines 请求-响应（与 db service 同风格，
实现 `crates/login/src/ids.rs`）：每行一条 UTF-8 JSON 请求 `{"id":N,"op":...}`，
回一行 `{"id":N,"ok":true,"data":{...}}` 或 `{"id":N,"ok":false,"error":"..."}`。

| op | 参数 | 响应 data | 语义 |
|---|---|---|---|
| `certify` | name, time | account_id, certified=true | 账号存在且未封禁（ban_until≤time）则标记已认证（Certificated） |
| `check` | name | certified | M2 进图前校验该账号是否已通过 LoginSrv 认证 |
| `online_count` | server, count | {} | M2 周期上报本区在线数（SendOnlineHumCountMsg；最近一次为准） |
| `get_online` | — | total, servers | 汇总各区在线数（BTreeMap 键序确定，回放可复现） |
| `ping` | — | pong=true | 保活 |

防护：坏行回错误不断连接；单行上限 64KiB，无换行洪水断开该连接（不影响其他）。
认证标记/在线数为进程内态（重启清零，与原版内存态一致；持久化待后续证据）。

接线：`openm2-login serve --ids-port 5600`（兼容 center 位置端口风格）；
`openm2-m2 --ids <addr> --server <名>` 上报后退出（连不上仅告警）。

黄金回放：`tests/replay/login/ids_0001_certify_online.jsonl`（认证→校验→双区
上报→汇总→ping）与 `ids_0002_errors.jsonl`（坏 JSON/未知 op/未知账号/缺字段），
均对 OpenM2 实测录制、fresh 进程态 replay diff=0（2026-12-26）。

## 9. 验收对照（P0-T06）

- [x] 附证据地址（VA + 脱壳副本 SHA-256）。
- [x] 帧定界、头长、分发表、注册校验、认证流程、存储 SQL 均有伪代码/字符串支撑。
- [x] 未决问题节列出，待黄金回放闭环。
- [x] 首条黄金回放对照：`tests/replay/login/0001_greeting.jsonl` 对 LFM2 实机回放
  diff=0（2026-12-25，掩码仅声明随机密钥区 0..22）；greeting/版本校验/白名单事实已回填 §3.3–§3.5。
- [ ] 非作者对照回放评审通过（待用户评审）。

## 10. 实名认证 URL 对接（F2.8，净室）

证据：样本 `LoginSrv/Logsrv.ini` [Server] 47-56 行 10 键 + LoginSrv 二进制
`https://eid.shumaidata.com/eid/check`、`idcard/name/code` 字面量、
`Authorization:APPCODE ` 头、`?`/`=`/`&` GET 拼接、`TFrmCertificationDebug` 调试窗体。

| 样本键 | LoginConfig 字段 | 默认（净室安全侧） |
|---|---|---|
| OpenCertification | open_certification | false（样本出厂 0） |
| CertificationURL | certification_url | 空（不内置第三方端点） |
| CertificationAppCode | certification_app_code | 空（凭据，绝不内置出厂值） |
| CertificationIndex | certification_index | 1（语义未确证，仅记录） |
| CertificationCardID | certification_card_id | "idcard"（查询参数名） |
| CertificationName | certification_name | "name"（查询参数名） |
| CertificationRetFiled1/RetValue1 | certification_ret_filed1/value1 | "code" / "0" |
| CertificationRetFiled2/RetValue2 | certification_ret_filed2/value2 | "result.res" / "1"（点路径） |

实现（`login/src/certification.rs`）：
- `Certifier::build_request`：GET `<url>?<CardID>=<idcard>&<Name>=<name>` +
  `Authorization: APPCODE <appcode>` 头；查询值 UTF-8 百分号编码（原版编码未确证，延后项）。
- `Certifier::judge`：响应 JSON 按点路径取 RetFiled1/2，标量文本须等于 RetValue1/2
  （样本 code=0 且 result.res=1 双条件）；缺失/不符/坏 JSON 拒绝。
- HTTP 发送经可插拔 `CertTransport`（同 m2 gold 网关风格），不引入 HTTP 客户端依赖；
  测试用 `MockTransport`。前置拒绝：Disabled / NotConfigured / EmptyInput。
- 延后项：真实第三方端点联调（需部署者 APPCODE）；注册/登录流程挂接点待实机证据。