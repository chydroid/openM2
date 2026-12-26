//! openm2-update：微端网关线路分配 + 资源缓存双模式（F11，P5-T06）。
//!
//! 规格：docs/protocol/update.md（证据：MirUpdateGate `!serverinfo.txt`/
//! 「5分钟内只分配高防组服务器」；UpdateServer 缓存/无缓存双版本）。
//! 净室：地区判定抽象为 RegionLookup，不捆绑 qqwry.dat 版权库。

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

/// 线路分组（update.md §2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineGroup {
    Telecom,
    Unicom,
    HighDefense,
    Default,
}

/// 一条微端线路。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub addr: String,
    pub port: u16,
    pub group: LineGroup,
}

impl Line {
    pub fn endpoint(&self) -> String {
        format!("{}:{}", self.addr, self.port)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    #[error("bad serverinfo line {0}: {1}")]
    BadLine(usize, &'static str),
    #[error("no line available")]
    NoLine,
    #[error("path rejected: {0}")]
    BadPath(String),
    #[error("resource not found: {0}")]
    NotFound(String),
    #[error("io: {0}")]
    Io(String),
}

/// 解析 serverinfo.txt（`;` 注释；`ip:port 关键字`）。
pub fn parse_serverinfo(text: &str) -> Result<Vec<Line>, UpdateError> {
    let mut lines = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let s = raw.trim();
        if s.is_empty() || s.starts_with(';') {
            continue;
        }
        let mut parts = s.splitn(2, char::is_whitespace);
        let ep = parts.next().unwrap();
        let kw = parts.next().unwrap_or("").trim();
        let (addr, port) = ep
            .rsplit_once(':')
            .ok_or(UpdateError::BadLine(i + 1, "missing :port"))?;
        if addr.is_empty() {
            return Err(UpdateError::BadLine(i + 1, "empty addr"));
        }
        let port: u16 = port
            .parse()
            .map_err(|_| UpdateError::BadLine(i + 1, "bad port"))?;
        let group = if kw.contains("高防") {
            LineGroup::HighDefense
        } else if kw.contains("电信") {
            LineGroup::Telecom
        } else if kw.contains("联通") {
            LineGroup::Unicom
        } else {
            LineGroup::Default
        };
        lines.push(Line {
            addr: addr.into(),
            port,
            group,
        });
    }
    Ok(lines)
}

/// 地区判定（可注入；默认实现返回 Default）。
pub trait RegionLookup {
    fn group_of(&self, client_ip: &str) -> LineGroup;
}

pub struct DefaultRegion;

impl RegionLookup for DefaultRegion {
    fn group_of(&self, _client_ip: &str) -> LineGroup {
        LineGroup::Default
    }
}

/// 线路分配器（update.md §2：高防窗口/粘性/掉线重分配/最小负载）。
pub struct Allocator<R: RegionLookup> {
    lines: Vec<Line>,
    load: Vec<usize>,
    sticky: HashMap<String, usize>,
    region: R,
    hd_window_ms: u64,
}

impl<R: RegionLookup> Allocator<R> {
    pub fn new(lines: Vec<Line>, region: R, hd_window_ms: u64) -> Self {
        let load = vec![0; lines.len()];
        Self {
            lines,
            load,
            sticky: HashMap::new(),
            region,
            hd_window_ms,
        }
    }

    /// 分配：粘性优先；高防窗口内仅高防组（无高防回退）；
    /// 候选优先级 地区组 > Default > 任意，同组取最小负载。
    pub fn assign(&mut self, client: &str, ip: &str, now_ms: u64) -> Result<&Line, UpdateError> {
        if let Some(&idx) = self.sticky.get(client) {
            return Ok(&self.lines[idx]);
        }
        if self.lines.is_empty() {
            return Err(UpdateError::NoLine);
        }
        let idx = if now_ms < self.hd_window_ms
            && self.lines.iter().any(|l| l.group == LineGroup::HighDefense)
        {
            self.pick(|g| g == LineGroup::HighDefense)
        } else {
            let want = self.region.group_of(ip);
            self.pick(|g| g == want)
                .or_else(|| self.pick(|g| g == LineGroup::Default))
                .or_else(|| self.pick(|_| true))
        }
        .ok_or(UpdateError::NoLine)?;
        self.load[idx] += 1;
        self.sticky.insert(client.into(), idx);
        Ok(&self.lines[idx])
    }

    fn pick(&self, pred: impl Fn(LineGroup) -> bool) -> Option<usize> {
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| pred(l.group))
            .min_by_key(|(i, _)| self.load[*i])
            .map(|(i, _)| i)
    }

    /// 掉线：清除粘性并减负载，下次连接重新分配。
    pub fn disconnect(&mut self, client: &str) {
        if let Some(idx) = self.sticky.remove(client) {
            self.load[idx] = self.load[idx].saturating_sub(1);
        }
    }

    pub fn active(&self) -> usize {
        self.sticky.len()
    }
}

/// 缓存双模式（update.md §3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheMode {
    /// 内存缓存 + TTL；过期回源刷新。
    Memory { ttl_ms: u64 },
    /// 无缓存：每次回源。
    Direct,
}

/// 资源服务：根目录内相对路径读取 + 缓存。
pub struct ResourceSrv {
    root: PathBuf,
    mode: CacheMode,
    cache: HashMap<String, (Vec<u8>, u64)>,
    hits: u64,
    misses: u64,
}

impl ResourceSrv {
    pub fn new(root: impl Into<PathBuf>, mode: CacheMode) -> Self {
        Self {
            root: root.into(),
            mode,
            cache: HashMap::new(),
            hits: 0,
            misses: 0,
        }
    }

    /// 路径校验：仅 Normal 组件（拒绝 `..`/绝对路径/盘符）。
    fn resolve(&self, rel: &str) -> Result<PathBuf, UpdateError> {
        let bytes = rel.as_bytes();
        let drive_prefix = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        let p = Path::new(rel);
        if rel.is_empty()
            || drive_prefix
            || rel.contains('\\')
            || rel.split('/').any(|seg| seg == "..")
            || p.components().any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(UpdateError::BadPath(rel.into()));
        }
        Ok(self.root.join(p))
    }

    pub fn get(&mut self, rel: &str, now_ms: u64) -> Result<Vec<u8>, UpdateError> {
        let full = self.resolve(rel)?;
        if let CacheMode::Memory { ttl_ms } = self.mode {
            if let Some((data, at)) = self.cache.get(rel) {
                if now_ms.saturating_sub(*at) < ttl_ms {
                    self.hits += 1;
                    return Ok(data.clone());
                }
            }
        }
        self.misses += 1;
        let data = std::fs::read(&full).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                UpdateError::NotFound(rel.into())
            } else {
                UpdateError::Io(e.to_string())
            }
        })?;
        if matches!(self.mode, CacheMode::Memory { .. }) {
            self.cache.insert(rel.into(), (data.clone(), now_ms));
        }
        Ok(data)
    }

    /// 热更失效。
    pub fn invalidate(&mut self, rel: &str) {
        self.cache.remove(rel);
    }

    pub fn stats(&self) -> (u64, u64) {
        (self.hits, self.misses)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedRegion(LineGroup);
    impl RegionLookup for FixedRegion {
        fn group_of(&self, _: &str) -> LineGroup {
            self.0
        }
    }

    const INFO: &str = ";微端IP:微端端口 关键字\n\
10.0.0.1:7009 电信\n\
10.0.0.2:7009 电信\n\
10.0.0.3:7009 联通\n\
10.0.0.4:7009 高防\n\
10.0.0.5:7009 默认\n";

    #[test]
    fn parse_lines() {
        let lines = parse_serverinfo(INFO).unwrap();
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0].group, LineGroup::Telecom);
        assert_eq!(lines[3].group, LineGroup::HighDefense);
        assert_eq!(lines[4].group, LineGroup::Default);
        assert_eq!(lines[0].endpoint(), "10.0.0.1:7009");
        assert!(parse_serverinfo("bad-line\n").is_err());
        assert!(parse_serverinfo("1.2.3.4:99999 x\n").is_err());
        assert!(parse_serverinfo(":7009 x\n").is_err());
        assert!(parse_serverinfo("; only comment\n\n").unwrap().is_empty());
    }

    /// 高防窗口：窗口内只分高防；窗口外按地区。
    #[test]
    fn hd_window_then_region() {
        let lines = parse_serverinfo(INFO).unwrap();
        let mut a = Allocator::new(lines, FixedRegion(LineGroup::Telecom), 300_000);
        assert_eq!(
            a.assign("c1", "1.1.1.1", 0).unwrap().group,
            LineGroup::HighDefense
        );
        assert_eq!(
            a.assign("c2", "1.1.1.1", 299_999).unwrap().group,
            LineGroup::HighDefense
        );
        assert_eq!(
            a.assign("c3", "1.1.1.1", 300_000).unwrap().group,
            LineGroup::Telecom
        );
        // 无高防线路时窗口内回退
        let no_hd: Vec<Line> = parse_serverinfo(INFO)
            .unwrap()
            .into_iter()
            .filter(|l| l.group != LineGroup::HighDefense)
            .collect();
        let mut b = Allocator::new(no_hd, FixedRegion(LineGroup::Unicom), 300_000);
        assert_eq!(
            b.assign("c1", "2.2.2.2", 0).unwrap().group,
            LineGroup::Unicom
        );
    }

    /// 粘性 + 掉线重分配 + 最小负载。
    #[test]
    fn sticky_and_reassign() {
        let lines = parse_serverinfo(INFO).unwrap();
        let mut a = Allocator::new(lines, FixedRegion(LineGroup::Telecom), 0);
        let first = a.assign("c1", "1.1.1.1", 1).unwrap().endpoint();
        // 粘性：重复分配同线路
        assert_eq!(a.assign("c1", "1.1.1.1", 2).unwrap().endpoint(), first);
        // 最小负载：第二个客户端分到另一条电信
        let second = a.assign("c2", "1.1.1.1", 3).unwrap().endpoint();
        assert_ne!(first, second);
        assert_eq!(a.active(), 2);
        // 掉线 → 重分配（负载已减，回到 first）
        a.disconnect("c1");
        assert_eq!(a.active(), 1);
        assert_eq!(a.assign("c1", "1.1.1.1", 4).unwrap().endpoint(), first);
        // 地区无匹配 → Default 兜底
        let mut b = Allocator::new(
            parse_serverinfo(INFO).unwrap(),
            FixedRegion(LineGroup::Unicom),
            0,
        );
        // 联通只有 1 条，先占用后仍分联通（同组唯一）
        assert_eq!(
            b.assign("x", "3.3.3.3", 1).unwrap().group,
            LineGroup::Unicom
        );
        // 空线路表
        let mut c = Allocator::new(vec![], DefaultRegion, 0);
        assert_eq!(c.assign("x", "1.1.1.1", 1), Err(UpdateError::NoLine));
        // Default 兜底：只有 Default 线路时任意地区可分
        let only_default = parse_serverinfo("10.0.0.5:7009 默认\n").unwrap();
        let mut d = Allocator::new(only_default, FixedRegion(LineGroup::Telecom), 0);
        assert_eq!(
            d.assign("x", "1.1.1.1", 1).unwrap().group,
            LineGroup::Default
        );
    }

    fn tmp_root(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openm2-update-test-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.pak"), b"v1").unwrap();
        dir
    }

    /// 缓存双模式：Memory 命中/TTL 过期刷新/invalidate；Direct 每次回源。
    #[test]
    fn cache_modes() {
        let root = tmp_root("cache");
        let mut m = ResourceSrv::new(&root, CacheMode::Memory { ttl_ms: 100 });
        assert_eq!(m.get("a.pak", 0).unwrap(), b"v1");
        // 文件改了但缓存未过期 → 仍 v1
        std::fs::write(root.join("a.pak"), b"v2").unwrap();
        assert_eq!(m.get("a.pak", 50).unwrap(), b"v1");
        assert_eq!(m.stats(), (1, 1));
        // TTL 过期 → 回源 v2
        assert_eq!(m.get("a.pak", 100).unwrap(), b"v2");
        // invalidate → 立即回源
        std::fs::write(root.join("a.pak"), b"v3").unwrap();
        m.invalidate("a.pak");
        assert_eq!(m.get("a.pak", 110).unwrap(), b"v3");
        // Direct：每次回源
        let mut d = ResourceSrv::new(&root, CacheMode::Direct);
        assert_eq!(d.get("a.pak", 0).unwrap(), b"v3");
        std::fs::write(root.join("a.pak"), b"v4").unwrap();
        assert_eq!(d.get("a.pak", 1).unwrap(), b"v4");
        assert_eq!(d.stats(), (0, 2));
        std::fs::remove_dir_all(&root).ok();
    }

    /// 目录穿越/绝对路径拒绝 + NotFound。
    #[test]
    fn path_guard() {
        let root = tmp_root("guard");
        let mut s = ResourceSrv::new(&root, CacheMode::Direct);
        for bad in ["../x", "a/../../x", "/etc/passwd", "C:/x", "", "./a.pak"] {
            assert!(
                matches!(s.get(bad, 0), Err(UpdateError::BadPath(_))),
                "should reject {bad}"
            );
        }
        assert!(matches!(
            s.get("missing.pak", 0),
            Err(UpdateError::NotFound(_))
        ));
        // 子目录正常
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/b.pak"), b"ok").unwrap();
        assert_eq!(s.get("sub/b.pak", 0).unwrap(), b"ok");
        std::fs::remove_dir_all(&root).ok();
    }
}
