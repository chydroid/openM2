//! M2 → 客户端 `SM_` 下行编码（据证实现，不臆造 ident）。
//!
//! 证据（`M2Server_unpacked.exe` VA）：
//! - `MakeMsg`（`0x71d260`）逐字确证 16 字节头布局与 `openm2_proto::MessageHeader`
//!   一致：`[+0]=recog(QWORD 低32)`、`[+8]=ident(dx)`、`[+0xa]=w_a(r9w)`、
//!   `[+0xc]=w_b(栈+0x28)`、`[+0xe]=w_c(栈+0x30)`。
//! - 下行入队 `0xd62cb0`：`r8w → rec+0`（ident）、`r9 → rec+0x8`、栈5 → `rec+0x10`、
//!   栈6 → `rec+0x18`（与 `cm.rs` 上行槽位映射同构）。
//! - 聊天下行 `SM_SAY`（`ProcessSayMsg 0xbb4f20` → `0xbd8c22`）：`ident=0x4e63`、
//!   `recog=0`、`w_a` 为颜色/样式字节（`0xbab240` 返回值低 8 位）、正文为格式化
//!   GBK 文本（发送侧 `[rsp+0x30]` 指针，Delphi 字符串）。
//! - 客户端链路文本一律 GBK（`0x4e63..0x4e6c` 为放行区间起点，见 `m2.md` §`0xbab520`）。

use openm2_proto::MessageHeader;

/// `SM_SAY`（`0x4e63`）：聊天下行（`ProcessSayMsg` 广播）。
pub const SM_SAY: u16 = 0x4e63;

/// UTF-8 → GBK 字节（链路正文编码；不可映射字符丢弃，与原版宽松行为一致）。
pub fn gbk_encode(text: &str) -> Vec<u8> {
    let (bytes, _, _) = encoding_rs::GBK.encode(text);
    bytes.into_owned()
}

/// GBK 字节 → UTF-8（`replacement` 容错解码）。
pub fn gbk_decode(bytes: &[u8]) -> String {
    let (text, _, _) = encoding_rs::GBK.decode(bytes);
    text.into_owned()
}

/// 构造 `SM_SAY` 下行消息头 + GBK 正文。
///
/// `sender_recog` 为发送者对象识别号（客户端按名字渲染时用），`color` 为
/// `w_a` 颜色/样式字节（原版 `0xbab240` 返回低 8 位）。
pub fn say_frame(sender_recog: i32, color: u8, text: &str) -> (MessageHeader, Vec<u8>) {
    let header = MessageHeader {
        recog: sender_recog,
        param: 0,
        ident: SM_SAY,
        w_a: u16::from(color),
        w_b: 0,
        w_c: 0,
    };
    (header, gbk_encode(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn say_header_matches_makemsg_layout() {
        let (h, body) = say_frame(0x11223344, 3, "hi");
        let b = h.to_bytes();
        assert_eq!(&b[0..4], &[0x44, 0x33, 0x22, 0x11]);
        assert_eq!(h.ident, SM_SAY);
        assert_eq!(h.w_a, 3);
        assert_eq!(h.param, 0);
        assert_eq!(body, b"hi");
    }

    #[test]
    fn gbk_roundtrip_and_ascii_passthrough() {
        assert_eq!(gbk_encode("hi"), b"hi");
        assert_eq!(gbk_decode(b"hi"), "hi");
        let enc = gbk_encode("你说");
        assert_eq!(enc.len(), 4); // 两个汉字 = 4 GBK 字节
        assert_eq!(gbk_decode(&enc), "你说");
        // 无效 GBK 序列容错处理：不 panic，返回合法 UTF-8 字符串（可能为空）。
        let bad = gbk_decode(&[0xff, 0xfe]);
        assert!(bad.chars().all(|c| c != '\u{0}'));
    }
}
