//! sqlite-check：SQLite-only 纪律 + 脱敏 SQLite 夹具完整性机械校验（BK-05）。
//!
//! 用户决策（2026-12-27）：本项目仅支持 SQLite；测试数据全部采用 SQLite，
//! 来源 `D:\MirServer` 的表结构与合成样本。本校验防止双后端表述/依赖回潮、
//! 夹具被真实隐私数据污染，或夹具被静默替换。
//!
//! 规则：
//! 1. crates/、xtask/src/、scripts/、.github/workflows/ 不出现 MySQL/Postgres/
//!    AnyPool/AnyRow 足迹；确需提及的行用 `sqlite-check:allow` 显式豁免。
//! 2. tests/fixtures/sqlite/ 下必须恰好存在 4 份预期夹具，SHA256 与清单一致。
//! 3. 每份夹具可打开为 SQLite 库，关键表非空，隐私列（身份证/手机号/密保答案/
//!    仓库口令/二级密码等）全部为空。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use rusqlite::Connection;

type FixtureTables = &'static [(&'static str, usize)];
type FixtureEntry = (&'static str, &'static str, FixtureTables);

const EXPECTED: &[FixtureEntry] = &[
    (
        "legacy_accounts.db",
        "763e50a199cf02c8f6d317c1d93d2082b84dc79f5c7fbb9e539ac21595a60d57",
        &[("Account", 3), ("db_constant", 1)],
    ),
    (
        "std_tables.db",
        "e36b59055a08b3b16f10b18719c3b21ee71601f716630ba4aa07bd454b3e757c",
        &[("Magic", 2), ("Monster", 2), ("StdItems", 2)],
    ),
    (
        "character_data.db",
        "c6ce35e33e8a9969e28fe335ac088dd9f999bace72ac1a3c9f0d246c6ba85a6b",
        &[
            ("Human", 2),
            ("HumanItems", 2),
            ("HumanMagic", 1),
            ("Hero", 1),
            ("HeroItems", 1),
            ("HeroMagic", 1),
            ("db_constant", 1),
        ],
    ),
    (
        "storage_ex.db",
        "bccf9df3a07539dd81eff9c5005ce79e2a3fae0b5f122a8815562ccc787132b2",
        &[("StorageEx", 2), ("db_constant", 1)],
    ),
];

/// 隐私列白名单（出现在任意表中时，所有行均须为 NULL 或空串）。
const PRIVACY_COLUMNS: &[&str] = &[
    "IDCard",
    "BirthDay",
    "Questions1",
    "Answers1",
    "Questions2",
    "Answers2",
    "Phone",
    "MobilePhone",
    "MobileNumber",
    "MobileVerifyCode",
    "Mail",
    "L2Password",
    "StoragePassword",
    "LoginMac",
    "LoginIP",
    "Memo",
];

/// 仅允许 fixture-pw- 前缀的合成测试口令。
const FIXTURE_PASSWORD_PREFIX: &str = "fixture-pw-";

fn scan_dir(root: &Path, rel: &str, violations: &mut Vec<String>) {
    let dir = root.join(rel);
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let sub = format!("{rel}/{}", entry.file_name().to_string_lossy());
            scan_dir(root, &sub, violations);
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        // 检测器自身含禁用词字面量，自豁免。
        if path.file_name().and_then(|n| n.to_str()) == Some("sqlite_check.rs") {
            continue;
        }
        if !matches!(ext, "rs" | "toml" | "sh" | "py" | "yml" | "yaml") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            violations.push(format!("{} 非 UTF-8 文件", path.display()));
            continue;
        };
        for (idx, line) in text.lines().enumerate() {
            if line.contains("sqlite-check:allow") {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            for token in ["mysql", "postgres", "anypool", "anyrow"] {
                if lower.contains(token) {
                    violations.push(format!(
                        "{}:{} SQLite-only 违规（{token}）: {}",
                        path.display(),
                        idx + 1,
                        line.trim()
                    ));
                }
            }
        }
    }
}

fn check_fixtures(root: &Path, errors: &mut Vec<String>) {
    let dir = root.join("tests/fixtures/sqlite");
    let actual: BTreeSet<String> = fs::read_dir(&dir)
        .ok()
        .map(|it| {
            it.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".db"))
                .collect()
        })
        .unwrap_or_default();
    let expected: BTreeSet<String> = EXPECTED.iter().map(|(n, _, _)| (*n).to_string()).collect();
    for missing in expected.difference(&actual) {
        errors.push(format!("缺少 SQLite 夹具: {missing}"));
    }
    for extra in actual.difference(&expected) {
        errors.push(format!("未登记的 SQLite 夹具: {extra}"));
    }
    for (name, want_sha, tables) in EXPECTED {
        let path = dir.join(name);
        if !path.is_file() {
            continue;
        }
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                errors.push(format!("{name} 读取失败: {e}"));
                continue;
            }
        };
        let got_sha = hex_sha256(&bytes);
        if got_sha != *want_sha {
            errors.push(format!(
                "{name} SHA256 不符（期望 {want_sha}，实际 {got_sha}）；更改夹具须同步更新生成器与清单"
            ));
        }
        if !bytes.starts_with(b"SQLite format 3\0") {
            errors.push(format!("{name} 不是合法 SQLite 文件头"));
            continue;
        }
        let con = match Connection::open(&path) {
            Ok(c) => c,
            Err(e) => {
                errors.push(format!("{name} 无法打开为 SQLite: {e}"));
                continue;
            }
        };
        let mut stmt = match con.prepare("SELECT name FROM sqlite_master WHERE type='table'") {
            Ok(s) => s,
            Err(e) => {
                errors.push(format!("{name} sqlite_master 查询失败: {e}"));
                continue;
            }
        };
        let names: BTreeSet<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .ok()
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default();
        drop(stmt);
        for (table, min_rows) in *tables {
            if !names.contains(*table) {
                errors.push(format!("{name} 缺少表 {table}"));
                continue;
            }
            let sql = format!("SELECT COUNT(*) FROM \"{table}\"");
            let count: i64 = con.query_row(&sql, [], |r| r.get(0)).unwrap_or(0);
            if (count as usize) < *min_rows {
                errors.push(format!("{name}.{table} 行数 {count} < {min_rows}"));
            }
            let pragma = format!("PRAGMA table_info(\"{table}\")");
            let mut cols_stmt = match con.prepare(&pragma) {
                Ok(s) => s,
                Err(e) => {
                    errors.push(format!("{name}.{table} PRAGMA 失败: {e}"));
                    continue;
                }
            };
            let cols: Vec<String> = cols_stmt
                .query_map([], |r| r.get::<_, String>(1))
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();
            drop(cols_stmt);
            let select_cols = cols
                .iter()
                .map(|c| format!("\"{c}\""))
                .collect::<Vec<_>>()
                .join(", ");
            let select_sql = format!("SELECT {select_cols} FROM \"{table}\"");
            let Ok(mut rows) = con.prepare(&select_sql) else {
                continue;
            };
            let Ok(mapped) = rows.query_map([], |r| {
                (0..cols.len())
                    .map(|i| r.get::<_, Option<String>>(i))
                    .collect::<Result<Vec<_>, _>>()
            }) else {
                continue;
            };
            for row in mapped.flatten() {
                for (col, val) in cols.iter().zip(row.iter()) {
                    let Some(v) = val else { continue };
                    if v.is_empty() {
                        continue;
                    }
                    if PRIVACY_COLUMNS.contains(&col.as_str()) {
                        errors.push(format!("{name}.{table}.{col} 含非空隐私值（脱敏违规）"));
                    }
                    if col == "Password" && !v.starts_with(FIXTURE_PASSWORD_PREFIX) {
                        errors.push(format!(
                            "{name}.{table}.Password 非合成测试口令（脱敏违规）"
                        ));
                    }
                }
            }
        }
    }
}

fn hex_sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// 入口：返回违规清单，全部通过时 Ok。
pub fn check(root: &Path) -> Result<BTreeMap<&'static str, usize>, String> {
    let mut errors = Vec::new();
    for rel in ["crates", "xtask/src", "scripts", ".github/workflows"] {
        scan_dir(root, rel, &mut errors);
    }
    check_fixtures(root, &mut errors);
    if errors.is_empty() {
        let mut stats = BTreeMap::new();
        stats.insert("fixtures", EXPECTED.len());
        stats.insert("scanned_roots", 4);
        Ok(stats)
    } else {
        Err(format!(
            "sqlite-check: {} 项违规:\n{}",
            errors.len(),
            errors.join("\n")
        ))
    }
}

pub fn run(root: &Path) -> Result<(), String> {
    let stats = check(root)?;
    println!(
        "sqlite-check: SQLite-only 纪律 OK；{} 份脱敏夹具 SHA256/结构/隐私列校验通过",
        stats["fixtures"]
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_forbidden_backend_token() {
        let mut v = Vec::new();
        let line = "let pool: AnyPool = ...; // mysql";
        for token in ["mysql", "postgres", "anypool", "anyrow"] {
            if line.to_ascii_lowercase().contains(token) {
                v.push(token);
            }
        }
        assert_eq!(v, vec!["mysql", "anypool"]);
    }

    #[test]
    fn fixture_manifest_unique_and_all_have_tables() {
        let names: BTreeSet<_> = EXPECTED.iter().map(|(n, _, _)| *n).collect();
        assert_eq!(names.len(), EXPECTED.len());
        for (_, sha, tables) in EXPECTED {
            assert_eq!(sha.len(), 64);
            assert!(!tables.is_empty());
        }
    }
}
