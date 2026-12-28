//! IDS 链路（F2.14，P1-T05；LoginSrv :5600 ↔ M2）。
//!
//! 证据：M2 dump `IDSocketConnect/IDSrvAddr/IDSrvPort/boIDSocketConnected`
//! （M2 主动连 LoginSrv IDS 口）+ `TFrmIDSoc.SendOnlineHumCountMsg`（在线数
//! 上报，逆向分析 §9.1）+ LoginSrv SQL `Certificated=?`（认证标记）。
//! 双侧 dump 均无命令字字面量 → 净室 JSON-lines 请求-响应（与 db service
//! 同风格）：每行一条 UTF-8 JSON 请求，回一行 JSON 响应。
//!
//! op 全集（M2 → LoginSrv）：
//! - `certify {name,time}`：登录认证联动——账号存在且未封禁则标记已认证；
//! - `check {name}`：M2 进图前校验该账号是否已通过 LoginSrv 认证；
//! - `online_count {server,count}`：M2 周期上报在线人数（SendOnlineHumCountMsg）；
//! - `get_online {}`：汇总各区在线数（监控/登录器人数显示）；
//! - `ping {}`：保活。
//!
//! 坏行回错误响应不断连接；单行上限 2×MAX_LINE_BYTES，无换行洪水断开该
//! 连接（不影响其他连接）。

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use openm2_db::AccountStore;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// 单行请求上限（字节）。
pub const MAX_LINE_BYTES: usize = 64 * 1024;

/// IDS 服务（LoginSrv 侧）：账号库 + 认证标记 + 各区在线数。
#[derive(Clone)]
pub struct IdsService {
    accounts: AccountStore,
    /// 已通过 LoginSrv 认证的账号（Certificated 语义，进程内）。
    certified: Arc<Mutex<HashSet<String>>>,
    /// 各区最近一次上报的在线人数（server 名 → count；BTreeMap 保证
    /// get_online 响应键序确定，黄金回放可复现）。
    online: Arc<Mutex<BTreeMap<String, u64>>>,
}

impl IdsService {
    pub fn new(accounts: AccountStore) -> Self {
        Self {
            accounts,
            certified: Arc::new(Mutex::new(HashSet::new())),
            online: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    /// 进程内直接标记账号已认证（供同进程 5500 登录服务在认证成功后联动调用，
    /// 避免绕过本机 TCP 回环或产生跨进程时序窗口）。
    pub fn certify_account(&self, name: &str) {
        self.certified.lock().unwrap().insert(name.to_string());
    }

    /// 进程内查询认证标记（与 `check` 操作同源）。
    pub fn is_certified(&self, name: &str) -> bool {
        self.certified.lock().unwrap().contains(name)
    }

    /// 处理一行请求 → (响应 JSON 文本, 是否成功)。坏 JSON/未知 op 均回
    /// 错误响应（id 尽量回显），不 panic、不断连接。
    pub async fn handle_line(&self, line: &str) -> (String, bool) {
        let v: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => return (err_resp(0, "bad json"), false),
        };
        let id = v.get("id").and_then(Value::as_i64).unwrap_or(0);
        let op = match v.get("op").and_then(Value::as_str) {
            Some(op) => op,
            None => return (err_resp(id, "missing field: op"), false),
        };
        match self.dispatch(op, &v).await {
            Ok(data) => (
                json!({"id": id, "ok": true, "data": data}).to_string(),
                true,
            ),
            Err(e) => (err_resp(id, &e), false),
        }
    }

    async fn dispatch(&self, op: &str, v: &Value) -> Result<Value, String> {
        match op {
            "certify" => {
                let name = s(v, "name")?;
                let time = i(v, "time")?;
                let a = self
                    .accounts
                    .get_by_name(name)
                    .await
                    .map_err(|e| e.to_string())?;
                if a.ban_until > time {
                    return Err(format!("account banned until {}", a.ban_until));
                }
                self.certified.lock().unwrap().insert(name.to_string());
                Ok(json!({"account_id": a.id.0, "certified": true}))
            }
            "check" => {
                let name = s(v, "name")?;
                let certified = self.certified.lock().unwrap().contains(name);
                Ok(json!({"certified": certified}))
            }
            "online_count" => {
                let server = s(v, "server")?;
                let count = u(v, "count")?;
                self.online
                    .lock()
                    .unwrap()
                    .insert(server.to_string(), count);
                Ok(json!({}))
            }
            "get_online" => {
                let map = self.online.lock().unwrap();
                let total: u64 = map.values().sum();
                Ok(json!({"total": total, "servers": *map}))
            }
            "ping" => Ok(json!({"pong": true})),
            _ => Err(format!("unknown op: {op}")),
        }
    }
}

fn err_resp(id: i64, msg: &str) -> String {
    json!({"id": id, "ok": false, "error": msg}).to_string()
}

fn s<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing field: {k}"))
}

fn i(v: &Value, k: &str) -> Result<i64, String> {
    v.get(k)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("missing field: {k}"))
}

fn u(v: &Value, k: &str) -> Result<u64, String> {
    v.get(k)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing field: {k}"))
}

/// 接收统计（监控/测试断言）。
#[derive(Debug, Default)]
pub struct IdsServerStats {
    pub dropped: AtomicU64,
    pub connections: AtomicU64,
}

/// IDS 监听器（LoginSrv :5600）：绑定后可取实际地址（测试用 :0）。
pub struct IdsServer {
    listener: TcpListener,
    service: IdsService,
    stats: Arc<IdsServerStats>,
}

impl IdsServer {
    pub async fn bind(addr: &str, service: IdsService) -> std::io::Result<Self> {
        Ok(Self {
            listener: TcpListener::bind(addr).await?,
            service,
            stats: Arc::new(IdsServerStats::default()),
        })
    }

    pub fn local_addr(&self) -> std::io::Result<std::net::SocketAddr> {
        self.listener.local_addr()
    }

    pub fn stats(&self) -> Arc<IdsServerStats> {
        self.stats.clone()
    }

    /// 服务循环（调用方 spawn；shutdown 由 abort 控制，与 center supervisor 一致）。
    pub async fn serve(self) -> std::io::Result<()> {
        loop {
            let (stream, _) = self.listener.accept().await?;
            self.stats.connections.fetch_add(1, Ordering::Relaxed);
            let svc = self.service.clone();
            let stats = self.stats.clone();
            tokio::spawn(async move {
                let _ = handle_conn(stream, svc, stats).await;
            });
        }
    }
}

async fn handle_conn(
    stream: TcpStream,
    svc: IdsService,
    stats: Arc<IdsServerStats>,
) -> std::io::Result<()> {
    let (rd, mut wr) = stream.into_split();
    let mut reader = BufReader::new(rd);
    loop {
        let mut line = String::new();
        // 限长读取：read_line 无上限，用 take 防单行洪水
        let n = (&mut reader)
            .take((MAX_LINE_BYTES * 2) as u64)
            .read_line(&mut line)
            .await?;
        if n == 0 {
            return Ok(()); // EOF
        }
        if !line.ends_with('\n') || line.len() > MAX_LINE_BYTES {
            // 超限/无换行洪水：丢弃并断开该连接（不影响其他连接）
            stats.dropped.fetch_add(1, Ordering::Relaxed);
            return Ok(());
        }
        let (resp, _ok) = svc.handle_line(line.trim_end()).await;
        wr.write_all(resp.as_bytes()).await?;
        wr.write_all(b"\n").await?;
    }
}

/// M2 侧 IDS 客户端（IDSocketConnect 语义：主动连 LoginSrv :5600）。
pub struct IdsClient {
    reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    writer: tokio::net::tcp::OwnedWriteHalf,
    next_id: i64,
}

impl IdsClient {
    pub async fn connect(addr: &str) -> std::io::Result<Self> {
        let stream = TcpStream::connect(addr).await?;
        let (rd, wr) = stream.into_split();
        Ok(Self {
            reader: BufReader::new(rd),
            writer: wr,
            next_id: 1,
        })
    }

    /// 发一条请求并等一行响应（请求-响应串行，M2 单连接泵内调用）。
    pub async fn request(&mut self, mut req: Value) -> std::io::Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        req["id"] = json!(id);
        let mut line = req.to_string();
        line.push('\n');
        self.writer.write_all(line.as_bytes()).await?;
        let mut resp = String::new();
        let n = self.reader.read_line(&mut resp).await?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "ids server closed",
            ));
        }
        serde_json::from_str(resp.trim_end()).map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("bad ids resp: {e}"),
            )
        })
    }

    pub async fn certify(&mut self, name: &str, time: i64) -> std::io::Result<Value> {
        self.request(json!({"op": "certify", "name": name, "time": time}))
            .await
    }

    pub async fn check(&mut self, name: &str) -> std::io::Result<Value> {
        self.request(json!({"op": "check", "name": name})).await
    }

    /// SendOnlineHumCountMsg：周期上报本区在线人数。
    pub async fn send_online_count(&mut self, server: &str, count: u64) -> std::io::Result<Value> {
        self.request(json!({"op": "online_count", "server": server, "count": count}))
            .await
    }

    pub async fn get_online(&mut self) -> std::io::Result<Value> {
        self.request(json!({"op": "get_online"})).await
    }

    pub async fn ping(&mut self) -> std::io::Result<Value> {
        self.request(json!({"op": "ping"})).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_db::NewAccount;

    async fn svc_with_account(name: &str) -> IdsService {
        let store = AccountStore::open_memory().await.unwrap();
        store
            .create(NewAccount {
                name,
                password: "pw123",
                quiz1: "q1",
                answer1: "a1",
                quiz2: "q2",
                answer2: "a2",
                reg_ip: "127.0.0.1",
                reg_time: 100,
            })
            .await
            .unwrap();
        IdsService::new(store)
    }

    async fn resp(svc: &IdsService, req: Value) -> Value {
        let (text, _ok) = svc.handle_line(&req.to_string()).await;
        serde_json::from_str(&text).unwrap()
    }

    #[tokio::test]
    async fn certify_marks_and_check_reads() {
        let svc = svc_with_account("hero").await;
        // 未认证
        let r = resp(&svc, json!({"id": 1, "op": "check", "name": "hero"})).await;
        assert_eq!(r["data"]["certified"], false);
        // 认证通过
        let r = resp(
            &svc,
            json!({"id": 2, "op": "certify", "name": "hero", "time": 200}),
        )
        .await;
        assert_eq!(r["ok"], true);
        assert_eq!(r["data"]["account_id"], 1);
        assert_eq!(r["data"]["certified"], true);
        let r = resp(&svc, json!({"id": 3, "op": "check", "name": "hero"})).await;
        assert_eq!(r["data"]["certified"], true);
    }

    #[tokio::test]
    async fn certify_rejects_banned_and_unknown() {
        let svc = svc_with_account("hero").await;
        svc.accounts.set_ban("hero", 900).await.unwrap();
        let r = resp(
            &svc,
            json!({"id": 1, "op": "certify", "name": "hero", "time": 200}),
        )
        .await;
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("banned"));
        // 封禁到期后可认证
        let r = resp(
            &svc,
            json!({"id": 2, "op": "certify", "name": "hero", "time": 901}),
        )
        .await;
        assert_eq!(r["ok"], true);
        // 未知账号
        let r = resp(
            &svc,
            json!({"id": 3, "op": "certify", "name": "nobody", "time": 200}),
        )
        .await;
        assert_eq!(r["ok"], false);
    }

    #[tokio::test]
    async fn online_count_aggregates_per_server() {
        let svc = svc_with_account("hero").await;
        resp(
            &svc,
            json!({"id": 1, "op": "online_count", "server": "z0", "count": 30}),
        )
        .await;
        resp(
            &svc,
            json!({"id": 2, "op": "online_count", "server": "z1", "count": 12}),
        )
        .await;
        let r = resp(&svc, json!({"id": 3, "op": "get_online"})).await;
        assert_eq!(r["data"]["total"], 42);
        assert_eq!(r["data"]["servers"]["z0"], 30);
        assert_eq!(r["data"]["servers"]["z1"], 12);
        // 覆盖上报（最近一次为准）
        resp(
            &svc,
            json!({"id": 4, "op": "online_count", "server": "z0", "count": 5}),
        )
        .await;
        let r = resp(&svc, json!({"id": 5, "op": "get_online"})).await;
        assert_eq!(r["data"]["total"], 17);
    }

    #[tokio::test]
    async fn bad_json_and_unknown_op_error_not_panic() {
        let svc = svc_with_account("hero").await;
        let (text, ok) = svc.handle_line("{not json").await;
        assert!(!ok);
        assert!(text.contains("bad json"));
        let r = resp(&svc, json!({"id": 7, "op": "nope"})).await;
        assert_eq!(r["ok"], false);
        assert_eq!(r["id"], 7);
        assert!(r["error"].as_str().unwrap().contains("unknown op"));
        // 缺字段
        let r = resp(&svc, json!({"id": 8, "op": "certify", "name": "hero"})).await;
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("time"));
        // ping 保活
        let r = resp(&svc, json!({"id": 9, "op": "ping"})).await;
        assert_eq!(r["data"]["pong"], true);
    }

    #[tokio::test]
    async fn tcp_end_to_end_client_server() {
        let svc = svc_with_account("hero").await;
        let server = IdsServer::bind("127.0.0.1:0", svc).await.unwrap();
        let addr = server.local_addr().unwrap();
        let stats = server.stats();
        let task = tokio::spawn(server.serve());
        let mut client = IdsClient::connect(&addr.to_string()).await.unwrap();
        // 认证 → 校验 → 上报 → 汇总 → ping
        let r = client.certify("hero", 200).await.unwrap();
        assert_eq!(r["ok"], true);
        let r = client.check("hero").await.unwrap();
        assert_eq!(r["data"]["certified"], true);
        let r = client.send_online_count("z0", 8).await.unwrap();
        assert_eq!(r["ok"], true);
        let r = client.get_online().await.unwrap();
        assert_eq!(r["data"]["total"], 8);
        let r = client.ping().await.unwrap();
        assert_eq!(r["data"]["pong"], true);
        assert_eq!(stats.connections.load(Ordering::Relaxed), 1);
        task.abort();
    }

    #[tokio::test]
    async fn flood_line_drops_only_that_connection() {
        let svc = svc_with_account("hero").await;
        let server = IdsServer::bind("127.0.0.1:0", svc).await.unwrap();
        let addr = server.local_addr().unwrap();
        let stats = server.stats();
        let task = tokio::spawn(server.serve());
        // 洪水连接：超 2×MAX_LINE_BYTES 无换行 → 服务端断开
        let mut flood = TcpStream::connect(addr).await.unwrap();
        let chunk = vec![b'x'; MAX_LINE_BYTES];
        for _ in 0..3 {
            flood.write_all(&chunk).await.unwrap();
        }
        let mut buf = [0u8; 1];
        // 服务端带未读数据 close 时内核会发 RST，客户端表现为 ConnectionReset；
        // EOF(Ok(0)) 与 ConnectionReset 均证明该连接已被服务端断开。
        match flood.read(&mut buf).await {
            Ok(n) => assert_eq!(n, 0, "flood connection must be closed"),
            Err(e) => assert!(
                matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                ),
                "unexpected flood read error: {e}"
            ),
        }
        assert_eq!(stats.dropped.load(Ordering::Relaxed), 1);
        // 其他连接不受影响
        let mut client = IdsClient::connect(&addr.to_string()).await.unwrap();
        let r = client.ping().await.unwrap();
        assert_eq!(r["data"]["pong"], true);
        task.abort();
    }

    async fn assert_jsonl_replay(svc: &IdsService, jsonl: &str) {
        let mut pending_req: Option<String> = None;
        for line in jsonl.lines().filter(|l| !l.trim().is_empty()) {
            let rec: Value = serde_json::from_str(line).unwrap();
            if rec["type"] != "frame" {
                continue;
            }
            let hex = rec["hex"].as_str().unwrap();
            let mut bytes = Vec::with_capacity(hex.len() / 2);
            let b = hex.as_bytes();
            for i in (0..b.len()).step_by(2) {
                bytes.push(
                    u8::from_str_radix(std::str::from_utf8(&b[i..i + 2]).unwrap(), 16).unwrap(),
                );
            }
            let text = String::from_utf8(bytes).unwrap();
            let text = text.trim_end_matches('\n').to_string();
            match rec["dir"].as_str().unwrap() {
                "c2s" => pending_req = Some(text),
                "s2c" => {
                    let req = pending_req.take().expect("s2c without preceding c2s");
                    let (actual, _ok) = svc.handle_line(&req).await;
                    assert_eq!(actual.as_bytes(), text.as_bytes());
                }
                other => panic!("unexpected direction {other}"),
            }
        }
    }

    #[tokio::test]
    async fn ids_golden_0001_certify_online_replay_matches_byte_for_byte() {
        let svc = svc_with_account("hero").await;
        assert_jsonl_replay(
            &svc,
            include_str!("../../../tests/replay/login/ids_0001_certify_online.jsonl"),
        )
        .await;
    }

    #[tokio::test]
    async fn ids_golden_0002_errors_replay_matches_byte_for_byte() {
        let svc = svc_with_account("hero").await;
        assert_jsonl_replay(
            &svc,
            include_str!("../../../tests/replay/login/ids_0002_errors.jsonl"),
        )
        .await;
    }
}
