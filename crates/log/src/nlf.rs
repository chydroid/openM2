//! LFM2 LogDataServer `.nlf` 落盘二进制格式兼容（F8.1 延后部分补齐；docs/protocol/log.md §1.2）。
//!
//! 净室纪律（ADR-0001）：本模块仅依据「文件可观察字段布局 + 反汇编偏移证据」独立实现，
//! 不复制反编译代码，不包含任何原版日志原文（单元测试全部使用合成数据）。
//!
//! 证据（`LogDataServer.exe` 落盘写入过程）：
//! - 文件名 `BaseDir/YYYY-MM-DD/Log-HHhMMm.nlf`；按记录顺序追加，无文件头、无记录数前缀。
//! - 每条记录定长前缀为 `u32, u32, u32(ident)`，随后 `str(map)`、`i32(x)`、`i32(y)`、
//!   `str(char)`、`u8(tag)`、`str(s2)`、`i64(n1)`、`str(s3)`、`i64(n2)`、`i64(n3)`、
//!   `str(message)`、`f64(TDateTime)`；字符串为 `u32 字节长度 + GBK 字节`，落盘单串上限 200 字节。
//! - `TDateTime` 为 Delphi 纪元（1899-12-30）起算的浮点天数；转换为 Unix 秒（四舍五入到秒）。

use crate::record::LogRecord;
use crate::store::LogStore;

/// `.nlf` 单串落盘最大字节数（写入函数上限 `0xc8`）。
pub const MAX_NLF_STR_BYTES: usize = 200;
/// 单条记录序列化后的字节上限：固定字段 73 字节（含 4 个 `u32` 串长前缀）+ 4×200 字节字符串。
pub const MAX_NLF_RECORD_BYTES: usize = 73 + MAX_NLF_STR_BYTES * 4;

/// Delphi `TDateTime` 纪元（1899-12-30 00:00:00）相对 Unix 纪元的秒数（25569 天）。
pub const DELPHI_EPOCH_UNIX_SECS: i64 = 2_209_161_600;

/// `.nlf` 单条原始记录（字段名与落盘布局一一对应，不臆造 `CM_` 或 ident 常量名）。
#[derive(Debug, Clone, PartialEq)]
pub struct NlfRecord {
    pub field0: u32,
    pub field1: u32,
    /// 日志类型编号（实机样本中出现 53..57、71、72 等；语义按大类映射，不硬编码具体 `CM_` 名称）。
    pub ident: u32,
    pub map: String,
    pub x: i32,
    pub y: i32,
    pub char_name: String,
    pub tag: u8,
    pub target: String,
    pub value1: i64,
    pub param: String,
    pub value2: i64,
    pub value3: i64,
    pub message: String,
    /// Delphi `TDateTime` 原始值（天数）。
    pub date_time: f64,
}

/// `.nlf` 解析/编码错误。
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum NlfError {
    #[error("unexpected EOF at offset {offset} (need {need} more bytes)")]
    UnexpectedEof { offset: usize, need: usize },
    #[error("string too long: {0} bytes (max 200)")]
    StringTooLong(usize),
    #[error("field too long: {0} bytes (max {1})")]
    FieldTooLong(usize, usize),
    #[error("timestamp not representable as Unix time: {0}")]
    InvalidDateTime(f64),
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], NlfError> {
        if self.pos + n > self.buf.len() {
            return Err(NlfError::UnexpectedEof {
                offset: self.pos,
                need: self.pos + n - self.buf.len(),
            });
        }
        let out = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    fn u32(&mut self) -> Result<u32, NlfError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i32(&mut self) -> Result<i32, NlfError> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i64(&mut self) -> Result<i64, NlfError> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn f64(&mut self) -> Result<f64, NlfError> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn str(&mut self) -> Result<String, NlfError> {
        let len = self.u32()? as usize;
        if len > MAX_NLF_STR_BYTES {
            return Err(NlfError::StringTooLong(len));
        }
        let raw = self.take(len)?;
        let (s, _, _) = encoding_rs::GBK.decode(raw);
        Ok(s.into_owned())
    }
}

fn push_str(out: &mut Vec<u8>, s: &str) -> Result<(), NlfError> {
    // `encoding_rs::GBK.encode` 将不可映射字符替换为 NCR（`&#...;`），不适合 ANSI 落盘；
    // 这里对不可映射字符显式替换为单字节 `?`，保证 GBK 字节确定且与 Delphi ANSI 行为一致。
    let mut gbk = Vec::with_capacity(s.len());
    for ch in s.chars() {
        let mut tmp = [0u8; 4];
        let utf8 = ch.encode_utf8(&mut tmp);
        let (b, _, had_errors) = encoding_rs::GBK.encode(utf8);
        if had_errors {
            gbk.push(b'?');
        } else {
            gbk.extend_from_slice(&b);
        }
    }
    if gbk.len() > MAX_NLF_STR_BYTES {
        return Err(NlfError::FieldTooLong(gbk.len(), MAX_NLF_STR_BYTES));
    }
    out.extend_from_slice(&(gbk.len() as u32).to_le_bytes());
    out.extend_from_slice(&gbk);
    Ok(())
}

impl NlfRecord {
    /// 将 `TDateTime`（天数）转换为 Unix 秒。
    pub fn unix_secs(date_time: f64) -> Result<i64, NlfError> {
        if !date_time.is_finite() || !(0.0..=3_000_000.0).contains(&date_time) {
            return Err(NlfError::InvalidDateTime(date_time));
        }
        Ok(((date_time - DELPHI_EPOCH_UNIX_SECS as f64 / 86_400.0) * 86_400.0).round() as i64)
    }

    /// 从字节流解析一条记录，返回记录与消费字节数；流末尾不完整返回 `UnexpectedEof`。
    pub fn from_bytes(buf: &[u8]) -> Result<(Self, usize), NlfError> {
        let mut r = Reader { buf, pos: 0 };
        let field0 = r.u32()?;
        let field1 = r.u32()?;
        let ident = r.u32()?;
        let map = r.str()?;
        let x = r.i32()?;
        let y = r.i32()?;
        let char_name = r.str()?;
        let tag = r.take(1)?[0];
        let target = r.str()?;
        let value1 = r.i64()?;
        let param = r.str()?;
        let value2 = r.i64()?;
        let value3 = r.i64()?;
        let message = r.str()?;
        let date_time = r.f64()?;
        Ok((
            Self {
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
            },
            r.pos,
        ))
    }

    /// 编码为 `.nlf` 二进制记录（往返测试 / 回放构造）。
    pub fn to_bytes(&self) -> Result<Vec<u8>, NlfError> {
        Self::unix_secs(self.date_time)?;
        let mut out = Vec::with_capacity(128);
        out.extend_from_slice(&self.field0.to_le_bytes());
        out.extend_from_slice(&self.field1.to_le_bytes());
        out.extend_from_slice(&self.ident.to_le_bytes());
        push_str(&mut out, &self.map)?;
        out.extend_from_slice(&self.x.to_le_bytes());
        out.extend_from_slice(&self.y.to_le_bytes());
        push_str(&mut out, &self.char_name)?;
        out.push(self.tag);
        push_str(&mut out, &self.target)?;
        out.extend_from_slice(&self.value1.to_le_bytes());
        push_str(&mut out, &self.param)?;
        out.extend_from_slice(&self.value2.to_le_bytes());
        out.extend_from_slice(&self.value3.to_le_bytes());
        push_str(&mut out, &self.message)?;
        out.extend_from_slice(&self.date_time.to_le_bytes());
        Ok(out)
    }

    /// 映射到 OpenM2 结构化日志（`LogRecord`）：
    /// - `ident` 71/72 与 `s3` 含点分 IP 的登录类 → `category="login"`；
    /// - 其余事件按参数归类为 `other`（具名 `ident` 语义未逐条实机核实前不硬编码 `trade`/`gold`）。
    /// - `account`：登录类记录的目标字段多为账号；其它记录 `target` 放入 `extra.target` 以保留语义边界。
    pub fn to_log_record(&self) -> Result<LogRecord, NlfError> {
        let ts = Self::unix_secs(self.date_time)?;
        let is_login_ip = self.param.split('.').count() == 4
            && self.param.split('.').all(|p| p.parse::<u8>().is_ok());
        let (category, account) = if matches!(self.ident, 71 | 72)
            || is_login_ip && self.message.is_empty() && self.value2 == 0
        {
            ("login", self.target.clone())
        } else {
            ("other", String::new())
        };
        let message = if self.message.is_empty() {
            format!(
                "ident={} target={} n=({}, {}, {})",
                self.ident, self.target, self.value1, self.value2, self.value3
            )
        } else {
            self.message.clone()
        };
        Ok(LogRecord {
            ts,
            category: category.to_string(),
            level: "info".into(),
            account,
            char: self.char_name.clone(),
            map: self.map.clone(),
            conn_id: 0,
            message,
            extra: serde_json::json!({
                "source": "nlf",
                "ident": self.ident,
                "tag": self.tag,
                "target": self.target,
                "x": self.x,
                "y": self.y,
                "n1": self.value1,
                "n2": self.value2,
                "n3": self.value3,
                "param": self.param,
            }),
        })
    }
}

/// 解析完整 `.nlf` 文件字节流（严格：截断/非法记录报错，不静默丢弃）。
pub fn parse_nlf(bytes: &[u8]) -> Result<Vec<NlfRecord>, NlfError> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < bytes.len() {
        let (rec, used) = NlfRecord::from_bytes(&bytes[pos..])?;
        out.push(rec);
        pos += used;
    }
    Ok(out)
}

/// 流式 `.nlf` 分帧器：支持任意切片的增量喂入（文件拷贝/网络分包均可用）。
#[derive(Debug, Default)]
pub struct NlfStreamDecoder {
    pending: Vec<u8>,
}

impl NlfStreamDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// 追加一段字节并尽可能多地解出完整记录；残片留待下次 `push`。
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<NlfRecord>, NlfError> {
        self.pending.extend_from_slice(chunk);
        let mut out = Vec::new();
        loop {
            match NlfRecord::from_bytes(&self.pending) {
                Ok((rec, used)) => {
                    self.pending.drain(..used);
                    out.push(rec);
                }
                Err(NlfError::UnexpectedEof { .. })
                    if self.pending.len() <= MAX_NLF_RECORD_BYTES =>
                {
                    break;
                }
                Err(NlfError::UnexpectedEof { .. }) => {
                    return Err(NlfError::UnexpectedEof {
                        offset: self.pending.len(),
                        need: 1,
                    });
                }
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    /// 流结束时仍有未解出的残片则报错（严格完整性）。
    pub fn finish(self) -> Result<(), NlfError> {
        if self.pending.is_empty() {
            Ok(())
        } else {
            Err(NlfError::UnexpectedEof {
                offset: self.pending.len(),
                need: 1,
            })
        }
    }

    /// 便捷方法：解码并写入 OpenM2 SQLite 存储，返回入库条数。
    pub async fn decode_into_store(
        &mut self,
        chunk: &[u8],
        store: &LogStore,
    ) -> Result<usize, NlfError> {
        let recs = self.push(chunk)?;
        let mut n = 0;
        for r in &recs {
            let lr = r.to_log_record()?;
            store
                .insert(&lr)
                .await
                .map_err(|_| NlfError::InvalidDateTime(lr.ts as f64))?;
            n += 1;
        }
        Ok(n)
    }
}

/// 整文件解析并导入 `LogStore`，返回导入条数。
pub async fn import_nlf_into_store(bytes: &[u8], store: &LogStore) -> Result<usize, NlfError> {
    let recs = parse_nlf(bytes)?;
    for r in &recs {
        let lr = r.to_log_record()?;
        store
            .insert(&lr)
            .await
            .map_err(|_| NlfError::InvalidDateTime(lr.ts as f64))?;
    }
    Ok(recs.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_login() -> NlfRecord {
        // 2026-01-02 12:00:00 = Delphi 46024.5
        NlfRecord {
            field0: 0,
            field1: 0,
            ident: 71,
            map: "n0".into(),
            x: 287,
            y: 616,
            char_name: "测试角色甲".into(),
            tag: 1,
            target: "acct_01".into(),
            value1: 0,
            param: "127.0.0.1".into(),
            value2: 0,
            value3: 0,
            message: String::new(),
            date_time: 46_024.5,
        }
    }

    fn sample_event() -> NlfRecord {
        NlfRecord {
            field0: 0,
            field1: 0,
            ident: 57,
            map: "n0139".into(),
            x: 18,
            y: 29,
            char_name: "测试角色乙".into(),
            tag: 3,
            target: "等级".into(),
            value1: 0,
            param: "0".into(),
            value2: 2,
            value3: 1,
            message: String::new(),
            date_time: 46_024.501,
        }
    }

    #[test]
    fn roundtrip_login_and_event_layout_lengths() {
        let r1 = sample_login();
        let b1 = r1.to_bytes().unwrap();
        assert_eq!(b1.len(), 73 + 2 + 10 + 7 + 9);
        let (back, used) = NlfRecord::from_bytes(&b1).unwrap();
        assert_eq!(used, b1.len());
        assert_eq!(back, r1);

        let r2 = sample_event();
        let b2 = r2.to_bytes().unwrap();
        let (back2, _) = NlfRecord::from_bytes(&b2).unwrap();
        assert_eq!(back2, r2);
    }

    #[test]
    fn parse_multi_record_nlf_to_end() {
        let mut blob = sample_login().to_bytes().unwrap();
        blob.extend_from_slice(&sample_event().to_bytes().unwrap());
        let recs = parse_nlf(&blob).unwrap();
        assert_eq!(recs, vec![sample_login(), sample_event()]);
    }

    #[test]
    fn stream_decoder_handles_byte_by_byte_chunks() {
        let mut blob = sample_login().to_bytes().unwrap();
        blob.extend_from_slice(&sample_event().to_bytes().unwrap());
        let mut dec = NlfStreamDecoder::new();
        let mut got = Vec::new();
        for b in &blob {
            got.extend(dec.push(&[*b]).unwrap());
        }
        dec.finish().unwrap();
        assert_eq!(got, vec![sample_login(), sample_event()]);

        let mut bad = NlfStreamDecoder::new();
        let full = sample_login().to_bytes().unwrap();
        assert!(bad.push(&full[..full.len() - 1]).unwrap().is_empty());
        assert!(bad.finish().is_err());
    }

    #[test]
    fn rejects_truncated_oversize_string_and_bad_datetime() {
        let mut b = sample_login().to_bytes().unwrap();
        assert!(matches!(
            NlfRecord::from_bytes(&b[..20]),
            Err(NlfError::UnexpectedEof { .. })
        ));
        // map 长度改为 201 字节
        b[12..16].copy_from_slice(&201u32.to_le_bytes());
        assert_eq!(NlfRecord::from_bytes(&b), Err(NlfError::StringTooLong(201)));

        let mut bad_dt = sample_login();
        bad_dt.date_time = f64::NAN;
        assert!(bad_dt.to_bytes().is_err());
    }

    #[test]
    fn maps_login_fields_to_structured_log_record() {
        let lr = sample_login().to_log_record().unwrap();
        assert_eq!(lr.category, "login");
        assert_eq!(lr.account, "acct_01");
        assert_eq!(lr.char, "测试角色甲");
        assert_eq!(lr.map, "n0");
        // Delphi 46024.5 -> 2026-01-02 12:00:00 UTC -> Unix 秒 = 1767355200
        assert_eq!(lr.ts, 1_767_355_200);
        assert!(lr.validate().is_ok());

        let ev = sample_event().to_log_record().unwrap();
        assert_eq!(ev.category, "other");
        assert_eq!(ev.account, "");
        assert_eq!(ev.extra["target"], "等级");
    }

    #[tokio::test]
    async fn import_into_log_store_persists_and_queryable() {
        let store = LogStore::open_memory().await.unwrap();
        let mut blob = sample_login().to_bytes().unwrap();
        blob.extend_from_slice(&sample_event().to_bytes().unwrap());
        let n = import_nlf_into_store(&blob, &store).await.unwrap();
        assert_eq!(n, 2);
        assert_eq!(store.count().await.unwrap(), 2);
        let q = crate::store::LogQuery {
            category: Some("login".into()),
            ..Default::default()
        };
        let rows = store.query(&q).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].char, "测试角色甲");
    }
}
