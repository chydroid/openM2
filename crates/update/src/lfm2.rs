//! LFM2 `UpdateServer_x64` 微端在线会话兼容（净室，仅依据静态行为证据与合成测试）。
//!
//! 帧封装：TCP 裸跑 20 字节小端 PACKED 头，无外层封装、无加密：
//! `+0 u32 magic=0xbbddee11`、`+4 u32 p1`、`+8 u16 cmd`、`+10 u16 p2`、
//! `+12 u32 p3`、`+16 u32 len`（负载字节数），帧总长 `20+len`。
//! 上行仅接受 `cmd` 1000..=1004 且 `len<=200`，违例延时关闭（默认 10ms）。
//!
//! 注意：原版加密 PAK 内容解密不在净室范围内；本模块服务普通磁盘文件（或已解出的资源），
//! `pak.txt` 的 `FilePassword` 是 PAK 文件口令而非网络登录口令，登录口令来自服务端配置 `Password`。
//! 证据地址与字段来源详见 `docs/protocol/update.md` §5。

use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

/// 线上帧魔数（`0x7238e6` 比较）。
pub const FRAME_MAGIC: u32 = 0xbbdd_ee11;
/// 帧头字节数（`0x7238a2` 比较 `0x14`）。
pub const FRAME_HEADER_LEN: usize = 20;
/// 上行负载最大字节数（`0x723a49` 比较 `0xc8`）。
pub const MAX_UPLINK_PAYLOAD: usize = 200;

/// 上行 cmd（`0x723be3` 分派）。
pub mod up {
    /// 口令登录。
    pub const PASSWORD: u16 = 1000;
    /// 客户端校验码应答。
    pub const CHECK_CODE: u16 = 1001;
    /// 请求文件（GBK 相对路径负载）。
    pub const FILE_REQUEST: u16 = 1002;
    /// 解析器接受但不分派处理（`0x723c0f` 落 `0x724391`）。
    pub const NOOP: u16 = 1003;
    /// 清空待处理文件请求队列（`0x724285` 分支）。
    pub const CLEAR_QUEUE: u16 = 1004;
}

/// 下行 cmd（`0x721e8b`/`0x721f95`/`0x7cd2d0` 等发送点）。
pub mod down {
    /// 口令登录结果：`p1=0`、`p2=is_password_ok`、`p3=tick`、`len=0`。
    pub const LOGIN_REPLY: u16 = 5000;
    /// 校验码下发：`p1=check1`、`p2=0`、`p3=check2`、`len=0`。
    pub const CHECK_CODE: u16 = 5001;
    /// 单文件请求结束/空文件/不可读：`len=0`，`p1` 回显请求。
    pub const FILE_END: u16 = 5002;
    /// 文件数据块（`p1` 回显请求，`p2=0`）。
    pub const FILE_DATA: u16 = 5003;
    /// 上游缓存块 flag!=0 分支使用的数据 cmd（`0x7cd61f`/`0x7cd548`）。
    pub const FILE_DATA_FLAG: u16 = 5004;
}

const CHECK_SALT_A: &[u8] = &[0x14, 0x28, 0x32];
const CHECK_SALT_B: &[u8] = &[0x0b, 0x16, 0x0e];

/// 校验码摘要 A（证据 `0x723e04..0x723ed8`）：初始 `0xaaaaaaaa` 的逐字节移位异或混合。
pub fn check_digest_a(data: &[u8]) -> u32 {
    let mut h: u32 = 0xaaaa_aaaa;
    for (i, &b) in data.iter().enumerate() {
        let b = u32::from(b);
        if (i + 1) & 1 == 0 {
            h ^= (h << 7) ^ b ^ (h >> 3);
        } else {
            h ^= !((h << 13) ^ b ^ (h >> 5));
        }
    }
    h
}

/// 校验码摘要 B（证据 `0x723ee3..0x723f9a`）：PJW/ELF 变体，高 nibble 折叠。
pub fn check_digest_b(data: &[u8]) -> u32 {
    let mut h: u32 = 0;
    for &b in data {
        h = (h << 4).wrapping_add(u32::from(b));
        let g = h & 0xf000_0000;
        if g != 0 {
            h ^= g >> 24;
        }
        h &= !g;
    }
    h
}

/// 由服务端下发的 `(check1, check2)` 计算客户端应在 `1001` 帧头回传的 `(p1, p3)`。
/// 输入串为盐字节拼接十进制数字 ASCII 字节（`0x4116d0` 先 `rdx` 盐串后 `r8` IntToStr 结果，再转 AnsiString）。
pub fn expected_check_reply(check1: u32, check2: u32) -> (u32, u32) {
    let mut s1 = CHECK_SALT_A.to_vec();
    s1.extend_from_slice(check1.to_string().as_bytes());
    let mut s2 = CHECK_SALT_B.to_vec();
    s2.extend_from_slice(check2.to_string().as_bytes());
    (check_digest_a(&s1), check_digest_b(&s2))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub p1: u32,
    pub cmd: u16,
    pub p2: u16,
    pub p3: u32,
    pub payload: Vec<u8>,
}

impl Frame {
    pub fn new(cmd: u16, p1: u32, p2: u16, p3: u32, payload: Vec<u8>) -> Self {
        Self {
            p1,
            cmd,
            p2,
            p3,
            payload,
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(FRAME_HEADER_LEN + self.payload.len());
        out.extend_from_slice(&FRAME_MAGIC.to_le_bytes());
        out.extend_from_slice(&self.p1.to_le_bytes());
        out.extend_from_slice(&self.cmd.to_le_bytes());
        out.extend_from_slice(&self.p2.to_le_bytes());
        out.extend_from_slice(&self.p3.to_le_bytes());
        out.extend_from_slice(&(self.payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.payload);
        out
    }
}

/// 帧头解析辅助。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub magic: u32,
    pub p1: u32,
    pub cmd: u16,
    pub p2: u16,
    pub p3: u32,
    pub len: u32,
}

impl Header {
    pub fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < FRAME_HEADER_LEN {
            return None;
        }
        Some(Self {
            magic: u32::from_le_bytes(buf[0..4].try_into().unwrap()),
            p1: u32::from_le_bytes(buf[4..8].try_into().unwrap()),
            cmd: u16::from_le_bytes(buf[8..10].try_into().unwrap()),
            p2: u16::from_le_bytes(buf[10..12].try_into().unwrap()),
            p3: u32::from_le_bytes(buf[12..16].try_into().unwrap()),
            len: u32::from_le_bytes(buf[16..20].try_into().unwrap()),
        })
    }
}

/// 流式拆包器：粘包/半包缓冲；遇非法帧返回错误（对应原版延时关闭分支）。
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
}

impl FrameDecoder {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// 按上行规则拆包（`len<=200`、cmd 1000..=1004）。
    pub fn next_frame(&mut self) -> Result<Option<Frame>, Lfm2Error> {
        self.next_frame_with(false)
    }

    /// 按下行规则拆包（不限制 `len` 与 cmd 范围）。
    pub fn next_downlink(&mut self) -> Result<Option<Frame>, Lfm2Error> {
        self.next_frame_with(true)
    }

    /// 若缓冲区开头是完整 12 字节探活请求（`0xad62c1c3`/`cmd=100`）则消费之；
    /// 返回 `None` 表示不是探活请求，`Some(false)` 表示探活头已匹配但半包未齐。
    pub fn consume_probe_request(&mut self) -> Option<bool> {
        if self.buf.len() < 4 {
            return None;
        }
        if u32::from_le_bytes(self.buf[0..4].try_into().ok()?) != crate::gate_lfm2::PROBE_MAGIC {
            return None;
        }
        if self.buf.len() < crate::gate_lfm2::PROBE_LEN {
            return Some(false);
        }
        if u16::from_le_bytes(self.buf[4..6].try_into().ok()?) != crate::gate_lfm2::PROBE_CMD_REQ {
            return None;
        }
        self.buf.drain(..crate::gate_lfm2::PROBE_LEN);
        Some(true)
    }

    fn next_frame_with(&mut self, downlink: bool) -> Result<Option<Frame>, Lfm2Error> {
        if self.buf.len() < FRAME_HEADER_LEN {
            return Ok(None);
        }
        let h = Header::decode(&self.buf).expect("checked header len");
        if h.magic != FRAME_MAGIC {
            return Err(Lfm2Error::BadMagic(h.magic));
        }
        if !downlink && !(up::PASSWORD..=up::CLEAR_QUEUE).contains(&h.cmd) {
            return Err(Lfm2Error::BadCmd(h.cmd));
        }
        if !downlink && h.len > MAX_UPLINK_PAYLOAD as u32 {
            return Err(Lfm2Error::PayloadTooLarge(h.len));
        }
        let total = FRAME_HEADER_LEN + h.len as usize;
        if self.buf.len() < total {
            return Ok(None);
        }
        let payload = self.buf[FRAME_HEADER_LEN..total].to_vec();
        self.buf.drain(..total);
        Ok(Some(Frame {
            p1: h.p1,
            cmd: h.cmd,
            p2: h.p2,
            p3: h.p3,
            payload,
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Lfm2Error {
    #[error("bad magic: {0:#x}")]
    BadMagic(u32),
    #[error("cmd out of range: {0}")]
    BadCmd(u16),
    #[error("uplink payload too large: {0}")]
    PayloadTooLarge(u32),
    #[error("io: {0}")]
    Io(String),
}

/// 会话配置。
#[derive(Debug, Clone)]
pub struct Lfm2Config {
    /// 登录口令（`UpdateServer.ini` `[Setup] Password`），与 GBK 解码后的 `1000` 负载精确比较。
    pub password: String,
    /// 是否要求 `1001` 校验码握手（原版 `Safe` 节 `IsCheckClient`）。
    pub check_client: bool,
    /// 下发 `5001` 后等待 `1001` 通过的超时毫秒数（证据常量 `0x7530`=30000）。
    pub check_timeout_ms: u64,
    /// 普通磁盘文件分块字节数（净室参数，原版块长来自上游缓存块描述符）。
    pub chunk_size: usize,
    /// 探活应答 `+8 u16` 回报给网关的下发端口（`0x7da600` 读自服务端配置字，默认取监听端口）。
    pub advertise_port: u16,
}

impl Default for Lfm2Config {
    fn default() -> Self {
        Self {
            password: String::new(),
            check_client: true,
            check_timeout_ms: 30_000,
            chunk_size: 32 * 1024,
            advertise_port: 0,
        }
    }
}

/// 文件内容来源（复用 `ResourceSrv` 的目录穿越防护与缓存）。
pub trait Lfm2FileSource {
    fn read(&mut self, rel: &str) -> Result<Vec<u8>, String>;
}

impl Lfm2FileSource for crate::ResourceSrv {
    fn read(&mut self, rel: &str) -> Result<Vec<u8>, String> {
        crate::ResourceSrv::get(self, rel, u64::MAX / 4).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone)]
struct FileRequest {
    p1: u32,
    /// 帧 `p2` 低字节（`0x72416a` 记录 `+0x4`），决定子命令分派（`0x722104`）。
    p2: u16,
    rel_path: String,
}

/// `p2∈{0,1,2}` 整文件直发分支（`0x7cad70`）的块头长度：`size-9` 为负载长度。
const WHOLE_FILE_HEADER_LEN: usize = 9;

/// 会话输出：调用方将 `bytes` 写入 TCP socket，并在 `close_now` 为真时关闭连接。
#[derive(Debug, Default)]
pub struct SessionOutput {
    pub bytes: Vec<u8>,
    pub close_now: bool,
    pub events: Vec<Lfm2Event>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lfm2Event {
    LoginResult(bool),
    CheckCodeSent { check1: u32, check2: u32 },
    CheckCodeVerified,
    FileCompleted { path: String, bytes: u64 },
    FileFailed { path: String, reason: String },
    DelayedClose { delay_ms: u64, reason: &'static str },
    QueueCleared,
}

/// 单连接状态机（对应 `TUpdateClientContext` 的握手与队列语义）。
pub struct Lfm2Session {
    cfg: Lfm2Config,
    decoder: FrameDecoder,
    password_ok: bool,
    login_reply_pending: bool,
    check_sent: bool,
    check_ok: bool,
    check1: u32,
    check2: u32,
    check_sent_at_ms: u64,
    queue: VecDeque<FileRequest>,
    close_at_ms: Option<u64>,
    rng: u64,
}

impl Lfm2Session {
    pub fn new(cfg: Lfm2Config, seed: u64) -> Self {
        let seed = if seed == 0 {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x9e37_79b9_7f4a_7c15)
        } else {
            seed
        };
        Self {
            cfg,
            decoder: FrameDecoder::default(),
            password_ok: false,
            login_reply_pending: false,
            check_sent: false,
            check_ok: false,
            check1: 0,
            check2: 0,
            check_sent_at_ms: 0,
            queue: VecDeque::new(),
            close_at_ms: None,
            rng: seed,
        }
    }

    fn next_random(&mut self) -> u32 {
        // 原版 `Random(0x7ffffffe)+1`（`0x721f42`/`0x721f63`），值域 `1..=0x7ffffffe`。
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % 0x7fff_fffe) as u32 + 1
    }

    pub fn password_ok(&self) -> bool {
        self.password_ok
    }

    pub fn check_ok(&self) -> bool {
        self.check_ok
    }

    fn schedule_close(
        &mut self,
        now_ms: u64,
        delay_ms: u64,
        reason: &'static str,
        out: &mut SessionOutput,
    ) {
        let at = now_ms.saturating_add(delay_ms);
        out.events
            .push(Lfm2Event::DelayedClose { delay_ms, reason });
        self.close_at_ms = Some(self.close_at_ms.map_or(at, |prev| prev.min(at)));
    }

    fn send_frame(&self, frame: Frame, out: &mut SessionOutput) {
        out.bytes.extend_from_slice(&frame.to_bytes());
    }

    pub fn feed_with_tick(
        &mut self,
        bytes: &[u8],
        now_ms: u64,
        now_tick: u32,
        out: &mut SessionOutput,
    ) {
        self.decoder.push(bytes);
        loop {
            match self.decoder.consume_probe_request() {
                Some(true) => {
                    out.bytes
                        .extend_from_slice(&crate::gate_lfm2::build_probe_reply(
                            now_tick as u16,
                            self.cfg.advertise_port,
                        ));
                    continue;
                }
                Some(false) => break,
                None => {}
            }
            match self.decoder.next_frame() {
                Ok(Some(frame)) => self.handle_frame(frame, now_ms, out),
                Ok(None) => break,
                Err(_) => {
                    self.schedule_close(now_ms, 10, "invalid frame", out);
                    break;
                }
            }
        }
    }

    fn handle_frame(&mut self, frame: Frame, now_ms: u64, out: &mut SessionOutput) {
        match frame.cmd {
            up::PASSWORD => {
                // 负载按 GBK AnsiString 解码（`0x4113e0` 转码后比较），与配置口令精确相等。
                let (text, _, _) = encoding_rs::GBK.decode(&frame.payload);
                self.password_ok = text.as_ref() == self.cfg.password;
                self.login_reply_pending = true;
                out.events.push(Lfm2Event::LoginResult(self.password_ok));
            }
            up::CHECK_CODE => {
                // 客户端把摘要放在帧头 `p1` 与 `p3`（`0x723d46`/`0x723d52` 读 `[rbp+0x230]`/`[rbp+0x238]`）。
                let (ea, eb) = expected_check_reply(self.check1, self.check2);
                if frame.p1 == ea && frame.p3 == eb {
                    self.check_ok = true;
                    out.events.push(Lfm2Event::CheckCodeVerified);
                } else {
                    // 校验失败不置位 `check_ok`，原版按 `CheckClientFailMode` 处理并延时 10ms 关闭。
                    self.schedule_close(now_ms, 10, "check code mismatch", out);
                }
            }
            up::FILE_REQUEST => {
                if !self.password_ok {
                    return;
                }
                if frame.payload.is_empty() {
                    out.events.push(Lfm2Event::FileFailed {
                        path: String::new(),
                        reason: "empty file name".into(),
                    });
                    self.schedule_close(now_ms, 300, "empty file name", out);
                    return;
                }
                let (text, _, _) = encoding_rs::GBK.decode(&frame.payload);
                let rel = text.replace('\\', "/");
                self.queue.push_back(FileRequest {
                    p1: frame.p1,
                    p2: frame.p2,
                    rel_path: rel,
                });
            }
            up::NOOP => {}
            up::CLEAR_QUEUE => {
                self.queue.clear();
                out.events.push(Lfm2Event::QueueCleared);
            }
            _ => {}
        }
    }

    /// 不带 tick 参数的兼容入口（探活应答 `+6` 退化为时间毫秒低 16 位）。
    pub fn feed(&mut self, bytes: &[u8], now_ms: u64, out: &mut SessionOutput) {
        self.feed_with_tick(bytes, now_ms, now_ms as u32, out);
    }

    /// 驱动周期任务（登录应答、5001 下发、超时、队列文件发送）。返回是否保持连接。
    pub fn tick(
        &mut self,
        now_ms: u64,
        now_tick: u32,
        files: &mut dyn Lfm2FileSource,
        out: &mut SessionOutput,
    ) -> bool {
        if let Some(at) = self.close_at_ms
            && now_ms >= at
        {
            out.close_now = true;
            return false;
        }

        // 5000 登录应答（`0x721e8b`）：p1=0, p2=ok, p3=GetTickCount。
        if self.login_reply_pending {
            self.login_reply_pending = false;
            self.send_frame(
                Frame::new(
                    down::LOGIN_REPLY,
                    0,
                    u16::from(self.password_ok),
                    now_tick,
                    vec![],
                ),
                out,
            );
        }

        // 5001 校验码下发（`0x721f04`）：口令正确且 IsCheckClient 开启且尚未下发。
        if self.password_ok && self.cfg.check_client && !self.check_sent {
            self.check1 = self.next_random();
            self.check2 = self.next_random();
            self.send_frame(
                Frame::new(down::CHECK_CODE, self.check1, 0, self.check2, vec![]),
                out,
            );
            self.check_sent = true;
            self.check_ok = false;
            self.check_sent_at_ms = now_ms;
            out.events.push(Lfm2Event::CheckCodeSent {
                check1: self.check1,
                check2: self.check2,
            });
        }

        // 校验超时（`0x722011`）：下发后 30000ms 内 `check_ok` 未置位则关闭。
        if self.check_sent
            && !self.check_ok
            && now_ms.saturating_sub(self.check_sent_at_ms) >= self.cfg.check_timeout_ms
        {
            out.close_now = true;
            return false;
        }

        // 每次 tick 最多处理一个队列请求，避免单个连接长占线程。
        if let Some(req) = self.queue.pop_front() {
            self.serve_file(&req, files, out);
        }

        !out.close_now
    }

    fn serve_file(
        &self,
        req: &FileRequest,
        files: &mut dyn Lfm2FileSource,
        out: &mut SessionOutput,
    ) {
        let data = match files.read(&req.rel_path) {
            Ok(d) => d,
            Err(reason) => {
                // 不可读/空文件均发 5002 空帧结束（`0x7cd30f`/`0x7cd789`）。
                self.send_frame(Frame::new(down::FILE_END, req.p1, 0, 0, vec![]), out);
                out.events.push(Lfm2Event::FileFailed {
                    path: req.rel_path.clone(),
                    reason,
                });
                return;
            }
        };
        // `p2∈{0,1,2}`（声音/地图/其他）走整文件直发 `0x7cad70`：资源视为「9 字节头 + 负载」，
        // `len=size-9`（`[rbp+0x70]`）、`p3`=头部字节 4..7（`[rbp+0x4b]`）、`cmd` 由头部字节 8
        // （`[rbp+0x4f]`）决定（`0→5003`，`≠0→5004`），一次发完；`size<=9` 无负载直接 `5002`。
        if req.p2 <= 2 {
            if data.len() <= WHOLE_FILE_HEADER_LEN {
                self.send_frame(Frame::new(down::FILE_END, req.p1, 0, 0, vec![]), out);
                out.events.push(Lfm2Event::FileFailed {
                    path: req.rel_path.clone(),
                    reason: "no payload after 9-byte header".into(),
                });
                return;
            }
            let header = &data[..WHOLE_FILE_HEADER_LEN];
            let p3 = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
            let cmd = if header[8] == 0 {
                down::FILE_DATA
            } else {
                down::FILE_DATA_FLAG
            };
            self.send_frame(
                Frame::new(cmd, req.p1, 0, p3, data[WHOLE_FILE_HEADER_LEN..].to_vec()),
                out,
            );
            self.send_frame(Frame::new(down::FILE_END, req.p1, 0, 0, vec![]), out);
            out.events.push(Lfm2Event::FileCompleted {
                path: req.rel_path.clone(),
                bytes: (data.len() - WHOLE_FILE_HEADER_LEN) as u64,
            });
            return;
        }
        if !data.is_empty() {
            let chunk = self.cfg.chunk_size.max(1);
            for (idx, part) in data.chunks(chunk).enumerate() {
                // 普通磁盘文件统一使用 5003（`0x7cd62b`）；上游 5004 对应缓存私有块 flag!=0。
                // p1 回显请求 p1；p3 写块起始字节偏移。
                let offset = (idx * chunk) as u32;
                self.send_frame(
                    Frame::new(down::FILE_DATA, req.p1, 0, offset, part.to_vec()),
                    out,
                );
            }
        }
        self.send_frame(Frame::new(down::FILE_END, req.p1, 0, 0, vec![]), out);
        out.events.push(Lfm2Event::FileCompleted {
            path: req.rel_path.clone(),
            bytes: data.len() as u64,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct MapFiles(HashMap<String, Vec<u8>>);
    impl Lfm2FileSource for MapFiles {
        fn read(&mut self, rel: &str) -> Result<Vec<u8>, String> {
            self.0
                .get(rel)
                .cloned()
                .ok_or_else(|| "not found".to_string())
        }
    }

    fn uplink(cmd: u16, p1: u32, p3: u32, payload: &[u8]) -> Vec<u8> {
        Frame::new(cmd, p1, 0, p3, payload.to_vec()).to_bytes()
    }

    fn uplink_p2(cmd: u16, p1: u32, p2: u16, p3: u32, payload: &[u8]) -> Vec<u8> {
        Frame::new(cmd, p1, p2, p3, payload.to_vec()).to_bytes()
    }

    fn collect_frames(bytes: &[u8]) -> Vec<Frame> {
        let mut dec = FrameDecoder::default();
        dec.push(bytes);
        let mut out = Vec::new();
        while let Some(f) = dec.next_downlink().unwrap() {
            out.push(f);
        }
        assert_eq!(dec.buf.len(), 0);
        out
    }

    #[test]
    fn frame_roundtrip_and_fragmented_sticky_packets() {
        let f1 = Frame::new(up::PASSWORD, 0, 0, 0, b"secret".to_vec());
        let f2 = Frame::new(up::FILE_REQUEST, 42, 0, 7, "map/1.map".as_bytes().to_vec());
        let mut raw = f1.to_bytes();
        raw.extend_from_slice(&f2.to_bytes());
        let mut dec = FrameDecoder::default();
        let mut got = Vec::new();
        for b in &raw {
            dec.push(&[*b]);
            if let Some(f) = dec.next_frame().unwrap() {
                got.push(f);
            }
        }
        assert_eq!(got, vec![f1, f2]);
        assert!(dec.next_frame().unwrap().is_none());
    }

    #[test]
    fn invalid_magic_cmd_len_rejected() {
        let mut bad_magic = uplink(up::PASSWORD, 0, 0, b"");
        bad_magic[0] = 0;
        let mut dec = FrameDecoder::default();
        dec.push(&bad_magic);
        assert_eq!(dec.next_frame(), Err(Lfm2Error::BadMagic(0xbbdd_ee00)));

        let mut dec = FrameDecoder::default();
        dec.push(&uplink(999, 0, 0, b""));
        assert_eq!(dec.next_frame(), Err(Lfm2Error::BadCmd(999)));
        let mut dec = FrameDecoder::default();
        dec.push(&uplink(1005, 0, 0, b""));
        assert_eq!(dec.next_frame(), Err(Lfm2Error::BadCmd(1005)));

        let mut dec = FrameDecoder::default();
        dec.push(&uplink(up::PASSWORD, 0, 0, &vec![0u8; 201]));
        assert_eq!(dec.next_frame(), Err(Lfm2Error::PayloadTooLarge(201)));
        let mut ok = FrameDecoder::default();
        ok.push(&uplink(up::PASSWORD, 0, 0, &[0u8; 200]));
        assert!(ok.next_frame().unwrap().is_some());
    }

    #[test]
    fn golden_check_digests_match_evidence_vectors() {
        assert_eq!(
            expected_check_reply(123456, 789012),
            (2_064_003_167, 28_036_914)
        );
        assert_eq!(expected_check_reply(1, 1), (1_916_794_767, 50_961));
        assert_eq!(
            expected_check_reply(2_147_483_646, 100),
            (1_082_369_846, 13_046_832)
        );
    }

    #[test]
    fn login_handshake_and_check_code_flow() {
        let cfg = Lfm2Config {
            password: "pw中文".into(),
            check_client: true,
            ..Default::default()
        };
        let mut s = Lfm2Session::new(cfg, 7);
        let mut files = MapFiles(HashMap::new());
        let mut out = SessionOutput::default();

        // 错误口令：5000 p2=0，不下发 5001。
        s.feed(&uplink(up::PASSWORD, 0, 0, b"wrong"), 0, &mut out);
        assert!(s.tick(0, 100, &mut files, &mut out));
        let frames = collect_frames(&out.bytes);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].cmd, down::LOGIN_REPLY);
        assert_eq!(frames[0].p2, 0);
        assert_eq!(frames[0].p3, 100);
        out.bytes.clear();

        // 正确 GBK 口令：先发 5000 p2=1，再发 5001 随机数。
        let pwd_gbk = encoding_rs::GBK.encode("pw中文").0.to_vec();
        s.feed(&uplink(up::PASSWORD, 0, 0, &pwd_gbk), 10, &mut out);
        assert!(s.tick(10, 200, &mut files, &mut out));
        let frames = collect_frames(&out.bytes);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].cmd, down::LOGIN_REPLY);
        assert_eq!(frames[0].p2, 1);
        assert_eq!(frames[1].cmd, down::CHECK_CODE);
        assert!(frames[1].p1 > 0 && frames[1].p3 > 0);
        let (c1, c2) = (frames[1].p1, frames[1].p3);
        out.bytes.clear();

        // 正确 1001 回传 p1/p3 摘要 → check_ok，不关闭。
        let (p1, p3) = expected_check_reply(c1, c2);
        s.feed(&uplink(up::CHECK_CODE, p1, p3, b""), 20, &mut out);
        assert!(s.tick(20_000, 20_200, &mut files, &mut out));
        assert!(s.check_ok());
        assert!(!out.close_now);
        assert!(s.tick(31_000, 31_000, &mut files, &mut out));
    }

    #[test]
    fn check_timeout_and_mismatch_close_connection() {
        let cfg = Lfm2Config {
            password: "x".into(),
            check_client: true,
            check_timeout_ms: 30_000,
            ..Default::default()
        };
        let mut s = Lfm2Session::new(cfg, 9);
        let mut files = MapFiles(HashMap::new());
        let mut out = SessionOutput::default();
        s.feed(&uplink(up::PASSWORD, 0, 0, b"x"), 0, &mut out);
        assert!(s.tick(0, 0, &mut files, &mut out));
        assert!(!s.check_ok());
        assert!(s.tick(29_999, 29_999, &mut files, &mut out));
        assert!(!s.tick(30_000, 30_000, &mut files, &mut out));
        assert!(out.close_now);

        let mut s = Lfm2Session::new(
            Lfm2Config {
                password: "x".into(),
                ..Default::default()
            },
            9,
        );
        let mut out = SessionOutput::default();
        s.feed(&uplink(up::PASSWORD, 0, 0, b"x"), 0, &mut out);
        assert!(s.tick(0, 0, &mut files, &mut out));
        s.feed(&uplink(up::CHECK_CODE, 1, 2, b""), 10, &mut out);
        assert!(s.tick(10, 10, &mut files, &mut out));
        assert!(!s.check_ok());
        assert!(s.tick(19, 19, &mut files, &mut out));
        assert!(!s.tick(20, 20, &mut files, &mut out));
    }

    #[test]
    fn file_request_requires_login_and_streams_chunks() {
        let cfg = Lfm2Config {
            password: "p".into(),
            check_client: false,
            chunk_size: 4,
            ..Default::default()
        };
        let mut s = Lfm2Session::new(cfg, 3);
        let mut files = MapFiles(HashMap::from([(
            "data/a.map".to_string(),
            vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        )]));
        let mut out = SessionOutput::default();

        // 未登录发 1002：忽略。
        s.feed(
            &uplink_p2(up::FILE_REQUEST, 55, 4, 0, b"data/a.map"),
            0,
            &mut out,
        );
        assert!(s.tick(0, 0, &mut files, &mut out));
        assert!(out.bytes.is_empty());

        // 登录后分块（`p2=4` 块容器 worker 分支）：4+4+2 → 5003,5003,5003 + 5002 结束帧。
        s.feed(&uplink(up::PASSWORD, 0, 0, b"p"), 1, &mut out);
        assert!(s.tick(1, 1, &mut files, &mut out));
        // 0x5c 即 Windows 分隔符，验证服务端归一化为 `/`（源码不写反斜杠字面量以符合跨平台扫描纪律）。
        let win_path = [b"data".as_slice(), &[0x5c], b"a.map".as_slice()].concat();
        s.feed(
            &uplink_p2(up::FILE_REQUEST, 55, 4, 0, &win_path),
            2,
            &mut out,
        );
        assert!(s.tick(2, 2, &mut files, &mut out));
        let frames = collect_frames(&out.bytes);
        let data_frames: Vec<_> = frames
            .iter()
            .filter(|f| f.cmd != down::LOGIN_REPLY)
            .collect();
        assert_eq!(
            data_frames.iter().map(|f| f.cmd).collect::<Vec<_>>(),
            vec![
                down::FILE_DATA,
                down::FILE_DATA,
                down::FILE_DATA,
                down::FILE_END
            ]
        );
        assert_eq!(data_frames[0].p1, 55);
        assert_eq!(data_frames[0].payload, vec![1, 2, 3, 4]);
        assert_eq!(data_frames[1].p3, 4);
        assert_eq!(data_frames[2].payload, vec![9, 10]);

        // 不存在文件：回 5002 空载。
        out.bytes.clear();
        s.feed(
            &uplink_p2(up::FILE_REQUEST, 77, 4, 0, b"missing.map"),
            3,
            &mut out,
        );
        assert!(s.tick(3, 3, &mut files, &mut out));
        let frames = collect_frames(&out.bytes);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].cmd, down::FILE_END);
        assert_eq!(frames[0].p1, 77);

        // 1004 清队列 + 空路径延时关闭。
        out.bytes.clear();
        s.feed(&uplink(up::CLEAR_QUEUE, 0, 0, b""), 4, &mut out);
        s.feed(&uplink(up::FILE_REQUEST, 0, 0, b""), 5, &mut out);
        assert!(s.tick(5, 5, &mut files, &mut out));
        assert!(s.tick(304, 304, &mut files, &mut out));
        assert!(!s.tick(305, 305, &mut files, &mut out));
        assert!(out.close_now);
    }

    #[test]
    fn whole_file_branch_strips_nine_byte_header() {
        let cfg = Lfm2Config {
            password: "p".into(),
            check_client: false,
            ..Default::default()
        };
        let mut s = Lfm2Session::new(cfg, 5);
        let mut header_zero = [0u8; WHOLE_FILE_HEADER_LEN];
        header_zero[4..8].copy_from_slice(&0x0012_3456u32.to_le_bytes());
        let mut with_data = header_zero.to_vec();
        with_data.extend_from_slice(b"payload-bytes");
        let mut header_flag = header_zero;
        header_flag[8] = 1;
        let mut cached = header_flag.to_vec();
        cached.extend_from_slice(b"cache-blk");
        let mut files = MapFiles(HashMap::from([
            ("wav/sound.lst".to_string(), with_data),
            ("wav/cache.lst".to_string(), cached),
            ("wav/tiny.lst".to_string(), vec![0u8; WHOLE_FILE_HEADER_LEN]),
        ]));
        let mut out = SessionOutput::default();
        s.feed(&uplink(up::PASSWORD, 0, 0, b"p"), 0, &mut out);
        assert!(s.tick(0, 0, &mut files, &mut out));

        // `p2=0` 整文件直发（`0x7cad70`）：剥 9 字节头、`p3`=头部字节 4..7、`cmd` 由字节 8 决定。
        out.bytes.clear();
        s.feed(
            &uplink_p2(up::FILE_REQUEST, 9, 0, 0xffff_ffff, b"wav/sound.lst"),
            1,
            &mut out,
        );
        assert!(s.tick(1, 1, &mut files, &mut out));
        let frames = collect_frames(&out.bytes);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].cmd, down::FILE_DATA);
        assert_eq!(frames[0].p1, 9);
        assert_eq!(frames[0].p2, 0);
        assert_eq!(frames[0].p3, 0x0012_3456);
        assert_eq!(frames[0].payload, b"payload-bytes".to_vec());
        assert_eq!(frames[1].cmd, down::FILE_END);
        assert_eq!(frames[1].p1, 9);

        // 头部字节 8 != 0 → 5004（缓存块 flag 分支）。
        out.bytes.clear();
        s.feed(
            &uplink_p2(up::FILE_REQUEST, 10, 1, 0, b"wav/cache.lst"),
            2,
            &mut out,
        );
        assert!(s.tick(2, 2, &mut files, &mut out));
        let frames = collect_frames(&out.bytes);
        assert_eq!(frames[0].cmd, down::FILE_DATA_FLAG);
        assert_eq!(frames[0].payload, b"cache-blk".to_vec());
        assert_eq!(frames[1].cmd, down::FILE_END);

        // 只有 9 字节头、无负载 → 只回 5002。
        out.bytes.clear();
        s.feed(
            &uplink_p2(up::FILE_REQUEST, 11, 2, 0, b"wav/tiny.lst"),
            3,
            &mut out,
        );
        assert!(s.tick(3, 3, &mut files, &mut out));
        let frames = collect_frames(&out.bytes);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].cmd, down::FILE_END);
        assert_eq!(frames[0].p1, 11);
    }
}
