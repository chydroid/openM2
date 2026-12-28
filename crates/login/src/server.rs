//! LoginSrv 5500 网络服务端（login.md §3/§6/§7，黄金回放 0002/0003 布局）。
//!
//! 线格式证据：
//! - 网关→LoginSrv：`%O<cid>/<ip>/<ip>$` 建链、`%A<cid>/#1<22字符头><正文>!$` 数据、
//!   `%X<cid>$` 断链；同时兼容客户端直连 `#<22字符头><正文>!`。
//! - LoginSrv→网关：`%<cid>/#<22字符头><MSB 6-bit 正文>!$`（ForwardGate `gateway_unwrap`
//!   剥出 `<inner>` 后补 `#`/`!` 投递给客户端，与 `tests/replay/login/0002`/`0003` 一致）。
//! - 消息头 22 字符为 MSB-first 6-bit（`MessageHeader::encode`）；正文亦按 MSB-first
//!   6-bit 编码（0002/0003 实测，区别于 greeting 的 LSB-first）。

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use openm2_db::{Account, AccountExt};
use openm2_proto::{MessageHeader, VersionCheck, encode_header_6bit};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::error::LoginError;
use crate::ids::IdsService;
use crate::policy::Registration;
use crate::service::LoginService;

/// 已确证上行 ident（login.md §3 分发表与 §7 Q2 实机闭环）。
pub const CM_PROTOCOL: u16 = 2000;
pub const CM_IDPASSWORD_LOGIN: u16 = 2001;
pub const CM_ADDNEWUSER: u16 = 2002;
pub const CM_UPDATEUSER: u16 = 2004;
pub const CM_SLOT_PASSWORD: u16 = 2006;
pub const CM_SELECTSERVER: u16 = 2008;
pub const CM_IDCARD: u16 = 2009;
pub const CM_GETBACKPASSWORD: u16 = 2010;

/// 已确证下行 ident。
pub const SM_PROTOCOL_REJECT: u16 = 501;
pub const SM_PROTOCOL_ACCEPT: u16 = 502;
pub const SM_NEWID_SUCCESS: u16 = 504;
pub const SM_NEWID_FAIL: u16 = 505;
pub const SM_GETBACK_FAIL: u16 = 509;
pub const SM_SELECTSERVER_INFO: u16 = 529;
pub const SM_ACCOUNT_INFO: u16 = 531;
pub const SM_CERTIFICATION_FAIL: u16 = 503;
pub const SM_SLOT_PASSWORD_RESULT: u16 = 2012;
pub const SM_IDCARD_RESULT: u16 = 2014;
pub const SM_LOGIN_READY: u16 = 8889;

const HEADER_CHARS: usize = 22;
/// `2002` 第一段 `b1`（159B 槽结构体）编码后的字符数（录制脚本 `msb(b1)[:214]`）。
const B1_ENC_CHARS: usize = 214;

/// LoginSrv 网络服务配置。
#[derive(Debug, Clone)]
pub struct LoginServerConfig {
    pub listen: String,
    /// 最低客户端版本号（`2000` 的 `recog < min_client_version` 回 501，否则 502）。
    pub min_client_version: i32,
    /// `%O` 建链后是否主动下发 `2008(w_b=257)` 通知（0002 录制中有，0003 中无；
    /// 默认关闭以保持确定性的请求-响应序列）。
    pub send_open_notice: bool,
    /// 选服信息 `529` 正文 `server_name/<group>/` 中的区服组槽。
    pub server_group: String,
}

impl Default for LoginServerConfig {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1:5500".to_string(),
            min_client_version: 0,
            send_open_notice: false,
            server_group: "0".to_string(),
        }
    }
}

/// 运行中的 LoginServer 句柄；`shutdown` 停止 accept 循环。
pub struct LoginServerHandle {
    pub local_addr: SocketAddr,
    join: tokio::task::JoinHandle<()>,
}

impl LoginServerHandle {
    pub async fn shutdown(self) {
        self.join.abort();
        let _ = self.join.await;
    }
}

/// LoginSrv 5500 服务端：共享 `LoginService` 与同进程 `IdsService`（登录成功写认证标记）。
pub struct LoginServer {
    cfg: LoginServerConfig,
    svc: Arc<LoginService>,
    ids: Option<IdsService>,
}

struct ServerShared {
    cfg: LoginServerConfig,
    svc: Arc<LoginService>,
    ids: Option<IdsService>,
    /// 当前在线账号 → 占用该账号的连接键（`%X`/EOF 时释放，避免跨连接误删）。
    online: Mutex<HashMap<String, u64>>,
    /// 同种敏感操作限频（按操作类型独立计时：注册与登录互不阻塞）。
    last_op: Mutex<HashMap<(String, u16), u64>>,
}

struct ConnState {
    cid: u32,
    ip: String,
    authed: Option<String>,
    session_key: u64,
}

impl LoginServer {
    pub fn new(cfg: LoginServerConfig, svc: Arc<LoginService>, ids: Option<IdsService>) -> Self {
        Self { cfg, svc, ids }
    }

    pub async fn bind(&self) -> std::io::Result<LoginServerHandle> {
        let listener = TcpListener::bind(&self.cfg.listen).await?;
        let local_addr = listener.local_addr()?;
        let shared = Arc::new(ServerShared {
            cfg: self.cfg.clone(),
            svc: self.svc.clone(),
            ids: self.ids.clone(),
            online: Mutex::new(HashMap::new()),
            last_op: Mutex::new(HashMap::new()),
        });
        let join = tokio::spawn(async move {
            loop {
                let Ok((stream, peer)) = listener.accept().await else {
                    break;
                };
                let srv = shared.clone();
                tokio::spawn(async move {
                    let _ = handle_socket(stream, peer, srv).await;
                });
            }
        });
        Ok(LoginServerHandle { local_addr, join })
    }
}

impl ServerShared {
    fn release_conn(&self, conn: &mut ConnState) {
        if let Some(acct) = conn.authed.take() {
            let mut online = self.online.lock().unwrap();
            if online.get(&acct) == Some(&conn.session_key) {
                online.remove(&acct);
            }
        }
    }

    fn mark_online(&self, account: &str, conn: &mut ConnState) {
        self.online
            .lock()
            .unwrap()
            .insert(account.to_string(), conn.session_key);
        conn.authed = Some(account.to_string());
        if let Some(ids) = &self.ids {
            ids.certify_account(account);
        }
    }

    fn check_op_rate(&self, account: &str, ident: u16, now_ms: u64) -> bool {
        let window = self.svc.config().op_interval_ms;
        if window == 0 {
            return true;
        }
        let mut map = self.last_op.lock().unwrap();
        if let Some(&last) = map.get(&(account.to_string(), ident))
            && now_ms.saturating_sub(last) < window
        {
            return false;
        }
        map.insert((account.to_string(), ident), now_ms);
        true
    }

    /// 处理一条内层消息（`22字符头 + 正文文本`），返回 0..N 条待发送的完整响应帧。
    async fn dispatch(
        &self,
        conn: &mut ConnState,
        inner: &[u8],
        gateway_framed: bool,
    ) -> Vec<Vec<u8>> {
        if inner.len() < HEADER_CHARS {
            return Vec::new();
        }
        let Ok(head_str) = std::str::from_utf8(&inner[..HEADER_CHARS]) else {
            return Vec::new();
        };
        let Ok(hdr) = MessageHeader::decode(head_str) else {
            return Vec::new();
        };
        let body_text = std::str::from_utf8(&inner[HEADER_CHARS..]).unwrap_or("");
        let body = msb_decode(body_text);
        let now_ms = now_millis();
        let mut out = Vec::new();

        let mut push =
            |ident: u16, recog: i32, param: i32, w_a: u16, w_b: u16, w_c: u16, payload: &[u8]| {
                out.push(make_downstream(
                    conn.cid,
                    gateway_framed,
                    MessageHeader {
                        recog,
                        param,
                        ident,
                        w_a,
                        w_b,
                        w_c,
                    },
                    payload,
                ));
            };

        match hdr.ident {
            CM_PROTOCOL => {
                let vc = VersionCheck {
                    min_client_version: self.cfg.min_client_version,
                };
                let ident = vc.decide(hdr.recog);
                push(ident, 0, 0, 0, 0, 0, b"");
            }
            CM_ADDNEWUSER => {
                let (b1, b2) = decode_reg_halves(body_text);
                let account = pascal_at(&b1, 0, 10);
                if !self.check_op_rate(&account, CM_ADDNEWUSER, now_ms) {
                    push(SM_NEWID_FAIL, 0, 3, 0, 0, 0, b"");
                    return out;
                }
                match self.handle_register(&b1, &b2, &conn.ip).await {
                    Ok(()) => push(SM_NEWID_SUCCESS, 0, 0, 0, 0, 0, b""),
                    Err(LoginError::Validation(code)) => push(SM_NEWID_FAIL, 0, code, 0, 0, 0, b""),
                    Err(LoginError::RegistrationDisabled) => {
                        push(SM_NEWID_FAIL, 0, -1, 0, 0, 0, b"")
                    }
                    Err(LoginError::RateLimited) => push(SM_NEWID_FAIL, 0, 3, 0, 0, 0, b""),
                    Err(_) => push(SM_NEWID_FAIL, 0, 0, 0, 0, 0, b""),
                }
            }
            CM_IDPASSWORD_LOGIN => {
                let text = String::from_utf8_lossy(&body);
                let Some((account, password)) = text.split_once('/') else {
                    push(SM_CERTIFICATION_FAIL, -1, 0, 0, 0, 0, b"");
                    return out;
                };
                if !self.check_op_rate(account, CM_IDPASSWORD_LOGIN, now_ms) {
                    push(SM_CERTIFICATION_FAIL, 0, 3, 0, 0, 0, b"");
                    return out;
                }
                match self
                    .svc
                    .login_checked(account, password, &conn.ip, now_ms)
                    .await
                {
                    Ok(_) => {
                        if let Ok(acc) = self.svc.store().get_by_name(account).await {
                            let ext = self
                                .svc
                                .store()
                                .get_account_ext(acc.id)
                                .await
                                .unwrap_or_default();
                            let info = build_account_info(&acc, password, &ext);
                            push(SM_ACCOUNT_INFO, 0, 0, 0, 0, 0, &info);
                        }
                        let sel = self.server_info_payload();
                        push(SM_SELECTSERVER_INFO, 0, 0, 0, 0, 1, &sel);
                        push(SM_LOGIN_READY, 0, 0, 0, 0, 0, b"");
                        self.mark_online(account, conn);
                    }
                    Err(LoginError::InvalidCredentials) => {
                        push(SM_CERTIFICATION_FAIL, -1, 0, 0, 0, 0, b"")
                    }
                    Err(LoginError::Banned(until)) => {
                        push(SM_CERTIFICATION_FAIL, -2, until as i32, 0, 0, 0, b"")
                    }
                    Err(LoginError::TooManyErrors) => {
                        push(SM_CERTIFICATION_FAIL, -3, 0, 0, 0, 0, b"")
                    }
                    Err(LoginError::RateLimited) => push(SM_CERTIFICATION_FAIL, 0, 3, 0, 0, 0, b""),
                    Err(_) => push(SM_CERTIFICATION_FAIL, -1, 0, 0, 0, 0, b""),
                }
            }
            CM_SELECTSERVER => {
                if conn.authed.is_some() {
                    let sel = self.server_info_payload();
                    push(SM_SELECTSERVER_INFO, 0, 0, 0, 0, 1, &sel);
                }
            }
            CM_SLOT_PASSWORD => {
                let given = String::from_utf8_lossy(&body);
                let pw = given.split('/').next().unwrap_or("");
                let mut code = 1u16;
                if let Some(acct) = conn.authed.as_deref()
                    && self
                        .svc
                        .store()
                        .verify_password(acct, pw)
                        .await
                        .unwrap_or(false)
                {
                    code = 0;
                }
                push(SM_SLOT_PASSWORD_RESULT, 0, 0, code, 0, 0, b"");
            }
            CM_IDCARD => {
                let given = String::from_utf8_lossy(&body);
                let idcard = given.split('/').next().unwrap_or(given.as_ref()).trim();
                let wa: u16 = if valid_idcard_18(idcard) { 0 } else { 3 };
                push(SM_IDCARD_RESULT, 0, 0, wa, 0, 0, b"");
            }
            CM_UPDATEUSER => {
                let text = String::from_utf8_lossy(&body);
                let parts: Vec<&str> = text.split('/').collect();
                if parts.len() == 3 {
                    match self
                        .svc
                        .change_password(parts[0], parts[1], parts[2], now_ms)
                        .await
                    {
                        Ok(()) => push(SM_PROTOCOL_ACCEPT, 0, 0, 0, 0, 0, b""),
                        Err(_) => push(SM_CERTIFICATION_FAIL, -1, 0, 0, 0, 0, b""),
                    }
                }
            }
            CM_GETBACKPASSWORD => {
                let text = String::from_utf8_lossy(&body);
                let parts: Vec<&str> = text.split('/').collect();
                if parts.len() == 4 {
                    match self
                        .svc
                        .getback_password(parts[0], parts[1], parts[2], parts[3], now_ms)
                        .await
                    {
                        Ok(()) => push(SM_NEWID_SUCCESS, 0, 0, 0, 0, 0, b""),
                        Err(LoginError::Validation(code)) => {
                            push(SM_GETBACK_FAIL, 0, code, 0, 0, 0, b"")
                        }
                        Err(_) => push(SM_GETBACK_FAIL, -1, 0, 0, 0, 0, b""),
                    }
                }
            }
            _ => {}
        }
        out
    }

    fn server_info_payload(&self) -> Vec<u8> {
        format!(
            "{}/{}/",
            self.svc.config().server_name,
            self.cfg.server_group
        )
        .into_bytes()
    }

    async fn handle_register(&self, b1: &[u8], b2: &[u8], ip: &str) -> Result<(), LoginError> {
        // 2002 两段定长 Pascal 槽结构体（0003 录制脚本精确槽位）：
        // b1: 0=账号(10) 11=密码(10) 22=问题1文本(20) 43=答案1(20) 58=生日(20)
        //     73=电话(20) 94=答案2(20) 107=推荐人(20)；b2: 0=quiz2(20)。
        let account = pascal_at(b1, 0, 10);
        let password = pascal_at(b1, 11, 10);
        let quiz1 = pascal_at(b1, 22, 20);
        let answer1 = pascal_at(b1, 43, 20);
        let birthday = pascal_at(b1, 58, 20);
        let phone = pascal_at(b1, 73, 20);
        let answer2 = pascal_at(b1, 94, 20);
        let referrer = pascal_at(b1, 107, 20);
        let quiz2 = match pascal_at(b2, 0, 20) {
            s if s.is_empty() => quiz1.clone(),
            s => s,
        };
        let reg = Registration {
            account: &account,
            password: &password,
            quiz1: &quiz1,
            answer1: &answer1,
            quiz2: &quiz2,
            answer2: &answer2,
        };
        let id = self.svc.register(reg, ip, now_millis()).await?;
        let ext = AccountExt {
            birthday,
            phone,
            quiz2_text: quiz1,
            answer2_ext: answer2,
            referrer,
        };
        self.svc.store().save_account_ext(id, &ext).await?;
        Ok(())
    }
}

fn decode_reg_halves(body_text: &str) -> (Vec<u8>, Vec<u8>) {
    let bytes = body_text.as_bytes();
    if bytes.len() <= B1_ENC_CHARS {
        return (msb_decode(body_text), Vec::new());
    }
    (
        msb_decode(&body_text[..B1_ENC_CHARS]),
        msb_decode(&body_text[B1_ENC_CHARS..]),
    )
}

fn pascal_at(buf: &[u8], off: usize, max_len: usize) -> String {
    if off >= buf.len() {
        return String::new();
    }
    let n = (buf[off] as usize).min(max_len).min(buf.len() - 1 - off);
    String::from_utf8_lossy(&buf[off + 1..off + 1 + n]).into_owned()
}

fn put_pascal(buf: &mut [u8], off: usize, max_len: usize, s: &str) {
    if off >= buf.len() {
        return;
    }
    let n = s.len().min(max_len).min(buf.len() - 1 - off);
    buf[off] = n as u8;
    buf[off + 1..off + 1 + n].copy_from_slice(&s.as_bytes()[..n]);
}

/// 531 账号资料 260B：前 8 个定长 Pascal 槽（前 120 字节）+ 140 个零字节（黄金 0003 实测）。
fn build_account_info(acc: &Account, password: &str, ext: &AccountExt) -> Vec<u8> {
    let mut buf = vec![0u8; 260];
    put_pascal(&mut buf, 0, 10, &acc.name);
    put_pascal(&mut buf, 11, 10, password);
    put_pascal(&mut buf, 22, 20, &ext.quiz2_text);
    put_pascal(&mut buf, 43, 20, &acc.answer1);
    put_pascal(&mut buf, 58, 20, &ext.birthday);
    put_pascal(&mut buf, 73, 20, &ext.phone);
    put_pascal(&mut buf, 94, 20, &ext.answer2_ext);
    put_pascal(&mut buf, 107, 20, &ext.referrer);
    buf
}

fn make_downstream(cid: u32, gateway_framed: bool, hdr: MessageHeader, body: &[u8]) -> Vec<u8> {
    let hs = encode_header_6bit(&hdr.to_bytes());
    let bs = msb_encode(body);
    if gateway_framed {
        format!("%{cid}/#{hs}{bs}!$").into_bytes()
    } else {
        format!("#{hs}{bs}!").into_bytes()
    }
}

fn msb_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 8).div_ceil(6));
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for &b in data {
        acc = (acc << 8) | b as u32;
        bits += 8;
        while bits >= 6 {
            bits -= 6;
            out.push((0x3c + ((acc >> bits) & 0x3f)) as u8 as char);
        }
        acc &= (1u32 << bits) - 1;
    }
    if bits > 0 {
        out.push((0x3c + ((acc << (6 - bits)) & 0x3f)) as u8 as char);
    }
    out
}

fn msb_decode(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 6 / 8);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for c in text.bytes() {
        if !(0x3c..=0x7b).contains(&c) {
            continue;
        }
        acc = (acc << 6) | (c - 0x3c) as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1u32 << bits) - 1;
        }
    }
    out
}

/// 18 位身份证校验（GB 11643 加权 mod 11）。
pub fn valid_idcard_18(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 18 || !b[..17].iter().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let weights = [7u32, 9, 10, 5, 8, 4, 2, 1, 6, 3, 7, 9, 10, 5, 8, 4, 2];
    const CODES: &[u8; 11] = b"10X98765432";
    let sum: u32 = b[..17]
        .iter()
        .zip(weights)
        .map(|(&c, w)| (c - b'0') as u32 * w)
        .sum();
    CODES[(sum % 11) as usize].eq_ignore_ascii_case(&b[17])
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn feed_packets(buf: &mut Vec<u8>) -> Vec<(bool, Vec<u8>)> {
    let mut out = Vec::new();
    loop {
        while matches!(buf.first(), Some(b) if *b != b'%' && *b != b'#') {
            buf.remove(0);
        }
        if buf.is_empty() {
            break;
        }
        if buf[0] == b'%' {
            if let Some(pos) = buf.iter().position(|&b| b == b'$') {
                out.push((true, buf.drain(..=pos).collect()));
                continue;
            }
            if buf.len() > 0x4000 {
                buf.clear();
            }
            break;
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'!') {
            out.push((false, buf.drain(..=pos).collect()));
            continue;
        }
        if buf.len() > 0x2001 {
            buf.clear();
        }
        break;
    }
    out
}

async fn handle_socket(
    stream: TcpStream,
    peer: SocketAddr,
    srv: Arc<ServerShared>,
) -> std::io::Result<()> {
    let (mut rd, mut wr) = stream.into_split();
    let mut next_key = 0u64;
    let mut buf = Vec::new();
    // 网关后端池会在同一 TCP 连接上复用多个 conn_id（`%O` 建链、`%A` 数据、`%X` 断链），
    // 因此按 cid 隔离会话状态；直连 `#…!` 帧使用 cid=0 槽位。
    let mut conns: HashMap<u32, ConnState> = HashMap::new();
    let new_conn = |cid: u32, key: u64| ConnState {
        cid,
        ip: peer.ip().to_string(),
        authed: None,
        session_key: key,
    };
    let mut chunk = [0u8; 8192];
    loop {
        let n = rd.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        for (is_gw, wire) in feed_packets(&mut buf) {
            if is_gw {
                let text = String::from_utf8_lossy(&wire);
                let body = text.trim_end_matches('$');
                let body = body.strip_prefix('%').unwrap_or(body);
                if let Some(rest) = body.strip_prefix('O') {
                    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
                    if digits > 0
                        && let Ok(cid) = rest[..digits].parse::<u32>()
                    {
                        if let Some(mut old) = conns.remove(&cid) {
                            srv.release_conn(&mut old);
                        }
                        next_key = next_key.wrapping_add(1).max(1);
                        let key = next_key.wrapping_add(cid as u64).max(1);
                        conns.insert(cid, new_conn(cid, key));
                        if srv.cfg.send_open_notice {
                            let pkt = make_downstream(
                                cid,
                                true,
                                MessageHeader {
                                    w_b: 257,
                                    w_c: 1,
                                    ..MessageHeader::new(2008)
                                },
                                b"",
                            );
                            wr.write_all(&pkt).await?;
                        }
                    }
                    continue;
                }
                if let Some(rest) = body.strip_prefix('X') {
                    if let Ok(cid) = rest.parse::<u32>()
                        && let Some(mut closed) = conns.remove(&cid)
                    {
                        srv.release_conn(&mut closed);
                    }
                    continue;
                }
            }
            let cid_opt = if is_gw {
                openm2_proto::gateway_unwrap(&wire).map(|(c, _)| c)
            } else {
                Some(0)
            };
            let Some(cid) = cid_opt else { continue };
            conns.entry(cid).or_insert_with(|| {
                next_key = next_key.wrapping_add(1).max(1);
                let key = next_key.wrapping_add(cid as u64).max(1);
                new_conn(cid, key)
            });
            let inner: Vec<u8> = if is_gw {
                openm2_proto::gateway_unwrap(&wire)
                    .map(|(_, inner)| inner)
                    .unwrap_or_default()
            } else {
                wire[1..wire.len() - 1].to_vec()
            };
            let replies = match conns.get_mut(&cid) {
                Some(conn) => srv.dispatch(conn, &inner, is_gw).await,
                None => Vec::new(),
            };
            for pkt in replies {
                wr.write_all(&pkt).await?;
            }
        }
    }
    for (_, mut c) in conns {
        srv.release_conn(&mut c);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_db::AccountStore;
    use openm2_login_test_support::test_config;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    mod openm2_login_test_support {
        pub fn test_config() -> crate::LoginConfig {
            crate::LoginConfig {
                op_interval_ms: 0,
                server_name: "OpenM2Test".to_string(),
                ..Default::default()
            }
        }
    }

    fn reg_packet(cid: u32) -> Vec<u8> {
        let mut b1 = vec![0u8; 160];
        let mut b2 = vec![0u8; 101];
        put_pascal(&mut b1, 0, 10, "u770301");
        put_pascal(&mut b1, 11, 10, "test1234");
        put_pascal(&mut b1, 22, 20, "question1");
        put_pascal(&mut b1, 43, 20, "answer1");
        put_pascal(&mut b1, 58, 20, "19900101");
        put_pascal(&mut b1, 73, 20, "13800138000");
        put_pascal(&mut b1, 94, 20, "answer2");
        put_pascal(&mut b1, 107, 20, "ref123");
        put_pascal(&mut b2, 0, 20, "quiz1");
        put_pascal(&mut b2, 45, 20, "19900101");
        let body = format!("{}{}", msb_encode(&b1), msb_encode(&b2));
        let hdr = MessageHeader::new(2002).encode();
        format!("%A{cid}/#1{hdr}{body}!$").into_bytes()
    }

    fn frame(cid: u32, ident: u16, body: &str) -> String {
        let hdr = MessageHeader::new(ident).encode();
        format!("%{cid}/#{hdr}{}!$", msb_encode(body.as_bytes()))
    }

    #[tokio::test]
    async fn register_login_select_matches_golden_0003_bodies() {
        let store = AccountStore::open_memory().await.unwrap();
        let ids = IdsService::new(store.clone());
        let svc = Arc::new(LoginService::new(store, test_config()));
        let server = LoginServer::new(
            LoginServerConfig {
                listen: "127.0.0.1:0".into(),
                ..Default::default()
            },
            svc,
            Some(ids.clone()),
        );
        let handle = server.bind().await.unwrap();
        let mut s = tokio::net::TcpStream::connect(handle.local_addr)
            .await
            .unwrap();
        s.write_all(b"%O7703/127.0.0.1/127.0.0.1$").await.unwrap();
        s.write_all(&reg_packet(7703)).await.unwrap();
        let login_body = msb_encode(b"u770301/test1234");
        let hdr = MessageHeader::new(2001).encode();
        s.write_all(format!("%A7703/#1{hdr}{login_body}!$").as_bytes())
            .await
            .unwrap();
        s.write_all(format!("%A7703/#1{}!$", MessageHeader::new(2008).encode()).as_bytes())
            .await
            .unwrap();
        let mut acc = Vec::new();
        let mut chunk = vec![0u8; 4096];
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            if let Ok(Ok(n)) =
                tokio::time::timeout(std::time::Duration::from_millis(300), s.read(&mut chunk))
                    .await
            {
                if n == 0 {
                    break;
                }
                acc.extend_from_slice(&chunk[..n]);
                let cur = String::from_utf8_lossy(&acc).into_owned();
                if cur.contains(&frame(7703, 8889, "")) && cur.contains(&frame(7703, 504, "")) {
                    break;
                }
            }
        }
        let text = String::from_utf8_lossy(&acc).into_owned();
        assert!(text.contains(&frame(7703, 504, "")), "504 missing: {text}");
        assert!(
            text.contains(&format!(
                "%7703/#{}{}!$",
                MessageHeader {
                    w_c: 1,
                    ..MessageHeader::new(529)
                }
                .encode(),
                msb_encode(b"OpenM2Test/0/")
            )),
            "529 mismatch: {text}"
        );
        assert!(
            text.contains(&frame(7703, 8889, "")),
            "8889 missing: {text}"
        );
        assert!(ids.is_certified("u770301"));
        handle.shutdown().await;
    }

    #[test]
    fn idcard_checksum_rules() {
        assert!(valid_idcard_18("11010519491231002X"));
        assert!(!valid_idcard_18("1234567"));
        assert!(!valid_idcard_18("110105194912310021"));
    }
}
