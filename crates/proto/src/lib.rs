//! openm2-proto：协议骨架。P1-T02 实现帧编解码与 Open 握手，P2-T02 加 Lfm2Compat。
//!
//! 已实现：登录链路 6-bit 头编解码（规格 docs/protocol/login.md §4，
//! 证据 LoginSrv 脱壳副本 FUN_00552c60/FUN_00552ba8，P0-T06）。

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

/// 解码 6-bit 文本；含字母表外字符（<0x3C 或 >0x7B）时返回 None（对齐原引擎清零行为）。
pub fn decode_6bit(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 6 / 8);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for &c in text.as_bytes() {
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

/// 登录帧定界符（login.md §2）：`#` 起始、`!` 结束。
pub const FRAME_START: u8 = b'#';
pub const FRAME_END: u8 = b'!';

/// 将 16 字节消息头封装为完整登录帧 `#<22字符>!`（正文另拼，login.md §3）。
pub fn wrap_header_frame(header16: &[u8; 16]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(24);
    frame.push(FRAME_START);
    frame.extend_from_slice(encode_6bit(header16).as_bytes());
    frame.push(FRAME_END);
    frame
}

/// 握手模式（详细规划 §4.4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HandshakeMode {
    /// 开放版本协商，默认；新客户端（F13）与 bot 使用。
    #[default]
    Open,
    /// LFM2 兼容：双向「不配套」版本校验 + ClientPassWord 口令（配置提供，不内置出厂值）。
    Lfm2Compat,
}

/// 握手状态机（§4.4）：Connected → Hello → VersionCheck → Authed → Streaming。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandshakeState {
    Connected,
    Hello,
    VersionCheck,
    Authed,
    Streaming,
}

impl HandshakeState {
    /// 合法的下一步状态；Streaming 为终态。
    pub fn next(self) -> Option<HandshakeState> {
        match self {
            Self::Connected => Some(Self::Hello),
            Self::Hello => Some(Self::VersionCheck),
            Self::VersionCheck => Some(Self::Authed),
            Self::Authed => Some(Self::Streaming),
            Self::Streaming => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mode_is_open() {
        assert_eq!(HandshakeMode::default(), HandshakeMode::Open);
    }

    #[test]
    fn sixbit_roundtrip_all_byte_values() {
        let data: Vec<u8> = (0..=255u8).collect();
        let enc = encode_6bit(&data);
        assert!(enc.bytes().all(|c| (0x3C..=0x7B).contains(&c)));
        assert_eq!(decode_6bit(&enc).unwrap(), data);
    }

    #[test]
    fn sixbit_header_16_bytes_yields_22_chars() {
        let header = [0u8; 16];
        let enc = encode_6bit(&header);
        assert_eq!(enc.len(), 22);
        assert_eq!(enc, "<".repeat(22));
        assert_eq!(decode_6bit(&enc).unwrap(), header.to_vec());
    }

    #[test]
    fn sixbit_known_vector_lsb_first() {
        // 0xFF 单字节：低 6 位 0x3F → '{'，余 2 位 0x03 → '?'
        assert_eq!(encode_6bit(&[0xFF]), "{?");
        assert_eq!(decode_6bit("{?").unwrap(), vec![0xFF]);
    }

    #[test]
    fn sixbit_decode_rejects_out_of_alphabet() {
        assert!(decode_6bit("abc").is_some()); // 'a'=0x61 在表内 [0x3C,0x7B]
        assert!(decode_6bit("!").is_none()); // '!'=0x21 越下界
        assert!(decode_6bit("\u{7C}").is_none()); // '|'=0x7C 越上界
    }

    #[test]
    fn frame_wrap_has_delimiters_and_22_char_header() {
        let mut header = [0u8; 16];
        // ident=2001(0x7D1) 小端写入前 2 字节（login.md §3：ident = rec & 0xFFFF）
        header[0] = 0xD1;
        header[1] = 0x07;
        let frame = wrap_header_frame(&header);
        assert_eq!(frame.len(), 24);
        assert_eq!(frame[0], b'#');
        assert_eq!(frame[23], b'!');
        let body = std::str::from_utf8(&frame[1..23]).unwrap();
        let decoded = decode_6bit(body).unwrap();
        assert_eq!(&decoded[..2], &[0xD1, 0x07]);
    }

    #[test]
    fn handshake_state_walks_to_streaming() {
        let mut s = HandshakeState::Connected;
        let mut steps = 0;
        while let Some(n) = s.next() {
            s = n;
            steps += 1;
        }
        assert_eq!(s, HandshakeState::Streaming);
        assert_eq!(steps, 4);
    }
}
