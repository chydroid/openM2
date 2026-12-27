//! script-matrix-check：校验 docs/script/commands.md 命令矩阵（F9.1，P4-T01）。
//! 规则：
//! 1. 矩阵行格式 `| 命令 | 类 | 证据偏移 | 语义 | 状态 |`，类 ∈ {cond,act,directive}，
//!    偏移为 0x 十六进制，状态 ∈ {recorded,semantics-TBD}；
//! 2. 命令名全表唯一；
//! 3. 关键高频命令必须存在（首批 100 命令的锚点集）；
//! 4. 规模下限：cond ≥ 100、act ≥ 200（证据表实测 287/712，防矩阵被误删空）。

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::Path;

#[derive(Debug)]
pub struct Row {
    pub name: String,
    pub class: String,
    pub offset: String,
    pub status: String,
}

#[derive(Debug)]
pub enum Error {
    /// (行号, 行内容, 原因)
    BadLine(usize, String, String),
    Duplicate(String),
    MissingAnchor(String),
    TooFew {
        class: String,
        got: usize,
        min: usize,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadLine(n, line, why) => write!(f, "第 {n} 行格式非法（{why}）: {line}"),
            Error::Duplicate(name) => write!(f, "命令重复: {name}"),
            Error::MissingAnchor(name) => write!(f, "缺少关键命令锚点: {name}"),
            Error::TooFew { class, got, min } => {
                write!(f, "{class} 类命令仅 {got} 条，低于下限 {min}")
            }
        }
    }
}

/// 首批实现锚点（P4-T03 高频 100 命令的核心子集 + DSL 指令）。
const ANCHORS: &[&str] = &[
    "CHECKLEVEL",
    "CHECKJOB",
    "CHECKITEM",
    "CHECKGOLD",
    "EQUAL",
    "LARGE",
    "SMALL",
    "RANDOM",
    "GIVE",
    "TAKE",
    "SET",
    "MOV",
    "GOTO",
    "MAPMOVE",
    "SENDMSG",
    "CLOSE",
    "BREAK",
    "#IF",
    "#ACT",
    "#ELSEACT",
    "#SAY",
    "#ELSESAY",
];

/// 解析并校验矩阵文本。
pub fn validate(text: &str) -> Result<Vec<Row>, Vec<Error>> {
    let mut rows = Vec::new();
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    let mut in_matrix = false;

    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let t = raw.trim();
        if t.starts_with("| 命令 |") {
            in_matrix = true;
            continue;
        }
        if !in_matrix || !t.starts_with('|') {
            continue;
        }
        if t.starts_with("|---") || t.starts_with("| ---") {
            continue;
        }
        let bad = |why: &str| Error::BadLine(line_no, t.to_string(), why.to_string());
        let cells: Vec<&str> = t.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() != 5 {
            errors.push(bad("必须为 5 列"));
            continue;
        }
        let (name, class, offset, _sem, status) =
            (cells[0], cells[1], cells[2], cells[3], cells[4]);
        if name.is_empty() {
            errors.push(bad("命令名为空"));
            continue;
        }
        if !matches!(class, "cond" | "act" | "directive") {
            errors.push(bad("类必须为 cond/act/directive"));
            continue;
        }
        if !offset.starts_with("0x")
            || offset.len() < 3
            || !offset[2..].chars().all(|c| c.is_ascii_hexdigit())
        {
            errors.push(bad("证据偏移必须为 0x 十六进制"));
            continue;
        }
        if !matches!(status, "recorded" | "semantics-TBD") {
            errors.push(bad("状态必须为 recorded/semantics-TBD"));
            continue;
        }
        if !seen.insert(name.to_string()) {
            errors.push(Error::Duplicate(name.to_string()));
            continue;
        }
        rows.push(Row {
            name: name.to_string(),
            class: class.to_string(),
            offset: offset.to_string(),
            status: status.to_string(),
        });
    }

    for anchor in ANCHORS {
        if !seen.contains(*anchor) {
            errors.push(Error::MissingAnchor(anchor.to_string()));
        }
    }
    for (class, min) in [("cond", 100usize), ("act", 200usize)] {
        let got = rows.iter().filter(|r| r.class == class).count();
        if got < min {
            errors.push(Error::TooFew {
                class: class.to_string(),
                got,
                min,
            });
        }
    }

    if errors.is_empty() {
        Ok(rows)
    } else {
        Err(errors)
    }
}

pub fn run(path: &Path) -> Result<(), String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
    match validate(&text) {
        Ok(rows) => {
            let cond = rows.iter().filter(|r| r.class == "cond").count();
            let act = rows.iter().filter(|r| r.class == "act").count();
            let dir = rows.iter().filter(|r| r.class == "directive").count();
            let recorded = rows.iter().filter(|r| r.status == "recorded").count();
            println!(
                "script-matrix-check: ok total={} cond={cond} act={act} directive={dir} recorded={recorded} tbd={}",
                rows.len(),
                rows.len() - recorded
            );
            if let Some(first) = rows.first() {
                println!("  first: {} @ {}", first.name, first.offset);
            }
            Ok(())
        }
        Err(errors) => {
            for e in &errors {
                eprintln!("  {e}");
            }
            Err(format!("script-matrix-check 失败：{} 处违规", errors.len()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good_matrix() -> String {
        let mut s = String::from(
            "# 矩阵\n\n| 命令 | 类 | 证据偏移 | 语义 | 状态 |\n|---|---|---|---|---|\n",
        );
        for a in ANCHORS {
            let class = if a.starts_with('#') {
                "directive"
            } else if a.starts_with("CHECK")
                || *a == "EQUAL"
                || *a == "LARGE"
                || *a == "SMALL"
                || *a == "RANDOM"
            {
                "cond"
            } else {
                "act"
            };
            s.push_str(&format!("| {a} | {class} | 0x577950 | 语义 | recorded |\n"));
        }
        // 补足规模下限
        for i in 0..100 {
            s.push_str(&format!(
                "| CHECKX{i} | cond | 0x578000 | — | semantics-TBD |\n"
            ));
        }
        for i in 0..200 {
            s.push_str(&format!(
                "| ACTX{i} | act | 0x582000 | — | semantics-TBD |\n"
            ));
        }
        s
    }

    #[test]
    fn good_matrix_passes() {
        let rows = validate(&good_matrix()).expect("合法矩阵应通过");
        assert!(rows.len() >= 300);
    }

    #[test]
    fn duplicate_detected() {
        let mut s = good_matrix();
        s.push_str("| GIVE | act | 0x581dbc | 重复 | recorded |\n");
        let errs = validate(&s).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| matches!(e, Error::Duplicate(n) if n == "GIVE"))
        );
    }

    #[test]
    fn bad_offset_detected() {
        let s = good_matrix().replace("| GIVE | act | 0x581dbc |", "| GIVE | act | zzz |");
        // 锚点行偏移在生成器里统一为 0x577950，直接构造坏行更可靠
        let mut s = s;
        s.push_str("| BADOFF | act | 12345 | — | recorded |\n");
        let errs = validate(&s).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| matches!(e, Error::BadLine(_, _, w) if w.contains("十六进制")))
        );
    }

    #[test]
    fn missing_anchor_detected() {
        let s = good_matrix().replace("| MAPMOVE | act | 0x577950 | 语义 | recorded |\n", "");
        let errs = validate(&s).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| matches!(e, Error::MissingAnchor(n) if n == "MAPMOVE"))
        );
    }

    #[test]
    fn too_few_detected() {
        let mut s = String::from("| 命令 | 类 | 证据偏移 | 语义 | 状态 |\n");
        for a in ANCHORS {
            let class = if a.starts_with('#') {
                "directive"
            } else {
                "act"
            };
            s.push_str(&format!("| {a} | {class} | 0x577950 | — | recorded |\n"));
        }
        let errs = validate(&s).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| matches!(e, Error::TooFew { class, .. } if class == "cond"))
        );
    }

    #[test]
    fn real_matrix_passes() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("docs/script/commands.md");
        let text = fs::read_to_string(&path).expect("commands.md 必须存在");
        let rows = validate(&text).unwrap_or_else(|errs| {
            panic!("真实矩阵校验失败: {errs:?}");
        });
        assert!(rows.len() >= 900, "实测应 ≥900 条，got {}", rows.len());
    }
}
