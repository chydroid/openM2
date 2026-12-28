# OpenM2 部署指南（P7-T06）

## 0. 发布前 GitHub Actions 全绿门禁（强制机制）

发布物必须来自 **GitHub Actions 已验证全绿的提交**。标准发布入口为
`scripts/release.sh`（或 `xtask release-gate`），严禁在 CI 红灯或尚未完成时发布：

- **必检项**：目标提交在 `CI` workflow 下存在已完成的 `push`/`workflow_dispatch`
  run 且 `conclusion=success`，且 `ubuntu-latest`、`macos-latest`、`windows-latest`、
  `security-audit` 四个 job 全部 `success`（`nightly-fuzz` 等 schedule 专属 job 允许 `skipped`，
  但任何 job 出现 `failure`/`cancelled`/`timed_out` 均判失败）。`schedule` 触发的 run 不算发布依据；
  被 concurrency 取消的旧 run 不掩盖后续未完成的 run。
- **标准一键发布**（自动执行：CI 门禁 `--wait` 轮询 → 打包 → `release-verify` 校验）：

```bash
bash scripts/release.sh --ref HEAD --sign-key "$OPENM2_SIGN_KEY"            # 在线检查 GitHub Actions
bash scripts/release.sh --ref HEAD --local-check --sign-key "$OPENM2_SIGN_KEY"  # 附加本地 fmt/clippy/test 门禁
```

- **单独校验门禁**：

```bash
# 在线检查指定提交（刚推送可加 --wait 轮询等待 CI 完成）
cargo run -p xtask -- release-gate --ref HEAD --wait

# 本地打包但强制要求当前 HEAD 已 CI 全绿（CI workflow 内部打包不传此 flag，避免自锁）
cargo run -p xtask -- release-pack --require-ci --sign-key "$OPENM2_SIGN_KEY"

# 离线复核（--from-json 读取 {runs, jobs} 快照，SHA 可精确校验）
cargo run -p xtask -- release-gate --ref <40位SHA> --from-json gate-snapshot.json
```

`release-gate` 通过系统 `curl` 调用 GitHub REST API，不新增 Rust HTTP 依赖；token 依次读取
`GITHUB_TOKEN`、`GH_TOKEN`，未设置时自动回退到 `git credential fill` 中的本机 GitHub 凭据，
避免长轮询耗尽匿名限额。`--repo` 默认从 `origin` 远程地址推断。

**GitHub 侧自动发布闭环（推送 tag）**：`.github/workflows/ci.yml` 支持推送 `v*` tag 触发，
`build-test` 三平台矩阵额外上传开区包/客户端包产物；`release-publish` job 依赖
`needs: [build-test, security-audit]`（任一平台或安全审计失败/取消均不会执行），运行时再次核对
`ubuntu-latest`/`macos-latest`/`windows-latest`/`security-audit` 均为 `success` 后才打包并创建
GitHub Release 上传附件。

## 1. 示例开区包生成

```bash
cargo run -p xtask -- release-pack
# 多区批量开区（BK-07）：N=1..=9，区 i 端口在单区基准上偏移 i*1000
cargo run -p xtask -- release-pack --zones 3
```

产物位于 `dist/openm2-server-<os>/`（确定性 `manifest.json`，无时间戳）：

| 路径 | 内容 |
|---|---|
| `bin/` | release 服务端二进制（`cargo build --release --bins`） |
| `config/topology.json` | 单区示例拓扑，与 `center::Topology` 契约一致 |
| `config/center.json` | 受管服务清单，与 `Topology::service_specs(None)` 端口一致 |
| `deploy/openm2-center.service` | Linux systemd 单元 |
| `deploy/install.sh` | Linux 一键部署脚本 |
| `deploy/start.sh` / `stop.sh` | POSIX 启停脚本 |
| `deploy/upgrade.sh` / `rollback.sh` | 跨版本升级（自动备份）/ 回滚脚本（BK-07） |
| `README.txt` / `manifest.json` | 说明与文件清单 |

示例端口拓扑（单区 `z0`）：共享 LoginGate 7000 / LoginSrv 5500 / Log 10000；
区 `z0` SelGate 客户端 7100、SelGate 后端 7101、RunGate 客户端 7200/7201、
M2 游戏口 7104、DB 7105。修改端口时须同时更新 `topology.json` 与 `center.json`
（两者端口一致性由 `xtask` 单测锁定）。

多区批量开区（`--zones N`，N=1..=9 对应 LFM2 DBPort0..8）：区 `z{i}` 端口为
单区基准 + `i*1000`（如 `z1` SelGate 8100/8101、RunGate 8200/8201、M2 8104、DB 8105），
`topology.json` 与 `center.json` 同步生成，端口全局唯一由 `xtask` 单测锁定。

### 1.1 与 LFM2 后端协议对接（可选实验模式，未实机验收）

OpenM2 的 Gate/M2 提供显式 `--lfm2` / `--lfm2-backend` 兼容桥接，用于 RunGate↔M2
`0xaa55aa55` 外层协议（`w_a=12` 口令、`w_a=5` 业务帧，见 `docs/protocol/m2.md` §5）。
**默认关闭**，不影响 OpenM2 自有拓扑；`--gate-password` 由部署者显式提供（无出厂口令）。

```bash
# OpenM2 Gate ↔ OpenM2 M2（w_a=12 口令为 OpenM2 自有扩展，两端口令一致）
bin/openm2-m2 --lfm2-backend 127.0.0.1:5000 --gate-password '<部署口令>'
bin/openm2-gate --lfm2 --listen 127.0.0.1:7200 --upstream 127.0.0.1:5000 \
  --gate-password '<部署口令>'

# 混合部署：OpenM2 Gate 桥 → 原版 LFM2 M2（不传 --gate-password；自动发 w_a=15 版本上报、w_a=16 配置请求、w_a=4 保活）
bin/openm2-gate --lfm2 --listen 127.0.0.1:7200 --upstream 127.0.0.1:5000

# 混合部署：原版 LFM2 RunGate → OpenM2 M2 后端（M2 不传 --gate-password，否则原版 RunGate 不发 w_a=12 会被拒）
bin/openm2-m2 --lfm2-backend 127.0.0.1:5000 --min-gate-version 20250624
```

> SelGate（角色网关，默认上游 `:5100`）使用 `%O/%A/%X` 网关文本封装，不走上述 `0xaa55aa55` 二进制桥：

```bash
# OpenM2 作为后端承接原版 SelGate（监听 :5100，协议证据见 docs/protocol/selgate.md §8）
bin/openm2-m2 --sel-backend 0.0.0.0:5100
# OpenM2 SelGate 转发到上游角色后端（--mode sel 始终走 %…$ ForwardGate，--lfm2 不会切换为 RunGate 桥）
bin/openm2-gate --mode sel --lfm2 --listen 0.0.0.0:7100 --upstream 127.0.0.1:5100
```

> 边界：M2 兼容监听当前做拆包、口令/版本裁决、原生控制面（`w_a=15` 版本上报、`w_a=16` 配置请求、
> `w_a=4` 保活回 `w_a=3`）与按 `session_handle` 回写路由（`BackendHub`），具体 `CM_/SM_` `ident` 业务语义
> 尚未实机互证，不应直接挂生产流量。`w_a=12` 口令是 OpenM2 自有扩展（原版 M2 收包树忽略 `w_a=12`，
> 原版 RunGate 也不发送它）：配置了非空 `--gate-password` 时 M2 要求 `w_a=12` 口令帧否则断开；
> 与原版对端混部时两端均不要配置 `--gate-password`。心跳方向遵循原版：RunGate 侧收到 `w_a=7` 回 `w_a=7`，
> M2 侧收到 `w_a=7` 不回包（防乒乓），保活由 RunGate 侧周期 `w_a=4`（M2 回 `w_a=3`）承担。

## 2. Linux systemd 一键部署

```bash
# 以 root 执行：创建 openm2 系统用户，安装到 /opt/openm2，注册并启动服务
bash deploy/install.sh
systemctl status openm2-center
```

可用环境变量覆盖安装位置：`OPENM2_DEST`（默认 `/opt/openm2`）、
`OPENM2_UNIT_DIR`（默认 `/etc/systemd/system`）。

systemd 单元使用 `User=openm2`、`WorkingDirectory=/opt/openm2`、
`NoNewPrivileges=true`、`ProtectSystem=strict`，可写路径限定
`/opt/openm2/data` 与 `/opt/openm2/logs`。

手动启停（非 systemd 环境）：

```bash
bash deploy/start.sh
bash deploy/stop.sh
```

## 3. Windows / macOS

```bash
bin/openm2-center --config config/center.json --topology config/topology.json
```

`--topology` 在启动前执行静态拓扑自检（索引/名字唯一、端口全局唯一、非零）
与端口占用探测；违规即拒绝启动（F1.5/F1.6）。Ctrl-C 停止全部受管子进程。

部署预检（BK-02）：加 `--check` 只做配置解析 + 拓扑自检 + 端口探测，
通过后打印 `check OK` 并退出 0，不拉活任何服务：

```bash
bin/openm2-center --config config/center.json --topology config/topology.json --check
```

CI 三 OS 矩阵在 release-pack 后对打包产物执行该预检（Server runtime smoke）。

## 4. 安全与净室边界

- 示例包为纯开源配置与脚本：不含 LFM2 二进制、壳密钥、WZL/PAK 版权素材或原版脚本。
- 管理 API 默认仅回环监听；对外暴露必须配置 `--token`（见 `docs/ops/security-audit.md`）。
- 客户端三平台打包见 `cargo run -p xtask -- bundle`（C-T14 / F13.20）。

## 5. 发布包签名校验（BK-07）

打包时可附带 HMAC-SHA256 签名，部署前校验完整性：

```bash
# 打包并签名（key 为共享密钥文件内容或直接传入字符串）
cargo run -p xtask -- release-pack --sign-key <key>
# 校验：逐文件 SHA256 checksums + manifest.sig 签名
cargo run -p xtask -- release-verify dist/openm2-server-<os> --sign-key <key>
```

`manifest.json` 内含每个文件的 SHA256 `checksums`；任何文件被篡改（或签名不匹配）
`release-verify` 返回非零。省略 `--sign-key` 时仅校验文件 SHA256。密钥应通过
环境变量/密钥文件提供，不要写入仓库。

## 6. 跨版本升级与回滚（BK-07）

```bash
# 在解包后的新版本目录内（自动备份旧版到 $DEST/backup/<时间戳>）
bash deploy/upgrade.sh
# 回滚到最近一次备份（或指定时间戳）
bash deploy/rollback.sh
bash deploy/rollback.sh 20261227_120000
```

`upgrade.sh` 流程：校验新包配置 → 备份旧版 `bin/config/manifest.json` →
停止并安装新二进制（保留既有 `config/*.json`，缺失才带入默认）→ 重启；
若 systemd 启动后 1s 内非 active 则自动恢复备份并重试启动。备份目录由
`OPENM2_BACKUP_DIR` 覆盖（默认 `$DEST/backup`），`LATEST` 记录最近一次时间戳。

## 7. 客户端连接

客户端二进制由 `bundle` 独立分发（`dist/openm2-client-<os>/`）；
服务端示例包启动后按 `config/topology.json` 的端口接入。实机客户端联调
仍受外部窗口限制，以三 OS headless 冒烟 + 回环测试替代（P5-T11）。
