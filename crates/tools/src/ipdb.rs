//! IP 库升级（P6-T06，F12.14/F6.28；规格 docs/protocol/ipdb.md）。
//!
//! QQWry(纯真) 格式事实来自授权样本 `Mir200/qqwry.dat` 的字节级观测：
//! 头 8 字节（索引起止 u32LE）、索引 7 字节/条（start_ip u32LE + u24LE 偏移）、
//! 记录 end_ip u32LE + mode（0=内联/1=整体重定向/2=国家重定向）、GBK 字符串、
//! 末条索引（start=0xFFFFFF00）的 area 为版本日期串。解析器为独立净室实现。

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IpDbError {
    #[error("truncated")]
    Truncated,
    #[error("bad-header")]
    BadHeader,
    #[error("bad-offset")]
    BadOffset,
}

/// 已解析的 IP 库（持有原始字节供查询）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpDb {
    data: Vec<u8>,
    index_start: usize,
    /// 索引条数（含末条版本记录）。
    pub count: usize,
    /// 末条 area 原文（如「2023年05月24日IP数据」）。
    pub version: String,
    /// 从版本串解析出的日期 (y, m, d)；不可解析为 None。
    pub version_date: Option<(u32, u32, u32)>,
}

fn u32le(d: &[u8], off: usize) -> Result<u32, IpDbError> {
    let b = d.get(off..off + 4).ok_or(IpDbError::Truncated)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn off3(d: &[u8], p: usize) -> Result<usize, IpDbError> {
    let b = d.get(p..p + 3).ok_or(IpDbError::Truncated)?;
    let v = usize::from(b[0]) | (usize::from(b[1]) << 8) | (usize::from(b[2]) << 16);
    if v >= d.len() {
        return Err(IpDbError::BadOffset);
    }
    Ok(v)
}

fn nul_at(d: &[u8], start: usize) -> Result<usize, IpDbError> {
    d.get(start..)
        .ok_or(IpDbError::Truncated)?
        .iter()
        .position(|&b| b == 0)
        .map(|p| start + p)
        .ok_or(IpDbError::Truncated)
}

fn cstr(d: &[u8], start: usize) -> Result<String, IpDbError> {
    let end = nul_at(d, start)?;
    let (cow, _, _) = encoding_rs::GBK.decode(&d[start..end]);
    Ok(cow.into_owned())
}

/// area 字段：可为 mode2 重定向，否则内联。
fn read_area(d: &[u8], p: usize) -> Result<String, IpDbError> {
    match d.get(p).ok_or(IpDbError::Truncated)? {
        2 => {
            let ap = off3(d, p + 1)?;
            cstr(d, ap)
        }
        _ => cstr(d, p),
    }
}

/// 自 p 读 country+area：mode2=国家重定向（area 在 p+4）；否则内联。
fn read_country_area(d: &[u8], p: usize) -> Result<(String, String), IpDbError> {
    match d.get(p).ok_or(IpDbError::Truncated)? {
        2 => {
            let cp = off3(d, p + 1)?;
            Ok((cstr(d, cp)?, read_area(d, p + 4)?))
        }
        _ => {
            let c = cstr(d, p)?;
            let end = nul_at(d, p)?;
            Ok((c, read_area(d, end + 1)?))
        }
    }
}

/// 记录：end_ip + mode + country/area。
fn read_record(d: &[u8], off: usize) -> Result<(u32, String, String), IpDbError> {
    let end_ip = u32le(d, off)?;
    let mode = *d.get(off + 4).ok_or(IpDbError::Truncated)?;
    let (c, a) = match mode {
        1 => {
            let p = off3(d, off + 5)?;
            // 重定向目标允许再跳一层 mode1（防环：最多两层）。
            match d.get(p).ok_or(IpDbError::Truncated)? {
                1 => {
                    let p2 = off3(d, p + 1)?;
                    read_country_area(d, p2)?
                }
                _ => read_country_area(d, p)?,
            }
        }
        2 => {
            let cp = off3(d, off + 5)?;
            (cstr(d, cp)?, read_area(d, off + 8)?)
        }
        _ => {
            let c = cstr(d, off + 4)?;
            let end = nul_at(d, off + 4)?;
            (c, read_area(d, end + 1)?)
        }
    };
    Ok((end_ip, c, a))
}

/// 从版本串提取日期：`YYYY年MM月DD日…`。
pub fn parse_version_date(area: &str) -> Option<(u32, u32, u32)> {
    let y_end = area.find('年')?;
    let y: u32 = area[..y_end].trim().parse().ok()?;
    let rest = &area[y_end + '年'.len_utf8()..];
    let m_end = rest.find('月')?;
    let m: u32 = rest[..m_end].parse().ok()?;
    let rest2 = &rest[m_end + '月'.len_utf8()..];
    let d_end = rest2.find('日')?;
    let d: u32 = rest2[..d_end].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((y, m, d))
}

impl IpDb {
    /// 解析 qqwry.dat 字节。
    pub fn parse(d: &[u8]) -> Result<Self, IpDbError> {
        let index_start = u32le(d, 0)? as usize;
        let index_end = u32le(d, 4)? as usize;
        if index_start < 8
            || index_end < index_start
            || index_end + 7 > d.len()
            || !(index_end - index_start).is_multiple_of(7)
        {
            return Err(IpDbError::BadHeader);
        }
        let count = (index_end - index_start) / 7 + 1;
        // 末条索引 → 版本记录
        let last_off = off3(d, index_end + 4)?;
        let (_, _, version) = read_record(d, last_off)?;
        let version_date = parse_version_date(&version);
        Ok(Self {
            data: d.to_vec(),
            index_start,
            count,
            version,
            version_date,
        })
    }

    fn index_entry(&self, i: usize) -> Result<(u32, usize), IpDbError> {
        let p = self.index_start + i * 7;
        let start_ip = u32le(&self.data, p)?;
        let off = off3(&self.data, p + 4)?;
        Ok((start_ip, off))
    }

    /// 查询 IP（网络序 u32）→ (country, area)。二分找最大 start_ip ≤ ip。
    pub fn lookup(&self, ip: u32) -> Result<(String, String), IpDbError> {
        let (mut lo, mut hi) = (0usize, self.count - 1);
        while lo < hi {
            let mid = (lo + hi + 1).div_ceil(2);
            let (start, _) = self.index_entry(mid)?;
            if start <= ip {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let (_, off) = self.index_entry(lo)?;
        let (end_ip, c, a) = read_record(&self.data, off)?;
        if ip > end_ip {
            // 区间空洞（异常库）：如实返回空串而非猜测。
            return Ok((String::new(), String::new()));
        }
        Ok((c, a))
    }

    /// 点分十进制 → u32（网络序）。
    pub fn ip_from_str(s: &str) -> Option<u32> {
        let mut parts = s.split('.');
        let mut v = 0u32;
        for _ in 0..4 {
            let p: u32 = parts.next()?.parse().ok()?;
            if p > 255 {
                return None;
            }
            v = (v << 8) | p;
        }
        if parts.next().is_some() {
            return None;
        }
        Some(v)
    }
}

/// 升级决策（证据语义：「当前数据库是最新版，无需升级」/「成功更新IP数据库」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeDecision {
    Upgrade,
    NoUpgrade,
}

/// 比对当前库与候选库：版本日期优先，其次记录数；保守不降级。
pub fn decide_upgrade(current: &IpDb, candidate: &IpDb) -> (UpgradeDecision, String) {
    if let (Some(c), Some(n)) = (current.version_date, candidate.version_date) {
        if n > c {
            return (
                UpgradeDecision::Upgrade,
                format!("版本更新: {} -> {}", current.version, candidate.version),
            );
        }
        if n < c {
            return (
                UpgradeDecision::NoUpgrade,
                format!("候选版本更旧: {} < {}", candidate.version, current.version),
            );
        }
    }
    if candidate.count > current.count {
        return (
            UpgradeDecision::Upgrade,
            format!("记录数增加: {} -> {}", current.count, candidate.count),
        );
    }
    (
        UpgradeDecision::NoUpgrade,
        "当前数据库是最新版，无需升级".to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 合成 qqwry 夹具（按规格格式事实构造，不含任何真实 IP 数据）。
    struct Builder {
        data: Vec<u8>,
        index: Vec<(u32, usize)>,
    }

    impl Builder {
        fn new() -> Self {
            Self {
                data: vec![0u8; 8],
                index: Vec::new(),
            }
        }
        fn push_str(&mut self, s: &str) -> usize {
            let p = self.data.len();
            let (gbk, _, _) = encoding_rs::GBK.encode(s);
            self.data.extend_from_slice(&gbk);
            self.data.push(0);
            p
        }
        fn put_off3(&mut self, at: usize, v: usize) {
            self.data[at] = v as u8;
            self.data[at + 1] = (v >> 8) as u8;
            self.data[at + 2] = (v >> 16) as u8;
        }
        /// mode0 内联记录（真实格式无标记字节：end_ip 后直接 country）。
        fn rec_inline(&mut self, start: u32, end: u32, country: &str, area: &str) {
            let off = self.data.len();
            self.data.extend_from_slice(&end.to_le_bytes());
            let (c, _, _) = encoding_rs::GBK.encode(country);
            self.data.extend_from_slice(&c);
            self.data.push(0);
            let (a, _, _) = encoding_rs::GBK.encode(area);
            self.data.extend_from_slice(&a);
            self.data.push(0);
            self.index.push((start, off));
        }
        /// mode2 国家重定向记录。
        fn rec_mode2(&mut self, start: u32, end: u32, country: &str, area: &str) {
            let cp = self.push_str(country);
            let off = self.data.len();
            self.data.extend_from_slice(&end.to_le_bytes());
            self.data.push(2);
            self.data.extend_from_slice(&[0, 0, 0]);
            let patch = off + 5;
            let (a, _, _) = encoding_rs::GBK.encode(area);
            self.data.extend_from_slice(&a);
            self.data.push(0);
            self.put_off3(patch, cp);
            self.index.push((start, off));
        }
        /// mode1 整体重定向记录（目标为内联 country+area）。
        fn rec_mode1(&mut self, start: u32, end: u32, country: &str, area: &str) {
            let target = self.data.len();
            let (c, _, _) = encoding_rs::GBK.encode(country);
            self.data.extend_from_slice(&c);
            self.data.push(0);
            let (a, _, _) = encoding_rs::GBK.encode(area);
            self.data.extend_from_slice(&a);
            self.data.push(0);
            let off = self.data.len();
            self.data.extend_from_slice(&end.to_le_bytes());
            self.data.push(1);
            self.data.extend_from_slice(&[0, 0, 0]);
            self.put_off3(off + 5, target);
            self.index.push((start, off));
        }
        fn finish(mut self) -> Vec<u8> {
            let index_start = self.data.len();
            for (start, off) in &self.index {
                self.data.extend_from_slice(&start.to_le_bytes());
                self.data.push(*off as u8);
                self.data.push((*off >> 8) as u8);
                self.data.push((*off >> 16) as u8);
            }
            let index_end = self.data.len() - 7;
            self.data[0..4].copy_from_slice(&(index_start as u32).to_le_bytes());
            self.data[4..8].copy_from_slice(&(index_end as u32).to_le_bytes());
            self.data
        }
    }

    fn sample() -> Vec<u8> {
        let mut b = Builder::new();
        b.rec_inline(0x0000_0000, 0x00FF_FFFF, "甲国", "甲区");
        b.rec_mode2(0x0100_0000, 0x01FF_FFFF, "乙国", "乙区");
        b.rec_mode1(0x0200_0000, 0x02FF_FFFF, "丙国", "丙区");
        b.rec_inline(0xFFFF_FF00, 0xFFFF_FFFF, "纯真网络", "2024年01月02日IP数据");
        b.finish()
    }

    #[test]
    fn parse_and_lookup_all_modes() {
        let db = IpDb::parse(&sample()).unwrap();
        assert_eq!(db.count, 4);
        assert_eq!(db.version, "2024年01月02日IP数据");
        assert_eq!(db.version_date, Some((2024, 1, 2)));
        assert_eq!(
            db.lookup(0x0000_0001).unwrap(),
            ("甲国".into(), "甲区".into())
        );
        assert_eq!(
            db.lookup(0x00FF_FFFF).unwrap(),
            ("甲国".into(), "甲区".into())
        );
        assert_eq!(
            db.lookup(0x0100_0005).unwrap(),
            ("乙国".into(), "乙区".into())
        );
        assert_eq!(
            db.lookup(0x02FF_FFFF).unwrap(),
            ("丙国".into(), "丙区".into())
        );
        assert_eq!(db.lookup(0xFFFF_FFFF).unwrap().0, "纯真网络");
    }

    #[test]
    fn ip_from_str_boundaries() {
        assert_eq!(IpDb::ip_from_str("0.0.0.1"), Some(1));
        assert_eq!(IpDb::ip_from_str("255.255.255.255"), Some(u32::MAX));
        assert_eq!(IpDb::ip_from_str("1.2.3"), None);
        assert_eq!(IpDb::ip_from_str("1.2.3.4.5"), None);
        assert_eq!(IpDb::ip_from_str("256.0.0.1"), None);
        assert_eq!(IpDb::ip_from_str("a.b.c.d"), None);
    }

    #[test]
    fn upgrade_decision_rules() {
        let cur = IpDb::parse(&sample()).unwrap();
        // 更新版本 → 升级
        let mut b = Builder::new();
        b.rec_inline(0, 0x00FF_FFFF, "甲国", "甲区");
        b.rec_inline(0xFFFF_FF00, 0xFFFF_FFFF, "纯真网络", "2024年06月01日IP数据");
        let newer = IpDb::parse(&b.finish()).unwrap();
        assert_eq!(decide_upgrade(&cur, &newer).0, UpgradeDecision::Upgrade);
        // 更旧版本 → 不升级（即使记录更多）
        let mut b = Builder::new();
        for i in 0..10u32 {
            b.rec_inline(i * 0x0100_0000, i * 0x0100_0000 + 0xFF_FFFF, "x", "y");
        }
        b.rec_inline(0xFFFF_FF00, 0xFFFF_FFFF, "纯真网络", "2023年01月01日IP数据");
        let older = IpDb::parse(&b.finish()).unwrap();
        assert_eq!(decide_upgrade(&cur, &older).0, UpgradeDecision::NoUpgrade);
        // 同版本记录更多 → 升级（cur 共 4 条，候选需 >4）
        let mut b = Builder::new();
        for i in 0..6u32 {
            b.rec_inline(i * 0x0100_0000, i * 0x0100_0000 + 0xFF_FFFF, "x", "y");
        }
        b.rec_inline(0xFFFF_FF00, 0xFFFF_FFFF, "纯真网络", "2024年01月02日IP数据");
        let same_more = IpDb::parse(&b.finish()).unwrap();
        assert_eq!(decide_upgrade(&cur, &same_more).0, UpgradeDecision::Upgrade);
        // 同版本同记录 → 无需升级
        let same = IpDb::parse(&sample()).unwrap();
        let (d, msg) = decide_upgrade(&cur, &same);
        assert_eq!(d, UpgradeDecision::NoUpgrade);
        assert!(msg.contains("无需升级"));
        // 自比 → 无需升级
        assert_eq!(decide_upgrade(&cur, &cur).0, UpgradeDecision::NoUpgrade);
    }

    #[test]
    fn version_date_parsing() {
        assert_eq!(
            parse_version_date("2023年05月24日IP数据"),
            Some((2023, 5, 24))
        );
        assert_eq!(parse_version_date("2024年12月1日"), Some((2024, 12, 1)));
        assert_eq!(parse_version_date("无日期"), None);
        assert_eq!(parse_version_date("2024年13月1日"), None);
        assert_eq!(parse_version_date("2024年1月32日"), None);
    }

    #[test]
    fn errors_explicit() {
        assert_eq!(IpDb::parse(&[]), Err(IpDbError::Truncated));
        assert_eq!(IpDb::parse(&[0u8; 8]), Err(IpDbError::BadHeader));
        let mut bad = sample();
        // 索引区间不对齐
        bad[4] ^= 1;
        assert_eq!(IpDb::parse(&bad), Err(IpDbError::BadHeader));
        // 截断
        let s = sample();
        assert_eq!(IpDb::parse(&s[..s.len() - 3]), Err(IpDbError::BadHeader));
        // 记录偏移越界：parse 只验末条，首条坏偏移在 lookup 时暴露
        let mut bad2 = sample();
        let is = u32::from_le_bytes(bad2[0..4].try_into().unwrap()) as usize;
        bad2[is + 4] = 0xFF;
        bad2[is + 5] = 0xFF;
        bad2[is + 6] = 0xFF;
        let db2 = IpDb::parse(&bad2).unwrap();
        assert!(matches!(
            db2.lookup(1),
            Err(IpDbError::BadOffset) | Err(IpDbError::Truncated)
        ));
    }
}
