//! 6-bit 编解码（login.md §4）：
//! - 消息头：MSB-first（`encode_header_6bit`/`decode_header_6bit`，真机 502/2008/2012/2014 实测确证）；
//! - on-connect greeting：LSB-first（`encode_6bit`/`decode_6bit`，20B 密钥+wave 末位恒 `<<<<<` 实测确证）。

/// 6-bit 编码字母表偏移：值 0..63 映射到 ASCII 0x3C..0x7B（'<'..='{'）。
const SIXBIT_OFFSET: u8 = 0x3C;

/// 将字节串编码为 6-bit 文本（LSB-first，greeting 使用）。
pub fn encode_6bit(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 8).div_ceil(6));
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for &b in data {
        acc |= (b as u32) << bits;
        bits += 8;
        while bits >= 6 {
            out.push((SIXBIT_OFFSET + (acc & 0x3F) as u8) as char);
            acc >>= 6;
            bits -= 6;
        }
    }
    if bits > 0 {
        out.push((SIXBIT_OFFSET + (acc & 0x3F) as u8) as char);
    }
    out
}

/// 解码 6-bit 文本（LSB-first）；任一字符越界 [0x3C,0x7B] 返回 None。
pub fn decode_6bit(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 6 / 8);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for c in text.bytes() {
        if !(0x3C..=0x7B).contains(&c) {
            return None;
        }
        acc |= ((c - SIXBIT_OFFSET) as u32) << bits;
        bits += 6;
        if bits >= 8 {
            out.push((acc & 0xFF) as u8);
            acc >>= 8;
            bits -= 8;
        }
    }
    Some(out)
}

/// 消息头 6-bit 编码（MSB-first）：16 字节小端头 → 22 字符。
pub fn encode_header_6bit(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 8).div_ceil(6));
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for &b in data {
        acc = (acc << 8) | b as u32;
        bits += 8;
        while bits >= 6 {
            bits -= 6;
            out.push((SIXBIT_OFFSET + ((acc >> bits) & 0x3F) as u8) as char);
        }
        acc &= (1u32 << bits) - 1;
    }
    if bits > 0 {
        out.push((SIXBIT_OFFSET + ((acc << (6 - bits)) & 0x3F) as u8) as char);
    }
    out
}

/// 消息头 6-bit 解码（MSB-first）；越界字符返回 None（整帧丢弃语义）。
pub fn decode_header_6bit(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 6 / 8);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for c in text.bytes() {
        if !(0x3C..=0x7B).contains(&c) {
            return None;
        }
        acc = (acc << 6) | (c - SIXBIT_OFFSET) as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1u32 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_byte_values() {
        let data: Vec<u8> = (0..=255u8).collect();
        let enc = encode_6bit(&data);
        assert!(enc.bytes().all(|c| (0x3C..=0x7B).contains(&c)));
        assert_eq!(decode_6bit(&enc).unwrap(), data);
        let m = encode_header_6bit(&data);
        assert_eq!(decode_header_6bit(&m).unwrap(), data);
    }

    #[test]
    fn header_16_bytes_yields_22_chars() {
        let header = [0u8; 16];
        for enc in [encode_6bit(&header), encode_header_6bit(&header)] {
            assert_eq!(enc.len(), 22);
            assert_eq!(enc, "<".repeat(22));
        }
    }

    #[test]
    fn known_vectors_lsb_vs_msb() {
        assert_eq!(encode_6bit(&[0xFF]), "{?");
        assert_eq!(encode_header_6bit(&[0xFF]), "{l");
    }

    #[test]
    fn real_capture_header_vectors() {
        // 黄金回放 0002_login_gate_proto.jsonl 实机响应头（MSB-first）：
        // ident=2008 (0x07D8), w_a=0, w_b=257(0x0101), w_c(tag)=1
        assert_eq!(
            decode_header_6bit("<<<<<<<<<<?T=l<<<L@=<<").unwrap(),
            [0, 0, 0, 0, 0, 0, 0, 0, 0xd8, 0x07, 0, 0, 1, 1, 1, 0]
        );
        // ident=502 (0x01F6) 版本校验通过
        assert_eq!(
            decode_header_6bit("<<<<<<<<<<?r<L<<<<<<<<").unwrap(),
            [0, 0, 0, 0, 0, 0, 0, 0, 0xf6, 0x01, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn decode_rejects_out_of_alphabet() {
        assert!(decode_6bit("abc").is_some());
        assert!(decode_6bit("!").is_none());
        assert!(decode_6bit("\u{7C}").is_none());
    }

    #[test]
    fn length_formula_matches_fun_00552b74() {
        assert_eq!(encode_6bit(&[0u8; 16]).len(), 22);
        assert_eq!(encode_6bit(&[0u8; 20]).len(), 27);
    }
}
