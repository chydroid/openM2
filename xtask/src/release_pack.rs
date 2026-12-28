//! release-pack：服务端示例开区包（P7-T06，F12 发布工程）。
//!
//! 用法：cargo run -p xtask -- release-pack [--out <dir>] [--bins <dir>] [--skip-build] [--zones N] [--sign-key <key>] [--require-ci]
//! 产物：dist/openm2-server-<os>/（纯开源配置与脚本，不含 LFM2 二进制/版权素材）：
//!   bin/            服务端二进制（cargo build --release --bin <SERVER_BINS> 产物）
//!   config/topology.json  单区示例拓扑（与 center::Topology 契约一致）
//!   config/center.json    受管服务清单（与 topology.service_specs 一致）
//!   deploy/openm2-center.service  Linux systemd 单元
//!   deploy/install.sh      Linux 一键部署（安装到 /opt/openm2 + systemd）
//!   deploy/start.sh / stop.sh     POSIX 启停脚本
//!   deploy/upgrade.sh / rollback.sh  跨版本升级/回滚（BK-07）
//!   manifest.json / README.txt

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// HMAC-SHA256（BK-07 发布包签名）。
type HmacSha256 = Hmac<Sha256>;

/// 字节切片转小写十六进制（BK-07）。
fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// SHA256 十六进制摘要（BK-07）。
fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex_encode(&h.finalize())
}

const SERVER_BINS: &[&str] = &[
    "openm2-center",
    "openm2-gate",
    "openm2-login",
    "openm2-db",
    "openm2-m2",
    "openm2-log",
    "openm2-admin-api",
    "openm2-listsrv",
    "openm2-update-gate",
    "openm2-update-srv",
    "openm2-tools",
    "openm2-launchgen",
];

/// 示例单区拓扑：共享 7000/5500/10000，区 z0 7100/7101/7200/7201/7104/7105。
/// 与 crates/center/src/topology.rs 的 Topology/ZoneConfig/SharedConfig 字段一致。
pub const TOPOLOGY_JSON: &str = r#"{
  "shared": {
    "login_client_port": 7000,
    "login_server_port": 5500,
    "log_port": 10000
  },
  "zones": [
    {
      "name": "z0",
      "index": 0,
      "sel_client_port": 7100,
      "sel_server_port": 7101,
      "run_client_ports": [7200, 7201],
      "run_server_port": 7104,
      "db_port": 7105
    }
  ]
}
"#;

/// 与 Topology::service_specs(None) 展开一致的服务清单（9 项）。
pub const CENTER_JSON: &str = r#"[
  {"name":"login-gate","program":"openm2-gate","args":["--mode","login","--listen","0.0.0.0:7000","--upstream","127.0.0.1:5500"],"health_addr":"127.0.0.1:7000"},
  {"name":"login","program":"openm2-login","args":["serve","--addr","0.0.0.0","--port","5500"],"health_addr":"127.0.0.1:5500"},
  {"name":"log","program":"openm2-log","args":["0.0.0.0:10000"],"health_addr":"127.0.0.1:10000"},
  {"name":"z0-db","program":"openm2-db","args":["7105"],"health_addr":"127.0.0.1:7105"},
  {"name":"z0-m2","program":"openm2-m2","args":["--sel-backend","0.0.0.0:7101","--lfm2-backend","0.0.0.0:7104","--ids","127.0.0.1:5600","--server","z0"],"health_addr":"127.0.0.1:7104"},
  {"name":"z0-selgate","program":"openm2-gate","args":["--mode","sel","--listen","0.0.0.0:7100","--upstream","127.0.0.1:7101"],"health_addr":"127.0.0.1:7100"},
  {"name":"z0-rungate0","program":"openm2-gate","args":["--mode","run","--lfm2","--listen","0.0.0.0:7200","--upstream","127.0.0.1:7104"],"health_addr":"127.0.0.1:7200"},
  {"name":"z0-rungate1","program":"openm2-gate","args":["--mode","run","--lfm2","--listen","0.0.0.0:7201","--upstream","127.0.0.1:7104"],"health_addr":"127.0.0.1:7201"}
]
"#;

pub const SYSTEMD_UNIT: &str = r#"[Unit]
Description=OpenM2 Server Center
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=openm2
Group=openm2
WorkingDirectory=/opt/openm2
ExecStart=/opt/openm2/bin/openm2-center --config /opt/openm2/config/center.json --topology /opt/openm2/config/topology.json
Restart=on-failure
RestartSec=3
LimitNOFILE=65536
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=/opt/openm2/data /opt/openm2/logs

[Install]
WantedBy=multi-user.target
"#;

pub const INSTALL_SH: &str = r#"#!/usr/bin/env bash
# OpenM2 Linux 一键部署（P7-T06）：安装示例开区包到 /opt/openm2 并注册 systemd。
set -euo pipefail
SRC="$(cd "$(dirname "$0")/.." && pwd)"
DEST="${OPENM2_DEST:-/opt/openm2}"
UNIT="${OPENM2_UNIT_DIR:-/etc/systemd/system}"

if [[ ! -f "$SRC/config/topology.json" || ! -f "$SRC/config/center.json" ]]; then
  echo "缺少 config/topology.json 或 config/center.json" >&2
  exit 1
fi
if [[ "$(id -u)" -ne 0 ]]; then
  echo "需要 root 权限安装 systemd 单元（或设置 OPENM2_DEST 到用户目录手动运行）" >&2
  exit 1
fi

id -u openm2 >/dev/null 2>&1 || useradd --system --home-dir "$DEST" --shell /usr/sbin/nologin openm2
mkdir -p "$DEST/bin" "$DEST/config" "$DEST/data" "$DEST/logs"
cp -f "$SRC"/bin/* "$DEST/bin/"
cp -f "$SRC/config/"*.json "$DEST/config/"
chmod +x "$DEST"/bin/*
chown -R openm2:openm2 "$DEST"

if command -v systemctl >/dev/null 2>&1; then
  cp -f "$SRC/deploy/openm2-center.service" "$UNIT/openm2-center.service"
  systemctl daemon-reload
  systemctl enable --now openm2-center
  echo "OpenM2 已安装并启动：systemctl status openm2-center"
else
  echo "未检测到 systemd，请手动运行：$DEST/bin/openm2-center --config $DEST/config/center.json --topology $DEST/config/topology.json"
fi
"#;

pub const START_SH: &str = r#"#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
exec "$ROOT/bin/openm2-center" --config "$ROOT/config/center.json" --topology "$ROOT/config/topology.json"
"#;

pub const STOP_SH: &str = r#"#!/usr/bin/env bash
set -euo pipefail
if command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet openm2-center; then
  systemctl stop openm2-center
  echo "openm2-center stopped via systemd"
else
  pkill -f 'openm2-center --config' || true
  echo "openm2-center stopped"
fi
"#;

pub const UPGRADE_SH: &str = r#"#!/usr/bin/env bash
# OpenM2 跨版本升级（BK-07）：备份旧版 → 安装新版 → 重启，启动失败自动回滚。
set -euo pipefail
SRC="$(cd "$(dirname "$0")/.." && pwd)"
DEST="${OPENM2_DEST:-/opt/openm2}"
BACKUP_ROOT="${OPENM2_BACKUP_DIR:-$DEST/backup}"
STAMP="$(date +%Y%m%d%H%M%S)"
BACKUP="$BACKUP_ROOT/$STAMP"

if [[ ! -f "$SRC/config/topology.json" || ! -f "$SRC/config/center.json" ]]; then
  echo "缺少 config/topology.json 或 config/center.json" >&2
  exit 1
fi
if [[ ! -x "$DEST/bin/openm2-center" ]]; then
  echo "未检测到现有安装（$DEST），请先运行 install.sh" >&2
  exit 1
fi

# 1) 备份旧版（bin + config + manifest）
mkdir -p "$BACKUP/bin" "$BACKUP/config"
cp -f "$DEST/bin/"* "$BACKUP/bin/"
cp -f "$DEST/config/"*.json "$BACKUP/config/"
if [[ -f "$DEST/manifest.json" ]]; then
  cp -f "$DEST/manifest.json" "$BACKUP/manifest.json"
fi
printf '%s\n' "$STAMP" > "$BACKUP_ROOT/LATEST"

# 2) 停止旧版并安装新版；保留既有 config（运维自定义），缺失才带入默认
if command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet openm2-center; then
  systemctl stop openm2-center
fi
cp -f "$SRC"/bin/* "$DEST/bin/"
chmod +x "$DEST"/bin/*
for f in "$SRC"/config/*.json; do
  base="$(basename "$f")"
  if [[ ! -f "$DEST/config/$base" ]]; then
    cp -f "$f" "$DEST/config/$base"
  fi
done
if [[ -f "$SRC/manifest.json" ]]; then
  cp -f "$SRC/manifest.json" "$DEST/manifest.json"
fi

# 3) 重启并确认存活；失败自动回滚到本次备份
if command -v systemctl >/dev/null 2>&1; then
  systemctl start openm2-center
  sleep 1
  if ! systemctl is-active --quiet openm2-center; then
    echo "启动失败，回滚到备份 $STAMP" >&2
    cp -f "$BACKUP/bin/"* "$DEST/bin/"
    cp -f "$BACKUP/config/"*.json "$DEST/config/"
    systemctl start openm2-center || true
    exit 1
  fi
  echo "升级完成（$STAMP）：systemctl status openm2-center"
else
  echo "无 systemd：请手动运行 $DEST/bin/openm2-center --config $DEST/config/center.json --topology $DEST/config/topology.json"
fi
"#;

pub const ROLLBACK_SH: &str = r#"#!/usr/bin/env bash
# OpenM2 回滚（BK-07）：从备份目录恢复 bin + config 并重启。
set -euo pipefail
DEST="${OPENM2_DEST:-/opt/openm2}"
BACKUP_ROOT="${OPENM2_BACKUP_DIR:-$DEST/backup}"
STAMP="${1:-}"
if [[ -z "$STAMP" && -f "$BACKUP_ROOT/LATEST" ]]; then
  STAMP="$(cat "$BACKUP_ROOT/LATEST")"
fi
if [[ -z "$STAMP" ]]; then
  echo "未找到备份：请传参 <stamp> 或先运行 upgrade.sh" >&2
  exit 1
fi
BACKUP="$BACKUP_ROOT/$STAMP"
if [[ ! -d "$BACKUP/bin" ]]; then
  echo "备份不存在：$BACKUP" >&2
  exit 1
fi
if command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet openm2-center; then
  systemctl stop openm2-center
elif command -v pkill >/dev/null 2>&1; then
  pkill -f 'openm2-center --config' || true
fi
cp -f "$BACKUP/bin/"* "$DEST/bin/"
chmod +x "$DEST"/bin/*
cp -f "$BACKUP/config/"*.json "$DEST/config/"
if [[ -f "$BACKUP/manifest.json" ]]; then
  cp -f "$BACKUP/manifest.json" "$DEST/manifest.json"
fi
if command -v systemctl >/dev/null 2>&1; then
  systemctl start openm2-center
  echo "已回滚到 $STAMP：systemctl status openm2-center"
else
  echo "已回滚到 $STAMP（无 systemd，请手动启动）"
fi
"#;

const README: &str = "OpenM2 Server Example Zone Package (AGPL-3.0)\n\
纯开源示例开区包：不含 LFM2 二进制、壳密钥、WZL/PAK 版权素材或原版脚本。\n\
\n\
Linux 一键部署（root）：bash deploy/install.sh\n\
手动启动：bash deploy/start.sh\n\
手动停止：bash deploy/stop.sh\n\
跨版本升级：bash deploy/upgrade.sh（自动备份旧版）\n\
回滚：bash deploy/rollback.sh [备份时间戳]\n\
Windows/macOS：bin/openm2-center --config config/center.json --topology config/topology.json\n\
\n\
示例拓扑：共享 7000/5500/10000，单区 z0（SelGate 7100、RunGate 7200/7201）。\n\
多区批量开区：cargo run -p xtask -- release-pack --zones N（N=1..=9，区 i 端口偏移 i*1000）。\n\
管理 API 默认仅回环监听；对外暴露必须配置 --token（见 docs/ops/security-audit.md）。\n";

/// 仅构建 `SERVER_BINS` 指定的 12 个服务端二进制，避免全量 `--bins` 连带编译
/// openm2-client / xtask 等非服务端 bin 的 LTO 链接。
fn server_build_args() -> Vec<String> {
    let mut args = vec!["build".to_string(), "--release".to_string()];
    for name in SERVER_BINS {
        args.push("--bin".to_string());
        args.push((*name).to_string());
    }
    args
}

/// 入口：构建 release 服务端二进制并打包示例开区包。
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let mut out = root.join("dist");
    let mut bins = root.join("target").join("release");
    let mut skip_build = false;
    let mut sign_key: Option<String> = None;
    let mut zones: usize = 1;
    let mut require_ci = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--require-ci" => require_ci = true,
            "--out" => {
                i += 1;
                out = PathBuf::from(args.get(i).ok_or("--out 缺少参数")?);
            }
            "--bins" => {
                i += 1;
                bins = PathBuf::from(args.get(i).ok_or("--bins 缺少参数")?);
            }
            "--skip-build" => skip_build = true,
            "--sign-key" => {
                i += 1;
                sign_key = Some(args.get(i).ok_or("--sign-key 缺少参数")?.clone());
            }
            "--zones" => {
                i += 1;
                let v = args.get(i).ok_or("--zones 缺少参数")?;
                zones = v
                    .parse::<usize>()
                    .map_err(|_| format!("--zones 非法: {v}"))?;
            }
            other => return Err(format!("未知参数: {other}")),
        }
        i += 1;
    }
    if require_ci {
        // 发布前置门禁：指定提交 GitHub Actions CI 全绿后才允许本地正式打包
        crate::release_gate::run(root, &[])?;
    }
    if !skip_build {
        let status = Command::new(env!("CARGO"))
            .args(server_build_args())
            .current_dir(root)
            .status()
            .map_err(|e| format!("cargo build 启动失败: {e}"))?;
        if !status.success() {
            return Err("cargo build 服务端二进制失败".into());
        }
    }
    let dir = package_zones(
        &bins,
        &out,
        std::env::consts::OS,
        std::env::consts::ARCH,
        zones,
    )?;
    if let Some(key) = &sign_key {
        sign_manifest(&dir, key)?;
    }
    println!("release-pack: {}", dir.display());
    Ok(())
}

/// 多区端口分配：zone i 在单区基准上偏移 i*1000（z0 与示例单区一致）。
fn zone_ports(i: usize) -> (u16, u16, [u16; 2], u16, u16) {
    let off = (i as u16) * 1000;
    (
        7100 + off,
        7101 + off,
        [7200 + off, 7201 + off],
        7104 + off,
        7105 + off,
    )
}

/// 生成 N 区拓扑 JSON（N=1 时与 TOPOLOGY_JSON 完全一致）。
pub fn topology_json(zones: usize) -> String {
    if zones == 1 {
        return TOPOLOGY_JSON.to_string();
    }
    let mut zs = Vec::new();
    for i in 0..zones {
        let (sel_c, sel_s, run_c, run_s, db) = zone_ports(i);
        zs.push(serde_json::json!({
            "name": format!("z{i}"),
            "index": i,
            "sel_client_port": sel_c,
            "sel_server_port": sel_s,
            "run_client_ports": [run_c[0], run_c[1]],
            "run_server_port": run_s,
            "db_port": db,
        }));
    }
    let topo = serde_json::json!({
        "shared": {
            "login_client_port": 7000,
            "login_server_port": 5500,
            "log_port": 10000,
        },
        "zones": zs,
    });
    serde_json::to_string_pretty(&topo).unwrap_or_default()
}

/// 生成 N 区受管服务清单（与 Topology::service_specs 顺序一致；N=1 时与 CENTER_JSON 一致）。
pub fn center_json(zones: usize) -> String {
    if zones == 1 {
        return CENTER_JSON.to_string();
    }
    let mut specs = vec![
        serde_json::json!({"name":"login-gate","program":"openm2-gate","args":["--mode","login","--listen","0.0.0.0:7000","--upstream","127.0.0.1:5500"],"health_addr":"127.0.0.1:7000"}),
        serde_json::json!({"name":"login","program":"openm2-login","args":["serve","--addr","0.0.0.0","--port","5500"],"health_addr":"127.0.0.1:5500"}),
        serde_json::json!({"name":"log","program":"openm2-log","args":["0.0.0.0:10000"],"health_addr":"127.0.0.1:10000"}),
    ];
    for i in 0..zones {
        let (sel_c, sel_s, run_c, run_s, db) = zone_ports(i);
        let name = format!("z{i}");
        specs.push(serde_json::json!({"name": format!("{name}-db"), "program": "openm2-db", "args": [db.to_string()], "health_addr": format!("127.0.0.1:{db}")}));
        specs.push(serde_json::json!({"name": format!("{name}-m2"), "program": "openm2-m2", "args": ["--sel-backend", format!("0.0.0.0:{sel_s}"), "--lfm2-backend", format!("0.0.0.0:{run_s}"), "--ids", "127.0.0.1:5600", "--server", name.clone()], "health_addr": format!("127.0.0.1:{run_s}")}));
        specs.push(serde_json::json!({"name": format!("{name}-selgate"), "program": "openm2-gate", "args": ["--mode", "sel", "--listen", format!("0.0.0.0:{sel_c}"), "--upstream", format!("127.0.0.1:{sel_s}")], "health_addr": format!("127.0.0.1:{sel_c}")}));
        for (j, p) in run_c.iter().enumerate() {
            specs.push(serde_json::json!({"name": format!("{name}-rungate{j}"), "program": "openm2-gate", "args": ["--mode", "run", "--lfm2", "--listen", format!("0.0.0.0:{p}"), "--upstream", format!("127.0.0.1:{run_s}")], "health_addr": format!("127.0.0.1:{p}")}));
        }
    }
    serde_json::to_string_pretty(&specs).unwrap_or_default()
}

/// 多区批量开区打包（BK-07）：zones 为区数量（1..=9，对应 LFM2 DBPort0..8）。
pub fn package_zones(
    bins: &Path,
    out: &Path,
    os: &str,
    arch: &str,
    zones: usize,
) -> Result<PathBuf, String> {
    if zones == 0 || zones > 9 {
        return Err(format!("zones 须在 1..=9（LFM2 DBPort0..8），实际 {zones}"));
    }
    let dir = out.join(format!("openm2-server-{os}"));
    let bin_dir = dir.join("bin");
    let cfg_dir = dir.join("config");
    let dep_dir = dir.join("deploy");
    for d in [&bin_dir, &cfg_dir, &dep_dir] {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let suffix = if os == "windows" { ".exe" } else { "" };
    let mut files: Vec<String> = Vec::new();
    for name in SERVER_BINS {
        let src = bins.join(format!("{name}{suffix}"));
        if !src.is_file() {
            return Err(format!(
                "二进制不存在: {}（先运行 release-pack 构建或检查 --bins 目录）",
                src.display()
            ));
        }
        let rel = format!("bin/{name}{suffix}");
        fs::copy(&src, bin_dir.join(format!("{name}{suffix}"))).map_err(|e| e.to_string())?;
        files.push(rel);
    }
    let mut write = |rel: &str, body: &str| -> Result<(), String> {
        fs::write(dir.join(rel), body).map_err(|e| e.to_string())?;
        files.push(rel.to_string());
        Ok(())
    };
    write("config/topology.json", &topology_json(zones))?;
    write("config/center.json", &center_json(zones))?;
    write("deploy/openm2-center.service", SYSTEMD_UNIT)?;
    write("deploy/install.sh", INSTALL_SH)?;
    write("deploy/start.sh", START_SH)?;
    write("deploy/stop.sh", STOP_SH)?;
    write("deploy/upgrade.sh", UPGRADE_SH)?;
    write("deploy/rollback.sh", ROLLBACK_SH)?;
    write("README.txt", README)?;
    files.sort();
    // BK-07：每文件 SHA256 校验和，供 release-verify 完整性校验。
    let mut checksums = serde_json::Map::new();
    for rel in &files {
        let body = fs::read(dir.join(rel)).map_err(|e| e.to_string())?;
        checksums.insert(rel.clone(), serde_json::json!(sha256_hex(&body)));
    }
    let manifest = serde_json::json!({
        "name": "openm2-server-example",
        "version": env!("CARGO_PKG_VERSION"),
        "os": os,
        "arch": arch,
        "license": "AGPL-3.0-only",
        "entry": "bin/openm2-center",
        "zones": zones,
        "files": files,
        "checksums": checksums,
        "assets": "none (clean-room, no copyrighted LFM2 assets)"
    });
    fs::write(
        dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(dir)
}

/// 对 manifest.json 做 HMAC-SHA256 签名，写入 manifest.sig（BK-07）。
pub fn sign_manifest(dir: &Path, key: &str) -> Result<(), String> {
    let data = fs::read(dir.join("manifest.json")).map_err(|e| e.to_string())?;
    let mut mac = HmacSha256::new_from_slice(key.as_bytes()).map_err(|e| e.to_string())?;
    mac.update(&data);
    fs::write(
        dir.join("manifest.sig"),
        hex_encode(&mac.finalize().into_bytes()),
    )
    .map_err(|e| e.to_string())
}

/// 校验开区包完整性（BK-07）：每文件 SHA256 与 manifest.checksums 一致；
/// 若提供 key，同时校验 manifest.sig 的 HMAC 签名。
pub fn verify_pack(dir: &Path, key: Option<&str>) -> Result<(), String> {
    let data = fs::read(dir.join("manifest.json")).map_err(|e| e.to_string())?;
    let text = std::str::from_utf8(&data).map_err(|e| e.to_string())?;
    let m: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let checksums = m
        .get("checksums")
        .and_then(|c| c.as_object())
        .ok_or("manifest 缺 checksums 字段")?;
    for (rel, want) in checksums {
        let body = fs::read(dir.join(rel)).map_err(|e| e.to_string())?;
        if sha256_hex(&body) != want.as_str().unwrap_or("") {
            return Err(format!("校验和不匹配: {rel}"));
        }
    }
    if let Some(key) = key {
        let sig_path = dir.join("manifest.sig");
        if !sig_path.is_file() {
            return Err("提供 --sign-key 但缺 manifest.sig".into());
        }
        let sig = fs::read_to_string(&sig_path).map_err(|e| e.to_string())?;
        let mut mac = HmacSha256::new_from_slice(key.as_bytes()).map_err(|e| e.to_string())?;
        mac.update(&data);
        if sig.trim() != hex_encode(&mac.finalize().into_bytes()) {
            return Err("manifest 签名不匹配".into());
        }
    }
    Ok(())
}

/// release-verify 子命令入口（BK-07）。
pub fn verify_cmd(args: &[String]) -> Result<(), String> {
    let mut dir: Option<PathBuf> = None;
    let mut key: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sign-key" => {
                i += 1;
                key = Some(args.get(i).ok_or("--sign-key 缺少参数")?.clone());
            }
            other => dir = Some(PathBuf::from(other)),
        }
        i += 1;
    }
    let dir = dir.ok_or("用法: release-verify <dir> [--sign-key <key>]")?;
    verify_pack(&dir, key.as_deref())?;
    println!("release-verify: {} 完整性校验通过", dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_bins(dir: &Path) -> PathBuf {
        let bins = dir.join("bins");
        fs::create_dir_all(&bins).unwrap();
        for name in SERVER_BINS {
            fs::write(bins.join(format!("{name}.exe")), b"dummy").unwrap();
        }
        bins
    }

    #[test]
    fn server_build_args_cover_only_server_bins() {
        let args = server_build_args();
        assert_eq!(args[0], "build");
        assert!(args.contains(&"--release".to_string()));
        assert!(!args.contains(&"--bins".to_string()));
        let bins: Vec<&str> = args
            .iter()
            .zip(args.iter().skip(1))
            .filter(|(a, _)| a.as_str() == "--bin")
            .map(|(_, b)| b.as_str())
            .collect();
        assert_eq!(bins, SERVER_BINS.to_vec());
    }

    #[test]
    fn topology_and_center_contract_match() {
        let topo: serde_json::Value = serde_json::from_str(TOPOLOGY_JSON).unwrap();
        assert_eq!(topo["shared"]["login_client_port"], 7000);
        assert_eq!(topo["shared"]["login_server_port"], 5500);
        assert_eq!(topo["shared"]["log_port"], 10000);
        let z = &topo["zones"][0];
        assert_eq!(z["name"], "z0");
        assert_eq!(z["index"], 0);
        assert_eq!(z["sel_client_port"], 7100);
        assert_eq!(z["sel_server_port"], 7101);
        assert_eq!(z["run_client_ports"], serde_json::json!([7200, 7201]));
        assert_eq!(z["run_server_port"], 7104);
        assert_eq!(z["db_port"], 7105);

        let specs: Vec<serde_json::Value> = serde_json::from_str(CENTER_JSON).unwrap();
        assert_eq!(specs.len(), 8);
        let ports: Vec<u16> = specs
            .iter()
            .map(|s| {
                s["health_addr"]
                    .as_str()
                    .unwrap()
                    .rsplit(':')
                    .next()
                    .unwrap()
                    .parse::<u16>()
                    .unwrap()
            })
            .collect();
        let mut expected = vec![7000, 5500, 10000, 7105, 7104, 7100, 7200, 7201];
        expected.sort_unstable();
        let mut got = ports.clone();
        got.sort_unstable();
        assert_eq!(got, expected, "center.json 端口须与 topology.json 一致");
        // 生成的 center.json 必须与 center::Topology::service_specs 展开逐项一致
        let topo_struct: openm2_center::Topology = serde_json::from_str(TOPOLOGY_JSON).unwrap();
        let expected_specs: Vec<serde_json::Value> = topo_struct
            .service_specs(None)
            .iter()
            .map(|s| {
                serde_json::json!({
                    "name": s.name,
                    "program": s.program,
                    "args": s.args,
                    "health_addr": s.health_addr,
                })
            })
            .collect();
        assert_eq!(
            specs, expected_specs,
            "CENTER_JSON 必须与 service_specs(None) 一致"
        );
    }

    #[test]
    fn package_layout_and_determinism() {
        let tmp = std::env::temp_dir().join(format!("openm2-release-pack-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let bins = dummy_bins(&tmp);
        let dir = package_zones(&bins, &tmp.join("out"), "windows", "x86_64", 1).unwrap();
        assert!(dir.join("bin/openm2-center.exe").is_file());
        assert!(dir.join("config/topology.json").is_file());
        assert!(dir.join("config/center.json").is_file());
        assert!(dir.join("deploy/openm2-center.service").is_file());
        assert!(dir.join("deploy/install.sh").is_file());
        assert!(dir.join("deploy/start.sh").is_file());
        assert!(dir.join("deploy/stop.sh").is_file());
        assert!(dir.join("deploy/upgrade.sh").is_file());
        assert!(dir.join("deploy/rollback.sh").is_file());
        assert!(dir.join("README.txt").is_file());
        let m: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(m["os"], "windows");
        assert_eq!(m["license"], "AGPL-3.0-only");
        assert_eq!(m["files"].as_array().unwrap().len(), SERVER_BINS.len() + 9);
        let first = fs::read(dir.join("manifest.json")).unwrap();
        package_zones(&bins, &tmp.join("out"), "windows", "x86_64", 1).unwrap();
        assert_eq!(first, fs::read(dir.join("manifest.json")).unwrap());
        fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn systemd_unit_and_install_script_guard() {
        assert!(SYSTEMD_UNIT.contains("ExecStart=/opt/openm2/bin/openm2-center"));
        assert!(SYSTEMD_UNIT.contains("--topology /opt/openm2/config/topology.json"));
        assert!(SYSTEMD_UNIT.contains("NoNewPrivileges=true"));
        assert!(INSTALL_SH.contains("set -euo pipefail"));
        assert!(INSTALL_SH.contains("systemctl enable --now openm2-center"));
        assert!(START_SH.contains("--config"));
        assert!(STOP_SH.contains("systemctl stop openm2-center"));
        assert!(UPGRADE_SH.contains("BACKUP_ROOT"));
        assert!(UPGRADE_SH.contains("systemctl start openm2-center"));
        assert!(ROLLBACK_SH.contains("LATEST"));
        assert!(ROLLBACK_SH.contains("已回滚到"));
    }

    #[test]
    fn package_rejects_missing_binary() {
        let tmp = std::env::temp_dir().join(format!("openm2-release-err-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        assert!(
            package_zones(&tmp.join("missing"), &tmp.join("out"), "linux", "x86_64", 1).is_err()
        );
        fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn manifest_contains_file_checksums() {
        let tmp = std::env::temp_dir().join(format!("openm2-rp-ck-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let bins = dummy_bins(&tmp);
        let dir = package_zones(&bins, &tmp.join("out"), "windows", "x86_64", 1).unwrap();
        let m: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
        let checksums = m["checksums"].as_object().unwrap();
        assert_eq!(checksums.len(), SERVER_BINS.len() + 9);
        for (rel, cs) in checksums {
            let cs = cs.as_str().unwrap();
            assert_eq!(cs.len(), 64, "{rel} 校验和长度");
            assert!(cs.chars().all(|c| c.is_ascii_hexdigit()));
        }
        fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn sign_and_verify_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("openm2-rp-sign-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let bins = dummy_bins(&tmp);
        let dir = package_zones(&bins, &tmp.join("out"), "windows", "x86_64", 1).unwrap();
        // 未签名：verify 仅校验 checksums 通过
        verify_pack(&dir, None).unwrap();
        // 签名后带正确 key 校验通过
        sign_manifest(&dir, "s3cret").unwrap();
        verify_pack(&dir, Some("s3cret")).unwrap();
        // 错误 key 签名不匹配
        assert!(verify_pack(&dir, Some("wrong")).is_err());
        // 篡改文件后 checksums 不匹配
        fs::write(dir.join("config/topology.json"), b"tampered").unwrap();
        assert!(verify_pack(&dir, Some("s3cret")).is_err());
        fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn multi_zone_topology_and_center_contract() {
        let topo: serde_json::Value = serde_json::from_str(&topology_json(3)).unwrap();
        let zones = topo["zones"].as_array().unwrap();
        assert_eq!(zones.len(), 3);
        for (i, z) in zones.iter().enumerate() {
            let off = i as u64 * 1000;
            assert_eq!(z["name"], format!("z{i}"));
            assert_eq!(z["index"], i as u64);
            assert_eq!(z["sel_client_port"], 7100 + off);
            assert_eq!(z["sel_server_port"], 7101 + off);
            assert_eq!(
                z["run_client_ports"],
                serde_json::json!([7200 + off, 7201 + off])
            );
            assert_eq!(z["run_server_port"], 7104 + off);
            assert_eq!(z["db_port"], 7105 + off);
        }
        // 端口全局唯一（含共享端口）
        let mut ports: Vec<u64> = vec![7000, 5500, 10000];
        for z in zones {
            ports.push(z["sel_client_port"].as_u64().unwrap());
            ports.push(z["sel_server_port"].as_u64().unwrap());
            ports.push(z["run_server_port"].as_u64().unwrap());
            ports.push(z["db_port"].as_u64().unwrap());
            for p in z["run_client_ports"].as_array().unwrap() {
                ports.push(p.as_u64().unwrap());
            }
        }
        let mut sorted = ports.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ports.len(), "多区端口须全局唯一");

        let specs: Vec<serde_json::Value> = serde_json::from_str(&center_json(3)).unwrap();
        assert_eq!(specs.len(), 3 + 5 * 3);
        let spec_ports: Vec<u64> = specs
            .iter()
            .map(|s| {
                s["health_addr"]
                    .as_str()
                    .unwrap()
                    .rsplit(':')
                    .next()
                    .unwrap()
                    .parse::<u64>()
                    .unwrap()
            })
            .collect();
        // center.json 健康端口 = 共享端口 + 各区 sel_client/run_server/db/run_client（不含 sel_server）
        let mut center_ports: Vec<u64> = vec![7000, 5500, 10000];
        for z in zones {
            center_ports.push(z["sel_client_port"].as_u64().unwrap());
            center_ports.push(z["run_server_port"].as_u64().unwrap());
            center_ports.push(z["db_port"].as_u64().unwrap());
            for p in z["run_client_ports"].as_array().unwrap() {
                center_ports.push(p.as_u64().unwrap());
            }
        }
        let mut a = spec_ports.clone();
        a.sort_unstable();
        let mut b = center_ports.clone();
        b.sort_unstable();
        assert_eq!(a, b, "多区 center.json 健康端口须与 topology.json 一致");
        // 单区输出与常量一致
        assert_eq!(topology_json(1), TOPOLOGY_JSON);
        assert_eq!(center_json(1), CENTER_JSON);
        // 越界区数拒绝
        assert!(package_zones(Path::new("x"), Path::new("y"), "linux", "x86_64", 0).is_err());
        assert!(package_zones(Path::new("x"), Path::new("y"), "linux", "x86_64", 10).is_err());
    }
}
