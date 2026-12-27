//! SelGate 选角消息族（P2-T02，F5.1）。
//!
//! 规格：`docs/protocol/selgate.md` §6；证据对象
//! `.sinocode/dump_SelGate/SelGate_unpacked.exe`（ImageBase 0x400000，
//! CODE RVA 0x1000 ↔ 文件偏移 0x400，VA = 文件偏移 + 0x400c00）。
//!
//! - 网关转发格式串 `A%d/#1%s!$`@文件偏移 0x83034（VA 0x483c34，交叉引用
//!   VA 0x483a88）；建链 `O%d/%s/%s$`@0x83168；断开 `X%d$`@0x83388。
//!   与 LoginGate 同族 16B 头 + 22 字符 MSB-first 6-bit 编码。
//! - 实机 SelGate:7100 探针（2026-12-27，黄金回放
//!   `tests/replay/sel/0001_selgate_querychr.jsonl`）：
//!   `ident=100` → `ident=527, w_b=1`；`ident=103` → `ident=528, w_b=0`；
//!   响应帧均为 24 字节 `#<22字符头>!`，无正文、无 greeting、逐字节确定。
//! - 语义映射：100/103 对应经典 CM_QUERYCHR/CM_SELCHR，
//!   527/528 对应 SM_QUERYCHR/SM_SELCHR；正文角色名/账号字段尚未由
//!   实机回包差异确证，故本模块仅固化已证实的 ident 与响应头，不臆造正文布局。

use crate::error::ProtoError;
use crate::frame::{ClientFrame, gateway_wrap};
use crate::header::MessageHeader;

/// 查询角色列表请求（SelGate:7100 实测回 527）。
pub const CM_QUERYCHR: u16 = 100;
/// 选择角色进入游戏请求（SelGate:7100 实测回 528）。
pub const CM_SELCHR: u16 = 103;
/// 查询角色列表响应（`w_b=1` 实测）。
pub const SM_QUERYCHR: u16 = 527;
/// 选择角色响应（`w_b=0` 实测）。
pub const SM_SELCHR: u16 = 528;
/// `SM_QUERYCHR` 实测 `w_b` 值（头偏移 0xc）。
pub const SM_QUERYCHR_W_B: u16 = 1;
/// `SM_SELCHR` 实测 `w_b` 值（头偏移 0xc）。
pub const SM_SELCHR_W_B: u16 = 0;

/// 客户端选角请求（仅已确证的 ident，正文原样保留）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelRequest {
    QueryChr(Vec<u8>),
    SelChr(Vec<u8>),
}

impl SelRequest {
    pub fn ident(&self) -> u16 {
        match self {
            Self::QueryChr(_) => CM_QUERYCHR,
            Self::SelChr(_) => CM_SELCHR,
        }
    }

    pub fn body(&self) -> &[u8] {
        match self {
            Self::QueryChr(b) | Self::SelChr(b) => b,
        }
    }

    /// 从 `#<22字符头><正文>!` 帧解析；未知 ident 返回 None。
    pub fn from_wire(wire: &[u8]) -> Result<Option<Self>, ProtoError> {
        let f = ClientFrame::from_wire(wire)?;
        Ok(match f.header.ident {
            CM_QUERYCHR => Some(Self::QueryChr(f.body)),
            CM_SELCHR => Some(Self::SelChr(f.body)),
            _ => None,
        })
    }

    /// 封装为客户端帧（头 + 正文 + 定界符）。
    pub fn to_wire(&self) -> Vec<u8> {
        ClientFrame::new(MessageHeader::new(self.ident()), self.body()).to_wire()
    }

    /// 封装为 SelGate 网关转发帧 `%A<cid>/#1<22字符头><正文>!$`
    /// （`gateway_wrap` 产出 `A<cid>/#1…!`，此处补齐 `%` 前缀与 `$` 后缀，
    /// 并剥去内层帧定界符）。
    pub fn to_gateway_wire(&self, conn_id: u32) -> Vec<u8> {
        let wire = self.to_wire();
        let mut out = vec![b'%'];
        out.extend_from_slice(&gateway_wrap(conn_id, &wire[1..wire.len() - 1]));
        out.push(b'$');
        out
    }
}

/// SelGate 响应（24 字节纯头帧，无正文）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelResponse {
    QueryChr { w_b: u16 },
    SelChr { w_b: u16 },
}

impl SelResponse {
    pub fn ident(&self) -> u16 {
        match self {
            Self::QueryChr { .. } => SM_QUERYCHR,
            Self::SelChr { .. } => SM_SELCHR,
        }
    }

    pub fn w_b(&self) -> u16 {
        match self {
            Self::QueryChr { w_b } | Self::SelChr { w_b } => *w_b,
        }
    }

    /// 从 `#<22字符头>!` 响应帧解析；未知 ident 返回 None。
    pub fn from_wire(wire: &[u8]) -> Result<Option<Self>, ProtoError> {
        let f = ClientFrame::from_wire(wire)?;
        if !f.body.is_empty() {
            return Err(ProtoError::FrameTooShort(f.body.len()));
        }
        Ok(match f.header.ident {
            SM_QUERYCHR => Some(Self::QueryChr { w_b: f.header.w_b }),
            SM_SELCHR => Some(Self::SelChr { w_b: f.header.w_b }),
            _ => None,
        })
    }

    pub fn to_wire(self) -> Vec<u8> {
        let mut h = MessageHeader::new(self.ident());
        h.w_b = self.w_b();
        ClientFrame::new(h, b"").to_wire()
    }
}

/// SelGate 选角响应裁决器（按实测 ident 映射，无状态）。
#[derive(Debug, Default, Clone, Copy)]
pub struct SelGatePeer;

impl SelGatePeer {
    pub fn new() -> Self {
        Self
    }

    /// 收到一条选角请求帧，返回对应的确定性响应帧；未知 ident 返回 None。
    pub fn on_request(&self, wire: &[u8]) -> Result<Option<Vec<u8>>, ProtoError> {
        Ok(SelRequest::from_wire(wire)?.map(|req| match req {
            SelRequest::QueryChr(_) => SelResponse::QueryChr {
                w_b: SM_QUERYCHR_W_B,
            }
            .to_wire(),
            SelRequest::SelChr(_) => SelResponse::SelChr { w_b: SM_SELCHR_W_B }.to_wire(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_querychr_wire_matches_selgate() {
        // 实机录制：tests/replay/sel/0001_selgate_querychr.jsonl
        let req = b"#<<<<<<<<<<=`<<<<<<<<<<!";
        let resp = b"#<<<<<<<<<<<K<\\<<<L<<<<!";
        assert_eq!(
            SelRequest::from_wire(req).unwrap(),
            Some(SelRequest::QueryChr(vec![]))
        );
        assert_eq!(
            SelResponse::from_wire(resp).unwrap(),
            Some(SelResponse::QueryChr { w_b: 1 })
        );
        assert_eq!(SelGatePeer::new().on_request(req).unwrap().unwrap(), resp);
        assert_eq!(SelResponse::QueryChr { w_b: 1 }.to_wire(), resp);
    }

    #[test]
    fn golden_selchr_wire_matches_selgate() {
        let req = b"#<<<<<<<<<<=c<<<<<<<<<<!";
        let resp = b"#<<<<<<<<<<<L<\\<<<<<<<<!";
        assert_eq!(
            SelRequest::from_wire(req).unwrap(),
            Some(SelRequest::SelChr(vec![]))
        );
        assert_eq!(
            SelResponse::from_wire(resp).unwrap(),
            Some(SelResponse::SelChr { w_b: 0 })
        );
        assert_eq!(SelGatePeer::new().on_request(req).unwrap().unwrap(), resp);
    }

    #[test]
    fn gateway_envelope_matches_selgate_format() {
        let wire = SelRequest::QueryChr(vec![]).to_gateway_wire(8801);
        assert_eq!(wire, b"%A8801/#1<<<<<<<<<<=`<<<<<<<<<<!$".to_vec());
    }

    #[test]
    fn unknown_ident_ignored() {
        let other = ClientFrame::new(MessageHeader::new(2001), b"").to_wire();
        assert_eq!(SelRequest::from_wire(&other).unwrap(), None);
        assert_eq!(SelGatePeer::new().on_request(&other).unwrap(), None);
        assert_eq!(SelResponse::from_wire(&other).unwrap(), None);
    }

    #[test]
    fn response_rejects_body() {
        let bad = ClientFrame::new(MessageHeader::new(SM_QUERYCHR), b"x").to_wire();
        assert_eq!(
            SelResponse::from_wire(&bad),
            Err(ProtoError::FrameTooShort(1))
        );
    }
}
