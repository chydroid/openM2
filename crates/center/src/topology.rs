//! 多区配置与端口拓扑自检（P3-T05；F1.4/F1.5/F1.6）。
//!
//! LFM2 格式证据（仅语义映射，不复制数据；D:\MirServer 授权格式参考）：
//! - DBServer/!GateList.ini：`[GateDBPortN]` 段，`<序号>=<端口>`（N=0..8 区索引，
//!   实测样本 `[GateDBPort0] 1=27201`）。
//! - SelGate/Config.ini：ServerPort=5100（连 M2 选角口）、GatePort=7100（客户端口），
//!   支持 ServerPort1/GatePort1 多实例后缀。
//! - RunGate/Config.ini：ServerPort=5000（连 M2 游戏口）、GatePort=7200（客户端口）、
//!   DBPort=27201（连 DBServer，须与 GateList 对应区端口一致）。
//!
//! 拓扑规则（F1.5）：网关 ServerPort 必须等于对端服务监听口；
//! 同一主机所有监听端口不得重复（F1.6 启动报错）。

use serde::{Deserialize, Serialize};

/// 一个游戏区的端口拓扑（OpenM2 原生 JSON 配置）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ZoneConfig {
    /// 区名（ASCII，资源名规范化 §2.5）。
    pub name: String,
    /// 区索引（对应 LFM2 GateDBPortN 的 N，0..=8）。
    pub index: u8,
    /// 客户端 → SelGate 端口（LFM2 GatePort，样本 7100）。
    pub sel_client_port: u16,
    /// SelGate → M2 选角服务端口（LFM2 ServerPort，样本 5100）。
    pub sel_server_port: u16,
    /// 客户端 → RunGate 端口列表（LFM2 GatePort，样本 7200）。
    pub run_client_ports: Vec<u16>,
    /// RunGate → M2 游戏服务端口（LFM2 ServerPort，样本 5000）。
    pub run_server_port: u16,
    /// DBServer 端口（LFM2 DBPort / GateList 值，样本 27201）。
    pub db_port: u16,
}

/// 全区共享服务端口。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SharedConfig {
    /// LoginGate 客户端口（样本 7000）。
    pub login_client_port: u16,
    /// LoginSrv 服务口（样本 5500）。
    pub login_server_port: u16,
    /// log 服务接收口（log.md §1.1，10000）。
    pub log_port: u16,
}

/// 完整拓扑：共享服务 + 多区。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Topology {
    pub shared: SharedConfig,
    pub zones: Vec<ZoneConfig>,
}

/// 拓扑违规（F1.5/F1.6）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TopologyError {
    #[error("zone index {0} out of range 0..=8 (LFM2 DBPort0..8)")]
    ZoneIndex(u8),
    #[error("duplicate zone index {0}")]
    DuplicateIndex(u8),
    #[error("duplicate zone name {0}")]
    DuplicateName(String),
    #[error("port {port} used by both {a} and {b}")]
    PortConflict { port: u16, a: String, b: String },
    #[error("zone {0}: no run gates configured")]
    NoRunGates(String),
    #[error("zone {0}: port 0 is invalid")]
    ZeroPort(String),
}

impl Topology {
    /// 静态自检：索引/名字唯一、端口全局唯一、非零（F1.5/F1.6）。
    pub fn validate(&self) -> Vec<TopologyError> {
        let mut errs = Vec::new();
        let mut owners: Vec<(u16, String)> = Vec::new();
        let mut claim = |port: u16, owner: String, errs: &mut Vec<TopologyError>| {
            if port == 0 {
                errs.push(TopologyError::ZeroPort(owner));
                return;
            }
            if let Some((_, prev)) = owners.iter().find(|(p, _)| *p == port) {
                errs.push(TopologyError::PortConflict {
                    port,
                    a: prev.clone(),
                    b: owner,
                });
            } else {
                owners.push((port, owner));
            }
        };
        claim(
            self.shared.login_client_port,
            "shared.login_client".into(),
            &mut errs,
        );
        claim(
            self.shared.login_server_port,
            "shared.login_server".into(),
            &mut errs,
        );
        claim(self.shared.log_port, "shared.log".into(), &mut errs);
        let mut seen_idx = Vec::new();
        let mut seen_name = Vec::new();
        for z in &self.zones {
            if z.index > 8 {
                errs.push(TopologyError::ZoneIndex(z.index));
            }
            if seen_idx.contains(&z.index) {
                errs.push(TopologyError::DuplicateIndex(z.index));
            }
            seen_idx.push(z.index);
            if seen_name.contains(&z.name) {
                errs.push(TopologyError::DuplicateName(z.name.clone()));
            }
            seen_name.push(z.name.clone());
            if z.run_client_ports.is_empty() {
                errs.push(TopologyError::NoRunGates(z.name.clone()));
            }
            claim(
                z.sel_client_port,
                format!("zone[{}].sel_client", z.name),
                &mut errs,
            );
            claim(
                z.sel_server_port,
                format!("zone[{}].sel_server", z.name),
                &mut errs,
            );
            claim(
                z.run_server_port,
                format!("zone[{}].run_server", z.name),
                &mut errs,
            );
            claim(z.db_port, format!("zone[{}].db", z.name), &mut errs);
            for (i, p) in z.run_client_ports.iter().enumerate() {
                claim(*p, format!("zone[{}].run_client[{i}]", z.name), &mut errs);
            }
        }
        errs
    }

    /// 所有监听端口（启动前占用探测用，F1.6）。
    pub fn listen_ports(&self) -> Vec<u16> {
        let mut ports = vec![
            self.shared.login_client_port,
            self.shared.login_server_port,
            self.shared.log_port,
        ];
        for z in &self.zones {
            ports.push(z.sel_client_port);
            ports.push(z.sel_server_port);
            ports.push(z.run_server_port);
            ports.push(z.db_port);
            ports.extend(z.run_client_ports.iter().copied());
        }
        ports.sort_unstable();
        ports.dedup();
        ports.retain(|p| *p != 0);
        ports
    }

    /// 启动前端口占用探测：尝试 bind 每个端口，返回被占用者（F1.6）。
    /// 跨平台：仅 tokio::net（§2.5）。
    pub async fn occupied_ports(&self) -> Vec<u16> {
        let mut busy = Vec::new();
        for p in self.listen_ports() {
            if tokio::net::TcpListener::bind(("127.0.0.1", p))
                .await
                .is_err()
            {
                busy.push(p);
            }
        }
        busy
    }

    /// 一键开区（F1.7）：拓扑展开为受管服务清单（supervisor 直接消费）。
    /// 命名约定：program = `openm2-<role>`（PATH 或 bin_dir 前缀），
    /// args 传监听端口；health_addr 指向各自监听口。
    /// 展开顺序：共享（login-gate/login/log）→ 每区（db/m2/selgate/rungate×N）。
    pub fn service_specs(&self, bin_dir: Option<&str>) -> Vec<crate::supervisor::ServiceSpec> {
        use crate::supervisor::ServiceSpec;
        let prog = |role: &str| match bin_dir {
            Some(dir) => format!("{dir}/openm2-{role}"),
            None => format!("openm2-{role}"),
        };
        let spec = |name: String, program: String, args: Vec<String>, port: u16| ServiceSpec {
            name,
            program,
            args,
            envs: Vec::new(),
            health_addr: format!("127.0.0.1:{port}"),
            restart_backoff_ms: 500,
            max_backoff_ms: 10_000,
        };
        let s = |v: &str| v.to_string();
        let mut out = vec![
            spec(
                "login-gate".into(),
                prog("gate"),
                vec![
                    s("--mode"),
                    s("login"),
                    s("--listen"),
                    format!("0.0.0.0:{}", self.shared.login_client_port),
                    s("--upstream"),
                    format!("127.0.0.1:{}", self.shared.login_server_port),
                ],
                self.shared.login_client_port,
            ),
            spec(
                "login".into(),
                prog("login"),
                vec![
                    s("serve"),
                    s("--addr"),
                    s("0.0.0.0"),
                    s("--port"),
                    self.shared.login_server_port.to_string(),
                ],
                self.shared.login_server_port,
            ),
            spec(
                "log".into(),
                prog("log"),
                vec![format!("0.0.0.0:{}", self.shared.log_port)],
                self.shared.log_port,
            ),
        ];
        for z in &self.zones {
            out.push(spec(
                format!("{}-db", z.name),
                prog("db"),
                vec![z.db_port.to_string()],
                z.db_port,
            ));
            out.push(spec(
                format!("{}-m2", z.name),
                prog("m2"),
                vec![
                    s("--sel-backend"),
                    format!("0.0.0.0:{}", z.sel_server_port),
                    s("--lfm2-backend"),
                    format!("0.0.0.0:{}", z.run_server_port),
                    s("--ids"),
                    s("127.0.0.1:5600"),
                    s("--server"),
                    s(&z.name),
                ],
                z.run_server_port,
            ));
            out.push(spec(
                format!("{}-selgate", z.name),
                prog("gate"),
                vec![
                    s("--mode"),
                    s("sel"),
                    s("--listen"),
                    format!("0.0.0.0:{}", z.sel_client_port),
                    s("--upstream"),
                    format!("127.0.0.1:{}", z.sel_server_port),
                ],
                z.sel_client_port,
            ));
            for (i, p) in z.run_client_ports.iter().enumerate() {
                out.push(spec(
                    format!("{}-rungate{i}", z.name),
                    prog("gate"),
                    vec![
                        s("--mode"),
                        s("run"),
                        s("--lfm2"),
                        s("--listen"),
                        format!("0.0.0.0:{p}"),
                        s("--upstream"),
                        format!("127.0.0.1:{}", z.run_server_port),
                    ],
                    *p,
                ));
            }
        }
        out
    }
}

/// 解析 LFM2 !GateList.ini 语义（F1.4）：`[GateDBPortN]` 段 → (区索引, 端口列表)。
/// 输入须已解码为 UTF-8/ASCII（GBK 解码在 import-ini 边界，§2.5）；端口值纯 ASCII。
pub fn parse_gate_list(text: &str) -> Result<Vec<(u8, Vec<u16>)>, String> {
    let mut out: Vec<(u8, Vec<u16>)> = Vec::new();
    let mut cur: Option<u8> = None;
    for (lineno, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(sec) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let idx = sec
                .strip_prefix("GateDBPort")
                .ok_or_else(|| format!("line {}: unknown section [{sec}]", lineno + 1))?
                .parse::<u8>()
                .map_err(|_| format!("line {}: bad zone index in [{sec}]", lineno + 1))?;
            if idx > 8 {
                return Err(format!("line {}: zone index {idx} > 8", lineno + 1));
            }
            if out.iter().any(|(i, _)| *i == idx) {
                return Err(format!(
                    "line {}: duplicate section for zone {idx}",
                    lineno + 1
                ));
            }
            out.push((idx, Vec::new()));
            cur = Some(idx);
        } else if let Some((k, v)) = line.split_once('=') {
            let idx = cur.ok_or_else(|| format!("line {}: entry outside section", lineno + 1))?;
            let _seq = k
                .trim()
                .parse::<u32>()
                .map_err(|_| format!("line {}: bad sequence key {k:?}", lineno + 1))?;
            let port = v
                .trim()
                .parse::<u16>()
                .map_err(|_| format!("line {}: bad port {v:?}", lineno + 1))?;
            out.iter_mut()
                .find(|(i, _)| *i == idx)
                .expect("section registered")
                .1
                .push(port);
        } else {
            return Err(format!("line {}: unrecognized {line:?}", lineno + 1));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(name: &str, index: u8, base: u16) -> ZoneConfig {
        ZoneConfig {
            name: name.into(),
            index,
            sel_client_port: base,
            sel_server_port: base + 1,
            run_client_ports: vec![base + 2, base + 3],
            run_server_port: base + 4,
            db_port: base + 5,
        }
    }

    fn topo(zones: Vec<ZoneConfig>) -> Topology {
        Topology {
            shared: SharedConfig {
                login_client_port: 7000,
                login_server_port: 5500,
                log_port: 10000,
            },
            zones,
        }
    }

    #[test]
    fn valid_multizone_topology() {
        let t = topo(vec![zone("z0", 0, 7100), zone("z1", 1, 7200)]);
        assert_eq!(t.validate(), vec![]);
        // 端口清单含共享+两区全部（去重排序）
        let ports = t.listen_ports();
        assert!(ports.contains(&7000) && ports.contains(&10000));
        assert!(ports.contains(&7100) && ports.contains(&7205));
        assert_eq!(ports.len(), 3 + 6 * 2);
    }

    #[test]
    fn detects_port_conflict_across_zones_and_shared() {
        // z1 的 sel_client 撞 z0 的 sel_client
        let mut z1 = zone("z1", 1, 7200);
        z1.sel_client_port = 7100;
        let errs = topo(vec![zone("z0", 0, 7100), z1]).validate();
        assert!(
            errs.iter()
                .any(|e| matches!(e, TopologyError::PortConflict { port: 7100, .. }))
        );
        // 区端口撞共享 log 口
        let mut z2 = zone("z2", 2, 7300);
        z2.db_port = 10000;
        let errs = topo(vec![z2]).validate();
        assert!(
            errs.iter()
                .any(|e| matches!(e, TopologyError::PortConflict { port: 10000, .. }))
        );
    }

    #[test]
    fn detects_bad_index_name_and_zero_port() {
        let errs = topo(vec![zone("a", 9, 7100)]).validate();
        assert!(errs.contains(&TopologyError::ZoneIndex(9)));
        let errs = topo(vec![zone("a", 0, 7100), zone("b", 0, 7200)]).validate();
        assert!(errs.contains(&TopologyError::DuplicateIndex(0)));
        let errs = topo(vec![zone("a", 0, 7100), zone("a", 1, 7200)]).validate();
        assert!(errs.contains(&TopologyError::DuplicateName("a".into())));
        let mut z = zone("a", 0, 7100);
        z.db_port = 0;
        let errs = topo(vec![z]).validate();
        assert!(errs.iter().any(|e| matches!(e, TopologyError::ZeroPort(_))));
        let mut z = zone("a", 0, 7100);
        z.run_client_ports.clear();
        assert!(
            topo(vec![z])
                .validate()
                .contains(&TopologyError::NoRunGates("a".into()))
        );
    }

    /// F1.4：GateList.ini 语义映射（格式样本自 D:\MirServer，仅格式）。
    #[test]
    fn gate_list_semantic_mapping() {
        let text = "[GateDBPort0]\n1=27201\n2=27202\n[GateDBPort1]\n1=27301\n";
        let got = parse_gate_list(text).unwrap();
        assert_eq!(got, vec![(0, vec![27201, 27202]), (1, vec![27301])]);
        // 注释/空行容忍
        assert_eq!(
            parse_gate_list("; c\n\n[GateDBPort0]\n1=27201\n").unwrap(),
            vec![(0, vec![27201])]
        );
        // 错误：越界索引/重复段/段外条目/坏端口
        assert!(parse_gate_list("[GateDBPort9]\n1=1\n").is_err());
        assert!(parse_gate_list("[GateDBPort0]\n[GateDBPort0]\n").is_err());
        assert!(parse_gate_list("1=27201\n").is_err());
        assert!(parse_gate_list("[GateDBPort0]\n1=abc\n").is_err());
        assert!(parse_gate_list("[Other]\n").is_err());
    }

    /// F1.6：端口占用探测（bind 实测）。
    #[tokio::test]
    async fn occupied_port_detected_at_startup() {
        // 并发测试可能在 squatter 释放后、再次 bind 前抢占同一 OS 临时端口（macOS 实测偶发），
        // 因此遇到释放后仍被占时换新临时端口重试，而不是误判 occupied_ports 失效。
        for attempt in 0..20 {
            let squatter = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let busy_port = squatter.local_addr().unwrap().port();
            let mut t = topo(vec![zone("z0", 0, 7100)]);
            // 仅保留被测端口：共享/选角等固定默认端口可能被并发测试或 TIME_WAIT 占用，
            // 干扰 drop(squatter) 后的 is_empty() 断言。
            t.shared.login_client_port = 0;
            t.shared.login_server_port = 0;
            t.shared.log_port = 0;
            t.zones[0].sel_client_port = 0;
            t.zones[0].sel_server_port = 0;
            t.zones[0].run_server_port = 0;
            t.zones[0].run_client_ports.clear();
            t.zones[0].db_port = busy_port;
            let busy = t.occupied_ports().await;
            assert_eq!(busy, vec![busy_port]);
            drop(squatter);
            if t.occupied_ports().await.is_empty() {
                return;
            }
            if attempt == 19 {
                panic!("released port still reported busy after 20 attempts");
            }
        }
    }

    #[test]
    fn topology_json_roundtrip() {
        let t = topo(vec![zone("z0", 0, 7100)]);
        let back: Topology = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert_eq!(back, t);
    }

    /// F1.7：一键开区展开（共享 3 + 每区 4+rungate 数）。
    #[test]
    fn one_click_zone_expansion() {
        let t = topo(vec![zone("z0", 0, 7100), zone("z1", 1, 7200)]);
        let specs = t.service_specs(Some("./bin"));
        // 3 共享 + 2 区 × (db/m2/selgate + 2 rungate) = 13
        assert_eq!(specs.len(), 13);
        assert_eq!(specs[0].name, "login-gate");
        assert_eq!(specs[0].program, "./bin/openm2-gate");
        assert_eq!(specs[0].health_addr, "127.0.0.1:7000");
        let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"z0-db") && names.contains(&"z1-m2"));
        assert!(names.contains(&"z0-rungate0") && names.contains(&"z0-rungate1"));
        assert!(names.contains(&"z1-selgate"));
        // 展开清单健康探测端口与拓扑一致且无重复（自检通过的拓扑展开必无冲突）
        let ports: Vec<String> = specs
            .iter()
            .map(|s| s.health_addr.rsplit(':').next().unwrap().to_string())
            .collect();
        let mut sorted = ports.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(ports.len(), sorted.len());
        // 无 bin_dir：PATH 查找名
        assert_eq!(t.service_specs(None)[0].program, "openm2-gate");
    }
}
