# P0-T05 首条登录黄金回放：录制操作步骤（需用户配合）

> 状态：录制器已就绪并通过自测（7 单测 + CLI 端到端冒烟 diff=0）。
> 工具位置（staging，稍后并入 openm2/xtask）：
> `.sinocode/p0_staging/replaytool/target/debug/openm2-replay-core.exe`
> 并入后命令形态：`cargo run -p xtask -- record ...` / `cargo run -p xtask -- replay ...`

## 前置确认（需用户回答）

1. **真实游戏客户端在哪？** 项目树内只找到 `登录器/MakeGameLogin.exe`（登录器生成器），
   未找到 `GameLogin.exe` / `Client.dat` 实体。请告知客户端目录，或确认需要用
   MakeGameLogin 三步向导生成一个登录器。
2. 录制用测试账号名（用于脱敏替换，例如 `test01` → `USER1`）。建议新建专用测试账号，
   不要用真实账号。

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