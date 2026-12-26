//! 武器声效数据拆分/合并（P6-T06，F12.15；规格 docs/protocol/weapon-sound.md）。
//!
//! 原版「武器声效数据折分合并工具」字符串证据全为 Delphi 运行时噪声，
//! 无可观测格式事实 → 净室自定开放格式（OWSD 容器 + 文本交换格式），
//! 待实机样本到位后复核。拆分按武器 Idx 区间分片，合并校验冲突/重叠。

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SoundError {
    #[error("truncated")]
    Truncated,
    #[error("bad-magic")]
    BadMagic,
    #[error("duplicate-weapon")]
    DuplicateWeapon,
    #[error("conflict")]
    Conflict,
    #[error("bad-line")]
    BadLine,
    #[error("empty-range")]
    EmptyRange,
}

/// 一条武器声效映射：武器 Idx → 声效 Id。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundEntry {
    pub weapon: u32,
    pub sound: u32,
}

/// 声效表（按 weapon 升序、无重复）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SoundTable {
    pub entries: Vec<SoundEntry>,
}

const MAGIC: &[u8; 4] = b"OWSD";

/// 拆分结果：分片表 + 每片武器 Idx 闭区间。
pub type Shard = (SoundTable, (u32, u32));

impl SoundTable {
    /// 从条目构建：排序 + 去重校验（同武器不同声效 → Conflict）。
    pub fn new(mut entries: Vec<SoundEntry>) -> Result<Self, SoundError> {
        entries.sort_by_key(|e| e.weapon);
        for w in entries.windows(2) {
            if w[0].weapon == w[1].weapon {
                return if w[0].sound == w[1].sound {
                    Err(SoundError::DuplicateWeapon)
                } else {
                    Err(SoundError::Conflict)
                };
            }
        }
        Ok(Self { entries })
    }

    /// OWSD 二进制：magic(4) + count(u32LE) + count×(weapon u32LE, sound u32LE)。
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.entries.len() * 8);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for e in &self.entries {
            out.extend_from_slice(&e.weapon.to_le_bytes());
            out.extend_from_slice(&e.sound.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(d: &[u8]) -> Result<Self, SoundError> {
        if d.len() < 8 {
            return Err(SoundError::Truncated);
        }
        if &d[0..4] != MAGIC {
            return Err(SoundError::BadMagic);
        }
        let count = u32::from_le_bytes(d[4..8].try_into().unwrap()) as usize;
        if d.len() < 8 + count * 8 {
            return Err(SoundError::Truncated);
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let p = 8 + i * 8;
            let weapon = u32::from_le_bytes(d[p..p + 4].try_into().unwrap());
            let sound = u32::from_le_bytes(d[p + 4..p + 8].try_into().unwrap());
            entries.push(SoundEntry { weapon, sound });
        }
        Self::new(entries)
    }

    /// 文本交换格式：每行 `weapon=sound`，`#` 注释与空行忽略。
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for e in &self.entries {
            s.push_str(&format!("{}={}\n", e.weapon, e.sound));
        }
        s
    }

    pub fn from_text(text: &str) -> Result<Self, SoundError> {
        let mut entries = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((w, s)) = line.split_once('=') else {
                return Err(SoundError::BadLine);
            };
            let weapon: u32 = w.trim().parse().map_err(|_| SoundError::BadLine)?;
            let sound: u32 = s.trim().parse().map_err(|_| SoundError::BadLine)?;
            entries.push(SoundEntry { weapon, sound });
        }
        Self::new(entries)
    }

    /// 按武器 Idx 闭区间拆分为 parts 份（等宽分片；空片保留为空表）。
    /// 返回 (分片表, 每片区间)。parts=0 → EmptyRange。
    pub fn split(&self, parts: usize) -> Result<Vec<Shard>, SoundError> {
        if parts == 0 {
            return Err(SoundError::EmptyRange);
        }
        if self.entries.is_empty() {
            return Ok((0..parts)
                .map(|_| (SoundTable::default(), (0, 0)))
                .collect());
        }
        let lo = self.entries.first().unwrap().weapon;
        let hi = self.entries.last().unwrap().weapon;
        let span = (hi - lo) as u64 + 1;
        let width = span.div_ceil(parts as u64);
        let mut out = Vec::with_capacity(parts);
        for i in 0..parts {
            let start = lo as u64 + i as u64 * width;
            let end = (start + width - 1).min(hi as u64);
            let entries: Vec<SoundEntry> = self
                .entries
                .iter()
                .copied()
                .filter(|e| (e.weapon as u64) >= start && (e.weapon as u64) <= end)
                .collect();
            out.push((SoundTable { entries }, (start as u32, end as u32)));
        }
        Ok(out)
    }

    /// 合并多片：同武器同声效去重，同武器不同声效 → Conflict。
    pub fn merge(parts: &[SoundTable]) -> Result<Self, SoundError> {
        let mut all: Vec<SoundEntry> = parts
            .iter()
            .flat_map(|t| t.entries.iter().copied())
            .collect();
        all.sort_by_key(|e| (e.weapon, e.sound));
        all.dedup();
        for w in all.windows(2) {
            if w[0].weapon == w[1].weapon {
                return Err(SoundError::Conflict);
            }
        }
        Ok(Self { entries: all })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SoundTable {
        SoundTable::new(vec![
            SoundEntry {
                weapon: 10,
                sound: 100,
            },
            SoundEntry {
                weapon: 20,
                sound: 200,
            },
            SoundEntry {
                weapon: 30,
                sound: 300,
            },
            SoundEntry {
                weapon: 40,
                sound: 400,
            },
            SoundEntry {
                weapon: 50,
                sound: 500,
            },
        ])
        .unwrap()
    }

    #[test]
    fn binary_roundtrip() {
        let t = sample();
        let bytes = t.to_bytes();
        assert_eq!(SoundTable::from_bytes(&bytes).unwrap(), t);
        // 空表往返
        let empty = SoundTable::default();
        assert_eq!(SoundTable::from_bytes(&empty.to_bytes()).unwrap(), empty);
    }

    #[test]
    fn text_roundtrip_with_comments() {
        let t = sample();
        let text = format!("# header\n\n{}\n# tail\n", t.to_text());
        assert_eq!(SoundTable::from_text(&text).unwrap(), t);
    }

    #[test]
    fn split_merge_roundtrip() {
        let t = sample();
        for parts in [1usize, 2, 3, 5, 8] {
            let shards = t.split(parts).unwrap();
            assert_eq!(shards.len(), parts);
            // 分片区间连续覆盖
            let total: usize = shards.iter().map(|(s, _)| s.entries.len()).sum();
            assert_eq!(total, t.entries.len());
            let tables: Vec<SoundTable> = shards.into_iter().map(|(s, _)| s).collect();
            assert_eq!(SoundTable::merge(&tables).unwrap(), t, "parts={parts}");
        }
        // 空表拆分
        let shards = SoundTable::default().split(3).unwrap();
        assert_eq!(shards.len(), 3);
        assert!(shards.iter().all(|(s, _)| s.entries.is_empty()));
    }

    #[test]
    fn merge_dedup_and_conflict() {
        let a = SoundTable::new(vec![SoundEntry {
            weapon: 1,
            sound: 10,
        }])
        .unwrap();
        let b = SoundTable::new(vec![SoundEntry {
            weapon: 1,
            sound: 10,
        }])
        .unwrap();
        // 完全重复 → 去重成功
        assert_eq!(SoundTable::merge(&[a.clone(), b]).unwrap().entries.len(), 1);
        // 同武器不同声效 → Conflict
        let c = SoundTable::new(vec![SoundEntry {
            weapon: 1,
            sound: 99,
        }])
        .unwrap();
        assert_eq!(SoundTable::merge(&[a, c]), Err(SoundError::Conflict));
    }

    #[test]
    fn new_rejects_duplicates() {
        assert_eq!(
            SoundTable::new(vec![
                SoundEntry {
                    weapon: 1,
                    sound: 10
                },
                SoundEntry {
                    weapon: 1,
                    sound: 10
                },
            ]),
            Err(SoundError::DuplicateWeapon)
        );
        assert_eq!(
            SoundTable::new(vec![
                SoundEntry {
                    weapon: 1,
                    sound: 10
                },
                SoundEntry {
                    weapon: 1,
                    sound: 20
                },
            ]),
            Err(SoundError::Conflict)
        );
        // 乱序输入 → 排序后合法
        let t = SoundTable::new(vec![
            SoundEntry {
                weapon: 9,
                sound: 90,
            },
            SoundEntry {
                weapon: 2,
                sound: 20,
            },
        ])
        .unwrap();
        assert_eq!(t.entries[0].weapon, 2);
    }

    #[test]
    fn errors_explicit() {
        assert_eq!(SoundTable::from_bytes(&[]), Err(SoundError::Truncated));
        assert_eq!(
            SoundTable::from_bytes(b"XXXX\x00\x00\x00\x00"),
            Err(SoundError::BadMagic)
        );
        let t = sample();
        let bytes = t.to_bytes();
        assert_eq!(
            SoundTable::from_bytes(&bytes[..bytes.len() - 1]),
            Err(SoundError::Truncated)
        );
        assert_eq!(SoundTable::from_text("1=2=3"), Err(SoundError::BadLine));
        assert_eq!(SoundTable::from_text("abc=1"), Err(SoundError::BadLine));
        assert_eq!(SoundTable::from_text("1"), Err(SoundError::BadLine));
        assert_eq!(t.split(0), Err(SoundError::EmptyRange));
    }
}
