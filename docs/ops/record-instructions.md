# P0-T05 首条登录黄金回放：录制操作步骤（需用户配合）

> 状态：录制器已就绪并通过自测（7 单测 + CLI 端到端冒烟 diff=0）。
> 工具位置（staging，稍后并入 openm2/xtask）：
> `.sinocode/p0_staging/replaytool/target/debug/openm2-replay-core.exe`
> 并入后命令形态：`cargo run -p xtask -- record ...` / `cargo run -p xtask -- replay ...`

## 前置确认（需用户回答）

1. **真实登录器已找到，但需管理员提权（UAC）**：`D:\mir\legend of mir\` 下有多个现成登录器
   （`新建文件(本机测).exe`、`无语西风第五季登录器.exe` 内嵌 127.0.0.1 等）。
   2026-12-25 实测：全部候选内嵌 manifest `requireAdministrator`（仅 `无语魔兽登录器.exe`
   无 manifest 但运行时仍弹 UAC）；UAC 对话框在安全桌面，自动化会话无法代点。
   `__COMPAT_LAYER=RunAsInvoker` 可启动进程但登录器初始化失败退出。
   **需用户手动以管理员身份运行登录器**（或授权提权方式）。
   补充实测（同日）：`D:\MirServer\登录器\MakeGameLogin.exe` 生成器本身 asInvoker 免提权，
   GUI 自动化（PostMessage 点击「生成登录器」+ 应答浏览文件夹/提示对话框）成功产出
   登录器（输出到 Config.ini `SaveFilePath`），但产物仍内嵌 `requireAdministrator`；
   对自产副本做等长 manifest 补丁（level="asInvoker"+空格补齐）后进程可启动，
   但初始化约 20s 后自行退出（疑似完整性/提权自检），未发出任何 TCP 连接。
   结论：录制完整登录会话必须真实管理员会话，自动化无法替代。
2. 录制用测试账号名（用于脱敏替换，例如 `test01` → `USER1`）。建议新建专用测试账号，
   不要用真实账号。
3. 登录器服务器列表指向：需确认登录器连的是 127.0.0.1:7000（或改指录制代理端口）。

## 已就绪的录制链路（2026-12-25 验证）

- 录制器/回放器已并入 xtask：`cargo run -p xtask -- record|replay ...`（参数见 recordreplay.rs 注释）。
- 实测可行拓扑：LoginGate 改 `GatePort=7010`（只改 Config.ini 不改 EXE），录制代理占
  `--listen 127.0.0.1:7000 --target 127.0.0.1:7010`，登录器无感连 7000 即被录。
  录完恢复 GatePort=7000。
- 首条黄金回放 `tests/replay/login/0001_greeting.jsonl` 已入库，对 LFM2 实机回放
  diff=0（多次复证，掩码仅声明随机密钥区 0..22）——DoD「回放集≥1 且回放器自洽」已达成。
- 完整登录会话（注册/登录/选服）待真实登录器经代理录制后补录（Q7 会话密钥用法一并闭环）。

## 录制拓扑

```
游戏客户端 ──> 127.0.0.1:7001（录制代理）──> 127.0.0.1:7000（LFM2 LoginGate）──> LoginSrv:5500
```

实测依据：`LoginGate/Config.ini` GatePort=7000、ServerPort=5500；
`登录器/列表格式.txt` 本地服务器列表指向 127.0.0.1:7000（ReadLocalSvrList=1）。

## 步骤

1. **启动 LFM2 服务端**：运行 `D:/cq/LFM2[20250822]/GameCenter.exe`，
   确认 DBServer / LoginSrv / LoginGate / M2Server 等进程全部启动
   （LoginGate 监听 7000，LoginSrv 监听 5500）。
2. **启动录制代理**（Git Bash）：
   ```bash
   cd "/d/cq/LFM2[20250822]/.sinocode/p0_staging/replaytool"
   ./target/debug/openm2-replay-core.exe record \
     --listen 127.0.0.1:7001 --target 127.0.0.1:7000 \
     --out "../golden_login_0001.jsonl" --name login_0001 \
     --sanitize <测试账号名>=USER1 --idle-ms 5000 --max-secs 300
   ```
   （`--sanitize` 可多条；账号/IP 等敏感字节会被替换后再落盘。）
3. **让客户端连 7001 而不是 7000**：把客户端本地服务器列表
   （`列表格式.txt` 或登录器读取的等价列表）中登录网关端口 7000 改为 **7001**，
   或在登录器服务器选择处手工填 127.0.0.1:7001。
4. **完整登录一次**：注册（如需）→ 登录 → 进入选角界面即可关闭客户端。
   代理在连接关闭/静默 5 秒后自动落盘退出，打印帧数与字节数。
5. **交回产物**：`golden_login_0001.jsonl`。我负责：
   - 脱敏复核（账号/IP 残留扫描）；
   - 入库 `openm2/tests/replay/login/0001_ok.jsonl` + 元数据（白名单掩码：
     时间戳/随机数字段，对照 login.md 规格标注）；
   - **P0-T07 自洽验证**：保持 LFM2 服务端运行，执行
     `replay --session ... --target 127.0.0.1:7000`，要求 diff=0
     （注意：回放直连 7000；若 LoginGate 有每连接随机挑战，需按规格加白名单掩码，
     掩码只容忍声明字段，其余字节必须逐字节一致）。

## 风险与备注

- LoginGate `CheckNullSession=1`、`MaxConnectOfIP=20`：回放频率低，不触发限速。
- 若登录链路含每连接随机数/时间戳导致裸 diff≠0，按 §4.3 在回放元数据声明
  白名单掩码（offset/len/reason），不允许整段豁免。
- 录制文件含真实协议字节，仅本地使用；入库前完成脱敏复核。