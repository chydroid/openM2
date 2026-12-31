//! 地图数据与加载（P2-T04，F6）。
//!
//! 自有格式设计（净室：不复制 LFM2 .Map 二进制；格式参考其「格子可行走位」语义）。
//! OpenM2 v0 文本地图：首行 `OPENM2MAP <w> <h>`，随后 h 行每行 w 字符，
//! `.`=可走，`#`=阻挡。资源名大小写规范化在加载边界处理（§2.5）。

use openm2_core::MapPoint;
use std::collections::HashMap;

/// 地图格子。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    Walkable,
    Blocked,
}

/// 一张地图。
#[derive(Debug, Clone)]
pub struct Map {
    pub name: String,
    pub width: i32,
    pub height: i32,
    tiles: Vec<Tile>,
}

/// 地图加载错误。
#[derive(Debug, thiserror::Error)]
pub enum MapError {
    #[error("bad header: {0}")]
    BadHeader(String),
    #[error("row {0}: expected {1} tiles, got {2}")]
    BadRow(usize, i32, usize),
    #[error("map not found: {0}")]
    NotFound(String),
}

impl Map {
    /// 解析文本地图（LF 行尾；\r 容忍）。
    pub fn parse(name: &str, text: &str) -> Result<Self, MapError> {
        let mut lines = text.lines();
        let header = lines
            .next()
            .ok_or_else(|| MapError::BadHeader("empty".into()))?;
        let mut parts = header.split_whitespace();
        if parts.next() != Some("OPENM2MAP") {
            return Err(MapError::BadHeader(header.into()));
        }
        let width: i32 = parts
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| MapError::BadHeader(header.into()))?;
        let height: i32 = parts
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| MapError::BadHeader(header.into()))?;
        if width <= 0 || height <= 0 {
            return Err(MapError::BadHeader(header.into()));
        }
        let mut tiles = Vec::with_capacity((width * height) as usize);
        for y in 0..height {
            let row = lines.next().ok_or(MapError::BadRow(y as usize, width, 0))?;
            let row = row.trim_end_matches('\r');
            if row.chars().count() != width as usize {
                return Err(MapError::BadRow(y as usize, width, row.chars().count()));
            }
            for ch in row.chars() {
                tiles.push(match ch {
                    '.' => Tile::Walkable,
                    '#' => Tile::Blocked,
                    other => return Err(MapError::BadHeader(format!("tile char {other:?}"))),
                });
            }
        }
        Ok(Self {
            name: name.to_string(),
            width,
            height,
            tiles,
        })
    }

    pub fn in_bounds(&self, p: MapPoint) -> bool {
        p.x >= 0 && p.y >= 0 && p.x < self.width && p.y < self.height
    }

    pub fn tile(&self, p: MapPoint) -> Option<Tile> {
        if !self.in_bounds(p) {
            return None;
        }
        Some(self.tiles[(p.y * self.width + p.x) as usize])
    }

    /// 可走 = 界内且非阻挡。
    pub fn walkable(&self, p: MapPoint) -> bool {
        self.tile(p) == Some(Tile::Walkable)
    }

    /// 首个可走格（自上而下、自左而右扫描）；用于会话入图的默认落点。
    pub fn first_walkable(&self) -> Option<MapPoint> {
        for y in 0..self.height {
            for x in 0..self.width {
                let p = MapPoint::new(x, y);
                if self.walkable(p) {
                    return Some(p);
                }
            }
        }
        None
    }
}

/// 地图集合（名字统一小写：资源名大小写规范化，§2.5）。
#[derive(Debug, Default, Clone)]
pub struct MapSet {
    maps: HashMap<String, Map>,
}

impl MapSet {
    pub fn insert(&mut self, map: Map) {
        self.maps.insert(map.name.to_ascii_lowercase(), map);
    }

    pub fn get(&self, name: &str) -> Option<&Map> {
        self.maps.get(&name.to_ascii_lowercase())
    }

    pub fn len(&self) -> usize {
        self.maps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.maps.is_empty()
    }

    /// 传送目标校验（F6.2：MapInfo 语义——目标图存在且落点可走）。
    /// 名字大小写规范化与 get 一致；非法目标由调用方拒绝并回发原位。
    pub fn teleport_ok(&self, map: &str, at: MapPoint) -> bool {
        self.get(map).is_some_and(|m| m.walkable(at))
    }

    /// 默认进图落点：优先地图名 `default`，否则取首张地图的首个可走格。
    pub fn default_spawn(&self) -> Option<(String, MapPoint)> {
        let pick = self.get("default").or_else(|| self.maps.values().next())?;
        let at = pick.first_walkable()?;
        Some((pick.name.to_ascii_lowercase(), at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Map {
        Map::parse("0", "OPENM2MAP 4 3\n....\n.##.\n....\n").unwrap()
    }

    #[test]
    fn parse_and_walkable() {
        let m = sample();
        assert_eq!((m.width, m.height), (4, 3));
        assert!(m.walkable(MapPoint::new(0, 0)));
        assert!(!m.walkable(MapPoint::new(1, 1)));
        assert!(!m.walkable(MapPoint::new(2, 1)));
        assert!(m.walkable(MapPoint::new(3, 2)));
        assert!(!m.walkable(MapPoint::new(-1, 0)));
        assert!(!m.walkable(MapPoint::new(4, 0)));
        assert_eq!(m.tile(MapPoint::new(9, 9)), None);
    }

    #[test]
    fn bad_inputs_rejected() {
        assert!(Map::parse("x", "").is_err());
        assert!(Map::parse("x", "WRONG 2 2\n..\n..\n").is_err());
        assert!(Map::parse("x", "OPENM2MAP 0 2\n..\n..\n").is_err());
        assert!(Map::parse("x", "OPENM2MAP 2 2\n..\n.\n").is_err());
        assert!(Map::parse("x", "OPENM2MAP 2 2\n..\n.X\n").is_err());
    }

    #[test]
    fn mapset_case_normalized() {
        let mut set = MapSet::default();
        set.insert(sample());
        assert!(set.get("0").is_some());
        let mut m2 = sample();
        m2.name = "TestMap".into();
        set.insert(m2);
        assert!(set.get("testmap").is_some());
        assert!(set.get("TESTMAP").is_some());
        assert_eq!(set.len(), 2);
    }

    #[test]
    fn teleport_target_validation() {
        let mut set = MapSet::default();
        set.insert(sample());
        // 存在且可走
        assert!(set.teleport_ok("0", MapPoint::new(0, 0)));
        // 阻挡格/越界/未知图：拒绝
        assert!(!set.teleport_ok("0", MapPoint::new(1, 1)));
        assert!(!set.teleport_ok("0", MapPoint::new(9, 9)));
        assert!(!set.teleport_ok("nosuch", MapPoint::new(0, 0)));
    }
}
