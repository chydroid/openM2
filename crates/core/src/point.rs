//! 地图坐标与八方向（传奇移动/视野判定基础）。

/// 地图坐标（i32 允许负值；边界校验在 m2 层做）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MapPoint {
    pub x: i32,
    pub y: i32,
}

impl MapPoint {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// 切比雪夫距离（传奇视野/相邻判定用八方向距离）。
    pub fn distance(self, other: MapPoint) -> i32 {
        (self.x - other.x).abs().max((self.y - other.y).abs())
    }

    /// 沿方向走一步。
    pub fn step(self, dir: Direction) -> MapPoint {
        let (dx, dy) = dir.delta();
        MapPoint::new(self.x + dx, self.y + dy)
    }
}

/// 八方向，编号对齐传奇协议惯例：0=上(北)，顺时针递增。
///
/// 坐标系：x 向右、y 向下（屏幕/地图数组惯例）；「上」即 y-1。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Direction {
    Up = 0,
    UpRight = 1,
    Right = 2,
    DownRight = 3,
    Down = 4,
    DownLeft = 5,
    Left = 6,
    UpLeft = 7,
}

impl Direction {
    pub const ALL: [Direction; 8] = [
        Direction::Up,
        Direction::UpRight,
        Direction::Right,
        Direction::DownRight,
        Direction::Down,
        Direction::DownLeft,
        Direction::Left,
        Direction::UpLeft,
    ];

    /// 协议字节 → 方向；>7 非法。
    pub fn from_u8(v: u8) -> Option<Direction> {
        Self::ALL.get(v as usize).copied()
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    /// 单位位移 (dx, dy)。
    pub fn delta(self) -> (i32, i32) {
        match self {
            Direction::Up => (0, -1),
            Direction::UpRight => (1, -1),
            Direction::Right => (1, 0),
            Direction::DownRight => (1, 1),
            Direction::Down => (0, 1),
            Direction::DownLeft => (-1, 1),
            Direction::Left => (-1, 0),
            Direction::UpLeft => (-1, -1),
        }
    }

    /// 反向（转身 180°）。
    pub fn opposite(self) -> Direction {
        Direction::from_u8((self.as_u8() + 4) % 8).expect("mod 8 always valid")
    }

    /// 由位移推断方向（仅接受单位八方向位移；(0,0) 与非法位移返回 None）。
    pub fn from_delta(dx: i32, dy: i32) -> Option<Direction> {
        Self::ALL.into_iter().find(|d| d.delta() == (dx, dy))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chebyshev_distance() {
        let a = MapPoint::new(10, 10);
        assert_eq!(a.distance(MapPoint::new(13, 12)), 3);
        assert_eq!(a.distance(MapPoint::new(8, 7)), 3);
        assert_eq!(a.distance(a), 0);
    }

    #[test]
    fn direction_roundtrip() {
        for d in Direction::ALL {
            assert_eq!(Direction::from_u8(d.as_u8()), Some(d));
            assert_eq!(d.opposite().opposite(), d);
            let (dx, dy) = d.delta();
            assert_eq!(Direction::from_delta(dx, dy), Some(d));
        }
        assert_eq!(Direction::from_u8(8), None);
        assert_eq!(Direction::from_delta(0, 0), None);
        assert_eq!(Direction::from_delta(2, 0), None);
    }

    #[test]
    fn step_and_adjacency() {
        let p = MapPoint::new(100, 100);
        for d in Direction::ALL {
            let q = p.step(d);
            assert_eq!(p.distance(q), 1);
            assert_eq!(q.step(d.opposite()), p);
        }
        assert_eq!(p.step(Direction::Up), MapPoint::new(100, 99));
        assert_eq!(p.step(Direction::DownRight), MapPoint::new(101, 101));
    }
}
