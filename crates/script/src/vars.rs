//! 变量系统（F9.3，P4-T02）。
//! 系列与槽位依据 Mir2 脚本公开惯例（docs/script/commands.md §2）：
//! - P0–P9：人物个人变量（按 NPC 隔离，int）
//! - D0–D9：每日变量（int，跨日清零由宿主调用 reset_daily）
//! - M0–M99：地图变量（int，按地图名隔离）
//! - N0–N99：NPC 变量（int，按 NPC 隔离）
//! - S0–S99：人物字符串变量（按 NPC 隔离）
//! - A0–A99：全局字符串变量
//! - G0–G99：全局整型变量
//!
//! 内建变量 `<$USERNAME>` 等由宿主提供上下文；`<$INT(G0)>`/`<$STR(A0)>` 从本 store 取值。
//! 净室：按公开惯例自研，不翻译反编译代码。

use std::collections::BTreeMap;

use crate::error::ScriptError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Series {
    P,
    D,
    M,
    N,
    S,
    A,
    G,
}

impl Series {
    pub fn max_slot(self) -> u32 {
        match self {
            Series::P | Series::D => 9,
            _ => 99,
        }
    }
    pub fn is_string(self) -> bool {
        matches!(self, Series::S | Series::A)
    }
}

/// 解析变量名（如 "G12"、"p3"）。
pub fn parse_var(name: &str) -> Result<(Series, u32), ScriptError> {
    let t = name.trim();
    let mut chars = t.chars();
    let series = match chars.next().map(|c| c.to_ascii_uppercase()) {
        Some('P') => Series::P,
        Some('D') => Series::D,
        Some('M') => Series::M,
        Some('N') => Series::N,
        Some('S') => Series::S,
        Some('A') => Series::A,
        Some('G') => Series::G,
        _ => return Err(ScriptError::UnknownVar(t.to_string())),
    };
    let digits = chars.as_str();
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(ScriptError::UnknownVar(t.to_string()));
    }
    let slot: u32 = digits
        .parse()
        .map_err(|_| ScriptError::VarSlotOutOfRange(t.to_string()))?;
    if slot > series.max_slot() {
        return Err(ScriptError::VarSlotOutOfRange(t.to_string()));
    }
    Ok((series, slot))
}

/// 变量作用域键：系列+槽位+隔离域（人物/地图/NPC；全局为空）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    series: Series,
    slot: u32,
    scope: String,
}

// Series 需要 Ord 以进 BTreeMap key
impl Ord for Series {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (*self as u8).cmp(&(*other as u8))
    }
}
impl PartialOrd for Series {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// 变量存储。scope 约定：P/S 用 "npc:玩家名"，M 用 "map:地图名"，N 用 "npc:NPC名"，
/// D 用 "day:玩家名"，A/G 全局（scope 空）。
#[derive(Debug, Default)]
pub struct VarStore {
    ints: BTreeMap<Key, i64>,
    strs: BTreeMap<Key, String>,
}

impl VarStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(name: &str, scope: &str) -> Result<Key, ScriptError> {
        let (series, slot) = parse_var(name)?;
        Ok(Key {
            series,
            slot,
            scope: scope.to_string(),
        })
    }

    pub fn get_int(&self, name: &str, scope: &str) -> Result<i64, ScriptError> {
        let k = Self::key(name, scope)?;
        if k.series.is_string() {
            return Err(ScriptError::UnknownVar(name.to_string()));
        }
        Ok(self.ints.get(&k).copied().unwrap_or(0))
    }

    pub fn set_int(&mut self, name: &str, scope: &str, v: i64) -> Result<(), ScriptError> {
        let k = Self::key(name, scope)?;
        if k.series.is_string() {
            return Err(ScriptError::UnknownVar(name.to_string()));
        }
        self.ints.insert(k, v);
        Ok(())
    }

    pub fn get_str(&self, name: &str, scope: &str) -> Result<String, ScriptError> {
        let k = Self::key(name, scope)?;
        if !k.series.is_string() {
            return Err(ScriptError::UnknownVar(name.to_string()));
        }
        Ok(self.strs.get(&k).cloned().unwrap_or_default())
    }

    pub fn set_str(&mut self, name: &str, scope: &str, v: &str) -> Result<(), ScriptError> {
        let k = Self::key(name, scope)?;
        if !k.series.is_string() {
            return Err(ScriptError::UnknownVar(name.to_string()));
        }
        self.strs.insert(k, v.to_string());
        Ok(())
    }

    /// 跨日清零 D 系列（宿主每日调用）。
    pub fn reset_daily(&mut self) {
        self.ints.retain(|k, _| k.series != Series::D);
    }

    /// 展开文本中的变量引用：
    /// - `<$NAME>`：内建变量，从 builtin 上下文取（如 USERNAME/MAPNAME/GOLD）；
    /// - `<$INT(G0)>` / `<$STR(A0)>`：从 store 取（scope 由调用方给定）；
    ///
    /// 未知引用原样保留（与原版「解析失败保留原文」行为一致，便于排错）。
    pub fn expand(&self, text: &str, scope: &str, builtin: &BTreeMap<String, String>) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("<$") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find('>') else {
                out.push_str(&rest[start..]);
                return out;
            };
            let token = &after[..end];
            let replaced = if let Some(inner) =
                token.strip_prefix("INT(").and_then(|s| s.strip_suffix(')'))
            {
                self.get_int(inner, scope).ok().map(|v| v.to_string())
            } else if let Some(inner) = token.strip_prefix("STR(").and_then(|s| s.strip_suffix(')'))
            {
                self.get_str(inner, scope).ok()
            } else {
                builtin.get(&token.to_ascii_uppercase()).cloned()
            };
            match replaced {
                Some(v) => out.push_str(&v),
                None => {
                    out.push_str("<$");
                    out.push_str(token);
                    out.push('>');
                }
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_var_series_and_slots() {
        assert_eq!(parse_var("G12").unwrap(), (Series::G, 12));
        assert_eq!(parse_var("p3").unwrap(), (Series::P, 3));
        assert!(matches!(
            parse_var("P10"),
            Err(ScriptError::VarSlotOutOfRange(_))
        ));
        assert!(matches!(
            parse_var("G100"),
            Err(ScriptError::VarSlotOutOfRange(_))
        ));
        assert!(matches!(parse_var("X1"), Err(ScriptError::UnknownVar(_))));
        assert!(matches!(parse_var("G"), Err(ScriptError::UnknownVar(_))));
        assert!(matches!(parse_var("G1a"), Err(ScriptError::UnknownVar(_))));
    }

    #[test]
    fn int_default_zero_and_scope_isolation() {
        let mut s = VarStore::new();
        assert_eq!(s.get_int("P0", "npc:alice").unwrap(), 0);
        s.set_int("P0", "npc:alice", 5).unwrap();
        s.set_int("P0", "npc:bob", 7).unwrap();
        assert_eq!(s.get_int("P0", "npc:alice").unwrap(), 5);
        assert_eq!(s.get_int("P0", "npc:bob").unwrap(), 7);
    }

    #[test]
    fn string_series_type_enforced() {
        let mut s = VarStore::new();
        s.set_str("A0", "", "hello").unwrap();
        assert_eq!(s.get_str("A0", "").unwrap(), "hello");
        assert!(s.get_int("A0", "").is_err());
        assert!(s.set_str("G0", "", "x").is_err());
        assert!(s.set_int("S0", "npc:a", 1).is_err());
    }

    #[test]
    fn reset_daily_only_clears_d() {
        let mut s = VarStore::new();
        s.set_int("D0", "day:alice", 3).unwrap();
        s.set_int("G0", "", 9).unwrap();
        s.reset_daily();
        assert_eq!(s.get_int("D0", "day:alice").unwrap(), 0);
        assert_eq!(s.get_int("G0", "").unwrap(), 9);
    }

    #[test]
    fn expand_builtin_and_store() {
        let mut s = VarStore::new();
        s.set_int("G0", "", 42).unwrap();
        s.set_str("A1", "", "屠龙").unwrap();
        let mut b = BTreeMap::new();
        b.insert("USERNAME".to_string(), "alice".to_string());
        let out = s.expand("你好 <$USERNAME>，G0=<$INT(G0)>，物品=<$STR(A1)>", "", &b);
        assert_eq!(out, "你好 alice，G0=42，物品=屠龙");
    }

    #[test]
    fn expand_unknown_kept_verbatim() {
        let s = VarStore::new();
        let b = BTreeMap::new();
        assert_eq!(
            s.expand("<$NOPE> x <$INT(X9)>", "", &b),
            "<$NOPE> x <$INT(X9)>"
        );
        assert_eq!(s.expand("未闭合 <$USERNAME", "", &b), "未闭合 <$USERNAME");
    }

    #[test]
    fn expand_scoped_vars() {
        let mut s = VarStore::new();
        s.set_int("P1", "npc:alice", 8).unwrap();
        let b = BTreeMap::new();
        assert_eq!(s.expand("<$INT(P1)>", "npc:alice", &b), "8");
        assert_eq!(s.expand("<$INT(P1)>", "npc:bob", &b), "0");
    }
}
