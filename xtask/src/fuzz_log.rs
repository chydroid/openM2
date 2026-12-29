//! fuzz-log：日志层确定性模糊测试（BK-01，扩展 fuzz 覆盖到 LFM2 二进制日志解析入口）。
//!
//! 用法：cargo run -p xtask -- fuzz-log [--cases N] [--seed S]
//!
//! 覆盖 `openm2-log` 的解析/编码入口：
//! `NlfRecord::{from_bytes, to_bytes, to_log_record, unix_secs}`、`parse_nlf`、
//! `NlfStreamDecoder::{push, finish}`、`parse_lfm2_datagram`、`LogRecord::{parse_line, to_line}`。
//! 不变量：任意字节/文本不得 panic；合法 `.nlf` 记录 `to_bytes`→`from_bytes` 往返一致；
//! 流式分帧逐字节喂入与整块喂入结果一致；合法 UDP 报文满足 ident/tag/时间戳/字符串长度
//! 约束且可编码为 `.nlf` 往返；合法 `LogRecord` JSON-lines 往返一致。
//! 确定性：xorshift64 PRNG（固定种子），同 seed 输出逐位可复现。

use openm2_log::lfm2_udp::Lfm2UdpError;
use openm2_log::nlf::{
    DELPHI_EPOCH_UNIX_SECS, MAX_NLF_RECORD_BYTES, MAX_NLF_STR_BYTES, NlfError, NlfRecord,
    NlfStreamDecoder, parse_nlf,
};
use openm2_log::{LogRecord, parse_lfm2_datagram};

const DEFAULT_CASES: usize = 5_000;
const DEFAULT_SEED: u64 = 0x5eed_6c6f_6700_0001;
const FIXED_NOW_UNIX_SECS: i64 = 1_767_355_200;

/// 确定性 xorshift64 PRNG。
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn pick(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }

    fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }
}

const STR_TOKENS: &[&str] = &[
    "",
    "a",
    "n0",
    "n0139",
    "127.0.0.1",
    "等级",
    "测试角色甲",
    "获得金币说明",
    "\t",
    " ",
    "$FF",
    "0x10",
    "-9223372036854775808",
    "18446744073709551615",
    "99999999999999999999",
];

const UDP_TOKENS: &[&str] = &[
    "",
    "0",
    "1",
    "-1",
    "6",
    "9",
    "53",
    "57",
    "71",
    "72",
    "$FF",
    "0x10",
    "-9223372036854775808",
    "99999999999999999999",
    "bad",
    "n0139",
    "玩家甲",
    "127.0.0.1",
    "获得金币说明",
    "  padded  ",
    "\t",
];

fn gen_gbk_safe_str(rng: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..rng.pick(12) {
        let tok = STR_TOKENS[rng.pick(STR_TOKENS.len())];
        if s.len() + tok.len() > MAX_NLF_STR_BYTES / 2 {
            break;
        }
        s.push_str(tok);
    }
    s
}

fn gen_bytes(rng: &mut Rng, max_len: usize) -> Vec<u8> {
    let len = rng.pick(max_len + 1);
    (0..len).map(|_| rng.byte()).collect()
}

fn gen_nlf_record(rng: &mut Rng) -> NlfRecord {
    let unix = FIXED_NOW_UNIX_SECS + rng.pick(200_000) as i64;
    NlfRecord {
        field0: rng.next_u64() as u32,
        field1: rng.next_u64() as u32,
        ident: [0, 53, 57, 71, 72, 999][rng.pick(6)],
        map: gen_gbk_safe_str(rng),
        x: rng.next_u64() as i32,
        y: rng.next_u64() as i32,
        char_name: gen_gbk_safe_str(rng),
        tag: rng.byte(),
        target: gen_gbk_safe_str(rng),
        value1: rng.next_u64() as i64,
        param: gen_gbk_safe_str(rng),
        value2: rng.next_u64() as i64,
        value3: rng.next_u64() as i64,
        message: gen_gbk_safe_str(rng),
        date_time: unix as f64 / 86_400.0 + DELPHI_EPOCH_UNIX_SECS as f64 / 86_400.0,
    }
}

fn gen_udp_datagram(rng: &mut Rng) -> Vec<u8> {
    let n = 1 + rng.pick(17);
    let mut fields = Vec::with_capacity(n);
    for _ in 0..n {
        fields.push(UDP_TOKENS[rng.pick(UDP_TOKENS.len())]);
    }
    // 字段值按 GBK 编码（与 LFM2 UDP 报文一致；解码后由 parse_lfm2_datagram 处理）。
    let joined = fields.join("\t");
    let (gbk, _, _) = encoding_rs::GBK.encode(&joined);
    gbk.into_owned()
}

fn assert_nlf_same(a: &NlfRecord, b: &NlfRecord) {
    assert_eq!(a.field0, b.field0);
    assert_eq!(a.field1, b.field1);
    assert_eq!(a.ident, b.ident);
    assert_eq!(a.map, b.map);
    assert_eq!(a.x, b.x);
    assert_eq!(a.y, b.y);
    assert_eq!(a.char_name, b.char_name);
    assert_eq!(a.tag, b.tag);
    assert_eq!(a.target, b.target);
    assert_eq!(a.value1, b.value1);
    assert_eq!(a.param, b.param);
    assert_eq!(a.value2, b.value2);
    assert_eq!(a.value3, b.value3);
    assert_eq!(a.message, b.message);
    assert_eq!(a.date_time.to_bits(), b.date_time.to_bits());
}

fn assert_nlf_invariants(rec: &NlfRecord) {
    assert!(NlfRecord::unix_secs(rec.date_time).is_ok());
    let bytes = rec.to_bytes().expect("valid NlfRecord must encode");
    assert!(bytes.len() <= MAX_NLF_RECORD_BYTES);
    let (back, used) = NlfRecord::from_bytes(&bytes).expect("encoded NlfRecord must parse");
    assert_eq!(used, bytes.len());
    assert_eq!(&back, rec);
    assert_nlf_same(&parse_nlf(&bytes).unwrap()[0], rec);
    let lr = rec
        .to_log_record()
        .expect("valid NlfRecord must map to LogRecord");
    assert!(lr.validate().is_ok());
    let line = lr.to_line();
    assert_eq!(LogRecord::parse_line(&line).unwrap(), lr);
}

fn assert_udp_invariants(rec: &NlfRecord, now: i64) {
    assert_ne!(rec.ident, 0);
    assert!(rec.tag <= 6);
    assert_eq!(NlfRecord::unix_secs(rec.date_time).unwrap(), now);
    for s in [
        &rec.map,
        &rec.char_name,
        &rec.target,
        &rec.param,
        &rec.message,
    ] {
        let mut gbk_len = 0usize;
        for ch in s.chars() {
            let mut tmp = [0u8; 4];
            let (b, _, _) = encoding_rs::GBK.encode(ch.encode_utf8(&mut tmp));
            gbk_len += b.len();
        }
        assert!(gbk_len <= MAX_NLF_STR_BYTES, "UDP 字符串超长: {gbk_len}");
    }
    assert_nlf_invariants(rec);
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Stats {
    inputs: usize,
    nlf_ok: usize,
    nlf_rejected: usize,
    nlf_roundtrips: usize,
    stream_records: usize,
    udp_ok: usize,
    udp_zero_ident: usize,
    udp_invalid_ts: usize,
    udp_roundtrips: usize,
    mutations_ok: usize,
    mutations_rejected: usize,
    log_ok: usize,
    log_rejected: usize,
}

fn exercise(rng: &mut Rng, stats: &mut Stats) {
    stats.inputs += 1;

    // 1) 随机字节：所有二进制入口不得 panic。
    let raw = gen_bytes(rng, 320);
    match NlfRecord::from_bytes(&raw) {
        Ok((rec, used)) => {
            stats.nlf_ok += 1;
            assert!(used <= raw.len());
            let parsed = parse_nlf(&raw[..used]).unwrap();
            assert_eq!(parsed.len(), 1);
            assert_nlf_same(&parsed[0], &rec);
        }
        Err(_) => stats.nlf_rejected += 1,
    }
    let _ = parse_nlf(&raw);
    let mut dec = NlfStreamDecoder::new();
    let _ = dec.push(&raw);

    // 2) 合法 NLF 记录：往返一致 + 流式分帧一致。
    let rec = gen_nlf_record(rng);
    let bytes = rec.to_bytes().expect("generated NlfRecord must encode");
    assert_nlf_invariants(&rec);
    stats.nlf_roundtrips += 1;

    let mut whole = NlfStreamDecoder::new();
    let got_whole = whole.push(&bytes).unwrap();
    whole.finish().unwrap();
    let mut chunked = NlfStreamDecoder::new();
    let mut got_chunked = Vec::new();
    for chunk in bytes.chunks(1 + rng.pick(7)) {
        got_chunked.extend(chunked.push(chunk).unwrap());
    }
    chunked.finish().unwrap();
    assert_eq!(got_whole, got_chunked);
    assert_eq!(got_whole, vec![rec.clone()]);
    stats.stream_records += got_whole.len();

    // 3) 合法 NLF 字节变异：截断/位翻转/串长字段篡改/日期篡改，均不得 panic；
    //    成功解析出的记录仍须满足编码与映射不变量。
    let mut mutated = bytes.clone();
    match rng.pick(4) {
        0 => mutated.truncate(rng.pick(mutated.len() + 1)),
        1 => {
            let i = rng.pick(mutated.len());
            mutated[i] ^= 1u8 << rng.pick(8);
        }
        2 => {
            // 第 4 个字段起为 map 串长前缀（u32 LE，偏移 12）。
            let len_v = [0u32, 1, 200, 201, u32::MAX][rng.pick(5)];
            mutated[12..16].copy_from_slice(&len_v.to_le_bytes());
        }
        _ => {
            let tail = mutated.len() - 8;
            let bad = [
                f64::NAN,
                f64::INFINITY,
                f64::NEG_INFINITY,
                -1.0,
                4_000_000.0,
            ][rng.pick(5)];
            mutated[tail..].copy_from_slice(&bad.to_le_bytes());
        }
    }
    match NlfRecord::from_bytes(&mutated) {
        Ok((mrec, used)) => {
            stats.mutations_ok += 1;
            let parsed = parse_nlf(&mutated[..used]).unwrap();
            assert_eq!(parsed.len(), 1);
            assert_nlf_same(&parsed[0], &mrec);
            // 变异字节可能含 GBK 非法序列（解码为 U+FFFD），不要求再编码往返一致；
            // 但编码/映射入口必须不 panic 且确定性。
            assert_eq!(mrec.to_bytes().ok(), mrec.to_bytes().ok());
            assert_eq!(mrec.to_log_record().is_ok(), mrec.to_log_record().is_ok());
        }
        Err(NlfError::UnexpectedEof { .. })
        | Err(NlfError::StringTooLong(_))
        | Err(NlfError::InvalidDateTime(_)) => stats.mutations_rejected += 1,
        Err(e) => panic!("unexpected NlfError: {e:?}"),
    }

    // 4) 随机 UDP 报文：确定性解析 + 不变量。
    let dg = gen_udp_datagram(rng);
    match parse_lfm2_datagram(&dg, FIXED_NOW_UNIX_SECS) {
        Ok(urec) => {
            stats.udp_ok += 1;
            assert_eq!(parse_lfm2_datagram(&dg, FIXED_NOW_UNIX_SECS).unwrap(), urec);
            assert_udp_invariants(&urec, FIXED_NOW_UNIX_SECS);
            stats.udp_roundtrips += 1;
        }
        Err(Lfm2UdpError::ZeroIdent) => stats.udp_zero_ident += 1,
        Err(Lfm2UdpError::InvalidTimestamp) => stats.udp_invalid_ts += 1,
        Err(Lfm2UdpError::Store(_)) => panic!("parse_lfm2_datagram must not fail on store"),
    }

    // 5) 随机 JSON-lines 文本（lossy UTF-8）：不得 panic；合法行往返一致。
    let text = String::from_utf8_lossy(&raw).into_owned();
    match LogRecord::parse_line(&text) {
        Ok(lr) => {
            stats.log_ok += 1;
            assert_eq!(LogRecord::parse_line(&lr.to_line()).unwrap(), lr);
        }
        Err(_) => stats.log_rejected += 1,
    }
}

fn run(cases: usize, seed: u64) -> Stats {
    let mut rng = Rng::new(seed);
    let mut stats = Stats::default();
    for _ in 0..cases {
        exercise(&mut rng, &mut stats);
    }
    stats
}

pub fn run_main(args: &[String]) -> Result<(), String> {
    let cases = args
        .iter()
        .position(|a| a == "--cases")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_CASES);
    let seed = args
        .iter()
        .position(|a| a == "--seed")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_SEED);

    let stats = std::panic::catch_unwind(|| run(cases, seed))
        .map_err(|_| "fuzz-log: 检测到 panic（日志解析入口缺陷）".to_string())?;

    println!("fuzz-log: cases={cases} seed={seed}");
    println!(
        "fuzz-log: inputs={} nlf_ok={} nlf_rejected={} nlf_roundtrips={} stream_records={} udp_ok={} udp_zero_ident={} udp_invalid_ts={} udp_roundtrips={} mutations_ok={} mutations_rejected={} log_ok={} log_rejected={}",
        stats.inputs,
        stats.nlf_ok,
        stats.nlf_rejected,
        stats.nlf_roundtrips,
        stats.stream_records,
        stats.udp_ok,
        stats.udp_zero_ident,
        stats.udp_invalid_ts,
        stats.udp_roundtrips,
        stats.mutations_ok,
        stats.mutations_rejected,
        stats.log_ok,
        stats.log_rejected
    );
    println!("fuzz-log: OK（无 panic、NLF/UDP/JSON-lines 往返一致不变量成立）");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_run_no_panic_and_deterministic() {
        let a = run(100, 42);
        let b = run(100, 42);
        assert_eq!(a.inputs, 100);
        assert_eq!(a, b);
        assert_eq!(a.nlf_roundtrips, 100);
        assert_eq!(a.udp_roundtrips, a.udp_ok);
    }

    #[test]
    fn malformed_nlf_and_udp_rejected_not_panicked() {
        assert!(matches!(
            NlfRecord::from_bytes(&[0u8; 10]),
            Err(NlfError::UnexpectedEof { .. })
        ));
        assert!(matches!(
            parse_lfm2_datagram(b"", FIXED_NOW_UNIX_SECS),
            Err(Lfm2UdpError::ZeroIdent)
        ));
        assert!(LogRecord::parse_line("{not json").is_err());
    }
}
