# OpenM2 安全基线与密钥管理（BK-03）

本文是生产部署的安全基线清单与密钥管理规范；审计结论见
[security-audit.md](security-audit.md)（P7-T04）。

## 1. 依赖审计（CI 周期化）

- `scripts/audit.sh`：运行 `cargo audit`，读取 `.cargo/audit.toml` 的已知中危
  忽略清单（仅登记已评估、上游未修复项：RUSTSEC-2026-0459 / RUSTSEC-2023-0071）。
- CI `security-audit` job：PR/push 与每日 schedule（03:00 UTC）均运行；
  高危/严重或未登记漏洞即失败。
- 忽略清单维护纪律：新增忽略必须附评估结论（影响面 + 上游跟踪链接），
  上游修复后移除对应条目并升级依赖。

```bash
bash scripts/audit.sh          # 本地审计（需 cargo install cargo-audit --locked）
```

## 2. 网络与监听基线

| 面 | 基线 |
|---|---|
| 管理 API（HTTP + legacy） | 默认仅回环监听；对外暴露必须配置 `--token`（程序强制拒绝无 token 的非回环监听） |
| token 比较 | Bearer 与 legacy AUTH 均常量时间比较（`subtle::ConstantTimeEq`） |
| 网关端口（7000/7100/7200…） | 面向公网；仅暴露拓扑声明端口，其余（DB 7105、M2 7104、SelGate 后端 7101 等）用防火墙限定内网 |
| 内网隔离建议 | 服务端进程间端口（login_server 5500、log 10000、db、m2、sel_server）仅绑定/放行内网网段；管理 API 经跳板机或 VPN 访问，不直接暴露公网 |
| mTLS（可选增强） | 跨机房部署时建议在反向代理层（如 nginx/Caddy）终结 mTLS 后再转发到回环管理 API；OpenM2 进程自身不做 TLS 终结 |

## 3. 密钥管理规范

1. **不入库**：token、签名密钥、数据库口令一律不写入仓库（含示例配置与测试夹具中的真实值）。
2. **来源优先级**：环境变量 > 权限受限的 secret 文件（`chmod 600`，属主为服务账号）> 交互输入。
3. **发布包签名密钥**（BK-07）：`release-pack --sign-key` / `release-verify --sign-key`
   的 key 建议取自环境变量（如 `--sign-key "$OPENM2_SIGN_KEY"`）；密钥文件放
   `/etc/openm2/`（root 属主 600），不进开区包。
4. **管理 token 注入**：systemd 用 `EnvironmentFile=/etc/openm2/admin.env`（600）
   提供 `OPENM2_ADMIN_TOKEN`，单元 ExecStart 引用之；避免 token 出现在
   `ps` 可见的命令行参数中（当前 CLI 为 `--token`，生产建议经 wrapper 从
   环境读取后传入，或仅回环 + 代理鉴权）。
5. **轮换**：token/签名密钥按季度轮换；轮换后旧开区包用旧 key 校验，新包用新 key，
   `manifest.sig` 与包一一对应，不跨版本复用。
6. **净室边界**：不内置 LFM2 出厂口令/壳密钥（ADR-0001）；示例配置中的口令字段
   均为占位符，部署时必须替换。

## 4. 部署检查清单

- [ ] 发布前 `cargo run -p xtask -- release-gate --ref <发布提交SHA>` 通过（或经 `bash scripts/release.sh` 发布），确认 GitHub Actions `CI` 三平台与 `security-audit` 全绿
- [ ] `bash scripts/audit.sh` 通过（或忽略项均有评估记录）
- [ ] 管理 API 绑定回环或已配置强 token（≥32 随机字符）
- [ ] 内网端口防火墙规则生效（仅公网客户端端口对外）
- [ ] secret 文件权限 600、属主正确、不在仓库/开区包内
- [ ] `release-verify <dir> --sign-key …` 校验通过后再执行 `install.sh`/`upgrade.sh`
- [ ] systemd 单元保留 `NoNewPrivileges=true`、`ProtectSystem=strict`
