//! LFM2 `LogDataServer.exe` 在线 UDP 日志报文兼容（docs/protocol/log.md §1.3）。
//!
//! 净室纪律（ADR-0001）：仅依据可观察格式与二进制偏移证据独立实现，不含原版代码或日志样本。
//!
//! 实证证据（`LogDataServer.exe`）：
//! - 窗体字段表 `+0x304` 对应 `IdUDPServerLog`（`TIdUDPServer`），`DefaultPort` 由 ini `Port`
//!   （默认 10000）在启动定时器 `0x4dea14` 经 `0x47236c` 写入组件端口；**监听协议为 UDP，非 TCP**。
//! - `OnUDPRead` 事件绑定 `0x4ded78`（DFM 事件名 `IdUDPServerLogUDPRead`）：回调直接把收到的
//!   `TStream` 原始字节按长度读成字符串，放入 `+0x334` 队列，无任何包头或长度前缀。
//! - 落盘函数 `0x4ddec4`（`WriteLogFile`）对队列字符串连续 15 次调用 `0x47b264`（按 `\t` 取下一个
//!   非空 token，跳过连续前导 `\t`；无更多 token 时返回空串），余串继续下一轮；字段映射：
//!   `t1`（不落盘前缀段）、`t2`→field0、`t3`→field1、`t4`→ident（`StrToIntDef(...,0)`，为 0 丢弃整条）、
//!   `t5`→map、`t6`→x（默认 -1）、`t7`→y（默认 -1）、`t8`→char、`t9`→tag（默认 0，超 0..6 归 0）、
//!   `t10`→target、`t11`→v1（默认 -1）、`t12`→param、`t13`→v2（默认 -1）、`t14`→v3（默认 -1）、
//!   `t15`→message；`TDateTime` 由服务端写盘时取当前时间（`0x40b1a0` `Now`）。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::net::UdpSocket;

use crate::nlf::NlfRecord;
use crate::store::LogStore;

/// 报文解析/入库错误。
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum Lfm2UdpError {
    /// `ident == 0`：原版 `WriteLogFile` 在 `0x4de42f..0x4de431` 直接跳过。
    #[error("ident is zero (dropped by LFM2 WriteLogFile rule)")]
    ZeroIdent,
    #[error("timestamp out of range")]
    InvalidTimestamp,
    #[error("store insert failed: {0}")]
    Store(String),
}

fn parse_delphi_int_raw(s: &str) -> Option<i64> {
    let t = s.trim_matches(|c: char| c.is_ascii_whitespace());
    if t.is_empty() {
        return None;
    }
    let (neg, body) = if let Some(rest) = t.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = t.strip_prefix('+') {
        (false, rest)
    } else {
        (false, t)
    };
    if body.is_empty() {
        return None;
    }
    let (radix, digits) = if let Some(h) = body.strip_prefix('$') {
        (16, h)
    } else if let Some(h) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        (16, h)
    } else {
        (10, body)
    };
    if digits.is_empty() {
        return None;
    }
    let mag = u64::from_str_radix(digits, radix).ok()?;
    if neg {
        if mag > (1u64 << 63) {
            None
        } else {
            Some(mag.wrapping_neg() as i64)
        }
    } else {
        i64::try_from(mag).ok()
    }
}

fn str_to_i32_def(s: &str, default: i32) -> i32 {
    parse_delphi_int_raw(s)
        .and_then(|v| i32::try_from(v).ok())
        .unwrap_or(default)
}

fn str_to_i64_def(s: &str, default: i64) -> i64 {
    parse_delphi_int_raw(s).unwrap_or(default)
}

/// 与原版落盘一致：GBK 编码后截断到 200 字节（`0x4de626` 等 `0xc8` 上限），不切断多字节汉字。
fn truncate_lfm2_str(s: String) -> String {
    let mut len = 0usize;
    for ch in s.chars() {
        let mut tmp = [0u8; 4];
        let utf8 = ch.encode_utf8(&mut tmp);
        let (b, _, had_errors) = encoding_rs::GBK.encode(utf8);
        let w = if had_errors { 1 } else { b.len() };
        if len + w > crate::nlf::MAX_NLF_STR_BYTES {
            break;
        }
        len += w;
    }
    if len == s.len() {
        s
    } else {
        // 边界按字符数而不是字节数定位：逐字符累计直到 GBK 长度达到 len
        let mut out = String::new();
        let mut gbk_len = 0usize;
        for ch in s.chars() {
            let mut tmp = [0u8; 4];
            let utf8 = ch.encode_utf8(&mut tmp);
            let (b, _, had_errors) = encoding_rs::GBK.encode(utf8);
            let w = if had_errors { 1 } else { b.len() };
            if gbk_len + w > crate::nlf::MAX_NLF_STR_BYTES {
                break;
            }
            gbk_len += w;
            out.push(ch);
        }
        out
    }
}

/// 对应 `0x47b264`：跳过连续 `\t` 取下一个非空段，余串写回 `work`（字符串字段不 trim）。
fn next_tab_token(work: &mut String) -> String {
    let s = work.as_str();
    let mut start = 0usize;
    let mut in_tok = false;
    let mut tok_end = s.len();
    let mut rest_start = s.len();
    for (i, ch) in s.char_indices() {
        if ch == '\t' {
            if in_tok {
                tok_end = i;
                rest_start = i + 1; // UTF-8 中 '\t' 恒为 1 字节
                break;
            }
            start = i + 1;
        } else if !in_tok {
            in_tok = true;
            start = i;
        }
    }
    if !in_tok {
        work.clear();
        return String::new();
    }
    let token = s[start..tok_end].to_string();
    work.drain(..rest_start);
    token
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 解析一帧原版 UDP 日志报文（裸 GBK、`\t` 分隔、无包头）为 `.nlf` 同构记录。
/// `now_unix_secs` 作为落盘时刻（对应原版写盘 `Now`）。
pub fn parse_lfm2_datagram(payload: &[u8], now_unix_secs: i64) -> Result<NlfRecord, Lfm2UdpError> {
    let (decoded, _, _) = encoding_rs::GBK.decode(payload);
    let mut rest = decoded.into_owned();

    let _t1_prefix = next_tab_token(&mut rest);
    let field0 = str_to_i32_def(&next_tab_token(&mut rest), 0) as u32;
    let field1 = str_to_i32_def(&next_tab_token(&mut rest), 0) as u32;
    let ident = str_to_i32_def(&next_tab_token(&mut rest), 0) as u32;
    if ident == 0 {
        return Err(Lfm2UdpError::ZeroIdent);
    }
    let map = truncate_lfm2_str(next_tab_token(&mut rest));
    let x = str_to_i32_def(&next_tab_token(&mut rest), -1);
    let y = str_to_i32_def(&next_tab_token(&mut rest), -1);
    let char_name = truncate_lfm2_str(next_tab_token(&mut rest));
    let raw_tag = str_to_i32_def(&next_tab_token(&mut rest), 0) as u8;
    let tag = if raw_tag > 6 { 0 } else { raw_tag };
    let target = truncate_lfm2_str(next_tab_token(&mut rest));
    let value1 = str_to_i64_def(&next_tab_token(&mut rest), -1);
    let param = truncate_lfm2_str(next_tab_token(&mut rest));
    let value2 = str_to_i64_def(&next_tab_token(&mut rest), -1);
    let value3 = str_to_i64_def(&next_tab_token(&mut rest), -1);
    let message = truncate_lfm2_str(next_tab_token(&mut rest));

    let date_time = now_unix_secs as f64 / 86_400.0 + 25_569.0;
    NlfRecord::unix_secs(date_time).map_err(|_| Lfm2UdpError::InvalidTimestamp)?;
    Ok(NlfRecord {
        field0,
        field1,
        ident,
        map,
        x,
        y,
        char_name,
        tag,
        target,
        value1,
        param,
        value2,
        value3,
        message,
        date_time,
    })
}

/// 接收统计。
#[derive(Debug, Default)]
pub struct Lfm2UdpStats {
    pub datagrams: AtomicU64,
    pub accepted: AtomicU64,
    pub dropped: AtomicU64,
}

/// 原版 `LogDataServer` UDP 日志接收器（入库为 OpenM2 `LogStore`）。
pub struct Lfm2UdpReceiver {
    socket: UdpSocket,
    store: LogStore,
    stats: Arc<Lfm2UdpStats>,
}

impl Lfm2UdpReceiver {
    pub async fn bind(addr: &str, store: LogStore) -> std::io::Result<Self> {
        Ok(Self {
            socket: UdpSocket::bind(addr).await?,
            store,
            stats: Arc::new(Lfm2UdpStats::default()),
        })
    }

    pub fn local_addr(&self) -> std::io::Result<std::net::SocketAddr> {
        self.socket.local_addr()
    }

    pub fn stats(&self) -> Arc<Lfm2UdpStats> {
        self.stats.clone()
    }

    /// 服务循环（UDP 单数据报对应一条日志记录；无应答回包，与原版一致）。
    pub async fn serve(self) -> std::io::Result<()> {
        let mut buf = vec![0u8; 65_536];
        loop {
            let (n, _) = self.socket.recv_from(&mut buf).await?;
            self.stats.datagrams.fetch_add(1, Ordering::Relaxed);
            if n == 0 {
                self.stats.dropped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let result = parse_lfm2_datagram(&buf[..n], current_unix_secs()).and_then(|rec| {
                rec.to_log_record()
                    .map_err(|e| Lfm2UdpError::Store(e.to_string()))
            });
            match result {
                Ok(lr) => match self.store.insert(&lr).await {
                    Ok(_) => {
                        self.stats.accepted.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(_) => {
                        self.stats.dropped.fetch_add(1, Ordering::Relaxed);
                    }
                },
                Err(_) => {
                    self.stats.dropped.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nlf::parse_nlf;
    use crate::store::LogQuery;

    fn gbk(s: &str) -> Vec<u8> {
        let (cow, _, _) = encoding_rs::GBK.encode(s);
        cow.into_owned()
    }

    fn build_datagram(fields: &[&str]) -> Vec<u8> {
        gbk(&fields.join("\t"))
    }

    #[test]
    fn next_token_matches_skip_empty_and_tail_semantics() {
        let mut w = "a\t\tb\t".to_string();
        assert_eq!(next_tab_token(&mut w), "a");
        assert_eq!(next_tab_token(&mut w), "b");
        assert_eq!(next_tab_token(&mut w), "");
        assert_eq!(w, "");

        let mut lead = "\t\tfoo\tbar".to_string();
        assert_eq!(next_tab_token(&mut lead), "foo");
        assert_eq!(next_tab_token(&mut lead), "bar");
        assert_eq!(lead, "");

        let mut tail = "\t\ttail_no_tab".to_string();
        assert_eq!(next_tab_token(&mut tail), "tail_no_tab");
        assert_eq!(tail, "");

        // 字段内部空白不 trim
        let mut sp = "  padded \tx".to_string();
        assert_eq!(next_tab_token(&mut sp), "  padded ");
    }

    #[test]
    fn parses_full_15_fields_with_exact_mapping_and_roundtrip_nlf() {
        let fields = [
            "SRV1",         // t1 未落盘前缀
            "12",           // field0
            "34",           // field1
            "57",           // ident
            "n0139",        // map
            "18",           // x
            "29",           // y
            "角色甲",       // char
            "3",            // tag
            "金币",         // target
            "5000",         // value1
            "detail",       // param
            "-20",          // value2
            "7",            // value3
            "获得金币说明", // message
        ];
        let payload = build_datagram(&fields);
        let rec = parse_lfm2_datagram(&payload, 1_767_355_200).unwrap();
        assert_eq!(rec.field0, 12);
        assert_eq!(rec.field1, 34);
        assert_eq!(rec.ident, 57);
        assert_eq!(rec.map, "n0139");
        assert_eq!(rec.x, 18);
        assert_eq!(rec.y, 29);
        assert_eq!(rec.char_name, "角色甲");
        assert_eq!(rec.tag, 3);
        assert_eq!(rec.target, "金币");
        assert_eq!(rec.value1, 5000);
        assert_eq!(rec.param, "detail");
        assert_eq!(rec.value2, -20);
        assert_eq!(rec.value3, 7);
        assert_eq!(rec.message, "获得金币说明");
        assert_eq!(NlfRecord::unix_secs(rec.date_time).unwrap(), 1_767_355_200);

        // 编码成 .nlf 后可被现有解析器完整解析回同一结构
        let bytes = rec.to_bytes().unwrap();
        assert_eq!(parse_nlf(&bytes).unwrap(), vec![rec.clone()]);
        let lr = rec.to_log_record().unwrap();
        assert!(lr.validate().is_ok());
    }

    #[test]
    fn applies_original_numeric_defaults_tag_clamp_and_zero_ident_drop() {
        // 数值字段非法 / tag 越界 / 缺尾部 token（不足 15 段时余串为空）
        let fields = [
            "P",
            "bad0",
            "0x10",
            "71",
            "map0",
            "badx",
            "99999999999999999999",
            "c",
            "9",
            "t",
            "noti64",
            "p",
            "badv2",
            "-9223372036854775808",
        ];
        let payload = build_datagram(&fields);
        let rec = parse_lfm2_datagram(&payload, 1_767_355_200).unwrap();
        assert_eq!(rec.field0, 0);
        assert_eq!(rec.field1, 16); // Delphi Val 支持 $/0x 十六进制兼容
        assert_eq!(rec.ident, 71);
        assert_eq!(rec.x, -1);
        assert_eq!(rec.y, -1);
        assert_eq!(rec.tag, 0); // 9 > 6 -> 0
        assert_eq!(rec.value1, -1);
        assert_eq!(rec.value2, -1);
        assert_eq!(rec.value3, i64::MIN);
        assert_eq!(rec.message, ""); // 第 15 段缺失 -> 空串

        // tag 负值经 u8 截断后 >6 -> 0；tag=6 保留
        let mut f2 = [
            "P", "0", "0", "71", "m", "0", "0", "c", "-1", "t", "0", "p", "0", "0", "m",
        ]
        .map(str::to_string);
        assert_eq!(
            parse_lfm2_datagram(
                &build_datagram(&f2.iter().map(String::as_str).collect::<Vec<_>>()),
                100
            )
            .unwrap()
            .tag,
            0
        );
        f2[8] = "6".into();
        let refs: Vec<&str> = f2.iter().map(String::as_str).collect();
        assert_eq!(
            parse_lfm2_datagram(&build_datagram(&refs), 100)
                .unwrap()
                .tag,
            6
        );

        // ident=0 或不足字段 -> ZeroIdent 丢弃
        let zero_id = build_datagram(&["P", "0", "0", "0", "m"]);
        assert_eq!(
            parse_lfm2_datagram(&zero_id, 100),
            Err(Lfm2UdpError::ZeroIdent)
        );
        assert_eq!(
            parse_lfm2_datagram(b"only_prefix", 100),
            Err(Lfm2UdpError::ZeroIdent)
        );
    }

    #[test]
    fn truncates_strings_to_200_gbk_bytes_without_splitting_hanzi() {
        // 60 个汉字 = 120 GBK 字节；再加 90 个 ASCII = 210 字节，应截断到恰好 200 字节
        let long_s = format!("{}{}", "汉".repeat(60), "a".repeat(90));
        let long_map = "图".repeat(120); // 240 GBK 字节 -> 截断为 100 个汉字 = 200 字节
        let fields = [
            "P",
            "0",
            "0",
            "53",
            long_map.as_str(),
            "1",
            "2",
            long_s.as_str(),
            "1",
            long_s.as_str(),
            "0",
            long_s.as_str(),
            "0",
            "0",
            long_s.as_str(),
        ];
        let rec = parse_lfm2_datagram(&build_datagram(&fields), 1_000).unwrap();
        assert_eq!(rec.map.chars().count(), 100);
        let (gbk, _, _) = encoding_rs::GBK.encode(&rec.char_name);
        assert_eq!(gbk.len(), 200);
        assert_eq!(gbk.len() % 2, 0);
        assert!(rec.to_bytes().is_ok());
    }

    #[test]
    fn collapses_consecutive_tabs_like_original_next_token() {
        // 连续 tab 被跳过：空字段不产出空 token，后续 token 依次前移（原版 0x47b264 行为）
        let fields = ["P", "1", "2", "53", "", "10"];
        let rec = parse_lfm2_datagram(&build_datagram(&fields), 1_000).unwrap();
        assert_eq!(rec.map, "10"); // 空 map 段被跳过，x 的 "10" 补位进 map
        assert_eq!(rec.x, -1);
    }

    #[tokio::test]
    async fn udp_receiver_end_to_end_stores_valid_and_drops_zero_ident() {
        let store = LogStore::open_memory().await.unwrap();
        let rx = Lfm2UdpReceiver::bind("127.0.0.1:0", store.clone())
            .await
            .unwrap();
        let addr = rx.local_addr().unwrap();
        let stats = rx.stats();
        let task = tokio::spawn(rx.serve());

        let sender = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let ok_dg = build_datagram(&[
            "M2",
            "0",
            "0",
            "71",
            "n0",
            "287",
            "616",
            "玩家A",
            "1",
            "acct_1",
            "0",
            "127.0.0.1",
            "0",
            "0",
            "登录成功",
        ]);
        let bad_dg = build_datagram(&["M2", "0", "0", "0", "n0"]);
        sender.send_to(&ok_dg, addr).await.unwrap();
        sender.send_to(&bad_dg, addr).await.unwrap();
        sender.send_to(&[], addr).await.unwrap();

        for _ in 0..100 {
            if stats.datagrams.load(Ordering::Relaxed) >= 3 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        // 等 SQLite 写入落盘完成
        for _ in 0..50 {
            if stats.accepted.load(Ordering::Relaxed) >= 1
                && stats.dropped.load(Ordering::Relaxed) >= 2
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(stats.datagrams.load(Ordering::Relaxed), 3);
        assert_eq!(stats.accepted.load(Ordering::Relaxed), 1);
        assert_eq!(stats.dropped.load(Ordering::Relaxed), 2);
        let rows = store.query(&LogQuery::default()).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].category, "login");
        assert_eq!(rows[0].account, "acct_1");
        assert_eq!(rows[0].char, "玩家A");
        task.abort();
    }
}
