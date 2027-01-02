# 实机 / REA 证据窗口清单与取证结果（F5.13 / F10.6 / F11.7）

- 日期：2027-01-01（同日更新：实机环境已在隔离副本内自建，并完成首轮取证）
- 状态：**环境已自建、部分证据已取到**。用户已授权「这个授权你直接安装」，
  故本文不再把「需用户提供原版环境」当作前置条件，改为逐项记录「取到 / 未取到」。
  `FEATURES.md` 三项在各自判定标准被实测满足前一律保持未勾选。
- 依据：`FEATURES.md` 第 75 / 169 / 180 行（F5.13 / F10.6 / F11.7）；
  `docs/protocol/selgate.md`、`docs/protocol/launchgen.md`、`docs/protocol/update.md`、
  `docs/protocol/login.md`；`docs/protocol/m2.md`「实机运行环境与取证记录（2027-01-01）」。
- 隔离约束：所有运行与改动仅在 `.sinocode/runtime/` 的副本内；`D:\MirServer` 原部署、
  仓库 `Mir200/` 与 `登录器/` 原件未改动（`登录器/Config.ini` mtime 仍为 2026-12-25）。

## 0.0 取证结果一览（2027-01-01 实测）

| 需求 | 取到 | 未取到 | 阻塞原因 |
|---|---|---|---|
| F5.13 混合部署互通 | 服务栈 + 三网关运行并各自监听（§0.1）；LoginGate on-connect greeting 27 字节原始字节；SelGate 无首包、RunGate 0 字节断开；7 个断点 VA 活进程逐字节一致；`xtask replay` 对 7000 的 0001 greeting 回放 `ok=true, masked_bytes=22`（§1.2）；**2027-01-02：补齐运行时副本缺文件后 RunGate→M2:5000 上游打通**（`游戏网关[0]…已打开...`、`引擎支持人数：30`×4，ESTABLISHED 长期保持，§1.1） | 判定标准要求的 `masked_bytes=0` 且逐字段一致；确定性帧的实机对齐（0002@5500：`ok=false expected_len=120 actual_len=90 first_mismatch=Some(47)`） | 仓库内无 LFM2 协议客户端（`openm2-bot` 走 Open 模式登录）；缺原版 `GameLogin.exe`（RunGate 上游阻塞已解除） |
| F10.6 生成配置被现有 GameLogin.exe 加载 | 静态键名比对：生成 `Config.ini` 15/15 键都在原版 478 键内；`MakeGameLogin.exe` 无授权/口令框、点击生成无产物 | 原版 `GameLogin.exe` 加载生成配置的实机结果 | 全机（仓库、`D:\MirServer` 全树、`*.rar`）无原版 `GameLogin.exe`；`MakeGameLogin.exe` 是生成器且未产出登录器 |
| F11.7 客户端实机资源更新 | 真实登录器走通 微端网关 → 资源服 链路：网关下发 `127.0.0.1\|7010`、1000 口令 `V8M2` → 5000、1002 请求 `wav\\sound.lst` → 5003 数据 + 5002 结束（§6） | 客户端把更新结果写入磁盘（每 ~11s 重试，未改写/创建 `wav\\sound.lst`） | 客户端收到 5003/5002 后仍重发同一 1002 请求，写入判据未闭合 |

非阻塞项：`pak.txt` 只在成熟版本 / 带加密图片资源的版本中才需要，基础版不需要
（用户补充，2027-01-01）。

### 0.1 实测环境（隔离副本）

| 组件 | 路径 | PID | `netstat -ano` 监听 | 上游 |
|---|---|---|---|---|
| DBServer | `DBServer/DBServer.exe` | 12844 | `0.0.0.0:5100`、`0.0.0.0:6000` | — |
| LoginSrv | `LoginSrv/LoginSrv.exe` | 26184 | `0.0.0.0:5500`、`0.0.0.0:5600` | — |
| M2Server | `.sinocode/runtime/Mir200/M2Server.exe` | 3596 | `127.0.0.1:5000` | 5600、6000 ESTABLISHED |
| LoginGate | `.sinocode/runtime/LoginGate/LoginGate.exe` | 552 | `0.0.0.0:7000` | → `127.0.0.1:5500` ESTABLISHED |
| SelGate | `.sinocode/runtime/SelGate/SelGate.exe` | 22392 | `0.0.0.0:7100` | → `127.0.0.1:5100` ESTABLISHED |
| RunGate | `.sinocode/runtime/RunGate/RunGate.exe` | 10764 | `0.0.0.0:7200`、`0.0.0.0:27201` | 配置指向 `127.0.0.1:5000`；**2027-01-01 时 netstat 未见上游连接**——根因与修复见 §1.1（2027-01-02 已 ESTABLISHED） |

证据：`.sinocode/verify_live_breakpoints_out.txt`（断点 7/7 一致）、
`.sinocode/gate_probe_out.txt`（三网关首包）、`.sinocode/probe_7008_out.txt`（`:7008`）、
`.sinocode/setup_keys_orig.txt` 与 `.sinocode/gen_keys_Config.ini.txt`（478 / 15 键）、
`.sinocode/makegamelogin_uia.txt` 与 `.sinocode/makegamelogin_edits.txt`（生成器控件实测）；
服务栈与副本改动的完整记录见 `docs/protocol/m2.md`「实机运行环境与取证记录（2027-01-01）」。

## 0. 复用资产：16 条 handler 的断点清单（间接出口已追源、待窗口确认）

来源 `.sinocode/open16_summary.txt`，覆盖 16 个唯一 handler / 17 个消息 ID。
断点落在**间接 `call`/`jmp` 站点**，命中时取该指令的目标地址（寄存器值或
`[reg+off]` 解引用结果），用于确认它是否最终走到 `0xbaacb0`/`0x71d260`/`0xacced0`。

| handler | ident | 最近出口深度 | 出口站点（首个 / 代表） |
|---|---|---|---|
| `0xc07d30` | `0x3f0` | 3 | 仅共性点 `0x440a60`，无自有出口点 |
| `0xc07f30` | `0x3f2` | 0 | `0xc08093` `call [rbx+0x218]`、`0xc080f8`、`0xc0811e`、`0xc08145`、`0xc08152` |
| `0xc081b0` | `0x3f3` | 0 | `0xc08552` `call [rax+0xb0]`、`0xc086e9` `call [rbx+0x220]` |
| `0xc08900` | `0x3f4` | 2 | `0x83517b` `call [rax+0x8]`（`0x835130` 内） |
| `0xc09310` | `0x3f7` | 0 | `0xc0949f` `jmp [rax+rax*1]`（表驱动分派）；一级 `0xdd3330` 的 `0xdd3419`/`0xdd343d` |
| `0xc094f0` | `0x3f8` | 2 | 仅共性点；**下行入队** `0xc0973e`→`0xd1dec0`→`0xd1e0c3` `call 0xd64550`（`edx=0x4e71` → 线上 `0x262`） |
| `0xc0a920` | `0x400` | 3 | 仅共性点 |
| `0xc1a990` | `0x3ea` | 2 | 仅共性点 |
| `0xc206a0` | `0x61`/`0x62` | 2 | `0xa05973` `call [rbx]`、`0xa05b5f`、`0x4e3cfd` `call [r13+0]`、`0x4e3d30` |
| `0xc43e90` | `0x94` | 2 | 仅共性点 |
| `0xc44170` | `0x95` | 1 | `0xdcc5c5` `call [rbx+0x60]`、`0xdcc5d8`、`0xdcc60b`（`0xdcc520`）；`0xdcb735`/`0xdcb748`/`0xdcb77b`（`0xdcb690`） |
| `0xc44280` | `0x96` | 0 | `0xc4437b` `call [rbx+0x30]`；一级 `0xde7440`；**下行入队** `0xc443ec` `call 0xd64550`（`edx=0x4eea` → 线上 `0x5b1`） |
| `0xc4d360` | `0xa1` | 3 | 仅共性点 `0x440a60` |
| `0xc62b10` | `0x138b` | 0 | 9 处 `call [rbx+0x30]`：`0xc62c7b`…`0xc62f3d`；一级 `0xd57b37` `call [rdi]` |
| `0xc7a460` | `0x1497` | 0 | `0xc7a5a1`、`0xc7a5c3` `call [rbx+0x30]`，`0xc7a667` `jmp [rsi]` |
| `0xc89d80` | `0x14d5` | 0 | `0xc89e52`、`0xc89f01`、`0xc8a02b` `call [rbx+0x30]`（已解析 → `0xbdacd0`，非发送）；`0xb7f1fe` `call [rbx-0x20]`（`0xb7f1a0`） |

共性出口覆盖面（分母 16，2027-01-01 更正）：

- `0x440a60`（出口 `0x440aff` `call [rbx-0x20]`）覆盖 13/16；
  未覆盖 `0xc62b10`、`0xc7a460`、`0xc89d80`。
- ~~`0xdc3c80`（12 个去重出口点 `0xdc3cfc` `jmp [rax]` … `0xdc5505` `jmp [rax+0x4f]`）
  覆盖 12/16~~ **作废**：`0xdc3c80` 是导入跳转桩（`jmp QWORD PTR [rip+0xb1b832]`，
  IAT `0x18df4b8`），`0xdc3c86` 起为数据区（`0xdc3d06` 起 UTF-16 `M2Share`、
  `0xdc3d25` `Setup.txt`），那 12 个「出口点」是线性解码数据所得 ⇒
  **`0xdc3cfc`、`0xdc5505` 从断点清单剔除**。
- `0xc89d80` 的 3 处深度 0 出口已静态解析到 `0xbdacd0`（`[self.vmt+0x30]`，
  `TPlayObject`/`TDummyObject`/`TRobotObject` 该槽同值），其闭包 `send=0`/`cb=0`
  ⇒ 这 3 点不下断点，仅保留 `0xb7f1fe`。
- `0xc89d80` 仍是唯一「`0x440a60` 未覆盖且有自身出口」的 handler（`0xb7f1fe`）。

判定标准：断点命中后若目标地址落在发送入口集合 `{0xbaacb0, 0x71d260, 0xacced0}`
或其一级 callee 内，则该 handler 记为「有发送路径」，转登记出线 ident；
若始终不命中，维持非发送型定界。
**补（2027-01-01）**：下沉集合需加**下行入队器 `0xd64550`**（§10，`d62cb0` 上层封装，
入队后由队列消费者发出）——已静态确认 16 条里 2 条达它：`0xc44280`（`0xc443ec`，
`edx=0x4eea` → 线上 `0x5b1`）与 `0xc094f0`（`0xd1e0c3`，`edx=0x4e71` → 线上 `0x262`），
两条对应的断点应改为「命中 `d64550` 取 `edx`」而非继续寻发送入口。
**再补（2027-01-01）**：把 80B 记录构造器 `0xd62cb0` 也计入 sink 后，**16 条里 10 条可达它**
（深度 1–3）：`0xc07f30`、`0xc43e90`、`0xc62b10`、`0xc7a460`、`0xc094f0`（d1）、
`0xc08900`、`0xc09310`、`0xc0a920`、`0xc44280`（d2）、`0xc1a990`（d3）；未命中 6 条：
`0xc07d30`、`0xc081b0`、`0xc206a0`、`0xc44170`、`0xc4d360`、`0xc89d80`。
`0xd62cb0` 全镜像 1030 个直接 `call` 点（`d64550` 只是其中一家封装），记录经 `0x72a3f0`
挂入 `[obj+0x858]` 链表。故本清单的「非发送型定界」仅指「未达三发送入口/回调」，
**不等于不产生下行记录**；对这 10 条的断点宜下在 `0xd62cb0` 入口（取 `r8w`=ident）或
`0x72a3f0`（记录挂链）而非继续寻发送入口。
这 6 条的闭包（203–343 节点）补扫（2027-01-01）：`0xd62cb0`/`0xd64550`/`0xd63340`/
`0xd63820`/`0xbab7f0` 均不可达，`0xc44170` 仅 depth 2 触到 `0x71d3a0`（字符串转 UTF-16
工具，非发送/记录路径）⇒ 真正的非发送型候选只有这 6 条。
9 条的 ident 已读出并对应到线上：`0xc07f30`/`0xc094f0`→`0x4e96`→`0x2ff`、
`0xc43e90`→`0x4ee7`→`0x5a6`、`0xc62b10`→`0x4efd`→`0x22c6`、`0xc7a460`→`0x4f30`→`0x2821`、
`0xc08900`→`0x4ea5`→`0x287`、`0xc09310`→`0x4ea4`→`0x28c`、`0xc0a920`→`0x4eaa`→`0x29f`、
`0xc44280`→`0x4eea`→`0x5b1`（经 `d64550`）；`0xc1a990`→`0x4e73`→`0x264`（`0xc57730`，
调用点 `0xb10671` 的 `r8d=WORD[rbp+0xd8]` 由调用方 `0xb103b0` 的 `0xb1042a`
`mov WORD PTR [rsp+0x28],0x4e73` 传入；`rbp=调用方 rsp-0xb0` ⇒ `[rbp+0xd8]=[rsp+0x28]`）。
故这 10 条在实机上只要命中 `0xd62cb0` 并匹配上述 `r8w` 即可确认出线 ident。
**补（2027-01-01）**：6 条表旧 wire 值为旧启发式误读，已按逐字实测（`mov ax,imm` →
`mov edx,eax` → `call 0xbaacb0`）更正并同步 `sm.rs`：`0x4e71`→`0x262`、`0x4e72`→`0x263`、
`0x4e81`→`0x28e`、`0x4e92`→`0x2cc`、`0x4eb6`→`0x27f`、`0x4ee4`→`0x5a3`。

**断点 VA 复核（2027-01-01）**：7 个断点 VA（`0x440a60`/`0x440aff`/`0xdc3cfc`/`0xdc5505`/`0xb7f1fe`/`0x83517b`/`0xcaa590`）
已在活进程 M2Server（PID 3596）内逐字节核验，与 REA 全内存转储 **7/7 一致**
（`.sinocode/verify_live_breakpoints_out.txt`，方法见 `m2.md` §5）。
**命中样本仍为 0 条**；16 条的间接出口已于 2027-01-02 逐条追源闭合（非发送型定界，
`0xc07f30` 的说话路径除外），断点清单与定界状态不变。

**出口追源（2027-01-02）**：16 条 handler 的间接出口已逐条静态追源（明细见
`docs/protocol/m2.md`「间接出口未闭合」段），结论：
- 深度 0 的 7 条：`0xc44280`/`0xc62b10`/`0xc7a460`/`0xc89d80` 的 `call [rbx+0x30]` 均落
  self 虚表 `+0x30` → `0xbdacd0`（`SysMsg`，非发送）；`0xc09310` 的 `0xc0949f` 与
  `0xc7a460` 的 `0xc7a667` 为数据区解码伪出口（函数体已止于 `ret`）；`0xc07f30` 的
  `+0x218`→`0xd07690`、`+0x138`→`0xbb4f20`（`ProcessSayMsg`），另 3 处经全局对象
  `0x169e1c0`→`TStringList`（`0x1466dd1` 以类引用 `0x4ba508` 创建，`+0x28`=`0x4ea5d0`、
  `+0x18`=`0x4ea570`，RTL 非发送，已闭合）；`0xc081b0` 的 `+0x220`→`0xd07910`（管理器
  `[0x169fcd0]`=`TUserEngine`（`0xaed7a8`），列表 `+0x160/+0x168` 元素属
  `TPlayObject`/`TDummyObject`/`TRobotObject`，三类 `+0x220` 槽同值，闭包 6 节点无发送，已闭合），
  另 1 处经全局对象 `0x169e9d0`→`THashedStringList`
  （`0x99f094` 以类引用 `[0x5303e0]=0x5304a8` 创建，`+0xb0`=`0x534b60`，RTL 非发送，已闭合）。
- 深度 1 的 `0xc44170`：6 处全部落 `TStringList` 方法（`0x4e9490`/`0x4ea5d0`/`0x4ea570`），
  RTL 列表操作、非发送。
- 深度 ≥2 的 8 条：最近站点多数仍是已作废的 `0xdc3c80` 伪出口或共性出口 `0x440a60`；
  新 callee 仅 `0x835130`/`0xa05820`/`0x4e3ce0`（RTL/虚分派替身），**仍含虚分派、不闭合**。
- ⇒ 16 条断点清单不变（命中样本仍 0）；「非发送型定界」口径不变，待实机窗口确认。

## 1. F5.13 混合部署互通（OpenM2 网关 ↔ LFM2 M2）

- **需求原文**：`FEATURES.md:75`，验收测试 `xtask replay`
  （`tests/replay/login/0001_greeting.jsonl`）与 `bot::e2e::e2e_p2_demo_login_to_save`。
- **当前状态**：**部分观测到，未闭环**。原版服务栈与三网关已在隔离副本内跑通（§0.1），
  但仓库内无会发 LFM2 登录帧的客户端（`openm2-bot` 仅 `register_and_login` Open 模式，
  `openm2/tests/bot/src/main.rs`）；RunGate 上游连接 2027-01-02 已打通（§1.1）。
- **已取到的字节级观测**（`.sinocode/gate_probe_out.txt`，裸 TCP 连接后 4s 内读 S→C）：

  | 目标 | 连接后首字节 | 对照 |
  |---|---|---|
  | `127.0.0.1:7000` LoginGate | 27 字节 `635649714d5d5f68634d61795c4564525b6364634c5c3c3c3c3c3c` | 按 `login.md` §4 的 LSB-first 解码得 20 字节 `a7d6d45138b26754f660825adf899e1008000000`：`byte16=0x08∈{0,4,8}`、`byte17..19=0`、末 5 字符恒 `<<<<<`，与 `login.md` §3.4 greeting 规格一致 |
  | `127.0.0.1:7100` SelGate | 无（4s 超时） | 与 `selgate.md`「无 on-connect greeting」一致 |
  | `127.0.0.1:7200` RunGate | 0 字节并断开 | 2027-01-01 观测；根因已确认：M2 副本缺文件处于“未就绪”，接连接后立即关闭（§1.1） |

  该 27 字节只证明「连接后服务端先下发 greeting」，**不构成握手成功或登录完成**。
- **观测点**：
  1. 握手帧：OpenM2 网关与原生 M2 的 `Lfm2Compat` 版本+口令握手，抓 `handshake_ok`
     对应的真实字节流（对照 `tests/replay/run/handshake_ok.jsonl`）。
  2. 上行 `CM_SELCHR`(103) / `CM_QUERYCHR`(100) 后的 S→C 回包，对照
     `tests/replay/sel/0001_selgate_querychr.jsonl` 的 24B `#<22字符头>!` 形态。
  3. M2 侧 handler：`ProcessUserMessage`（VA `0xb06920`，`[rax+0x8]` 上限 `0x4e20`）
     在 `0x2..0x149d` 的具名映射补齐后，核对实机 ident 是否落在已知集合内。
- **判定标准**：实机字节流与黄金回放逐字段一致，且 `xtask replay` 仍
  `ok=true, masked_bytes=0`；不一致处记录差异字段后回填 `m2.md`。
- **采集方式**：`xtask record --listen <addr> --target <addr> --out <file> --name <名>`
  录制，`xtask replay` 回放比对（两子命令均在 `openm2/xtask/src/main.rs` 注册；
  `openm2/target/release/xtask.exe` 已构建）。
- **下一步**：RunGate 上游连接已打通（§1.1，2027-01-02），可直接按上述观测点录一次；
  （或补齐 LFM2 登录帧客户端后录制）

### 1.2 `xtask replay` 回放实测（2027-01-01）

四条命令均以 `timeout 90` 前缀执行，使用 `openm2/target/release/xtask.exe`。

| # | 会话 / 目标 | 原文结果 | 输出文件 |
|---|---|---|---|
| 1 | `tests/replay/login/0001_greeting.jsonl` → `127.0.0.1:7000` | `replay diff: ok=true expected_len=27 actual_len=27 first_mismatch=None masked_bytes=22` | `.sinocode/replay_0001_7000_out.txt` |
| 2 | `tests/replay/login/0002_login_gate_proto.jsonl` → `127.0.0.1:7000` | 退出码 1：`错误: 远程主机强迫关闭了一个现有的连接。 (os error 10054)` | `.sinocode/replay_0002_7000_out.txt` |
| 3 | 同上 → `127.0.0.1:5500`（样本 meta 的 `target`，录制端口） | `replay diff: ok=false expected_len=120 actual_len=90 first_mismatch=Some(47) masked_bytes=22` | `.sinocode/replay_0002_5500_out.txt` |
| 4 | 同上 + `--quiet-ms 3000` → `127.0.0.1:5500` | 与 #3 完全一致：`ok=false expected_len=120 actual_len=90 first_mismatch=Some(47) masked_bytes=22` | `.sinocode/replay_0002_5500_quiet3000_out.txt` |

- **#1**：`masked_bytes=22` 来自 `0001` 白名单声明的每连接随机密钥区 `{offset:0,len:22}`
  （`login.md` §3.4）。27 字节中 22 字节被掩码、5 字节（含末 `<<<<<` 零尾）逐字节一致。
  **不满足**判定标准的 `masked_bytes=0`。
- **#2**：`0002` 的 meta `target` 为 `127.0.0.1:5500`，帧形如 `%O<cid>/<ip>/<ip>$`、
  `%A<cid>/#1<6bit>!$`（网关 ↔ LoginSrv 内部协议，`login.md` §6.4）。把它发到 7000
  属**目标不匹配**，该连接被对端立即关闭，**不计为 F5.13 证据**。
- **#3/#4**：`0002` 的 S→C 黄金流按 jsonl 切为 4 帧各 30 字节（行 3/5/7/9，合计 120B），
  实机 `actual_len=90` = 3 帧，**少收 1 帧（30B）**。`first_mismatch=47` 落在 s2c
  第 2 帧（行 5，流偏移 30..59）内第 17 字节，**不在**白名单掩码区（帧 1 的 offset 6..27）。
  加大 `--quiet-ms 3000` 后结果不变，说明不是读超时导致的缺口；成因**未定**。
- 结论：**F5.13 部分取到，未达判定标准**，`FEATURES.md:75` 维持 `- [ ]`。

### 1.1 RunGate 上游连接：已解决（2027-01-02，根因＝运行时副本缺文件）

- RunGate 副本 `Config.ini`（`.sinocode/runtime/RunGate/Config.ini`）：
  `ServerAddr=127.0.0.1`、`ServerPort=5000`、`GateAddr=0.0.0.0`、`GatePort=7200`、`DBPort=27201`。
- M2Server 副本 `!Setup.txt`：`GateAddr=127.0.0.1`、`GatePort=5000`、`GateLoad=0`，与 RunGate 配置**一致**。
- 2027-01-01 观测：`netstat -ano | grep -w 10764` 仅 `0.0.0.0:7200` 与 `0.0.0.0:27201` **LISTENING**，
  无到 `127.0.0.1:5000` 的连接；手动探测 `127.0.0.1:5000` 被接受后 0.001s 内即 EOF。
- **根因（2027-01-02 确认）**：运行时副本 `.sinocode\runtime\Mir200` 相对原部署 `D:\MirServer\Mir200`
  缺 **1230** 个文件（`!runaddr.txt`、`!Servertable.txt`、`Exps.ini`、`MsgList.txt`、`Castle\*`、`Envir\*` 等），
  M2 初始化大量失败（`加载公告提示信息失败！！！`、`行会信息文件未找到！！！`、`Load GuardList Error ！！！Code: -1`、
  `脚本文件未找到: .\Envir\Market_Def\QFunction-0.txt` 等）→ 进入“服务器未就绪”状态 → 5000 接受连接后立即关闭，
  日志从不出现 `游戏网关[0]…已打开...`（原部署日志该行 + `引擎支持人数：30`×4 均正常）。
- **修复**：`.sinocode/sync_missing.py` 从 `D:\MirServer\Mir200` 只增不改补齐 1230 个文件（跳过 Log 目录）后重启 M2：
  日志 `2027-1-2 10:24:38 游戏网关[0](127.0.0.1:61703)已打开...`、`10:24:59 引擎支持人数：30`×4，
  `127.0.0.1:5000 ⇄ 61703 ESTABLISHED` 长期保持、不再断开。
- **旁证（tap 转发引入断开循环）**：RunGate `ServerPort` 临时改 5050 经 `.sinocode/tap5000.py`（5050→5000）转发抓包时，
  握手帧 20B×3（0x0a / 0x04 / 0x10）与 M2 回包（207B + 20B）都正常，但网关每 ≈5 s 出现
  `已打开...` → `已关闭...` 循环并重连；把 `ServerPort` 改回 5000 直连（原配置值，备份 `Config.ini.tap5050.bak`）后连接稳定。
  抓包用 tap 时需留意该现象。

## 2. F10.6 生成配置被现有 GameLogin.exe 加载

- **需求原文**：`FEATURES.md:169`，验收测试 `launchgen::tests::generate_cross_loadable`
  与 `launchgen::tests::ui_ref_generate_gbk_roundtrip`；实现位于 `openm2/crates/launchgen/src/`。
- **当前状态**：**静态键名比对完成，实机加载未取到**。
- **已取到**：
  - 原版 `登录器/Config.ini`（GBK）`[Setup]` 去重键名 **478** 个（`.sinocode/setup_keys_orig.txt`）；
  - `openm2-launchgen` 实跑产物（`.sinocode/launchgen_out/`）的 `Config.ini` 含 **15** 个 `[Setup]` 键
    （`.sinocode/gen_keys_Config.ini.txt`），`comm -13` 为空 → **15/15 全落在原版 478 键内**，无越界键；
  - 生成的 `Config.txt` 5 键（`ServerName`/`ServerIP`/`ServerPort`/`ListAddr`/`UpdateAddr`）
    在原版 `Config.ini` 中**不存在**，仓库内也没有原版 `Config.txt` 样本 → 该 5 键仍属自定、待复核；
  - 登录器生成器副本 `MakeGameLogin.exe` 实测（`登录器/` 复制到 `.sinocode/runtime/登录器`）：
    窗口「登录器生成器 [2025-8-22]」class `TFrmMain`，63 个控件、3 页签，
    按钮「生成登录器(M)」「保存配置(G)」，**无授权 / 口令 / 机器码输入框**；
    点击「生成登录器(M)」无弹窗、无新文件、无外部连接，副本 `Config.ini` 被回写但内容 diff 为空；
    PE 为 32 位（`machine 0x14c`）。输出：`.sinocode/makegamelogin_uia.txt`、`.sinocode/makegamelogin_edits.txt`。
    该进程已终止（其后台作业退出码 1 由终止造成）。
- **未取到**：原版 `GameLogin.exe` 加载生成配置的实机结果。
- **阻塞原因**：原版 `GameLogin.exe` 全机不可得（`find . -iname "GameLogin*"` 无命中；
  `D:\MirServer` 全树 exe 清单无此项；`*.rar` 内 grep 无命中）。`MakeGameLogin.exe` 是生成器，
  本次实测未产出登录器产物。
- **观测点**：
  1. 用 `openm2-launchgen` 生成配置后，由原版 `GameLogin.exe` 启动，观察是否报
     「配置文件错误 / 找不到服务器」类提示。
  2. 键名核验：逐键比对生成的 `Config.ini` 与原版 `登录器/Config.ini` 的 `[Setup]` 键集合，
     特别确认 `配置文件=` 指向的 `Config.txt` 是否被读取。
  3. 编码：GBK 回读，对比 `ui_ref_generate_gbk_roundtrip` 的断言口径。
- **判定标准**：原版登录器能载入生成配置并正常显示服务器列表，且 GBK 回读无乱码；
  `Config.txt` 键名若有偏差，以实机结果为准回填 `launchgen.md`。
- **风险**：`GameLogin.exe` 为原版闭源程序，实机加载只作观测，不做修改或打包分发。

## 3. F11.7 客户端实机资源更新成功

- **需求原文**：`FEATURES.md:180`，验收测试 `update::tests::parse_lines`、
  `hd_window_then_region`、`sticky_and_reassign`、`cache_modes`。
- **当前状态**：**未取到**。
- **已取到（负面观测）**：
  - `MirUpdateGate.exe` 曾监听 `0.0.0.0:7008`（PID 22712），裸 TCP 连接被对端立即关闭、
    **返回 0 字节**，两次复测一致（`.sinocode/probe_7008_out.txt`）；
  - `UpdateServer_x64.exe`（PID 8588）进程存在但 `netstat` 无任何监听端口，
    窗口标题「暂缺」、CPU 时间 `0:00:00`。
  - 两者随后均被终止（后台作业 #1/#2 退出码 1 由终止造成，stdout/stderr 各 0 字节）。
- **未取到**：原版登录器走完 `:7008 → :7009` 的更新会话。
- **阻塞原因**：原版登录器缺失；`:7008` 不返回字节；`UpdateServer` 无监听端口。
  另 `docs/protocol/update.md` §6 已明列未与原版联调，以单测 + 回环集成测试替代。
- **观测点**：
  1. 登录器裸 TCP 连 `:7008` 后无需发送请求字节即触发分配（`update.md` §7.1，连接事件
     `0x4a9a90`），核对下发的 `host|advertised_port` 文本。
  2. 资源服 `:7009` 侧按 §5 协议的请求/响应，核对分块与 9 字节块描述符。
  3. 三模式回环：线路分配 / 粘性重分配 / 缓存双模式，与现有单测断言对齐。
- **判定标准**：原版登录器走完 `:7008 → :7009` 链路并成功更新至少一个资源文件；
  服务端日志与 `update::tests` 的断言口径一致。
- **边界**：原版加密 PAK 的内部解密与块索引还原不在净室范围，窗口内只观测
  已解出的普通文件/资源目录路径。

## 4. 后续取证顺序建议

1. **F10.6 / F11.7**：二者共用同一个缺失对象——原版 `GameLogin.exe`（及可运行的登录器目录）。
   拿到后按 §2 / §3 的观测点各做一次即可。
2. **F11.7 端口面**：需一份可用的 `UpdateServer` 配置（监听端口 + `!serverinfo.txt` 线路表）；
   当前 `UpdateServer_x64.exe` 不监听任何端口。
3. **F5.13**：RunGate 上游连接已打通（§1.1，2027-01-02：补齐运行时副本缺失文件后网关正常打开）；
   或提供一个会发 LFM2 登录帧的客户端，再按 §1 录制。

每项取证结束后回填对应协议文档，并按 `FEATURES.md` 的验收口径决定是否勾选；
未取得实机结果的项一律保持未勾选。

## 5. 隔离运行环境的启动步骤（可复现）

如需重新起栈取证，按下列顺序启动（工作目录与 2027-01-01 实测一致）：

| 顺序 | 工作目录 | 命令 | 期望监听 |
|---|---|---|---|
| 1 | `D:\cq\LFM2[20250822]\DBServer` | `./DBServer.exe` | `0.0.0.0:5100`、`0.0.0.0:6000` |
| 2 | `D:\cq\LFM2[20250822]\LoginSrv` | `./LoginSrv.exe` | `0.0.0.0:5500`、`0.0.0.0:5600` |
| 3 | `.sinocode\runtime\Mir200` | `./M2Server.exe` | `127.0.0.1:5000` |
| 4 | `.sinocode\runtime\LoginGate` | `./LoginGate.exe` | `0.0.0.0:7000`（上游 5500 ESTABLISHED） |
| 5 | `.sinocode\runtime\SelGate` | `./SelGate.exe` | `0.0.0.0:7100`（上游 5100 ESTABLISHED） |
| 6 | `.sinocode\runtime\RunGate` | `./RunGate.exe` | `0.0.0.0:7200`、`0.0.0.0:27201`（上游 127.0.0.1:5000 ESTABLISHED，见 §1.1） |

启动 M2Server 副本前必须已具备的四处改动（只改副本；仓库 `Mir200/` 工程根与 `D:\MirServer` 原件不动）：

1. `.sinocode\runtime\Mir200\!Setup.txt` 置 `UseSqliteDB=1`；否则启动报
   `[错误]***64位引擎不支持BDE数据库***`，进程不监听任何端口。
2. 同一文件置 `SqliteDBFile=D:\cq\LFM2[20250822]\.sinocode\runtime\Mud2\DB\GEEM2.db`
   （SQLite 3 库，从 `D:\MirServer\Mud2\DB\GEEM2.db` 复制，290816 字节）。
   键名依据：`docs/protocol/m2.md` 的「实机运行环境与取证记录（2027-01-01）」§2 键名核实
   （`UseSqliteDB`/`SqliteDBFile` UTF-16LE 各 2 次；`SqliteDBName` 0 次）。
3. `.sinocode\runtime\Mir200\Envir\MapInfo.txt` 与 `Envir\Map\` 下 257 个 `*.map`
   （从 `D:\MirServer\Mir200\Envir` 复制）；缺失时启动报 `地图数据加载失败！！！Code: -1`。
4. **补齐其余缺失文件**（2027-01-02 新增，必须）：`python .sinocode/sync_missing.py`
   把 `D:\MirServer\Mir200` 中副本缺失的文件只增不改地补进 `.sinocode\runtime\Mir200`
   （本次补入 1230 个，跳过 `Log`/`ConLog`/`ChrLog`）。缺文件时 M2 虽监听 5000，但
   接受连接后立即关闭、日志从不打印 `游戏网关[...]已打开`；补齐后该行与 `引擎支持人数：30`×4 才出现（§1.1）。

三个网关的副本 `Config.ini` 未作功能修改（LoginGate 7000→5500、SelGate 7100→5100、
RunGate 7200/27201→5000）。RunGate 曾把 `ServerPort` 临时改为 5050 接 tap 抓包
（备份 `.sinocode/runtime/RunGate/Config.ini.tap5050.bak`），已改回 5000 直连——经 tap 转发时
网关每 ≈5 s `已打开…已关闭` 循环（§1.1），直连后稳定。后台启动可用 `.sinocode/keep_stack.py`
（常驻，拉起 DBServer/LoginSrv/M2Server/LoginGate/SelGate）与 `.sinocode/keep_rungate.py`（拉起 RunGate）。
停止服务时直接结束上述进程即可，端口释放用
`netstat -ano | grep -E ':(5000|5100|5500|5600|6000|7000|7100|7200|27201) '` 复核。

## 6. 真实登录器 ↔ openm2 更新栈实机取证（2027-01-01 晚）

在 §0.1/§5 隔离栈之上，用用户提供的配套登录器
`D:\mir\legend of mir\无语西风第五季登录器.exe`（manifest 为 `requireAdministrator`；
同目录 `openm2_rec_invoker.exe` 为其同源 `asInvoker` 副本，用于免提权启动）做实测。

### 6.1 链路与逐帧字节

1. 登录器远程列表第二项「无语西风永远的经典」：`服务器端口=7000`（LoginGate）、
   `微端IP=127.0.0.1`、`微端端口=8002`。点击「开始游戏」后游戏客户端进程连 `127.0.0.1:8002`。
2. 用 `openm2-update-gate` 在 `8003` 监听、`tap 8002 → 8003` 抓包（`.sinocode/tap_8002.log`）：
   连接建立后网关即下发 14 字节文本 `127.0.0.1|7010`（`3132372e302e302e317c37303130`），
   客户端随即连接 `7010`。
3. `tap 7010 → 7011` 指向 `openm2-update-srv .sinocode/runtime/updatesrv_root 0.0.0.0:7011 0
   --lfm2 --password V8M2 --advertise-port 7010`（`cache_ttl_ms=0` Direct，`.sinocode/tap_7010.log`）。
4. 逐帧：

   | 方向 | 帧 | 字节 |
   |---|---|---|
   | C→S | 1000 口令 | `11eeddbb 00000000 e803 0000 00000000 04000000` + `V8M2` |
   | S→C | 5000 应答 | `11eeddbb 00000000 8813 0100 …`（20B，`p2=1`） |
   | C→S | 1002 文件请求 | `11eeddbb 01000000 ea03 0000 ffffffff 0d000000` + `wav\sound.lst` |
   | S→C | 5003 数据块 | `11eeddbb 01000000 8b13 0000 00000000 <len>` + 文件字节（单块，如 19461/26） |
   | S→C | 5002 结束帧 | `11eeddbb 01000000 8a13 0000 00000000 00000000`（20B 空载，`p1` 回显） |

### 6.2 结果与未闭合项

- 网关地址分配、口令握手、文件请求与 5003/5002 应答均与 `docs/protocol/update.md` §5/§7 规格一致；
  客户端 `1000` 口令值就是配置里的 `V8M2`。
- **客户端未把文件写入磁盘**：把资源根换成 19461 字节标记版、26 字节小文件后，
  `D:\mir\legend of mir\wav\sound.lst` 既未被改写也未被创建（客户端原文件已备份并原样恢复，
  mtime 仍为 2025-07-08）；客户端约每 11 秒重连并重发同一 `1002 wav\sound.lst`（累计 46 次，
  全部是该路径）。
- **5002 逐次送达（更正早前「仅 2 帧」的误判）**：5002 帧与 5003 尾段常在同一 TCP 包里
  （日志按行解析只按行首帧头计 cmd，导致漏计）。按完整 20 字节帧 `11eeddbb010000008a13…`
  精确匹配，抓包日志中出现 **46 次**，与 46 次 1002 一一对应；5003 帧头 44 次（前 2 次请求
  时资源根尚无该文件，直接回 5002 空帧）。因此客户端确实收到了「5003 数据 + 5002 结束」，
  不是结束帧缺失。
- **下发的三个版本都未落盘**：5003 长度字段序列为 19432（原版 6 次）→ 19461（标记版 14 次）
  → 26（小文件 15 次），客户端收到后仍按 ~11 秒重试同一 1002，磁盘文件未变。
- **排除缓存容器假设**：实测时段被改写的 `ClientData.dat`（156142B，zlib，解压 615181B）
  解压后是 GBK UI 配置文本（如「攻击模式 [800]」），不含 `sound.lst`/标记串，不是资源缓存。
  同期被写的只有 `Config/..set`、`debug/2027-01/01.txt`、`haom2.ini`。
- **重试方是登录器本体**：游戏客户端调试日志显示其多次 `AppInit: 1..11` 后立刻 `Finalize`
  退出；持续发 1000/1002 的进程是登录器本体（PID 20372）。
- 排除权限原因：同一实测时段客户端在自己的目录写回了 `haom2.ini`（96 字节，仅
  `WindowMode`/`VSync` 等设置项），说明该目录可写，未写 `wav\sound.lst` 是客户端接受了但
  未落盘的逻辑结果，而不是写权限被拒。
- 结论：**F11.7 仍不满足判定标准**（「成功更新至少一个资源文件」），`FEATURES.md:180` 维持 `- [ ]`；
  已取到的字节级证据与未闭合项如上，后续需定位客户端接受 5003/5002 的写入条件。
- 服务端侧复核（静态反汇编，`.sinocode/updatesrv/clean_exec.txt`）：1002 请求处理按记录 `+0x4` 字节
  （= 帧 `p2` 低字节，`0x72416a` 写入）做子命令分派（`0x722104`）：`p2∈{0,1,2}` → 对象 `0x846b28`
  （vmt `0x7cab58`）+0x10 = `0x7cad70`（整文件直发）；`p2=3` → `0x846b88`+0x10=`0x7cc590`
  （→worker `0x7cbce0`）；`p2=4` → 对象 `0x846b50`（vmt `0x7cccd0`）+0x10=`0x7cdb60`
  （→worker `0x7cd2d0`，分块流式）；`p2=5` → `0x846b88`+0x18=`0x7cc700`（→worker `0x7cc160`）；
  `p2=6` → `0x846b50`+0x18=`0x7cdcd0`（→worker `0x7cd750`，4 字节计数帧）。
  `p2∈{0,1,2}` 的类别串为 UTF-16LE 字面量 `0x7233e0`「声音」/`0x7233f4`「地图」/`0x723408`「其他」，
  日志模板 `0x72341c`；`p2=3` 日志串 `0x723514`「请求黑名单文件」、`p2=5` 日志串 `0x723550`「请求图片」。
  查表失败（`0x6fccd0`<0）与起始块索引 `<0` 都直接回 5002 空帧。**请求 `p3` → 起始块索引已闭合**：
  记录 `+0x8`（= 帧 p3）→ 调用点 `0x72290c` 的 `[rsp+0x20]` → `0x7cdb60` 第 5 参 `[rbp+0xa0]`
  → `0x7cdc39 r9d` → worker `0x7cd2f4 [rbp+0xb8]`；客户端发的 `p3=0xffffffff` 落在 `<0` 分支，原版
  只回 5002。实机抓包中客户端 1002 的 `p2=0`，走 `0x7cad70`：流长取 `vmt[0]` → `len=size-9`，读 9 字节头
  到 `[rbp+0x47]`，`p3=[rbp+0x4b]`（头部字节 4..7）、`cmd` 由字节 8（`[rbp+0x4f]`，`0→5003`/`≠0→5004`）
  决定，一次发完整文件（非分块）。详见 `docs/protocol/update.md` §5.2/§5.3。
- **自建伪更新服对照实验（F11.7）**：隔离栈上以自写伪更新服（`.sinocode/fake_upsrv.py`，实现
  `0xbbddee11` 帧 + 网关探活应答 `0xad62c1c3`/`cmd=500` 下发 `advertise_port=7010`）逐项变体测试，
  客户端全程不落盘，`D:\mir\legend of mir\wav\sound.lst` 始终为 19432B（mtime 2025-07-08）：
  - `--check-client` 握手（详见下条）：伪更新服 5001 挑战 `0x12345678/0x0f0f0f0f` 同样收到摘要正确的
    1001 回传，仍不落盘——校验不是写盘前置条件。
  - `5003` 的 `p3` 变体：回显请求 `p3=0xffffffff`、写 0（偏移）——两种都不落盘（排除 p3 语义假设）。
  - 分块：`5003` 只回 4096B 首块 + `5002` 后，客户端只发过 1 次 `1002` 便不再继续请求。
  - 时序变体 `seq`：一次 `1002` 只回一帧（第 1 次回 `5003` 整文件 19461B，第 2 次回 `5002`）——
    客户端确实会按「一次一帧」再发第二次 `1002`，但仍不落盘。
  - 时序变体 `seqclose`：`5002` 后立即 `shutdown` 关连接——客户端只是重连重来（重新 `1000`/`1002`），仍不落盘。
  - 结论：在服务端所有可达变体下客户端都不写 `wav\sound.lst`，F11.7 缺的写入条件在客户端侧，
    无客户端反汇编材料时无法继续收敛，`FEATURES.md:180` 继续维持 `- [ ]`。
- **`--check-client`（5001/1001 校验握手）实测（2027-01-01 22:40，仍不落盘）**：在
  `openm2-update-srv … 0 --lfm2 --password V8M2 --advertise-port 7010 --check-client` 下，
  客户端对 5001 挑战回了 1001 帧，回传的 `(p1,p3)` 与净室 `expected_check_reply` 公式
  **逐字节一致**：服务端 5001 `p1=0x4fced9ad`、`p3=0x4627e5eb` → 客户端 1001
  `p1=0x8696f6c1`、`p3=0x06458f13`，计算值完全相同（`.sinocode/tap_7010_cc.log`）。
  之后客户端照旧发 `1002 wav\sound.lst`（`p3=0xffffffff`），收到 5003(19461 字节)+5002 后
  仍不落盘、不回 1003（全日志 `eb03` 0 次）、1 秒内反复重连重发。**校验握手不是写盘的前置条件。**
- **原版 worker `0x7cd2d0` 块容器构造（本轮新增逐字证据）**：资源在服务端以 9 字节块描述符
  容器存放——`[rbp+0x6b]` 1B flag、`[rbp+0x6c]` 4B len、`[rbp+0x70]` 4B param。
  `0x7cd434`：`[obj+0x10]` 块表按索引 `[rbp+0xb8]` 经 `0x4fe040` 取块偏移
  （块偏移 ≥ 流长 `0x7cd464` → 5002）；`0x7cd46d..0x7cd4a4` Seek 后读 9 字节描述符
  （vtable[0x18]，读不满 9 → 5002）；`[rbp+0x6c]`≤0 → 5002；`0x7cd4f8..0x7cd513` 读 len
  字节数据；`0x7cd527..0x7cd587` 组帧：`p1=[rbp+0xb0]` 回显、`flag!=0 → 0x138c(5004)`
  `否则 0x138b(5003)`、`p2=0`、`len=[rbp+0x6c]`、`p3=[rbp+0x70]`（块描述符 param，非递增序号）。
  发送后 `[rbp+0x46]=1` 跳 `0x7cd69b` 发 5002 并返回，**一次 1002 只回一个 5003 块 + 5002**，
  下一块要客户端再发 1002。**净室实现已对齐 `0x7cad70`（`p2∈{0,1,2}` 整文件直发）**：
  资源文件视为「9 字节头 + 负载」，剥 9 字节头、`p3`=头部字节 4..7、`cmd` 由字节 8 决定
  （`0→5003`/`≠0→5004`）、一次发完整文件后发 `5002`；`p2≥3`（块容器/图片/计数分支，
  依赖上游 PAK 块表）才退化为按 `chunk_size` 分块（见 `docs/protocol/update.md` §5.3）。
