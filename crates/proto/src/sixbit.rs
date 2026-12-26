//! 6-bit 头编解码（login.md §4，证据 FUN_00552c60/FUN_00552ba8，LSB-first）。

/// 6-bit 编码字母表偏移：值 0..63 映射到 ASCII 0x3C..0x7B（'<'..='{'）。
const SIXBIT_OFFSET: u8 = 0x3C;

/// 将字节串编码为 6-bit 文本（LSB-first，每 3 字节 → 4 字符，尾部补余）。
/// 16 字节消息头 → 22 字符（login.md §3）。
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

/// 解码 6-bit 文本；任一字符越界 [0x3C,0x7B] 返回 None（整帧丢弃语义，
/// FUN_00552c60 行 25–28）。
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_byte_values() {
        let data: Vec<u8> = (0..=255u8).collect();
        let enc = encode_6bit(&data);
        assert!(enc.bytes().all(|c| (0x3C..=0x7B).contains(&c)));
        assert_eq!(decode_6bit(&enc).unwrap(), data);
    }

    #[test]
    fn header_16_bytes_yields_22_chars() {
        let header = [0u8; 16];
        let enc = encode_6bit(&header);
        assert_eq!(enc.len(), 22);
        assert_eq!(enc, "<".repeat(22));
        assert_eq!(decode_6bit(&enc).unwrap(), header.to_vec());
    }

    #[test]
    fn known_vector_lsb_first() {
        // 0xFF 单字节：低 6 位 0x3F → '{'，余 2 位 0x03 → '?'
        assert_eq!(encode_6bit(&[0xFF]), "{?");
        assert_eq!(decode_6bit("{?").unwrap(), vec![0xFF]);
    }

    #[test]
    fn decode_rejects_out_of_alphabet() {
        assert!(decode_6bit("abc").is_some()); // 'a'=0x61 在表内 [0x3C,0x7B]
        assert!(decode_6bit("!").is_none()); // '!'=0x21 越下界
        assert!(decode_6bit("\u{7C}").is_none()); // '|'=0x7C 越上界
    }

    #[test]
    fn length_formula_matches_fun_00552b74() {
        // ⌈n×8/6⌉：16→22、20→27（greeting 实测长度，login.md §3.4）
        assert_eq!(encode_6bit(&[0u8; 16]).len(), 22);
        assert_eq!(encode_6bit(&[0u8; 20]).len(), 27);
    }
}
