//! OpenM2 P0-T05/T07: TCP session recorder + golden replay differ.
//!
//! Clean-room tooling: records raw byte streams between a real client and a
//! server through a local TCP proxy, then replays the client side against any
//! server implementation and diffs the server byte stream (stream-level, since
//! TCP chunk boundaries are not stable across runs).
//!
//! Session file format (JSONL):
//! - line 1: `{"type":"meta", ...}` (target, whitelist masks, sanitize info)
//! - then:   `{"type":"frame","t_ms":<u64>,"dir":"c2s"|"s2c","hex":"..."}`
//!
//! Whitelist masks (`{offset,len,reason}`) apply to the concatenated S->C
//! byte stream and declare tolerated regions (timestamps / random fields).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    C2S,
    S2C,
}

/// A tolerated region in the S->C byte stream (timestamps, random nonces...).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mask {
    pub offset: usize,
    pub len: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMeta {
    pub name: String,
    /// Original capture target, e.g. "127.0.0.1:7000" (LFM2 LoginGate).
    pub target: String,
    pub recorded_at: String,
    pub sanitized: bool,
    pub whitelist: Vec<Mask>,
    /// 可选前置清理步骤（`xtask replay --preflight` 时执行）。
    #[serde(default)]
    pub preflight: Vec<crate::preflight::PreflightStep>,
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub t_ms: u64,
    pub dir: Dir,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub meta: SessionMeta,
    pub frames: Vec<Frame>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type")]
enum Line {
    #[serde(rename = "meta")]
    Meta(SessionMeta),
    #[serde(rename = "frame")]
    Frame { t_ms: u64, dir: Dir, hex: String },
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub fn hex_decode(s: &str) -> Result<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return Err("hex string has odd length".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.into()))
        .collect()
}

impl Session {
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut out = String::new();
        out.push_str(&serde_json::to_string(&Line::Meta(self.meta.clone()))?);
        out.push('\n');
        for f in &self.frames {
            let line = Line::Frame {
                t_ms: f.t_ms,
                dir: f.dir,
                hex: hex_encode(&f.data),
            };
            out.push_str(&serde_json::to_string(&line)?);
            out.push('\n');
        }
        std::fs::write(path, out)?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Session> {
        let text = std::fs::read_to_string(path)?;
        let mut lines = text.lines();
        let meta = match lines.next().map(serde_json::from_str::<Line>) {
            Some(Ok(Line::Meta(m))) => m,
            _ => return Err("session file must start with a meta line".into()),
        };
        let mut frames = Vec::new();
        for (i, l) in lines.enumerate() {
            if l.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<Line>(l)? {
                Line::Frame { t_ms, dir, hex } => frames.push(Frame {
                    t_ms,
                    dir,
                    data: hex_decode(&hex)?,
                }),
                Line::Meta(_) => {
                    return Err(format!("unexpected second meta line at line {}", i + 2).into());
                }
            }
        }
        Ok(Session { meta, frames })
    }

    /// Concatenated byte stream for one direction.
    pub fn stream(&self, dir: Dir) -> Vec<u8> {
        let mut v = Vec::new();
        for f in &self.frames {
            if f.dir == dir {
                v.extend_from_slice(&f.data);
            }
        }
        v
    }
}

/// Replace every occurrence of `find` with `replace` (byte-level sanitize).
pub fn sanitize_bytes(data: &[u8], rules: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut out = data.to_vec();
    for (find, replace) in rules {
        if find.is_empty() || find.len() > out.len() {
            continue;
        }
        let mut i = 0;
        while i + find.len() <= out.len() {
            if &out[i..i + find.len()] == find.as_slice() {
                out.splice(i..i + find.len(), replace.iter().copied());
                i += replace.len();
            } else {
                i += 1;
            }
        }
    }
    out
}

pub struct RecordOptions {
    pub listen: String,
    pub target: String,
    pub out: PathBuf,
    pub name: String,
    /// (find, replace) byte rules applied to both directions before saving.
    pub sanitize: Vec<(Vec<u8>, Vec<u8>)>,
    /// Declared tolerated regions on the S->C stream (random key / timestamps).
    pub whitelist: Vec<Mask>,
    /// Stop after this much silence once at least one frame was captured.
    pub idle_stop: Duration,
    pub max_duration: Duration,
}

struct Shared {
    frames: Mutex<Vec<Frame>>,
    start: Instant,
    last_activity: Mutex<Instant>,
    active: AtomicUsize,
}

/// Run the recording proxy. Blocks until stop condition; writes session file.
pub fn record(opts: &RecordOptions) -> Result<Session> {
    let listener = TcpListener::bind(&opts.listen)?;
    listener.set_nonblocking(true)?;
    let shared = Arc::new(Shared {
        frames: Mutex::new(Vec::new()),
        start: Instant::now(),
        last_activity: Mutex::new(Instant::now()),
        active: AtomicUsize::new(0),
    });
    let deadline = Instant::now() + opts.max_duration;
    let mut accepted_any = false;

    loop {
        match listener.accept() {
            Ok((client, _peer)) => {
                accepted_any = true;
                // Windows 上 TcpListener::set_nonblocking(true) 会让 accept 出的
                // socket 继承非阻塞标志，spawn_pipe 的阻塞 read 会遇 WouldBlock
                // 直接退出并截断连接；此处显式恢复阻塞模式。
                client.set_nonblocking(false)?;
                let upstream = TcpStream::connect(&opts.target)?;
                upstream.set_nonblocking(false)?;
                shared.active.fetch_add(1, Ordering::SeqCst);
                spawn_pipe(client, upstream, Arc::clone(&shared), opts.sanitize.clone());
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e.into()),
        }
        let frames_empty = shared.frames.lock().map(|f| f.is_empty()).unwrap_or(true);
        let idle = shared
            .last_activity
            .lock()
            .map(|t| t.elapsed() > opts.idle_stop)
            .unwrap_or(false);
        let no_active = shared.active.load(Ordering::SeqCst) == 0;
        if accepted_any && no_active && !frames_empty {
            break;
        }
        if !frames_empty && idle {
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let frames = shared
        .frames
        .lock()
        .map(|mut f| std::mem::take(&mut *f))
        .unwrap_or_default();
    let meta = SessionMeta {
        name: opts.name.clone(),
        target: opts.target.clone(),
        recorded_at: chrono_like_now(),
        sanitized: !opts.sanitize.is_empty(),
        whitelist: opts.whitelist.clone(),
        preflight: Vec::new(),
    };
    let session = Session { meta, frames };
    if let Some(parent) = opts.out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    session.save(&opts.out)?;
    Ok(session)
}

fn spawn_pipe(
    client: TcpStream,
    upstream: TcpStream,
    shared: Arc<Shared>,
    sanitize: Vec<(Vec<u8>, Vec<u8>)>,
) {
    // Per-connection guard: two pipe threads; when both finish, the
    // connection is no longer active.
    let pipes_left = Arc::new(AtomicUsize::new(2));
    let c2s = (client.try_clone(), upstream.try_clone(), Dir::C2S);
    let s2c = (upstream.try_clone(), client.try_clone(), Dir::S2C);
    for (reader, writer, dir) in [c2s, s2c] {
        let (reader, writer) = match (reader, writer) {
            (Ok(r), Ok(w)) => (r, w),
            _ => {
                // Both pipes fail together if cloning failed; drop the
                // connection entirely.
                shared.active.fetch_sub(1, Ordering::SeqCst);
                return;
            }
        };
        let shared = Arc::clone(&shared);
        let sanitize = sanitize.clone();
        let pipes_left = Arc::clone(&pipes_left);
        std::thread::spawn(move || {
            let mut reader = reader;
            let mut writer = writer;
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let data = sanitize_bytes(&buf[..n], &sanitize);
                        let t_ms = shared.start.elapsed().as_millis() as u64;
                        if let Ok(mut frames) = shared.frames.lock() {
                            frames.push(Frame {
                                t_ms,
                                dir,
                                data: data.clone(),
                            });
                        }
                        if let Ok(mut last) = shared.last_activity.lock() {
                            *last = Instant::now();
                        }
                        if writer.write_all(&data).is_err() {
                            break;
                        }
                        let _ = writer.flush();
                    }
                }
            }
            let _ = writer.shutdown(std::net::Shutdown::Write);
            if pipes_left.fetch_sub(1, Ordering::SeqCst) == 1 {
                shared.active.fetch_sub(1, Ordering::SeqCst);
            }
        });
    }
}

/// UTC-ish timestamp without external deps (seconds since epoch formatted).
fn chrono_like_now() -> String {
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("unix:{}", d.as_secs())
}

#[derive(Debug, Clone)]
pub struct DiffReport {
    pub ok: bool,
    pub expected_len: usize,
    pub actual_len: usize,
    pub first_mismatch: Option<usize>,
    pub masked_bytes: usize,
}

/// Stream-level diff with whitelist masks applied to BOTH streams.
pub fn diff_streams(expected: &[u8], actual: &[u8], masks: &[Mask]) -> DiffReport {
    let mut e = expected.to_vec();
    let mut a = actual.to_vec();
    let mut masked_bytes = 0usize;
    for m in masks {
        for buf in [&mut e, &mut a] {
            let end = (m.offset + m.len).min(buf.len());
            if m.offset < end {
                masked_bytes += end - m.offset;
                for b in &mut buf[m.offset..end] {
                    *b = 0;
                }
            }
        }
    }
    let first_mismatch =
        e.iter()
            .zip(a.iter())
            .position(|(x, y)| x != y)
            .or(if e.len() != a.len() {
                Some(e.len().min(a.len()))
            } else {
                None
            });
    DiffReport {
        ok: first_mismatch.is_none(),
        expected_len: expected.len(),
        actual_len: actual.len(),
        first_mismatch,
        masked_bytes: masked_bytes / 2,
    }
}

pub struct ReplayOptions {
    pub target: String,
    /// Playback speed factor (1.0 = recorded timing).
    pub speed: f64,
    /// After last C->S frame, wait until this much silence before closing.
    pub quiet: Duration,
    pub timeout: Duration,
}

/// Replay the C->S side of a session against `opts.target`, collect the S->C
/// stream and diff it against the recording (whitelist masks from meta).
pub fn replay(session: &Session, opts: &ReplayOptions) -> Result<DiffReport> {
    let stream = TcpStream::connect(&opts.target)?;
    stream.set_nodelay(true).ok();
    let mut writer = stream.try_clone()?;
    let mut reader = stream;
    reader.set_read_timeout(Some(Duration::from_millis(50)))?;

    let collected: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
    let last_rx = Arc::new(Mutex::new(Instant::now()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader_collected = Arc::clone(&collected);
    let reader_last = Arc::clone(&last_rx);
    let reader_stop = Arc::clone(&stop);
    let reader_handle = std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Ok(mut c) = reader_collected.lock() {
                        c.extend_from_slice(&buf[..n]);
                    }
                    if let Ok(mut t) = reader_last.lock() {
                        *t = Instant::now();
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    if reader_stop.load(Ordering::SeqCst) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    let start = Instant::now();
    let deadline = start + opts.timeout;
    let speed = if opts.speed > 0.0 { opts.speed } else { 1.0 };
    for f in session.frames.iter().filter(|f| f.dir == Dir::C2S) {
        let due = Duration::from_millis((f.t_ms as f64 / speed) as u64);
        while start.elapsed() < due {
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        writer.write_all(&f.data)?;
        writer.flush()?;
        if Instant::now() >= deadline {
            break;
        }
    }
    // Wait for the server to go quiet (or timeout).
    loop {
        let idle = last_rx
            .lock()
            .map(|t| t.elapsed() > opts.quiet)
            .unwrap_or(true);
        if idle || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = writer.shutdown(std::net::Shutdown::Write);
    stop.store(true, Ordering::SeqCst);
    let _ = reader_handle.join();

    let actual = collected.lock().map(|c| c.clone()).unwrap_or_default();
    let expected = session.stream(Dir::S2C);
    Ok(diff_streams(&expected, &actual, &session.meta.whitelist))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic mock server: for each received chunk replies with a
    /// fixed header + echo of the chunk. `vary` inserts a per-connection
    /// counter byte at offset 2 of the first reply (to exercise masks).
    fn mock_server(vary: bool) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let handle = std::thread::spawn(move || {
            let mut conn_no: u8 = 0;
            for incoming in listener.incoming() {
                let mut sock = match incoming {
                    Ok(s) => s,
                    Err(_) => break,
                };
                conn_no = conn_no.wrapping_add(1);
                let mut buf = [0u8; 4096];
                let mut first = true;
                loop {
                    let n = match sock.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    // Byte-stream deterministic mock: one 3-byte header per
                    // connection, then echo every received byte. Must NOT depend
                    // on TCP chunk boundaries (they differ across OSes; replay
                    // at high speed coalesces writes on Linux).
                    let mut reply = Vec::new();
                    if first {
                        reply.push(0x52); // 'R'
                        reply.push(0x45); // 'E'
                        reply.push(if vary { conn_no } else { 0x00 });
                        first = false;
                    }
                    reply.extend_from_slice(&buf[..n]);
                    if sock.write_all(&reply).is_err() {
                        break;
                    }
                }
            }
        });
        (addr, handle)
    }

    fn tmp_path(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "openm2_replay_test_{}_{}.jsonl",
            tag,
            std::process::id()
        ));
        p
    }

    fn record_against(target: &str, out: &Path, sanitize: Vec<(Vec<u8>, Vec<u8>)>) -> Session {
        // Find a free port for the proxy.
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let listen = probe.local_addr().unwrap().to_string();
        drop(probe);
        let opts = RecordOptions {
            listen: listen.clone(),
            target: target.to_string(),
            out: out.to_path_buf(),
            name: "test".into(),
            sanitize,
            whitelist: Vec::new(),
            idle_stop: Duration::from_millis(300),
            max_duration: Duration::from_secs(10),
        };
        let rec = std::thread::spawn(move || record(&opts).unwrap());
        std::thread::sleep(Duration::from_millis(100));
        let mut client = TcpStream::connect(&listen).unwrap();
        client.write_all(b"hello account=alice").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        client.write_all(b"second frame").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        drop(client);
        rec.join().unwrap()
    }

    #[test]
    fn hex_roundtrip() {
        let data = [0u8, 1, 0xfe, 0xff, 0x7f];
        assert_eq!(hex_decode(&hex_encode(&data)).unwrap(), data);
        assert!(hex_decode("abc").is_err());
    }

    #[test]
    fn session_save_load_roundtrip() {
        let s = Session {
            meta: SessionMeta {
                name: "t".into(),
                target: "127.0.0.1:1".into(),
                recorded_at: "unix:0".into(),
                sanitized: false,
                whitelist: vec![Mask {
                    offset: 2,
                    len: 1,
                    reason: "counter".into(),
                }],
                preflight: Vec::new(),
            },
            frames: vec![
                Frame {
                    t_ms: 0,
                    dir: Dir::C2S,
                    data: vec![1, 2, 3],
                },
                Frame {
                    t_ms: 5,
                    dir: Dir::S2C,
                    data: vec![4, 5],
                },
            ],
        };
        let p = tmp_path("roundtrip");
        s.save(&p).unwrap();
        let loaded = Session::load(&p).unwrap();
        assert_eq!(loaded.frames.len(), 2);
        assert_eq!(loaded.stream(Dir::C2S), vec![1, 2, 3]);
        assert_eq!(loaded.stream(Dir::S2C), vec![4, 5]);
        assert_eq!(loaded.meta.whitelist.len(), 1);
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn sanitize_replaces_account_bytes() {
        let rules = vec![(b"alice".to_vec(), b"USER1".to_vec())];
        let out = sanitize_bytes(b"login alice ok alice", &rules);
        assert_eq!(out, b"login USER1 ok USER1");
    }

    #[test]
    fn record_then_replay_self_consistent_diff_zero() {
        let (addr, _h) = mock_server(false);
        let p = tmp_path("selfok");
        let session = record_against(&addr, &p, vec![]);
        assert!(!session.frames.is_empty());
        assert!(!session.stream(Dir::C2S).is_empty());
        assert!(!session.stream(Dir::S2C).is_empty());
        let report = replay(
            &session,
            &ReplayOptions {
                target: addr.clone(),
                speed: 100.0,
                quiet: Duration::from_millis(200),
                timeout: Duration::from_secs(5),
            },
        )
        .unwrap();
        assert!(report.ok, "expected diff=0, got {report:?}");
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn replay_detects_mismatch() {
        let (addr, _h) = mock_server(false);
        let p = tmp_path("mismatch");
        let mut session = record_against(&addr, &p, vec![]);
        // Tamper expected stream: flip a byte the mock will never produce.
        if let Some(f) = session.frames.iter_mut().find(|f| f.dir == Dir::S2C) {
            f.data[0] ^= 0xff;
        }
        let report = replay(
            &session,
            &ReplayOptions {
                target: addr,
                speed: 100.0,
                quiet: Duration::from_millis(200),
                timeout: Duration::from_secs(5),
            },
        )
        .unwrap();
        assert!(!report.ok);
        assert_eq!(report.first_mismatch, Some(0));
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn whitelist_mask_tolerates_random_field() {
        let (addr, _h) = mock_server(true);
        let p = tmp_path("mask");
        let mut session = record_against(&addr, &p, vec![]);
        // The mock varies byte offset 2 of the S->C stream per connection.
        session.meta.whitelist.push(Mask {
            offset: 2,
            len: 1,
            reason: "mock per-connection counter".into(),
        });
        let report = replay(
            &session,
            &ReplayOptions {
                target: addr,
                speed: 100.0,
                quiet: Duration::from_millis(200),
                timeout: Duration::from_secs(5),
            },
        )
        .unwrap();
        assert!(report.ok, "masked diff should be 0, got {report:?}");
        assert!(report.masked_bytes >= 1);
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn diff_reports_length_mismatch() {
        let r = diff_streams(&[1, 2, 3], &[1, 2], &[]);
        assert!(!r.ok);
        assert_eq!(r.first_mismatch, Some(2));
    }
}
