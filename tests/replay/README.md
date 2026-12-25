# 登录黄金回放集（P0-T05/T07）

## 会话清单

| 文件 | 内容 | 掩码声明 | 验证结果 |
|---|---|---|---|
| `login/0001_greeting.jsonl` | LFM2 LoginSrv on-connect greeting（27 字符 6-bit 文本，s2c-only） | `{offset:0,len:22}` 每连接随机会话密钥（16B key + wave 选择子，login.md §3.4） | 2026-12-25 对 LFM2 实机回放 diff=0（masked_bytes=22，其余 5 字节逐字节一致） |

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

- 0001 为 s2c-only greeting 会话；完整登录会话（注册/登录/选服）被 Q7 阻塞：
  明文 `#…!` 帧在 greeting 后被服务端重置，疑似须以会话密钥编码（login.md §7 Q7，
  D-PROTO 关注项）。解决后补 `0002_register.jsonl`、`0003_login.jsonl`。
- 掩码纪律：仅容忍 meta.whitelist 声明的 `{offset,len,reason}` 区域；禁止无理由掩码。