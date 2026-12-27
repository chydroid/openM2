//! 跨服 SpanRegion：主区 :7777 行协议 + 转出/回迁/重登（P6-T02，F6）。
//!
//! 净室协议见 docs/protocol/span.md（证据仅为符号存在性，协议自定文本行 LF）。
//! 纯逻辑 `MasterCore`（确定性、可单测）与 TCP 壳分离（§3.3 IO/逻辑分离）。

use std::collections::BTreeMap;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// 跨服配置。
#[derive(Debug, Clone)]
pub struct SpanConfig {
    /// 从区 IP 白名单（字符串精确匹配）。
    pub slave_ips: Vec<String>,
    /// 单从区在服跨服人数上限。
    pub per_slave_cap: usize,
    /// 总在服跨服人数上限。
    pub total_cap: usize,
}

impl Default for SpanConfig {
    fn default() -> Self {
        Self {
            slave_ips: Vec::new(),
            per_slave_cap: 200,
            total_cap: 1_000,
        }
    }
}

/// 跨服访客（转出记录 + 回迁坐标）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visitor {
    pub origin_server: u32,
    pub origin_chr: String,
    pub new_name: String,
    pub origin_map: String,
    pub origin_x: u32,
    pub origin_y: u32,
    pub payload: String,
    /// 掉线待重登。
    pub relogin: bool,
}

/// 单连接会话（注册后绑定 server_id）。
#[derive(Debug, Default)]
pub struct Session {
    pub server: Option<u32>,
}

/// 主区状态机（行协议处理；返回响应行，不含 LF）。
#[derive(Debug)]
pub struct MasterCore {
    pub config: SpanConfig,
    /// server_id -> 区名。
    slaves: BTreeMap<u32, String>,
    /// 目标区名字（含本地占用名）-> 访客。
    visitors: BTreeMap<String, Visitor>,
    /// 本地已占用名（目标区原有角色）。
    local_names: Vec<String>,
}

impl MasterCore {
    pub fn new(config: SpanConfig) -> Self {
        Self {
            config,
            slaves: BTreeMap::new(),
            visitors: BTreeMap::new(),
            local_names: Vec::new(),
        }
    }

    /// 目标区本地角色名占用（重名判定用）。
    pub fn add_local_name(&mut self, name: &str) {
        self.local_names.push(name.to_string());
    }

    pub fn visitor(&self, name: &str) -> Option<&Visitor> {
        self.visitors.get(name)
    }

    pub fn visitor_count(&self) -> usize {
        self.visitors.len()
    }

    fn name_taken(&self, name: &str) -> bool {
        self.visitors.contains_key(name) || self.local_names.iter().any(|n| n == name)
    }

    /// 重名规则：`chr_<server_id>`，再冲突追加 `_2`…。
    fn alloc_name(&self, chr: &str, server: u32) -> String {
        if !self.name_taken(chr) {
            return chr.to_string();
        }
        let base = format!("{chr}_{server}");
        if !self.name_taken(&base) {
            return base;
        }
        let mut n = 2;
        loop {
            let cand = format!("{base}_{n}");
            if !self.name_taken(&cand) {
                return cand;
            }
            n += 1;
        }
    }

    fn server_visitor_count(&self, server: u32) -> usize {
        self.visitors
            .values()
            .filter(|v| v.origin_server == server)
            .count()
    }

    /// 处理一行命令（peer_ip 用于 HELLO 白名单）。
    pub fn handle(&mut self, sess: &mut Session, peer_ip: &str, line: &str) -> String {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let cmd = parts.first().copied().unwrap_or("");
        match cmd {
            "HELLO" => {
                if parts.len() != 3 {
                    return "DENY bad-hello".into();
                }
                if !self.config.slave_ips.iter().any(|ip| ip == peer_ip) {
                    return "DENY ip-not-allowed".into();
                }
                let Ok(id) = parts[1].parse::<u32>() else {
                    return "DENY bad-server-id".into();
                };
                if let Some(old) = self.slaves.get(&id)
                    && old != parts[2]
                {
                    return "DENY id-conflict".into();
                }
                self.slaves.insert(id, parts[2].to_string());
                sess.server = Some(id);
                format!("WELCOME {id}")
            }
            "PONG" => "OK".into(),
            _ => {
                let Some(server) = sess.server else {
                    return "DENY not-registered".into();
                };
                match cmd {
                    "XFER-OUT" => self.xfer_out(server, &parts),
                    "XFER-BACK" => self.xfer_back(server, &parts),
                    "RELOGIN" => self.relogin(server, &parts),
                    _ => "DENY unknown-cmd".into(),
                }
            }
        }
    }

    fn xfer_out(&mut self, server: u32, parts: &[&str]) -> String {
        // XFER-OUT <chr> <map> <x> <y> <payload>
        if parts.len() != 6 {
            return "XFER-ERR bad-args".into();
        }
        if self.visitors.len() >= self.config.total_cap {
            return "XFER-ERR total-cap".into();
        }
        if self.server_visitor_count(server) >= self.config.per_slave_cap {
            return "XFER-ERR slave-cap".into();
        }
        let (Ok(x), Ok(y)) = (parts[3].parse::<u32>(), parts[4].parse::<u32>()) else {
            return "XFER-ERR bad-coord".into();
        };
        let new_name = self.alloc_name(parts[1], server);
        self.visitors.insert(
            new_name.clone(),
            Visitor {
                origin_server: server,
                origin_chr: parts[1].to_string(),
                new_name: new_name.clone(),
                origin_map: parts[2].to_string(),
                origin_x: x,
                origin_y: y,
                payload: parts[5].to_string(),
                relogin: false,
            },
        );
        format!("XFER-OK {new_name}")
    }

    fn xfer_back(&mut self, server: u32, parts: &[&str]) -> String {
        // XFER-BACK <new_name>
        if parts.len() != 2 {
            return "BACK-ERR bad-args".into();
        }
        let Some(v) = self.visitors.get(parts[1]) else {
            return "BACK-ERR no-such-visitor".into();
        };
        if v.origin_server != server {
            return "BACK-ERR not-origin".into();
        }
        let v = self.visitors.remove(parts[1]).unwrap();
        format!(
            "BACK {} {} {} {} {}",
            v.origin_chr, v.origin_map, v.origin_x, v.origin_y, v.payload
        )
    }

    fn relogin(&mut self, server: u32, parts: &[&str]) -> String {
        // RELOGIN <new_name>：仅原区可恢复待重登访客
        if parts.len() != 2 {
            return "RELOGIN-ERR bad-args".into();
        }
        let Some(v) = self.visitors.get_mut(parts[1]) else {
            return "RELOGIN-ERR no-such-visitor".into();
        };
        if v.origin_server != server || !v.relogin {
            return "RELOGIN-ERR not-pending".into();
        }
        v.relogin = false;
        format!("RELOGIN-OK {}", v.new_name)
    }

    /// 从区断线：标记其全部访客待重登（回迁坐标保留）。
    pub fn mark_relogin(&mut self, server: u32) {
        for v in self.visitors.values_mut() {
            if v.origin_server == server {
                v.relogin = true;
            }
        }
    }
}

/// 启动主区 TCP 服务（:7777 由调用方指定）。返回实际监听地址。
/// 每连接独立会话；断线标记该从区访客 relogin。
pub async fn spawn_master(
    addr: &str,
    core: std::sync::Arc<tokio::sync::Mutex<MasterCore>>,
) -> std::io::Result<std::net::SocketAddr> {
    let listener = TcpListener::bind(addr).await?;
    let local = listener.local_addr()?;
    tokio::spawn(async move {
        loop {
            let Ok((stream, peer)) = listener.accept().await else {
                break;
            };
            let core = core.clone();
            tokio::spawn(async move {
                let peer_ip = peer.ip().to_string();
                let mut sess = Session::default();
                let _ = serve_conn(stream, &peer_ip, &mut sess, core.clone()).await;
                if let Some(server) = sess.server {
                    core.lock().await.mark_relogin(server);
                }
            });
        }
    });
    Ok(local)
}

async fn serve_conn(
    stream: TcpStream,
    peer_ip: &str,
    sess: &mut Session,
    core: std::sync::Arc<tokio::sync::Mutex<MasterCore>>,
) -> std::io::Result<()> {
    let (rd, mut wr) = stream.into_split();
    let mut lines = BufReader::new(rd).lines();
    while let Some(line) = lines.next_line().await? {
        let resp = core.lock().await.handle(sess, peer_ip, &line);
        wr.write_all(resp.as_bytes()).await?;
        wr.write_all(b"\n").await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core() -> MasterCore {
        MasterCore::new(SpanConfig {
            slave_ips: vec!["10.0.0.2".into()],
            per_slave_cap: 2,
            total_cap: 3,
        })
    }

    fn hello(c: &mut MasterCore, s: &mut Session, id: &str, name: &str) -> String {
        c.handle(s, "10.0.0.2", &format!("HELLO {id} {name}"))
    }

    #[test]
    fn whitelist_and_register() {
        let mut c = core();
        let mut s = Session::default();
        assert_eq!(
            c.handle(&mut s, "10.9.9.9", "HELLO 2 zoneB"),
            "DENY ip-not-allowed"
        );
        assert_eq!(hello(&mut c, &mut s, "2", "zoneB"), "WELCOME 2");
        // 同 id 同名重复注册允许（重连）；异名拒绝
        let mut s2 = Session::default();
        assert_eq!(hello(&mut c, &mut s2, "2", "zoneB"), "WELCOME 2");
        let mut s3 = Session::default();
        assert_eq!(hello(&mut c, &mut s3, "2", "evil"), "DENY id-conflict");
        // 未注册命令拒绝
        let mut s4 = Session::default();
        assert_eq!(
            c.handle(&mut s4, "10.0.0.2", "XFER-OUT hero m0 1 2 cGF5"),
            "DENY not-registered"
        );
    }

    #[test]
    fn xfer_roundtrip_and_rename_chain() {
        let mut c = core();
        let mut s = Session::default();
        hello(&mut c, &mut s, "2", "zoneB");
        c.add_local_name("hero");
        // 本地重名 → hero_2
        assert_eq!(
            c.handle(&mut s, "10.0.0.2", "XFER-OUT hero m0 3 4 cGF5"),
            "XFER-OK hero_2"
        );
        // 再转同名 → hero_2_2
        assert_eq!(
            c.handle(&mut s, "10.0.0.2", "XFER-OUT hero m1 5 6 b3RoZXI="),
            "XFER-OK hero_2_2"
        );
        // 回迁：坐标与 payload 原样
        assert_eq!(
            c.handle(&mut s, "10.0.0.2", "XFER-BACK hero_2"),
            "BACK hero m0 3 4 cGF5"
        );
        assert!(c.visitor("hero_2").is_none());
        assert_eq!(
            c.handle(&mut s, "10.0.0.2", "XFER-BACK hero_2"),
            "BACK-ERR no-such-visitor"
        );
    }

    #[test]
    fn capacity_limits() {
        let mut c = core();
        let mut s = Session::default();
        hello(&mut c, &mut s, "2", "zoneB");
        for i in 0..2 {
            assert!(
                c.handle(&mut s, "10.0.0.2", &format!("XFER-OUT u{i} m0 1 1 eA=="))
                    .starts_with("XFER-OK")
            );
        }
        // 单从区上限 2
        assert_eq!(
            c.handle(&mut s, "10.0.0.2", "XFER-OUT u2 m0 1 1 eA=="),
            "XFER-ERR slave-cap"
        );
        // 另一从区可到总上限 3
        let mut s3 = Session::default();
        hello(&mut c, &mut s3, "3", "zoneC");
        assert!(
            c.handle(&mut s3, "10.0.0.2", "XFER-OUT v0 m0 1 1 eA==")
                .starts_with("XFER-OK")
        );
        assert_eq!(
            c.handle(&mut s3, "10.0.0.2", "XFER-OUT v1 m0 1 1 eA=="),
            "XFER-ERR total-cap"
        );
    }

    #[test]
    fn relogin_and_origin_guard() {
        let mut c = core();
        let mut s = Session::default();
        hello(&mut c, &mut s, "2", "zoneB");
        c.handle(&mut s, "10.0.0.2", "XFER-OUT hero m0 7 8 cGF5");
        // 非原区不可回迁
        let mut s3 = Session::default();
        hello(&mut c, &mut s3, "3", "zoneC");
        assert_eq!(
            c.handle(&mut s3, "10.0.0.2", "XFER-BACK hero"),
            "BACK-ERR not-origin"
        );
        // 掉线 → 待重登；原区恢复
        c.mark_relogin(2);
        assert!(c.visitor("hero").unwrap().relogin);
        assert_eq!(
            c.handle(&mut s3, "10.0.0.2", "RELOGIN hero"),
            "RELOGIN-ERR not-pending"
        );
        assert_eq!(
            c.handle(&mut s, "10.0.0.2", "RELOGIN hero"),
            "RELOGIN-OK hero"
        );
        assert!(!c.visitor("hero").unwrap().relogin);
        // 回迁坐标仍在
        assert_eq!(
            c.handle(&mut s, "10.0.0.2", "XFER-BACK hero"),
            "BACK hero m0 7 8 cGF5"
        );
    }

    /// 双区联调（TCP 回环）：注册 → 转出 → 断线重登 → 回迁。
    #[tokio::test]
    async fn tcp_two_zone_loopback() {
        let core = std::sync::Arc::new(tokio::sync::Mutex::new(MasterCore::new(SpanConfig {
            slave_ips: vec!["127.0.0.1".into()],
            ..Default::default()
        })));
        let addr = spawn_master("127.0.0.1:0", core.clone()).await.unwrap();

        async fn talk(
            stream: &mut tokio::io::BufReader<tokio::net::tcp::OwnedReadHalf>,
            wr: &mut tokio::net::tcp::OwnedWriteHalf,
            line: &str,
        ) -> String {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            wr.write_all(format!("{line}\n").as_bytes()).await.unwrap();
            let mut buf = String::new();
            let n = stream.read_line(&mut buf).await.unwrap();
            assert!(n > 0, "unexpected EOF reading response to {line}");
            buf.trim().to_string()
        }

        let s = TcpStream::connect(addr).await.unwrap();
        let (rd, mut wr) = s.into_split();
        let mut a = tokio::io::BufReader::new(rd);
        assert_eq!(talk(&mut a, &mut wr, "HELLO 2 zoneB").await, "WELCOME 2");
        assert_eq!(
            talk(&mut a, &mut wr, "XFER-OUT hero m0 9 10 cGF5").await,
            "XFER-OK hero"
        );
        // 断线 → relogin 标记
        drop((a, wr));
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(core.lock().await.visitor("hero").unwrap().relogin);
        // 重连恢复 + 回迁
        let s2 = TcpStream::connect(addr).await.unwrap();
        let (rd2, mut wr2) = s2.into_split();
        let mut a2 = tokio::io::BufReader::new(rd2);
        assert_eq!(talk(&mut a2, &mut wr2, "HELLO 2 zoneB").await, "WELCOME 2");
        assert_eq!(
            talk(&mut a2, &mut wr2, "RELOGIN hero").await,
            "RELOGIN-OK hero"
        );
        assert_eq!(
            talk(&mut a2, &mut wr2, "XFER-BACK hero").await,
            "BACK hero m0 9 10 cGF5"
        );
        assert_eq!(core.lock().await.visitor_count(), 0);
    }
}
