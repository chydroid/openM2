//! DBServer 双链路 TCP 服务（F7.5，P1-T04；协议见 docs/protocol/db.md）。
//!
//! 原版 DBServer 监听 M2(:6000) 与 LoginSrv(:16300) 两条链路（规划 §端口表，
//! Dbsrc.ini/Logsrv.ini DBSPort 实测）；dump 字符串仅见 SQLite/MySQL 存储与
//! 网关路由表，无命令字证据 → 净室自定 JSON-lines 请求-响应（与 log receiver
//! 同风格）：每行一条 UTF-8 JSON 请求，回一行 JSON 响应。
//!
//! 链路隔离：账号 op 仅 Login 链路、角色 op 仅 M2 链路（对齐原版职责分离）；
//! 两链路共享同一账号/角色库（AccountStore 池）。坏行回错误响应不断连接；
//! 单行上限 2×MAX_LINE_BYTES，无换行洪水断开该连接（不影响其他连接）。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use openm2_core::{AccountId, CharacterId, MapPoint};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::account::{AccountStore, NewAccount};
use crate::character::{Character, CharacterStore, NewCharacter, Progress, RankKind};

/// 单行请求上限（字节）。
pub const MAX_LINE_BYTES: usize = 64 * 1024;

/// 链路角色：M2(:6000) 角色库 / LoginSrv(:16300) 账号库。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbLink {
    M2,
    Login,
}

impl DbLink {
    fn name(self) -> &'static str {
        match self {
            Self::M2 => "m2",
            Self::Login => "login",
        }
    }
}

/// 双链路共享服务句柄（账号/角色同库）。
#[derive(Clone)]
pub struct DbService {
    accounts: AccountStore,
    chars: CharacterStore,
}

impl DbService {
    /// 从账号库构造（角色库共池，对齐 CharacterStore::from_pool 惯例）。
    pub fn new(accounts: AccountStore) -> Self {
        let chars = CharacterStore::from_pool(accounts.pool().clone());
        Self { accounts, chars }
    }

    pub fn accounts(&self) -> &AccountStore {
        &self.accounts
    }

    pub fn chars(&self) -> &CharacterStore {
        &self.chars
    }

    /// 处理一行请求 → (响应 JSON 文本, 是否成功)。坏 JSON/未知 op/错链路
    /// 均回错误响应（id 尽量回显），不 panic、不断连接。
    pub async fn handle_line(&self, link: DbLink, line: &str) -> (String, bool) {
        let v: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => return (err_resp(0, "bad json"), false),
        };
        let id = v.get("id").and_then(Value::as_i64).unwrap_or(0);
        let op = match v.get("op").and_then(Value::as_str) {
            Some(op) => op,
            None => return (err_resp(id, "missing field: op"), false),
        };
        match self.dispatch(link, op, &v).await {
            Ok(data) => (
                json!({"id": id, "ok": true, "data": data}).to_string(),
                true,
            ),
            Err(e) => (err_resp(id, &e), false),
        }
    }

    async fn dispatch(&self, link: DbLink, op: &str, v: &Value) -> Result<Value, String> {
        // 链路隔离：账号 op 仅 Login，角色 op 仅 M2。
        const LOGIN_OPS: &[&str] = &[
            "register",
            "verify",
            "change_password",
            "set_l2",
            "verify_l2",
            "record_login",
            "bump_error",
            "set_ban",
            "unlock",
            "get_account",
            "count",
        ];
        const M2_OPS: &[&str] = &[
            "create_char",
            "list_chars",
            "get_char",
            "get_char_by_name",
            "save_char",
            "delete_char",
            "set_mute",
            "top",
        ];
        let allowed = match link {
            DbLink::Login => LOGIN_OPS,
            DbLink::M2 => M2_OPS,
        };
        if !allowed.contains(&op) {
            if LOGIN_OPS.contains(&op) || M2_OPS.contains(&op) {
                return Err(format!(
                    "wrong link: op {op} not allowed on {} link",
                    link.name()
                ));
            }
            return Err(format!("unknown op: {op}"));
        }
        let db = |e: crate::DbError| e.to_string();
        match op {
            // ---- Login 链路（账号库）----
            "register" => {
                let id = self
                    .accounts
                    .create(NewAccount {
                        name: s(v, "name")?,
                        password: s(v, "password")?,
                        quiz1: opt_s(v, "quiz1"),
                        answer1: opt_s(v, "answer1"),
                        quiz2: opt_s(v, "quiz2"),
                        answer2: opt_s(v, "answer2"),
                        reg_ip: opt_s(v, "ip"),
                        reg_time: i(v, "time")?,
                    })
                    .await
                    .map_err(db)?;
                Ok(json!({"account_id": id.0}))
            }
            "verify" => {
                let valid = self
                    .accounts
                    .verify_password(s(v, "name")?, s(v, "password")?)
                    .await
                    .map_err(db)?;
                Ok(json!({"valid": valid}))
            }
            "change_password" => {
                self.accounts
                    .change_password(s(v, "name")?, s(v, "password")?)
                    .await
                    .map_err(db)?;
                Ok(json!({}))
            }
            "set_l2" => {
                self.accounts
                    .set_l2_password(s(v, "name")?, s(v, "l2")?)
                    .await
                    .map_err(db)?;
                Ok(json!({}))
            }
            "verify_l2" => {
                let valid = self
                    .accounts
                    .verify_l2_password(s(v, "name")?, s(v, "l2")?)
                    .await
                    .map_err(db)?;
                Ok(json!({"valid": valid}))
            }
            "record_login" => {
                self.accounts
                    .record_login(s(v, "name")?, opt_s(v, "ip"), i(v, "time")?)
                    .await
                    .map_err(db)?;
                Ok(json!({}))
            }
            "bump_error" => {
                let count = self
                    .accounts
                    .bump_error_count(s(v, "name")?)
                    .await
                    .map_err(db)?;
                Ok(json!({"count": count}))
            }
            "set_ban" => {
                self.accounts
                    .set_ban(s(v, "name")?, i(v, "until")?)
                    .await
                    .map_err(db)?;
                Ok(json!({}))
            }
            "unlock" => {
                self.accounts.unlock(s(v, "name")?).await.map_err(db)?;
                Ok(json!({}))
            }
            "get_account" => {
                let a = self.accounts.get_by_name(s(v, "name")?).await.map_err(db)?;
                // 净室安全：pass_hash/答案不下发（校验走 verify/verify_l2）。
                Ok(json!({
                    "id": a.id.0, "name": a.name,
                    "ban_until": a.ban_until, "must_change_pw": a.must_change_pw,
                    "error_count": a.error_count, "has_l2": !a.l2_password.is_empty(),
                    "quiz1": a.quiz1, "quiz2": a.quiz2,
                    "last_login_ip": a.last_login_ip, "last_login_time": a.last_login_time,
                }))
            }
            "count" => {
                let n = self.accounts.count().await.map_err(db)?;
                Ok(json!({"count": n}))
            }
            // ---- M2 链路（角色库）----
            "create_char" => {
                let id = self
                    .chars
                    .create(NewCharacter {
                        account_id: AccountId(u(v, "account_id")?),
                        name: s(v, "name")?,
                        job: u8v(v, "job")?,
                        sex: u8v(v, "sex")?,
                        hair: u8v(v, "hair")?,
                        map: s(v, "map")?,
                        pos: MapPoint::new(i(v, "x")? as i32, i(v, "y")? as i32),
                        create_time: i(v, "time")?,
                    })
                    .await
                    .map_err(db)?;
                Ok(json!({"char_id": id.0}))
            }
            "list_chars" => {
                let list = self
                    .chars
                    .list_by_account(AccountId(u(v, "account_id")?))
                    .await
                    .map_err(db)?;
                Ok(json!({"chars": list.iter().map(char_json).collect::<Vec<_>>()}))
            }
            "get_char" => {
                let c = self
                    .chars
                    .get_for_account(
                        CharacterId(u(v, "char_id")?),
                        AccountId(u(v, "account_id")?),
                    )
                    .await
                    .map_err(db)?;
                Ok(char_json(&c))
            }
            "get_char_by_name" => {
                let c = self.chars.get_by_name(s(v, "name")?).await.map_err(db)?;
                Ok(char_json(&c))
            }
            "save_char" => {
                let saved = self
                    .chars
                    .save_progress(
                        CharacterId(u(v, "char_id")?),
                        Progress {
                            map: s(v, "map")?,
                            pos: MapPoint::new(i(v, "x")? as i32, i(v, "y")? as i32),
                            level: i(v, "level")?,
                            hp: i(v, "hp")?,
                            mp: i(v, "mp")?,
                            exp: i(v, "exp")?,
                            now: i(v, "time")?,
                        },
                    )
                    .await
                    .map_err(db)?;
                Ok(json!({"saved": saved}))
            }
            "delete_char" => {
                let deleted = self
                    .chars
                    .soft_delete(
                        CharacterId(u(v, "char_id")?),
                        AccountId(u(v, "account_id")?),
                        i(v, "time")?,
                    )
                    .await
                    .map_err(db)?;
                Ok(json!({"deleted": deleted}))
            }
            "set_mute" => {
                let muted = self
                    .chars
                    .set_mute(CharacterId(u(v, "char_id")?), i(v, "until")?)
                    .await
                    .map_err(db)?;
                Ok(json!({"muted": muted}))
            }
            "top" => {
                let kind = match s(v, "kind")? {
                    "level" => RankKind::Level,
                    "exp" => RankKind::Exp,
                    other => return Err(format!("bad rank kind: {other}")),
                };
                let limit = u(v, "limit")? as u32;
                let list = self.chars.top(kind, limit).await.map_err(db)?;
                Ok(json!({"chars": list.iter().map(char_json).collect::<Vec<_>>()}))
            }
            _ => Err(format!("unknown op: {op}")),
        }
    }
}

fn char_json(c: &Character) -> Value {
    json!({
        "id": c.id.0, "account_id": c.account_id.0, "name": c.name,
        "job": c.job, "sex": c.sex, "hair": c.hair, "level": c.level,
        "map": c.map, "x": c.pos.x, "y": c.pos.y,
        "hp": c.hp, "mp": c.mp, "exp": c.exp,
        "create_time": c.create_time, "last_online": c.last_online,
        "mute_until": c.mute_until,
    })
}

fn err_resp(id: i64, msg: &str) -> String {
    json!({"id": id, "ok": false, "error": msg}).to_string()
}

fn s<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing field: {k}"))
}

fn opt_s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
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

fn u8v(v: &Value, k: &str) -> Result<u8, String> {
    let n = u(v, k)?;
    if n > u8::MAX as u64 {
        return Err(format!("field out of range: {k}"));
    }
    Ok(n as u8)
}

/// 接收统计（监控/测试断言）。
#[derive(Debug, Default)]
pub struct DbServerStats {
    pub accepted: AtomicU64,
    pub dropped: AtomicU64,
    pub connections: AtomicU64,
}

/// 单链路监听器：绑定后可取实际地址（测试用 :0）。
pub struct LinkServer {
    listener: TcpListener,
    link: DbLink,
    service: DbService,
    stats: Arc<DbServerStats>,
}

impl LinkServer {
    pub async fn bind(addr: &str, link: DbLink, service: DbService) -> std::io::Result<Self> {
        Ok(Self {
            listener: TcpListener::bind(addr).await?,
            link,
            service,
            stats: Arc::new(DbServerStats::default()),
        })
    }

    pub fn local_addr(&self) -> std::io::Result<std::net::SocketAddr> {
        self.listener.local_addr()
    }

    pub fn stats(&self) -> Arc<DbServerStats> {
        self.stats.clone()
    }

    /// 服务循环（调用方 spawn；shutdown 由 abort 控制，与 center supervisor 一致）。
    pub async fn serve(self) -> std::io::Result<()> {
        loop {
            let (stream, _) = self.listener.accept().await?;
            self.stats.connections.fetch_add(1, Ordering::Relaxed);
            let svc = self.service.clone();
            let stats = self.stats.clone();
            let link = self.link;
            tokio::spawn(async move {
                let _ = handle_conn(stream, svc, link, stats).await;
            });
        }
    }
}

async fn handle_conn(
    stream: TcpStream,
    svc: DbService,
    link: DbLink,
    stats: Arc<DbServerStats>,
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
        if !line.ends_with('\n') && line.len() >= MAX_LINE_BYTES * 2 {
            return Ok(()); // 无换行洪水：断开该连接
        }
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            continue;
        }
        let (resp, ok) = svc.handle_line(link, trimmed).await;
        if ok {
            stats.accepted.fetch_add(1, Ordering::Relaxed);
        } else {
            stats.dropped.fetch_add(1, Ordering::Relaxed);
        }
        wr.write_all(resp.as_bytes()).await?;
        wr.write_all(b"\n").await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    async fn svc() -> DbService {
        DbService::new(AccountStore::open_memory().await.unwrap())
    }

    async fn call(svc: &DbService, link: DbLink, req: Value) -> Value {
        let (resp, ok) = svc.handle_line(link, &req.to_string()).await;
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["ok"].as_bool(), Some(ok));
        v
    }

    /// Login 链路账号全流程 + 链路隔离（角色 op 拒绝）。
    #[tokio::test]
    async fn login_link_account_flow_and_isolation() {
        let svc = svc().await;
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":1,"op":"register","name":"a1","password":"pw","quiz1":"q","answer1":"a","ip":"1.2.3.4","time":100}),
        )
        .await;
        assert_eq!(r["data"]["account_id"], 1);
        // 重复注册 → 错误响应（不断连接）
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":2,"op":"register","name":"a1","password":"pw","time":100}),
        )
        .await;
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("already exists"));
        // 密码校验
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":3,"op":"verify","name":"a1","password":"pw"}),
        )
        .await;
        assert_eq!(r["data"]["valid"], true);
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":4,"op":"verify","name":"a1","password":"bad"}),
        )
        .await;
        assert_eq!(r["data"]["valid"], false);
        // 错误计数/封禁/解锁
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":5,"op":"bump_error","name":"a1"}),
        )
        .await;
        assert_eq!(r["data"]["count"], 1);
        call(
            &svc,
            DbLink::Login,
            json!({"id":6,"op":"set_ban","name":"a1","until":999}),
        )
        .await;
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":7,"op":"get_account","name":"a1"}),
        )
        .await;
        assert_eq!(r["data"]["ban_until"], 999);
        assert_eq!(r["data"]["error_count"], 1);
        assert!(r["data"].get("pass_hash").is_none(), "hash 不得下发");
        call(
            &svc,
            DbLink::Login,
            json!({"id":8,"op":"unlock","name":"a1"}),
        )
        .await;
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":9,"op":"get_account","name":"a1"}),
        )
        .await;
        // unlock 语义 = UnLockAccount：清错误计数；解封走 set_ban(0)（account.rs 既有测试确证）
        assert_eq!(r["data"]["error_count"], 0);
        assert_eq!(r["data"]["ban_until"], 999);
        call(
            &svc,
            DbLink::Login,
            json!({"id":16,"op":"set_ban","name":"a1","until":0}),
        )
        .await;
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":17,"op":"get_account","name":"a1"}),
        )
        .await;
        assert_eq!(r["data"]["ban_until"], 0);
        // L2
        call(
            &svc,
            DbLink::Login,
            json!({"id":10,"op":"set_l2","name":"a1","l2":"l2pw"}),
        )
        .await;
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":11,"op":"verify_l2","name":"a1","l2":"l2pw"}),
        )
        .await;
        assert_eq!(r["data"]["valid"], true);
        // 链路隔离：账号 op 在 M2 链路拒绝，角色 op 在 Login 链路拒绝
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":12,"op":"verify","name":"a1","password":"pw"}),
        )
        .await;
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("wrong link"));
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":13,"op":"list_chars","account_id":1}),
        )
        .await;
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("wrong link"));
        // 未知 op / 坏 JSON / 缺字段
        let r = call(&svc, DbLink::Login, json!({"id":14,"op":"nope"})).await;
        assert!(r["error"].as_str().unwrap().contains("unknown op"));
        let (resp, ok) = svc.handle_line(DbLink::Login, "not json").await;
        assert!(!ok);
        assert!(resp.contains("bad json"));
        let r = call(
            &svc,
            DbLink::Login,
            json!({"id":15,"op":"verify","name":"a1"}),
        )
        .await;
        assert!(
            r["error"]
                .as_str()
                .unwrap()
                .contains("missing field: password")
        );
    }

    /// M2 链路角色全流程（建/存/查/删/禁言/排行）。
    #[tokio::test]
    async fn m2_link_char_flow() {
        let svc = svc().await;
        call(
            &svc,
            DbLink::Login,
            json!({"id":1,"op":"register","name":"a1","password":"pw","time":100}),
        )
        .await;
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":2,"op":"create_char","account_id":1,"name":"战士甲","job":0,"sex":0,"hair":1,"map":"0","x":330,"y":270,"time":100}),
        )
        .await;
        assert_eq!(r["data"]["char_id"], 1);
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":3,"op":"save_char","char_id":1,"map":"0","x":331,"y":271,"level":5,"hp":100,"mp":50,"exp":1234,"time":200}),
        )
        .await;
        assert_eq!(r["data"]["saved"], true);
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":4,"op":"get_char","char_id":1,"account_id":1}),
        )
        .await;
        assert_eq!(r["data"]["level"], 5);
        assert_eq!(r["data"]["x"], 331);
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":5,"op":"get_char_by_name","name":"战士甲"}),
        )
        .await;
        assert_eq!(r["data"]["id"], 1);
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":6,"op":"set_mute","char_id":1,"until":888}),
        )
        .await;
        assert_eq!(r["data"]["muted"], true);
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":7,"op":"top","kind":"level","limit":10}),
        )
        .await;
        assert_eq!(r["data"]["chars"][0]["mute_until"], 888);
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":8,"op":"list_chars","account_id":1}),
        )
        .await;
        assert_eq!(r["data"]["chars"].as_array().unwrap().len(), 1);
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":9,"op":"delete_char","char_id":1,"account_id":1,"time":300}),
        )
        .await;
        assert_eq!(r["data"]["deleted"], true);
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":10,"op":"list_chars","account_id":1}),
        )
        .await;
        assert_eq!(r["data"]["chars"].as_array().unwrap().len(), 0);
        // 越权：他人账号查不到
        let r = call(
            &svc,
            DbLink::M2,
            json!({"id":11,"op":"get_char","char_id":1,"account_id":2}),
        )
        .await;
        assert_eq!(r["ok"], false);
    }

    /// F7.5 端到端：双链路 TCP 共池——Login 注册 → M2 建角/存盘/查回。
    #[tokio::test]
    async fn dual_link_tcp_shared_pool() {
        let svc = svc().await;
        let login = LinkServer::bind("127.0.0.1:0", DbLink::Login, svc.clone())
            .await
            .unwrap();
        let m2 = LinkServer::bind("127.0.0.1:0", DbLink::M2, svc.clone())
            .await
            .unwrap();
        let (la, ma) = (login.local_addr().unwrap(), m2.local_addr().unwrap());
        let lstats = login.stats();
        let mstats = m2.stats();
        let lt = tokio::spawn(login.serve());
        let mt = tokio::spawn(m2.serve());

        // Login 链路注册
        let mut s = TcpStream::connect(la).await.unwrap();
        s.write_all(
            b"{\"id\":1,\"op\":\"register\",\"name\":\"hero\",\"password\":\"pw\",\"time\":100}\n",
        )
        .await
        .unwrap();
        let mut buf = vec![0u8; 4096];
        let n = s.read(&mut buf).await.unwrap();
        let r: Value = serde_json::from_slice(&buf[..n]).unwrap();
        assert_eq!(r["data"]["account_id"], 1);
        s.shutdown().await.unwrap();

        // M2 链路建角 + 存盘 + 查回（共池可见 Login 注册的账号）
        let mut s = TcpStream::connect(ma).await.unwrap();
        let reqs = concat!(
            "{\"id\":1,\"op\":\"create_char\",\"account_id\":1,\"name\":\"H\",\"job\":0,\"sex\":0,\"hair\":1,\"map\":\"0\",\"x\":1,\"y\":2,\"time\":100}\n",
            "{\"id\":2,\"op\":\"save_char\",\"char_id\":1,\"map\":\"0\",\"x\":3,\"y\":4,\"level\":2,\"hp\":10,\"mp\":5,\"exp\":7,\"time\":200}\n",
            "{\"id\":3,\"op\":\"get_char\",\"char_id\":1,\"account_id\":1}\n",
        );
        s.write_all(reqs.as_bytes()).await.unwrap();
        s.shutdown().await.unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        let lines: Vec<&str> = std::str::from_utf8(&out)
            .unwrap()
            .trim()
            .split('\n')
            .collect();
        assert_eq!(lines.len(), 3);
        let r: Value = serde_json::from_str(lines[2]).unwrap();
        assert_eq!(r["data"]["level"], 2);
        assert_eq!(r["data"]["x"], 3);
        assert_eq!(lstats.accepted.load(Ordering::Relaxed), 1);
        assert_eq!(mstats.accepted.load(Ordering::Relaxed), 3);
        lt.abort();
        mt.abort();
    }

    /// 坏行回错误不断连接 + 无换行洪水断开（不影响其他连接）。
    #[tokio::test]
    async fn bad_line_keeps_conn_and_flood_cut() {
        let svc = svc().await;
        let srv = LinkServer::bind("127.0.0.1:0", DbLink::Login, svc)
            .await
            .unwrap();
        let addr = srv.local_addr().unwrap();
        let stats = srv.stats();
        let task = tokio::spawn(srv.serve());

        // 洪水连接：无换行超长数据 → 被断开
        let flood = tokio::spawn(async move {
            let mut s = TcpStream::connect(addr).await.unwrap();
            let junk = vec![b'x'; MAX_LINE_BYTES * 3];
            let _ = s.write_all(&junk).await;
            let _ = s.shutdown().await;
        });
        // 正常连接：坏行 → 错误响应，随后好行仍成功
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"not json\n{\"id\":9,\"op\":\"count\"}\n")
            .await
            .unwrap();
        s.shutdown().await.unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        let lines: Vec<&str> = std::str::from_utf8(&out)
            .unwrap()
            .trim()
            .split('\n')
            .collect();
        assert_eq!(lines.len(), 2);
        let bad: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(bad["ok"], false);
        let good: Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(good["ok"], true);
        flood.await.unwrap();
        assert_eq!(stats.accepted.load(Ordering::Relaxed), 1);
        assert_eq!(stats.dropped.load(Ordering::Relaxed), 1);
        assert!(stats.connections.load(Ordering::Relaxed) >= 2);
        task.abort();
    }

    /// 黄金回放（tests/replay/db/*）：c2s 字节流重放到 TCP 服务，
    /// s2c 逐行 JSON 语义比对（键序无关；id/时间戳均请求侧固定，确定性）。
    async fn replay_session(file: &str, link: DbLink, seed_account: bool) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/replay/db")
            .join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        let mut c2s = Vec::new();
        let mut expect: Vec<Value> = Vec::new();
        for line in text.lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            if v["type"] == "meta" {
                continue;
            }
            let bytes = hex_decode(v["hex"].as_str().unwrap());
            if v["dir"] == "c2s" {
                c2s.extend_from_slice(&bytes);
            } else {
                for l in String::from_utf8(bytes).unwrap().trim().split('\n') {
                    expect.push(serde_json::from_str(l).unwrap());
                }
            }
        }
        let svc = svc().await;
        if seed_account {
            // m2 会话前置：账号 id=1（与录制时一致）
            svc.accounts()
                .create(NewAccount {
                    name: "hero",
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
        }
        let srv = LinkServer::bind("127.0.0.1:0", link, svc).await.unwrap();
        let addr = srv.local_addr().unwrap();
        let task = tokio::spawn(srv.serve());
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(&c2s).await.unwrap();
        s.shutdown().await.unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        let got: Vec<Value> = std::str::from_utf8(&out)
            .unwrap()
            .trim()
            .split('\n')
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(got.len(), expect.len(), "response count mismatch in {file}");
        for (g, e) in got.iter().zip(expect.iter()) {
            assert_eq!(g, e, "response mismatch in {file}");
        }
        task.abort();
    }

    fn hex_decode(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn replay_db_login_register() {
        replay_session("0001_login_register.jsonl", DbLink::Login, false).await;
    }

    #[tokio::test]
    async fn replay_db_m2_char() {
        replay_session("0002_m2_char.jsonl", DbLink::M2, true).await;
    }
}
