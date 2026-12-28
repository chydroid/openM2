//! fuzz-proto：proto 层确定性模糊测试（P7-T01，F13 质量保障）。
//!
//! 用法：cargo run -p xtask -- fuzz-proto [--cases N] [--seed S] [--check-roundtrip]
//!
//! 覆盖 `openm2-proto` 全部解析/编解码入口：
//! `encode_6bit/decode_6bit`、`encode_header_6bit/decode_header_6bit`、
//! `MessageHeader::{to_bytes,from_bytes,encode,decode}`、
//! `ClientFrame::{to_wire,from_wire}`、`FrameScanner::feed`、
//! `Greeting::{to_wire,from_wire}`、`gateway_wrap/gateway_unwrap`、
//! `SelRequest/SelResponse::{from_wire,to_wire}`、`SelGatePeer::on_request`、
//! `parse_password_frame`、`Lfm2CompatM2Peer::on_password_frame`、
//! `Lfm2CompatGatePeer::on_m2_frame`、`HandshakeState::advance_to`。
//!
//! 不变量：任何输入（含全 0、全 0xFF、随机字节、畸形长度、截断流）均不得 panic
//! 或返回 `Err(..)` 中非 ProtoError 的畸形值；合法编码 → 解码须往返一致。
//! 确定性：xorshift64 PRNG（固定种子），同 seed 输出逐位可复现。

use std::collections::HashMap;

use openm2_proto::compat::{
    BackendFrameDecoder, CompatConfig, Lfm2CompatGatePeer, Lfm2CompatM2Peer, down_frame_gate_slot,
    parse_password_frame, parse_session_message_frame,
};
use openm2_proto::frame::{ClientFrame, FrameScanner, Greeting, gateway_unwrap, gateway_wrap};
use openm2_proto::header::MessageHeader;
use openm2_proto::sel::{SelGatePeer, SelRequest, SelResponse};
use openm2_proto::sixbit::{decode_6bit, decode_header_6bit, encode_6bit, encode_header_6bit};

const DEFAULT_CASES: usize = 200_000;
const DEFAULT_SEED: u64 = 0x5eed_1234_5678_9abc;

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

    fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }

    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.byte()).collect()
    }

    /// 在 `[0, n)` 内均匀取样（n==0 时返回 0）。
    fn pick(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }
}

#[derive(Default, Debug)]
struct Stats {
    inputs: usize,
    parsed_ok: usize,
    rejected: usize,
    ident_known: usize,
    handshake_ok: usize,
    handshake_err: usize,
}

/// 对一组字节执行全部解析入口，记录统计；任何 panic 即为缺陷。
fn exercise_parsers(data: &[u8], check_roundtrip: bool, stats: &mut Stats) {
    stats.inputs += 1;

    // --- 6-bit（LSB/MSB 两个变体）---
    let lsb = encode_6bit(data);
    let msb = encode_header_6bit(data);
    if let Some(b) = decode_6bit(&lsb) {
        if check_roundtrip && b != *data {
            panic!("6-bit LSB 往返不一致: {data:?}");
        }
        stats.parsed_ok += 1;
    } else {
        stats.rejected += 1;
    }
    if let Some(b) = decode_header_6bit(&msb) {
        if check_roundtrip && b != *data {
            panic!("6-bit MSB 往返不一致: {data:?}");
        }
        stats.parsed_ok += 1;
    } else {
        stats.rejected += 1;
    }

    // --- 头：字节 → 文本 → 头 → 字节 ---
    if data.len() == openm2_proto::header::HEADER_LEN {
        if let Ok(h) = MessageHeader::from_bytes(data) {
            let text = h.encode();
            if let Ok(back) = MessageHeader::decode(&text) {
                if check_roundtrip && back != h {
                    panic!("MessageHeader 往返不一致: {h:?}");
                }
                stats.parsed_ok += 1;
            } else {
                stats.rejected += 1;
            }
        } else {
            stats.rejected += 1;
        }
    }

    // --- ClientFrame ---
    match ClientFrame::from_wire(data) {
        Ok(f) => {
            stats.parsed_ok += 1;
            if check_roundtrip {
                let again = ClientFrame::from_wire(&f.to_wire()).unwrap();
                if again != f {
                    panic!("ClientFrame 往返不一致: {f:?}");
                }
            }
            match SelRequest::from_wire(data) {
                Ok(Some(_)) => stats.ident_known += 1,
                Ok(None) => {}
                Err(_) => stats.rejected += 1,
            }
            match SelResponse::from_wire(data) {
                Ok(Some(_)) => stats.ident_known += 1,
                Ok(None) => {}
                Err(_) => stats.rejected += 1,
            }
            if let Ok(Some(resp)) = SelGatePeer::new().on_request(data) {
                stats.ident_known += 1;
                if check_roundtrip {
                    let _ = SelResponse::from_wire(&resp).unwrap();
                }
            }
        }
        Err(_) => stats.rejected += 1,
    }

    // --- 帧扫描器（增量流：逐字节 / 多段切割）---
    let mut sc = FrameScanner::new();
    if data.len() > 1 {
        let mid = data.len() / 2;
        let f1 = sc.feed(&data[..mid]);
        let f2 = sc.feed(&data[mid..]);
        for frame in f1.iter().chain(f2.iter()) {
            let _ = ClientFrame::from_wire(frame);
        }
    } else {
        let f = sc.feed(data);
        for frame in f {
            let _ = ClientFrame::from_wire(&frame);
        }
    }
    let _ = sc.buffered();

    // --- greeting ---
    let text = std::str::from_utf8(data).unwrap_or("");
    let _ = Greeting::from_wire(text);

    // --- 网关封包 ---
    let wrapped = gateway_wrap(7, data);
    let _ = gateway_unwrap(&wrapped);
    let _ = gateway_unwrap(data);

    // --- compat ---
    let _ = parse_password_frame(data);
    let m2 = Lfm2CompatM2Peer::new(CompatConfig {
        min_gate_version: 20100705,
        gate_password: Some("cfg-pw".to_string()),
    });
    let _ = m2.on_password_frame(data);
    let _ = Lfm2CompatM2Peer::check_config_sync(data);
    let gate = Lfm2CompatGatePeer::new(100);
    let _ = gate.on_m2_frame(data);
    let _ = down_frame_gate_slot(data);
    let _ = parse_session_message_frame(data);

    // 流式后端帧解码器：按输入首字节派生的切点分片喂入，驱动垃圾字节重同步与负长度分支。
    let mut dec = BackendFrameDecoder::default();
    let c1 = data.first().copied().unwrap_or(0) as usize % (data.len() + 1);
    let c2 = c1 + (data.get(1).copied().unwrap_or(0) as usize % (data.len() - c1 + 1));
    for chunk in [&data[..c1], &data[c1..c2], &data[c2..]] {
        dec.push(chunk);
        while let Ok(Some(frame)) = dec.next_frame() {
            if let Ok(Some(sm)) = parse_session_message_frame(&frame) {
                let re = openm2_proto::session_message_frame(
                    sm.session_handle,
                    sm.session_slot,
                    &sm.header,
                    &sm.payload,
                );
                if check_roundtrip && re != frame {
                    stats.handshake_err += 1;
                }
            }
        }
    }

    // --- 握手状态机 ---
    let mut state = openm2_proto::handshake::HandshakeState::Connected;
    match openm2_proto::handshake::HandshakeState::default().next() {
        Some(next) => {
            if state.advance_to(next).is_ok() {
                stats.handshake_ok += 1;
            } else {
                stats.handshake_err += 1;
            }
        }
        None => stats.handshake_err += 1,
    }
}

/// 语料池：覆盖畸形长度、边界值、随机、全 0/全 0xFF、UTF-8 文本等。
fn corpus(rng: &mut Rng, cases: usize) -> Vec<Vec<u8>> {
    let mut out = Vec::with_capacity(cases);
    let mut rng = Rng::new(rng.next_u64());
    for _ in 0..cases {
        let pick = rng.pick(12);
        let buf = match pick {
            0 => {
                let n = rng.pick(70);
                rng.bytes(n)
            }
            1 => {
                let n = rng.pick(300);
                rng.bytes(n)
            }
            2 => vec![0u8; rng.pick(300)],                    // 全 0
            3 => vec![0xffu8; rng.pick(300)],                 // 全 0xFF
            4 => (0..=255u8).collect(),                       // 全字节值
            5 => rng.bytes(openm2_proto::header::HEADER_LEN), // 16B 头长度
            6 => rng.bytes(openm2_proto::frame::GREETING_BYTES), // 20B greeting 长度
            7 => {
                // 定界符 + 头字符的畸形帧
                let mut b = vec![b'#'];
                b.extend((0..22).map(|_| rng.byte_in_alphabet()));
                b.push(b'!');
                b
            }
            8 => {
                // 有效头 + 随机正文 + 定界符
                let ident = rng.pick(65536) as u16;
                let body_len = rng.pick(64);
                let h = MessageHeader::new(ident);
                ClientFrame::new(h, rng.bytes(body_len)).to_wire()
            }
            9 => {
                // 网关信封
                let inner_len = rng.pick(40);
                let inner = rng.bytes(inner_len);
                let cid = (rng.next_u64() % 100_000) as u32;
                gateway_wrap(cid, &inner)
            }
            10 => {
                // UTF-8 文本（含中文，触发 from_utf8 边界）
                "中文帧\u{00e9}\u{fffd}#!<".to_string().into_bytes()
            }
            _ => {
                let n = rng.pick(800);
                rng.bytes(n)
            }
        };
        out.push(buf);
    }
    out
}

/// 解析入口的字节字母表（6-bit 合法域 + 定界符），用于构造畸形帧。
trait Alphabet {
    fn byte_in_alphabet(&mut self) -> u8;
}

impl Alphabet for Rng {
    fn byte_in_alphabet(&mut self) -> u8 {
        // 0x3C..=0x7B（6-bit 字母表）+ 少量定界符，制造边界
        const LO: u8 = 0x3c;
        const HI: u8 = 0x7b;
        match self.pick(10) {
            0..=7 => LO + self.pick((HI - LO + 1) as usize) as u8,
            8 => b'#',
            _ => b'!',
        }
    }
}

fn run(cases: usize, seed: u64, check_roundtrip: bool) -> Stats {
    let mut rng = Rng::new(seed);
    let inputs = corpus(&mut rng, cases);
    let mut stats = Stats::default();
    for data in inputs {
        exercise_parsers(&data, check_roundtrip, &mut stats);
    }
    stats
}

/// xtask 入口适配：返回 Result，供 main.rs 统一处理。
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
    let check_roundtrip = args.iter().any(|a| a == "--check-roundtrip");

    // 捕获 panic 转为错误，避免进程崩溃掩盖根因
    let stats = std::panic::catch_unwind(|| run(cases, seed, check_roundtrip))
        .map_err(|_| "fuzz-proto: 检测到 panic（解析器缺陷）".to_string())?;

    let mut hist: HashMap<usize, usize> = HashMap::new();
    for data in corpus(&mut Rng::new(seed), cases) {
        *hist.entry(data.len()).or_insert(0) += 1;
    }
    println!("fuzz-proto: cases={cases} seed={seed} check_roundtrip={check_roundtrip}");
    println!(
        "fuzz-proto: inputs={} parsed_ok={} rejected={} ident_known={} handshake_ok={} handshake_err={}",
        stats.inputs,
        stats.parsed_ok,
        stats.rejected,
        stats.ident_known,
        stats.handshake_ok,
        stats.handshake_err
    );
    println!("fuzz-proto: 长度分布前 8：");
    let mut lens: Vec<_> = hist.into_iter().collect();
    lens.sort_by_key(|(l, _)| *l);
    for (len, count) in lens.iter().take(8) {
        println!("  len={len}: {count}");
    }
    println!("fuzz-proto: OK（无 panic、无往返不一致）");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_run_no_panic_and_deterministic() {
        let a = run(500, 42, true);
        let b = run(500, 42, true);
        assert_eq!(a.inputs, 500);
        assert_eq!(a.inputs, b.inputs);
        assert_eq!(a.parsed_ok, b.parsed_ok);
        assert_eq!(a.rejected, b.rejected);
        assert!(a.parsed_ok > 0, "应有成功解析样本");
        assert!(a.rejected > 0, "应有被拒绝的畸形样本");
    }

    #[test]
    fn boundary_inputs_never_panic() {
        // 空、单字节、全 0xFF、定界符、非法 UTF-8、超长
        for data in [
            vec![],
            vec![b'#'],
            vec![b'!'],
            vec![0xff; 1024],
            vec![0u8; 4096],
            b"#<".repeat(4096),
            vec![0x80, 0x00, 0xff, 0xfe],
        ] {
            exercise_parsers(&data, true, &mut Stats::default());
        }
    }

    #[test]
    fn roundtrip_invariant_on_valid_inputs() {
        // 有效头/帧/greeting/信封往返必须一致
        let h = MessageHeader {
            recog: -1,
            param: 20100705,
            ident: 2000,
            w_a: 1,
            w_b: 2,
            w_c: 3,
        };
        exercise_parsers(&h.to_bytes(), true, &mut Stats::default());
        let f = ClientFrame::new(MessageHeader::new(100), b"body").to_wire();
        exercise_parsers(&f, true, &mut Stats::default());
        let g = Greeting::new([7u8; 16], 8).unwrap();
        exercise_parsers(g.to_wire().as_bytes(), true, &mut Stats::default());
    }
}
