//! 远程脚本服务（F9.17/F9.18，P4-T09）。
//!
//! 协议规格：docs/protocol/remote-script.md v0（行文本 UTF-8）。
//! 服务器：std::net 每连接一线程（与原版 Delphi TServerSocket 形态同构，净室自研）。
//! 开关：`系统插件.ini [setup] 远程脚本=0/1`；本 crate 只接收已解码 UTF-8
//! 文本（GBK 解码在 import-ini/proto 边界，§2.5）。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// 单行上限（8 KiB）。
pub const MAX_LINE: usize = 8 * 1024;
/// 单文件上限（1 MiB）。
pub const MAX_FILE: u64 = 1024 * 1024;

/// 解析 `系统插件.ini` 等价文本中的远程脚本开关（F9.18）。
/// 只认 `[setup]` 段的 `远程脚本=0/1`；缺省/非法值视为关闭（安全默认）。
pub fn parse_switch_ini(text: &str) -> bool {
    let mut in_setup = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with(';') || t.starts_with('#') || t.is_empty() {
            continue;
        }
        if t.starts_with('[') {
            in_setup = t.eq_ignore_ascii_case("[setup]");
            continue;
        }
        if in_setup {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim() == "远程脚本" {
                    return v.trim() == "1";
                }
            }
        }
    }
    false
}

/// 远程脚本运行配置（OpenM2 目标格式 script.toml 的运行时结构）。
#[derive(Debug, Clone)]
pub struct RemoteConfig {
    /// 是否启用（来自 系统插件.ini 开关）。
    pub enabled: bool,
    pub listen: SocketAddr,
    /// 服务根目录（对应原版 Mir200\Envir）。
    pub root: PathBuf,
    /// 全局口令（空=免认证，对应原版 AllUserPass）。
    pub password: String,
    /// 允许 IP 列表（空=不限制，对应原版 ConnectIP.txt）。
    pub allow_ips: Vec<IpAddr>,
}

impl RemoteConfig {
    pub fn new(listen: SocketAddr, root: impl Into<PathBuf>) -> Self {
        Self {
            enabled: true,
            listen,
            root: root.into(),
            password: String::new(),
            allow_ips: Vec::new(),
        }
    }
}

/// 路径安全检查：仅允许根内相对路径（拒绝 `..`/绝对路径/盘符前缀）。
fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    if rel.is_empty() {
        return Some(root.to_path_buf());
    }
    // Windows 下 \ 是分隔符，Unix 下不是；两侧都必须把 \ 视为路径分隔符检查，
    // 否则 ..\secret.txt 在 Linux/macOS 会绕过 components 检查。
    let bytes = rel.as_bytes();
    let drive_prefix = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if drive_prefix || rel.contains('\\') || rel.split('/').any(|seg| seg == "..") {
        return None;
    }
    let p = Path::new(rel);
    for c in p.components() {
        match c {
            Component::Normal(_) => {}
            _ => return None,
        }
    }
    Some(root.join(p))
}

/// 远程脚本服务器（后台线程；drop 时停止接受新连接）。
pub struct RemoteScriptServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl RemoteScriptServer {
    /// 绑定并启动；`enabled=false` 时返回 None（F9.18 开关语义）。
    pub fn start(cfg: RemoteConfig) -> std::io::Result<Option<Self>> {
        if !cfg.enabled {
            return Ok(None);
        }
        let listener = TcpListener::bind(cfg.listen)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = Arc::clone(&stop);
        let cfg = Arc::new(cfg);
        let handle = std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, peer)) => {
                        let cfg = Arc::clone(&cfg);
                        if !cfg.allow_ips.is_empty() && !cfg.allow_ips.contains(&peer.ip()) {
                            drop(stream); // 过滤连接（原版语义：命中即断）
                            continue;
                        }
                        std::thread::spawn(move || {
                            let _ = serve_conn(stream, &cfg);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Some(Self {
            addr,
            stop,
            handle: Some(handle),
        }))
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Drop for RemoteScriptServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn read_line(r: &mut BufReader<TcpStream>) -> std::io::Result<Option<String>> {
    let mut line = String::new();
    let n = r.take(MAX_LINE as u64 + 1).read_line(&mut line)?;
    if n == 0 {
        return Ok(None); // EOF
    }
    if n > MAX_LINE {
        return Ok(Some("\0too-long".into()));
    }
    Ok(Some(line.trim_end_matches(['\r', '\n']).to_string()))
}

fn serve_conn(stream: TcpStream, cfg: &RemoteConfig) -> std::io::Result<()> {
    // Windows 上 accept 出的 socket 继承监听器的非阻塞模式（与 Unix 不同），
    // 必须显式恢复阻塞，否则数据未到达时 read 立即 WouldBlock 导致断连。
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut w = stream.try_clone()?;
    let mut r = BufReader::new(stream);
    let mut authed = cfg.password.is_empty();
    loop {
        let Some(line) = read_line(&mut r)? else {
            return Ok(());
        };
        if line == "\0too-long" {
            writeln!(w, "ERR too-large")?;
            return Ok(());
        }
        let (cmd, arg) = match line.split_once(' ') {
            Some((c, a)) => (c, a),
            None => (line.as_str(), ""),
        };
        match cmd {
            "QUIT" => return Ok(()),
            "AUTH" => {
                if !cfg.password.is_empty() && arg == cfg.password {
                    authed = true;
                    writeln!(w, "OK")?;
                } else {
                    writeln!(w, "ERR auth")?;
                }
            }
            _ if !authed => writeln!(w, "ERR auth")?,
            "GET" => {
                let Some(path) = safe_join(&cfg.root, arg) else {
                    writeln!(w, "ERR forbidden")?;
                    continue;
                };
                match std::fs::metadata(&path) {
                    Ok(m) if m.is_file() && m.len() <= MAX_FILE => {
                        let bytes = std::fs::read(&path)?;
                        writeln!(w, "OK {}", bytes.len())?;
                        w.write_all(&bytes)?;
                        writeln!(w)?;
                    }
                    Ok(m) if m.len() > MAX_FILE => writeln!(w, "ERR too-large")?,
                    _ => writeln!(w, "ERR not-found")?,
                }
            }
            "LIST" => {
                let Some(path) = safe_join(&cfg.root, arg) else {
                    writeln!(w, "ERR forbidden")?;
                    continue;
                };
                let Ok(rd) = std::fs::read_dir(&path) else {
                    writeln!(w, "ERR not-found")?;
                    continue;
                };
                let mut names: Vec<String> = rd
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect();
                names.sort();
                writeln!(w, "OK {}", names.len())?;
                for n in names {
                    writeln!(w, "{n}")?;
                }
            }
            _ => writeln!(w, "ERR bad-request")?,
        }
    }
}

/// 客户端会话（M2 侧远程脚本模式用）。
pub struct RemoteClient {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl RemoteClient {
    pub fn connect(addr: SocketAddr, password: &str) -> std::io::Result<Self> {
        let stream = TcpStream::connect(addr)?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut c = Self {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
        };
        if !password.is_empty() {
            writeln!(c.writer, "AUTH {password}")?;
            let resp = c.read_status()?;
            if resp != "OK" {
                return Err(std::io::Error::other(format!("远程脚本认证失败: {resp}")));
            }
        }
        Ok(c)
    }

    fn read_status(&mut self) -> std::io::Result<String> {
        let mut line = String::new();
        let n = (&mut self.reader)
            .take(MAX_LINE as u64 + 1)
            .read_line(&mut line)?;
        if n == 0 || n > MAX_LINE {
            return Err(std::io::Error::other("远程脚本响应异常"));
        }
        Ok(line.trim_end_matches(['\r', '\n']).to_string())
    }

    /// 取文件内容（UTF-8 文本）。
    pub fn fetch(&mut self, relpath: &str) -> std::io::Result<String> {
        writeln!(self.writer, "GET {relpath}")?;
        let status = self.read_status()?;
        let Some(len) = status.strip_prefix("OK ") else {
            return Err(std::io::Error::other(format!("GET 失败: {status}")));
        };
        let len: usize = len
            .parse()
            .map_err(|_| std::io::Error::other("长度字段非法"))?;
        if len as u64 > MAX_FILE {
            return Err(std::io::Error::other("文件超限"));
        }
        let mut buf = vec![0u8; len];
        self.reader.read_exact(&mut buf)?;
        // 消耗结尾换行
        let mut nl = [0u8; 1];
        self.reader.read_exact(&mut nl)?;
        String::from_utf8(buf).map_err(|_| std::io::Error::other("非 UTF-8 文件"))
    }

    /// 列目录。
    pub fn list(&mut self, reldir: &str) -> std::io::Result<Vec<String>> {
        writeln!(self.writer, "LIST {reldir}")?;
        let status = self.read_status()?;
        let Some(n) = status.strip_prefix("OK ") else {
            return Err(std::io::Error::other(format!("LIST 失败: {status}")));
        };
        let n: usize = n
            .parse()
            .map_err(|_| std::io::Error::other("条目数字段非法"))?;
        let mut out = Vec::with_capacity(n.min(4096));
        for _ in 0..n {
            out.push(self.read_status()?);
        }
        Ok(out)
    }
}

impl Drop for RemoteClient {
    fn drop(&mut self) {
        let _ = writeln!(self.writer, "QUIT");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openm2_remote_{tag}_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Market_Def")).unwrap();
        std::fs::write(dir.join("MapInfo.txt"), "0 比奇省\n").unwrap();
        std::fs::write(dir.join("MonGen.txt"), "0 50 50 稻草人 10 5\n").unwrap();
        std::fs::write(
            dir.join("Market_Def").join("老兵.txt"),
            "[@main]\n#SAY\n你好\n",
        )
        .unwrap();
        dir
    }

    fn server(tag: &str, password: &str, allow: Vec<IpAddr>) -> (RemoteScriptServer, PathBuf) {
        let root = temp_root(tag);
        let mut cfg = RemoteConfig::new("127.0.0.1:0".parse().unwrap(), root.clone());
        cfg.password = password.into();
        cfg.allow_ips = allow;
        let s = RemoteScriptServer::start(cfg).unwrap().unwrap();
        (s, root)
    }

    #[test]
    fn switch_ini_parsing() {
        assert!(parse_switch_ini("[setup]\n远程脚本=1\n"));
        assert!(!parse_switch_ini("[setup]\n远程脚本=0\n"));
        assert!(!parse_switch_ini(
            ";需要启用插件的参数设置为1\n[setup]\nIP插件=1\n远程脚本=0\n"
        ));
        // 其他段的同名键不生效
        assert!(!parse_switch_ini(
            "[other]\n远程脚本=1\n[setup]\n远程脚本=0\n"
        ));
        // 缺省关闭
        assert!(!parse_switch_ini("[setup]\nIP插件=1\n"));
        assert!(!parse_switch_ini(""));
        assert!(!parse_switch_ini("[setup]\n远程脚本=yes\n"));
    }

    #[test]
    fn disabled_switch_does_not_start() {
        let mut cfg = RemoteConfig::new("127.0.0.1:0".parse().unwrap(), ".");
        cfg.enabled = parse_switch_ini("[setup]\n远程脚本=0\n");
        assert!(RemoteScriptServer::start(cfg).unwrap().is_none());
    }

    #[test]
    fn fetch_and_list_roundtrip() {
        let (s, root) = server("roundtrip", "", vec![]);
        let mut c = RemoteClient::connect(s.addr(), "").unwrap();
        assert_eq!(c.fetch("MapInfo.txt").unwrap(), "0 比奇省\n");
        assert_eq!(
            c.fetch("Market_Def/老兵.txt").unwrap(),
            "[@main]\n#SAY\n你好\n"
        );
        let names = c.list("").unwrap();
        assert!(names.contains(&"MapInfo.txt".to_string()));
        assert!(names.contains(&"MonGen.txt".to_string()));
        assert!(names.contains(&"Market_Def".to_string()));
        assert_eq!(c.list("Market_Def").unwrap(), vec!["老兵.txt"]);
        drop(c);
        drop(s);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn password_auth_required() {
        let (s, root) = server("auth", "pw-123456", vec![]);
        // 错误口令
        assert!(RemoteClient::connect(s.addr(), "wrong").is_err());
        // 未认证直接 GET
        let stream = TcpStream::connect(s.addr()).unwrap();
        let mut w = stream.try_clone().unwrap();
        let mut r = BufReader::new(stream);
        writeln!(w, "GET MapInfo.txt").unwrap();
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "ERR auth");
        // 正确口令
        let mut c = RemoteClient::connect(s.addr(), "pw-123456").unwrap();
        assert_eq!(c.fetch("MonGen.txt").unwrap(), "0 50 50 稻草人 10 5\n");
        drop(c);
        drop(s);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn path_traversal_rejected() {
        let (s, root) = server("traversal", "", vec![]);
        let mut c = RemoteClient::connect(s.addr(), "").unwrap();
        for bad in [
            "../secret.txt",
            "..\\secret.txt", // portability:allow 攻击输入夹具，必须含反斜杠变体
            "/etc/passwd",
            "C:/x",
            "a/../../b",
        ] {
            let err = c.fetch(bad).unwrap_err().to_string();
            assert!(err.contains("forbidden"), "path={bad} err={err}");
        }
        assert!(c.list("..").is_err());
        drop(c);
        drop(s);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ip_allowlist_filters() {
        // 只允许 10.9.9.9 → 本机 127.0.0.1 连接被立即关闭
        let (s, root) = server("ipfilter", "", vec!["10.9.9.9".parse().unwrap()]);
        let stream = TcpStream::connect(s.addr()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut r = BufReader::new(stream);
        let mut buf = String::new();
        let n = r.read_line(&mut buf).unwrap();
        assert_eq!(n, 0, "不在允许列表的连接应被关闭");
        drop(s);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn not_found_and_bad_request() {
        let (s, root) = server("errors", "", vec![]);
        let mut c = RemoteClient::connect(s.addr(), "").unwrap();
        assert!(c
            .fetch("no-such.txt")
            .unwrap_err()
            .to_string()
            .contains("not-found"));
        assert!(c.list("no-such-dir").is_err());
        drop(c);
        drop(s);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn safe_join_rules() {
        let root = Path::new("/srv/envir");
        assert!(safe_join(root, "Market_Def/a.txt").is_some());
        assert!(safe_join(root, "").is_some());
        assert!(safe_join(root, "../x").is_none());
        assert!(safe_join(root, "/abs").is_none());
        assert!(safe_join(root, "a/../b").is_none());
    }
}
