# 登录黄金回放集（P0-T05/T07）

## 会话清单

| 文件 | 内容 | 掩码声明 | 验证结果 |
|---|---|---|---|
| `login/0001_greeting.jsonl` | LFM2 LoginSrv on-connect greeting（27 字符 6-bit 文本，s2c-only） | `{offset:0,len:22}` 每连接随机会话密钥（16B key + wave 选择子，login.md §3.4） | 2026-12-25 对 LFM2 实机回放 diff=0（masked_bytes=22，其余 5 字节逐字节一致） |
| `login/0002_login_gate_proto.jsonl` | LoginSrv:5500 网关协议会话：%O 建链→版本 2000(recog=20100705) 回 502→2006 口令槽校验回 2012→2009 身份证校验回 2014 | `{offset:6,len:22}` 建链 greeting 随机密钥区（其余 S→C 逐字节确定） | 2026-12-27 `xtask replay` 连续 3 次 diff=0（masked_bytes=22，ok=true） |
| `login/0003_register_login_select.jsonl` | LoginSrv:5500 完整「注册新账号→登录→选服认证」：2002 注册回 504→2001 登录回 531+529(OpenM2Test/0/)+8889→2008 选服认证回 529（10 帧，S→C 538B） | `{offset:6,len:22}` greeting 随机密钥区（其余 516B S→C 逐字节确定） | 2026-12-27 `xtask replay` 连续 4 次 diff=0（masked_bytes=22，ok=true） |
| `sel/0001_selgate_querychr.jsonl` | SelGate:7100 选角探针：`%O` 建链→`ident=100` (`CM_QUERYCHR`) 回 `527(w_b=1)`→`%X`（4 帧，S→C 24B） | 无（逐字节确定） | 2026-12-27 `xtask replay` 连续 6 次 diff=0（masked_bytes=0，ok=true） |
| `run/handshake_ok.jsonl` | 合成 RunGate↔M2 `w_a=12/16` 口令接受与配置同步握手向量（由 `proto/tests/replay_handshake.rs` 直接喂给兼容状态机，非 `xtask replay` 网络目标） | 无（合成固定口令槽 24B） | 2026-12-27 状态机回放测试 |
| `run/handshake_mismatch.jsonl` | 合成 RunGate↔M2 版本不配套握手向量（回 `w_a=15` 通知帧） | 无 | 2026-12-27 状态机回放测试 |
| `run/session_business.jsonl` | 合成 RunGate↔M2 `w_a=12/16/5/7` 认证、配置同步、上下行业务帧与双向心跳向量（`proto/tests/replay_session_business.rs`） | 无 | 2026-12-28 编译通过（`--no-run`），测试窗口统一执行 |

## 录制环境（可复现）

1. 启动链路（项目内原始 EXE，仅运行不修改）：`LoginSrv/LoginSrv.exe` → `LoginGate/LoginGate.exe`。
   - LoginSrv 需要 `DB/ApexID.DB`（首启自建）与列表文件 `!serveraddr.txt`（网关 IP 白名单）、
     `!addrtable.txt`、`!UserLimit.txt`，且 `Logsrv.ini` `ServerName` 非空；缺失时网关被
     「非法地址连接」拒绝（login.md §3.5）。测试列表文件按 D:\MirServer 成熟版格式自建 ASCII 内容。
   - DBServer 非登录链路必需（账号库为 LoginSrv 内嵌 SQLite）。
2. 录制（Windows 路径须用 `D:/...` 风格，MSYS `/d/...` 会被 Windows exe 误解析）：

```bash
cargo build -p xtask
./target/debug/xtask.exe record --listen 127.0.0.1:7001 --target 127.0.0.1:7000 \
  --out "D:/.../tests/replay/login/0001_greeting.jsonl" --name login_greeting_0001 \
  --mask "0:22:per-connection-random-session-key(LoginSrv FUN_00561dc4, 16B key+wave, login.md)" \
  --idle-ms 4000 --max-secs 30 &
python tests/replay/tools/probe_greet.py 7001   # 只收 greeting 不发送
```

3. 回放自洽验证：

```bash
./target/debug/xtask.exe replay --session tests/replay/login/0001_greeting.jsonl \
  --target 127.0.0.1:7000 --quiet-ms 1500 --timeout-secs 20
# 期望：replay diff: ok=true ... masked_bytes=22
```

## 探针工具（tests/replay/tools/）

- `probe_greet.py`：连接后只收 on-connect greeting（最简黄金回放录制用）。
- `probe_nondet.py`：非确定性刻画（无发送 greeting / 整体 6-bit 解码 / 版本字段扫描）。
- `probe_full.py`：完整交换探针（greeting → 2000 版本校验 → 2001）。

## 已知限制 / 后续会话

- 掩码纪律：仅容忍 meta.whitelist 声明的 `{offset,len,reason}` 区域；禁止无理由掩码。
## 0002 复现说明（直连 LoginSrv 网关协议，绕过客户端侧混淆过滤）

```bash
./target/debug/xtask.exe replay --session tests/replay/login/0002_login_gate_proto.jsonl   --target 127.0.0.1:5500 --speed 2.0 --quiet-ms 1200
```

样本由直连 `127.0.0.1:5500` 的 `%O/%A/%X` 协议探针录制（LoginGate 7000 侧仅稳定转发无正文 25B 帧）。
回放时 LoginSrv 须在运行且 127.0.0.1 在 `!serveraddr.txt` 内。掩码 offset 相对拼接后的 S→C 流。

OpenM2 自带 `openm2-login` 二进制复现（已实测 `xtask replay` `ok=true`、`diff=0`）：

```bash
# 0002（带建链 2008(w_b=257) 通知，120B S→C；INI 配置 [Server] ServerName=OpenM2Test、EnableMakingID=1）
./target/debug/openm2-login.exe serve --db sqlite:///tmp/login-replay.db --ini Lsrv.ini --port 5500 --ids-port 0 --open-notice
# 0003（默认不发建链 2008 通知，538B S→C；同一干净 DB 依次各跑一次）
./target/debug/openm2-login.exe serve --db sqlite:///tmp/login-replay.db --ini Lsrv.ini --port 5500 --ids-port 0
```

## 0003 复现说明（2002 注册→2001 登录→2008 选服认证）

```bash
./target/debug/xtask.exe replay --session tests/replay/login/0003_register_login_select.jsonl \
  --target 127.0.0.1:5500 --speed 1.0 --quiet-ms 1500 --preflight
```

- 录制时序：建连 400ms 后等待满 >3000ms（避开注册限流）发 2002，随后每步间隔约 600ms。
- 测试账号固定为 `u770301` / `test1234`（本地虚构测试凭据，非真实用户数据）。
- **自动前置清理（`--preflight`）**：会话 meta 的 `preflight` 字段声明两步——先用 3 个独立连接
  以 `2001` 冲突登录顶掉 LoginSrv 内存在线标记（否则重放回 `503(recog=-3)`，长度由 538B 变 471B），
  再调用 `tests/replay/tools/preflight_sql_delete.py`（标准库 sqlite3，仅允许删除
  `LoginSrv/DB/ApexID.DB` 的 `Account='u770301'` 行）。**顺序不可倒置**：先删 DB 行会导致
  顶会话的 `2001` 找不到账号、无法清除在线标记。
- 满足该前置后已连续 6 次验证 `ok=true, expected_len=538, actual_len=538, masked_bytes=22`。
- 注册正文布局、2001/2009 语义更正详见 `docs/protocol/login.md` §4 分发表与 §7 Q2/Q4。

## 0001 sel 复现说明（SelGate:7100 选角消息族）

```bash
./target/debug/xtask.exe replay --session tests/replay/sel/0001_selgate_querychr.jsonl \
  --target 127.0.0.1:7100 --quiet-ms 1200
```

- SelGate 无 on-connect greeting；`%O<cid>/127.0.0.1/127.0.0.1$` 建链后发
  `%A<cid>/#1<22字符MSB头>!$`，`ident=100` 回 24B `#<22字符头>!`（`ident=527, w_b=1`）。
- 同连接发过 100 后 103 不再回包，故 103 (`CM_SELCHR`→`528, w_b=0`) 的黄金帧
  固化在 `crates/proto/src/sel.rs` 单测与 `crates/proto/tests/replay_sel.rs`。
- 证据与语义映射见 `docs/protocol/selgate.md` §6。
- OpenM2 实测（2026-12-28）：该样本录制在**网关→后端信封层**（`%O/%A/%X`），直连 `openm2-m2 --sel-backend` 返回后端交付格式 `%<cid>/#…!$`（31B），不直接走 `xtask replay`。
  真实客户端视角两跳链路 `客户端裸帧 → openm2-gate --mode sel → openm2-m2 --sel-backend` 实测返回 24B `#<<<<<<<<<<<K<\<<<L<<<<!`，与该样本期望的 S→C 逐字节一致。
