//! 16 字节消息头（login.md §6.2 MakeMsg 0x47b100 汇编直读布局，两侧确证）。
//!
//! 布局（小端）：`[0..3]=recog`、`[4..7]=param`、`[8..9]=ident`、
//! `[0xa..0xb]=w_a`、`[0xc..0xd]=w_b`、`[0xe..0xf]=w_c`。
//! dispatcher 以 ident@8 分发（§3）；w_a/w_b 在部分分支用作 param 低/高与索引
//! （b2&0x7F），语义固化待 Q3 残余闭环，此处按证据保留原始字。

use crate::error::ProtoError;
use crate::sixbit::{decode_header_6bit, encode_header_6bit};

/// 头字节数（16B → 22 字符 6-bit）。
pub const HEADER_LEN: usize = 16;
/// 6-bit 编码后头字符数。
pub const HEADER_CHARS: usize = 22;

/// 登录链路消息头。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MessageHeader {
    pub recog: i32,
    pub param: i32,
    pub ident: u16,
    pub w_a: u16,
    pub w_b: u16,
    pub w_c: u16,
}

impl MessageHeader {
    pub fn new(ident: u16) -> Self {
        Self {
            ident,
            ..Self::default()
        }
    }

    pub fn to_bytes(self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[0..4].copy_from_slice(&self.recog.to_le_bytes());
        b[4..8].copy_from_slice(&self.param.to_le_bytes());
        b[8..10].copy_from_slice(&self.ident.to_le_bytes());
        b[10..12].copy_from_slice(&self.w_a.to_le_bytes());
        b[12..14].copy_from_slice(&self.w_b.to_le_bytes());
        b[14..16].copy_from_slice(&self.w_c.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, ProtoError> {
        if b.len() != HEADER_LEN {
            return Err(ProtoError::BadHeaderLen(b.len()));
        }
        let rd16 = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        Ok(Self {
            recog: i32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            param: i32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            ident: rd16(8),
            w_a: rd16(10),
            w_b: rd16(12),
            w_c: rd16(14),
        })
    }

    /// 编码为 22 字符 6-bit 头文本（MSB-first）。
    pub fn encode(self) -> String {
        encode_header_6bit(&self.to_bytes())
    }

    /// 从 22 字符头文本解码（MSB-first）。
    pub fn decode(text: &str) -> Result<Self, ProtoError> {
        let bytes = decode_header_6bit(text).ok_or(ProtoError::InvalidSixbit)?;
        Self::from_bytes(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_layout_matches_evidence() {
        let h = MessageHeader {
            recog: 0x11223344,
            param: 0x55667788u32 as i32,
            ident: 2001,
            w_a: 0x0102,
            w_b: 0x0304,
            w_c: 0x0506,
        };
        let b = h.to_bytes();
        assert_eq!(&b[0..4], &[0x44, 0x33, 0x22, 0x11]);
        assert_eq!(&b[8..10], &[0xD1, 0x07]); // ident 2001 小端 @8
        assert_eq!(MessageHeader::from_bytes(&b).unwrap(), h);
    }

    #[test]
    fn text_roundtrip_22_chars() {
        let h = MessageHeader {
            recog: -12345,
            param: 7,
            ident: 2000,
            w_a: 1,
            w_b: 2,
            w_c: 3,
        };
        let enc = h.encode();
        assert_eq!(enc.len(), HEADER_CHARS);
        assert_eq!(MessageHeader::decode(&enc).unwrap(), h);
    }

    #[test]
    fn decode_rejects_bad_input() {
        assert_eq!(
            MessageHeader::from_bytes(&[0u8; 15]),
            Err(ProtoError::BadHeaderLen(15))
        );
        assert_eq!(
            MessageHeader::decode(&"!".repeat(22)),
            Err(ProtoError::InvalidSixbit)
        );
        // 21 字符 → 15 字节，长度非法
        assert!(MessageHeader::decode(&"<".repeat(21)).is_err());
    }
}
