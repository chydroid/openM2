//! openm2-listsrv：TCP 列表服务器 :1923 兼容（F12，P5-T07）。
//!
//! 规格：docs/protocol/listsrv.md（证据：dump_TCP列表服务器 setup.ini/ServerPort/
//! 空连接超时；登录器/列表格式.txt 格式样本）。
//! GBK↔UTF-8 仅在本 crate 边界（§2.5 纪律）。

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// 列表最小有效字节数（使用说明.txt：<1K 视为无效）。
pub const MIN_LIST_BYTES: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListError {
    #[error("list too small: {0} bytes (< {MIN_LIST_BYTES})")]
    TooSmall(usize),
    #[error("bad line {0}: {1}")]
    BadLine(usize, &'static str),
    #[error("io: {0}")]
    Io(String),
}

/// 一条服务器列表条目（10 字段，listsrv.md §2）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListEntry {
    pub color: i32,
    pub group: String,
    pub title: String,
    pub name: String,
    pub ip: String,
    pub port: u16,
    pub auto_expand: bool,
    pub micro_ip: String,
    /// 0 = 不使用微端。
    pub micro_port: u16,
    /// 0 = 不使用防火墙。
    pub shield_port: u16,
    pub shield_type: u8,
}

/// 组头行（`颜色=组标题|`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupHeader {
    pub color: i32,
    pub group: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerList {
    pub entries: Vec<ListEntry>,
    pub groups: Vec<GroupHeader>,
}

/// GBK 字节 → UTF-8 文本（边界转码）。
pub fn gbk_to_utf8(bytes: &[u8]) -> String {
    let (cow, _, _) = encoding_rs::GBK.decode(bytes);
    cow.into_owned()
}

/// UTF-8 文本 → GBK 字节（回发原始格式）。
pub fn utf8_to_gbk(text: &str) -> Vec<u8> {
    let (cow, _, _) = encoding_rs::GBK.encode(text);
    cow.into_owned()
}

fn parse_color(s: &str) -> Result<i32, &'static str> {
    let t = s.trim();
    if t.is_empty() {
        return Ok(-1);
    }
    t.parse().map_err(|_| "bad color")
}

/// 解析列表文本（UTF-8；调用方先做 GBK 边界转码）。
pub fn parse_list(text: &str) -> Result<ServerList, ListError> {
    let mut out = ServerList::default();
    let mut in_server = false;
    for (i, raw) in text.lines().enumerate() {
        let s = raw.trim();
        if s.is_empty() || s.starts_with(';') {
            continue;
        }
        if s.eq_ignore_ascii_case("[Server]") {
            in_server = true;
            continue;
        }
        if s.starts_with('[') {
            in_server = false;
            continue;
        }
        if !in_server {
            continue;
        }
        let (color_s, body) = s
            .split_once('=')
            .ok_or(ListError::BadLine(i + 1, "missing ="))?;
        let color = parse_color(color_s).map_err(|e| ListError::BadLine(i + 1, e))?;
        let fields: Vec<&str> = body.split('|').collect();
        match fields.len() {
            // 组头行：`251=网通服务器|` → split 得 ["网通服务器", ""]
            2 if fields[1].is_empty() => {
                out.groups.push(GroupHeader {
                    color,
                    group: fields[0].into(),
                });
            }
            10 => {
                let port: u16 = fields[4]
                    .parse()
                    .map_err(|_| ListError::BadLine(i + 1, "bad port"))?;
                let expand: u8 = fields[5]
                    .parse()
                    .map_err(|_| ListError::BadLine(i + 1, "bad expand"))?;
                if expand > 1 {
                    return Err(ListError::BadLine(i + 1, "expand not 0/1"));
                }
                let micro_port: u16 = fields[7]
                    .parse()
                    .map_err(|_| ListError::BadLine(i + 1, "bad micro port"))?;
                let shield_port: u16 = fields[8]
                    .parse()
                    .map_err(|_| ListError::BadLine(i + 1, "bad shield port"))?;
                let shield_type: u8 = fields[9]
                    .parse()
                    .map_err(|_| ListError::BadLine(i + 1, "bad shield type"))?;
                if fields[3].is_empty() {
                    return Err(ListError::BadLine(i + 1, "empty ip"));
                }
                out.entries.push(ListEntry {
                    color,
                    group: fields[0].into(),
                    title: fields[1].into(),
                    name: fields[2].into(),
                    ip: fields[3].into(),
                    port,
                    auto_expand: expand == 1,
                    micro_ip: fields[6].into(),
                    micro_port,
                    shield_port,
                    shield_type,
                });
            }
            _ => return Err(ListError::BadLine(i + 1, "field count not 10")),
        }
    }
    Ok(out)
}

/// 加载列表文件（GBK 边界 + <1KB 无效规则）。
pub fn load_list_file(path: &Path) -> Result<(ServerList, Vec<u8>), ListError> {
    let bytes = std::fs::read(path).map_err(|e| ListError::Io(e.to_string()))?;
    if bytes.len() < MIN_LIST_BYTES {
        return Err(ListError::TooSmall(bytes.len()));
    }
    let text = gbk_to_utf8(&bytes);
    let list = parse_list(&text)?;
    Ok((list, bytes))
}

/// setup.ini 关键项（listsrv.md §1）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    pub server_port: u16,
    pub empty_link_secs: u64,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            server_port: 1923,
            empty_link_secs: 5,
        }
    }
}

/// 解析 setup.ini（仅取 [setup] 的 ServerPort/EmptyLinkTime；GBK 边界）。
pub fn parse_setup(bytes: &[u8]) -> Setup {
    let text = gbk_to_utf8(bytes);
    let mut s = Setup::default();
    let mut in_setup = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_setup = line.eq_ignore_ascii_case("[setup]");
            continue;
        }
        if !in_setup || line.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "ServerPort" => {
                    if let Ok(p) = v.trim().parse() {
                        s.server_port = p;
                    }
                }
                "EmptyLinkTime" => {
                    if let Ok(t) = v.trim().parse() {
                        s.empty_link_secs = t;
                    }
                }
                _ => {}
            }
        }
    }
    s
}

/// 列表目录热加载：按 mtime 检测变化（AutoReadFile 语义）。
pub struct ListDir {
    dir: PathBuf,
    /// 文件名 → (mtime, 原始 GBK 字节)。
    loaded: Vec<(String, SystemTime, Vec<u8>)>,
}

impl ListDir {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            loaded: Vec::new(),
        }
    }

    /// 扫描目录，重载新增/变更的 .txt；返回本次是否有变化。
    /// 无效列表（<1KB/解析失败）跳过不加载。
    pub fn refresh(&mut self) -> Result<bool, ListError> {
        let rd = std::fs::read_dir(&self.dir).map_err(|e| ListError::Io(e.to_string()))?;
        let mut changed = false;
        let mut seen: Vec<String> = Vec::new();
        for ent in rd.flatten() {
            let path = ent.path();
            if path.extension().and_then(|e| e.to_str()) != Some("txt") {
                continue;
            }
            let fname = path.file_name().unwrap().to_string_lossy().into_owned();
            seen.push(fname.clone());
            let mtime = ent
                .metadata()
                .and_then(|m| m.modified())
                .map_err(|e| ListError::Io(e.to_string()))?;
            if let Some((_, old_mt, _)) = self.loaded.iter().find(|(n, _, _)| *n == fname)
                && *old_mt == mtime
            {
                continue;
            }
            match load_list_file(&path) {
                Ok((_, bytes)) => {
                    self.loaded.retain(|(n, _, _)| *n != fname);
                    self.loaded.push((fname, mtime, bytes));
                    changed = true;
                }
                Err(_) => continue, // 无效列表不予加载
            }
        }
        // 删除的文件移除
        let before = self.loaded.len();
        self.loaded.retain(|(n, _, _)| seen.contains(n));
        if self.loaded.len() != before {
            changed = true;
        }
        Ok(changed)
    }

    /// 按名称取原始 GBK 字节（回发客户端）。
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.loaded
            .iter()
            .find(|(n, _, _)| n == name)
            .map(|(_, _, b)| b.as_slice())
    }

    /// LFM2 原版列表请求查找（`0x4b2e18` 调 `0x40b5b4` CompareText，ASCII 大小写不敏感）：
    /// 兼容请求带 `.txt` 文件名或仅列表名（不带扩展名），忽略路径分隔符前缀。
    pub fn get_lfm2(&self, name: &str) -> Option<&[u8]> {
        let clean = name.trim().replace('\\', "/");
        let base = clean.rsplit('/').next().unwrap_or("");
        self.loaded
            .iter()
            .find(|(n, _, _)| {
                if n.eq_ignore_ascii_case(base) {
                    return true;
                }
                let stem = n
                    .get(..n.len().saturating_sub(4))
                    .filter(|_| n.to_ascii_lowercase().ends_with(".txt"));
                stem.is_some_and(|s| s.eq_ignore_ascii_case(base))
            })
            .map(|(_, _, b)| b.as_slice())
    }

    pub fn names(&self) -> Vec<&str> {
        self.loaded.iter().map(|(n, _, _)| n.as_str()).collect()
    }
}

/// LFM2 `TCP列表服务器` 列表请求魔数（`+0 u32` 小端，`0x4b4497` 比较常量）。
pub const LFM2_LIST_MAGIC: u32 = 0x5676_cf96;
/// 请求固定头长度：`magic(4) + name_len(4)`。
pub const LFM2_LIST_HEADER_LEN: usize = 8;
/// 单文件名字节数防御上限（原版按 `name_len+8` 等包，净室限制异常超长头）。
pub const LFM2_MAX_NAME_LEN: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lfm2ListError {
    BadMagic(u32),
    EmptyName,
    NameTooLong(usize),
}

impl std::fmt::Display for Lfm2ListError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadMagic(m) => write!(f, "bad list request magic {m:#x}"),
            Self::EmptyName => write!(f, "empty list name"),
            Self::NameTooLong(n) => write!(f, "list name too long: {n}"),
        }
    }
}

impl std::error::Error for Lfm2ListError {}

/// 构造 LFM2 列表请求帧：`magic(u32 LE) | name_len(u32 LE) | GBK(name)`。
pub fn build_lfm2_list_request(name: &str) -> Vec<u8> {
    let (gbk, _, _) = encoding_rs::GBK.encode(name);
    let mut out = Vec::with_capacity(LFM2_LIST_HEADER_LEN + gbk.len());
    out.extend_from_slice(&LFM2_LIST_MAGIC.to_le_bytes());
    out.extend_from_slice(&(gbk.len() as u32).to_le_bytes());
    out.extend_from_slice(&gbk);
    out
}

/// 构造 LFM2 列表应答帧：`data_len(u32 LE) | raw_gbk_bytes`（`0x4b4525..0x4b4549` 两次 Send）。
pub fn encode_lfm2_list_reply(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

/// 流式列表请求解码器（允许粘包/半包；消费步长 `name_len+8`，见 `0x4b4598..0x4b45b1`）。
#[derive(Debug, Default)]
pub struct Lfm2ListDecoder {
    buf: Vec<u8>,
}

impl Lfm2ListDecoder {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// 取下一个请求的 UTF-8 列表名。
    /// 返回 `Ok(None)` 表示半包继续等待；返回 `Err` 时调用方应直接断开（对应原版 `0x4661f8`）。
    pub fn next_request(&mut self) -> Result<Option<String>, Lfm2ListError> {
        if self.buf.len() < LFM2_LIST_HEADER_LEN {
            return Ok(None);
        }
        let magic = u32::from_le_bytes(self.buf[0..4].try_into().unwrap());
        if magic != LFM2_LIST_MAGIC {
            return Err(Lfm2ListError::BadMagic(magic));
        }
        let name_len = u32::from_le_bytes(self.buf[4..8].try_into().unwrap()) as usize;
        if name_len == 0 {
            return Err(Lfm2ListError::EmptyName);
        }
        if name_len > LFM2_MAX_NAME_LEN {
            return Err(Lfm2ListError::NameTooLong(name_len));
        }
        if self.buf.len() < LFM2_LIST_HEADER_LEN + name_len {
            return Ok(None);
        }
        let name_bytes: Vec<u8> =
            self.buf[LFM2_LIST_HEADER_LEN..LFM2_LIST_HEADER_LEN + name_len].to_vec();
        self.buf.drain(..LFM2_LIST_HEADER_LEN + name_len);
        let (text, _, _) = encoding_rs::GBK.decode(&name_bytes);
        Ok(Some(text.into_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 按格式自建 ASCII/中文夹具（不复制原版数据）。
    fn fixture_text() -> String {
        let mut s = String::from(
            "[Server]\n; comment\n\
251=电信服务器|测试标题A|测试名称A|127.0.0.1|7000|1|127.0.0.1|0|0|0\n\
251=网通服务器|测试标题B|测试名称B|127.0.0.1|7001|0|127.0.0.1|7009|0|0\n\
251=网通服务器|\n",
        );
        // 填充到 >=1KB（注释行）
        while s.len() < MIN_LIST_BYTES {
            s.push_str("; padding padding padding padding padding padding padding padding\n");
        }
        s
    }

    #[test]
    fn parse_entries_and_group_header() {
        let list = parse_list(&fixture_text()).unwrap();
        assert_eq!(list.entries.len(), 2);
        assert_eq!(list.groups.len(), 1);
        assert_eq!(
            list.groups[0],
            GroupHeader {
                color: 251,
                group: "网通服务器".into()
            }
        );
        let a = &list.entries[0];
        assert_eq!(a.port, 7000);
        assert!(a.auto_expand);
        assert_eq!(a.micro_port, 0);
        let b = &list.entries[1];
        assert!(!b.auto_expand);
        assert_eq!(b.micro_port, 7009);
        assert_eq!(b.color, 251);
    }

    #[test]
    fn parse_rejects_bad_lines() {
        assert!(matches!(
            parse_list("[Server]\n251=a|b|c\n"),
            Err(ListError::BadLine(2, _))
        ));
        assert!(matches!(
            parse_list("[Server]\n251=a|b|c|1.2.3.4|xx|1|1.2.3.4|0|0|0\n"),
            Err(ListError::BadLine(2, _))
        ));
        assert!(matches!(
            parse_list("[Server]\n251=a|b|c|1.2.3.4|7000|2|1.2.3.4|0|0|0\n"),
            Err(ListError::BadLine(2, _))
        ));
        assert!(matches!(
            parse_list("[Server]\nno-equals\n"),
            Err(ListError::BadLine(2, _))
        ));
        assert!(matches!(
            parse_list("[Server]\n251=a|b|c||7000|1|1.2.3.4|0|0|0\n"),
            Err(ListError::BadLine(2, _))
        ));
        // 其他节忽略
        let l = parse_list("[Other]\n251=x\n[Server]\n251=g|\n").unwrap();
        assert_eq!(l.groups.len(), 1);
        // 空颜色 = -1
        let l = parse_list("[Server]\n=g|\n").unwrap();
        assert_eq!(l.groups[0].color, -1);
    }

    #[test]
    fn gbk_roundtrip_and_small_file() {
        let text = fixture_text();
        let gbk = utf8_to_gbk(&text);
        assert_eq!(gbk_to_utf8(&gbk), text);
        // <1KB 无效
        let dir = std::env::temp_dir().join(format!("openm2-listsrv-small-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let small = dir.join("small.txt");
        std::fs::write(&small, utf8_to_gbk("[Server]\n251=g|\n")).unwrap();
        assert!(matches!(
            load_list_file(&small),
            Err(ListError::TooSmall(_))
        ));
        // 有效文件
        let ok = dir.join("ok.txt");
        std::fs::write(&ok, &gbk).unwrap();
        let (list, raw) = load_list_file(&ok).unwrap();
        assert_eq!(list.entries.len(), 2);
        assert_eq!(raw, gbk);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn setup_parse() {
        let ini = utf8_to_gbk("[setup]\nServerPort=1923\nEmptyLinkTime=5\nAutoReadFile=1\n;注释\n");
        let s = parse_setup(&ini);
        assert_eq!(
            s,
            Setup {
                server_port: 1923,
                empty_link_secs: 5
            }
        );
        // 缺省与坏值容错
        let s = parse_setup(b"[setup]\nServerPort=abc\n");
        assert_eq!(s, Setup::default());
        let s = parse_setup(b"[setup]\nServerPort=2923\nEmptyLinkTime=9\n");
        assert_eq!(s.server_port, 2923);
        assert_eq!(s.empty_link_secs, 9);
    }

    #[test]
    fn listdir_hot_reload() {
        let dir = std::env::temp_dir().join(format!("openm2-listsrv-dir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut ld = ListDir::new(&dir);
        assert!(!ld.refresh().unwrap()); // 空目录
        let f = dir.join("a.txt");
        std::fs::write(&f, utf8_to_gbk(&fixture_text())).unwrap();
        assert!(ld.refresh().unwrap());
        assert_eq!(ld.names(), vec!["a.txt"]);
        assert!(ld.get("a.txt").is_some());
        // 未变更 → false
        assert!(!ld.refresh().unwrap());
        // 无效小文件不加载
        std::fs::write(dir.join("bad.txt"), b"[Server]\n").unwrap();
        assert!(!ld.refresh().unwrap());
        assert!(ld.get("bad.txt").is_none());
        // 删除 → 移除
        std::fs::remove_file(&f).unwrap();
        assert!(ld.refresh().unwrap());
        assert!(ld.names().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// TCP 回环集成：连上即收列表原始字节（GBK）。
    #[test]
    fn tcp_serve_roundtrip() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let gbk = utf8_to_gbk(&fixture_text());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let payload = gbk.clone();
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            sock.set_write_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            sock.write_all(&payload).unwrap();
        });
        let mut client = std::net::TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut got = Vec::new();
        client.read_to_end(&mut got).unwrap();
        server.join().unwrap();
        assert_eq!(got, gbk);
        assert_eq!(parse_list(&gbk_to_utf8(&got)).unwrap().entries.len(), 2);
    }

    #[test]
    fn lfm2_list_codec_and_partial() {
        let req = build_lfm2_list_request("列表一.txt");
        let mut dec = Lfm2ListDecoder::default();
        dec.push(&req[..6]);
        assert_eq!(dec.next_request().unwrap(), None);
        dec.push(&req[6..]);
        assert_eq!(dec.next_request().unwrap().as_deref(), Some("列表一.txt"));
        // 粘包两帧
        let mut two = build_lfm2_list_request("a.txt");
        two.extend_from_slice(&build_lfm2_list_request("b.txt"));
        dec.push(&two);
        assert_eq!(dec.next_request().unwrap().as_deref(), Some("a.txt"));
        assert_eq!(dec.next_request().unwrap().as_deref(), Some("b.txt"));
        // 坏魔数与空名拒绝
        let mut bad = req.clone();
        bad[0] ^= 0xff;
        dec.push(&bad);
        assert!(dec.next_request().is_err());
        let mut dec2 = Lfm2ListDecoder::default();
        dec2.push(&LFM2_LIST_MAGIC.to_le_bytes());
        dec2.push(&0u32.to_le_bytes());
        assert_eq!(dec2.next_request(), Err(Lfm2ListError::EmptyName));
        // 应答帧长度头
        let rep = encode_lfm2_list_reply(&[1, 2, 3]);
        assert_eq!(rep, vec![3, 0, 0, 0, 1, 2, 3]);
    }

    #[test]
    fn lfm2_name_lookup_case_and_stem() {
        let mut ld = ListDir::new("nonexistent");
        let mtime = SystemTime::now();
        ld.loaded.push(("列表A.txt".into(), mtime, b"gbk".to_vec()));
        assert_eq!(ld.get_lfm2("列表a.TXT"), Some(&b"gbk"[..]));
        assert_eq!(ld.get_lfm2("列表A"), Some(&b"gbk"[..]));
        assert_eq!(ld.get_lfm2("不存在"), None);
    }
}
