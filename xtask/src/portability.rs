//! portability-check：跨平台纪律机械扫描（详细规划 §2.5）。
//! 规则：
//! 1. platform crate 之外出现 `use windows::` / `use winapi::` / `#[cfg(windows)]`
//!    （含 cfg(all(windows,…)) 等变体）即违规；platform 内允许。
//! 2. 字符串字面量中的反斜杠路径：保守只查源码文本 `\\` 后跟盘符（C: 等）或目录名
//!    （字母/下划线开头且后随 `\\`、`/` 或字符串结束引号），避免误伤 `\n` 等转义与正则。
//! 3. crates 内同目录文件名大小写冲突（Linux/macOS 大小写敏感）。
//! 4. 非 UTF-8 源文件（.rs/.toml/.md）。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum Violation {
    /// Windows-only 导入/cfg：(文件, 行号, 片段)
    WindowsOnly(PathBuf, usize, String),
    /// 反斜杠路径字面量：(文件, 行号, 片段)
    BackslashPath(PathBuf, usize, String),
    /// 大小写冲突：(目录, 名A, 名B)
    CaseConflict(PathBuf, String, String),
    /// 非 UTF-8 文件
    NonUtf8(PathBuf),
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Violation::WindowsOnly(p, n, s) => {
                write!(
                    f,
                    "{}:{n} Windows-only API（只允许在 platform crate）: {s}",
                    p.display()
                )
            }
            Violation::BackslashPath(p, n, s) => {
                write!(
                    f,
                    "{}:{n} 反斜杠路径字面量（用 std::path 拼接）: {s}",
                    p.display()
                )
            }
            Violation::CaseConflict(dir, a, b) => {
                write!(f, "{} 文件名大小写冲突: {a} vs {b}", dir.display())
            }
            Violation::NonUtf8(p) => write!(f, "{} 非 UTF-8 源文件", p.display()),
        }
    }
}

/// 扫描单行源码文本（不含行尾换行）。`in_platform` 为 true 时豁免规则 1。
/// 行内带 `portability:allow` 注释标记可显式豁免（仅限检测器自身样本/文档示例，需 review）。
pub fn check_line(line: &str, in_platform: bool) -> Vec<&'static str> {
    if line.contains("portability:allow") {
        return Vec::new();
    }
    let mut hits = Vec::new();
    let t = line.trim_start();
    if !in_platform {
        if t.starts_with("use windows::")
            || t.starts_with("use winapi::")
            || t.starts_with("pub use windows::")
            || t.starts_with("pub use winapi::")
            || t.starts_with("extern crate windows")
            || t.starts_with("extern crate winapi")
        {
            hits.push("windows-only-import");
        }
        if let Some(rest) = t.strip_prefix("#[cfg(") {
            let cond = rest.split(']').next().unwrap_or("");
            // cfg(windows) / cfg(all(windows, …)) / cfg(any(windows, …)) / cfg(not(windows))
            let word_boundary = |s: &str| {
                s.match_indices("windows").any(|(i, _)| {
                    let before = s[..i].chars().next_back();
                    let after = s[i + "windows".len()..].chars().next();
                    let ok_b = before
                        .map(|c| !c.is_alphanumeric() && c != '_')
                        .unwrap_or(true);
                    let ok_a = after
                        .map(|c| !c.is_alphanumeric() && c != '_')
                        .unwrap_or(true);
                    ok_b && ok_a
                })
            };
            if word_boundary(cond) {
                hits.push("cfg-windows");
            }
        }
    }
    if has_backslash_path(line) {
        hits.push("backslash-path");
    }
    hits
}

/// 保守检测源码文本中的反斜杠路径字面量：
/// 源码里连续两个反斜杠字符（Rust 转义后为一个 `\`）后跟
/// (a) 盘符 `X:`，或 (b) 目录名（字母/下划线开头，后随 `\\`、`/` 或结束引号）。
/// 单个 `\` 后跟 n/t/r/0/" 等视为普通转义，不报。
pub fn has_backslash_path(line: &str) -> bool {
    let b = line.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b'\\' && b[i + 1] == b'\\' {
            let rest = &line[i + 2..];
            let mut c = rest.chars();
            let first = c.next();
            let second = c.next();
            // (a) 盘符模式：双反斜杠后跟盘符字母加冒号 portability:allow
            if let (Some(d), Some(':')) = (first, second) {
                if d.is_ascii_alphabetic() {
                    return true;
                }
            }
            // (b) 目录名模式：双反斜杠后跟名字（≥ 2 字符）再跟路径分隔或结束引号； portability:allow
            //     单字符名多为正则转义，不报）
            if let Some(d) = first {
                if d.is_ascii_alphabetic() || d == '_' {
                    let name_len = rest
                        .chars()
                        .take_while(|ch| {
                            ch.is_ascii_alphanumeric() || *ch == '_' || *ch == '-' || *ch == '.'
                        })
                        .count();
                    let after = rest.chars().nth(name_len);
                    match after {
                        Some('\\') | Some('/') => return true,
                        Some('"') if name_len >= 2 => return true,
                        _ => {}
                    }
                }
            }
            i += 2; // 跳过这一对，避免 \\\\ 重叠误判
        } else {
            i += 1;
        }
    }
    false
}

/// 同目录文件名大小写冲突检测。输入：(目录, 文件名) 列表。
pub fn find_case_conflicts(entries: &[(PathBuf, String)]) -> Vec<Violation> {
    let mut by_dir: BTreeMap<&Path, BTreeMap<String, &str>> = BTreeMap::new();
    let mut out = Vec::new();
    for (dir, name) in entries {
        let lower = name.to_lowercase();
        let map = by_dir.entry(dir.as_path()).or_default();
        if let Some(prev) = map.get(&lower) {
            if *prev != name.as_str() {
                out.push(Violation::CaseConflict(
                    dir.clone(),
                    (*prev).to_string(),
                    name.clone(),
                ));
            }
        } else {
            map.insert(lower, name.as_str());
        }
    }
    out
}

fn is_source_file(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()),
        Some("rs") | Some("toml") | Some("md")
    )
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>, entries: &mut Vec<(PathBuf, String)>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for ent in rd.flatten() {
        let path = ent.path();
        let name = ent.file_name().to_string_lossy().into_owned();
        if name == "target" || name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            if let Some(parent) = path.parent() {
                entries.push((parent.to_path_buf(), name.clone()));
            }
            walk(&path, files, entries);
        } else {
            if let Some(parent) = path.parent() {
                entries.push((parent.to_path_buf(), name.clone()));
            }
            if is_source_file(&path) {
                files.push(path);
            }
        }
    }
}

/// 扫描 workspace 根下 crates/ 与 xtask/。
pub fn scan(root: &Path) -> Result<Vec<Violation>, String> {
    let mut files = Vec::new();
    let mut entries = Vec::new();
    for sub in ["crates", "xtask"] {
        let dir = root.join(sub);
        if dir.is_dir() {
            walk(&dir, &mut files, &mut entries);
        }
    }
    let mut violations = find_case_conflicts(&entries);
    for file in &files {
        let bytes = fs::read(file).map_err(|e| format!("读取 {} 失败: {e}", file.display()))?;
        let Ok(text) = String::from_utf8(bytes) else {
            violations.push(Violation::NonUtf8(file.clone()));
            continue;
        };
        // platform crate 内豁免规则 1（路径含 crates/platform/ 或 crates\platform\）
        let in_platform = file.components().any(|c| c.as_os_str() == "platform")
            && file.components().any(|c| c.as_os_str() == "crates");
        for (idx, line) in text.lines().enumerate() {
            for hit in check_line(line, in_platform) {
                let v = match hit {
                    "backslash-path" => {
                        Violation::BackslashPath(file.clone(), idx + 1, line.trim().to_string())
                    }
                    _ => Violation::WindowsOnly(file.clone(), idx + 1, line.trim().to_string()),
                };
                violations.push(v);
            }
        }
    }
    Ok(violations)
}

pub fn run(root: &Path) -> Result<(), String> {
    let violations = scan(root)?;
    if violations.is_empty() {
        println!("portability-check: 扫描 crates/ 与 xtask/ 完成，0 违规");
        println!("portability-check: OK");
        Ok(())
    } else {
        for v in &violations {
            eprintln!("  {v}");
        }
        Err(format!(
            "portability-check 失败：{} 处违规",
            violations.len()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_windows_import_outside_platform() {
        assert!(check_line("use windows::Win32::System::Threading;", false)
            .contains(&"windows-only-import"));
        assert!(check_line("use winapi::um::winsock2;", false).contains(&"windows-only-import"));
        // platform 内豁免
        assert!(check_line("use windows::Win32::System::Threading;", true).is_empty());
    }

    #[test]
    fn detects_cfg_windows_variants() {
        assert!(check_line("#[cfg(windows)]", false).contains(&"cfg-windows"));
        assert!(
            check_line("#[cfg(all(windows, target_pointer_width = \"64\"))]", false)
                .contains(&"cfg-windows")
        );
        assert!(check_line("#[cfg(windows)]", true).is_empty());
        // cfg(test) 与标识符 windows_x 不误报
        assert!(check_line("#[cfg(test)]", false).is_empty());
        assert!(check_line("#[cfg(windows_like)]", false).is_empty());
    }

    #[test]
    fn detects_backslash_drive_and_dir_paths() {
        // 源码文本中的双反斜杠（Rust 字面量转义）
        assert!(has_backslash_path(r#"let p = "C:\\Mir200\\Envir";"#)); // portability:allow
        assert!(has_backslash_path(r#"let p = "data\\Envir\\MonGen.txt";"#)); // portability:allow
        assert!(has_backslash_path(r#"let p = "base\\sub";"#)); // portability:allow
                                                                // 普通转义与正则不误报
        assert!(!has_backslash_path(r#"println!("line\n");"#));
        assert!(!has_backslash_path(r#"let re = "\\d+\\s";"#));
        assert!(!has_backslash_path(r#"let re = "\\d{2}";"#));
        assert!(!has_backslash_path(r#"let s = "a\tb\"c";"#));
        assert!(!has_backslash_path(
            "let p = std::path::Path::new(\"data\").join(\"envir\");"
        ));
    }

    #[test]
    fn detects_case_conflicts_same_dir_only() {
        let d1 = PathBuf::from("crates/m2/src");
        let d2 = PathBuf::from("crates/db/src");
        let entries = vec![
            (d1.clone(), "Map.rs".to_string()),
            (d1.clone(), "map.rs".to_string()),
            (d2.clone(), "map.rs".to_string()), // 不同目录不冲突
        ];
        let v = find_case_conflicts(&entries);
        assert_eq!(v.len(), 1);
        assert!(matches!(&v[0], Violation::CaseConflict(dir, a, b)
            if dir == &d1 && a == "Map.rs" && b == "map.rs"));
    }

    #[test]
    fn allow_marker_suppresses_line() {
        assert!(check_line("use winapi::um::x; // portability:allow", false).is_empty());
        assert!(check_line("use winapi::um::x;", false).contains(&"windows-only-import"));
    }

    #[test]
    fn detects_non_utf8_source_file() {
        let dir = std::env::temp_dir().join(format!("xtask_port_test_{}", std::process::id()));
        let crate_dir = dir.join("crates").join("bad").join("src");
        fs::create_dir_all(&crate_dir).expect("create temp dirs");
        // GBK 字节序列（0xD6 0xD0 = "中"），非法 UTF-8
        fs::write(
            crate_dir.join("lib.rs"),
            [0x2f, 0x2f, 0x20, 0xD6, 0xD0, 0x0a],
        )
        .expect("write non-utf8 sample");
        let v = scan(&dir).expect("scan must succeed");
        fs::remove_dir_all(&dir).ok();
        assert!(
            v.iter().any(|x| matches!(x, Violation::NonUtf8(_))),
            "non-utf8 sample must be detected, got: {v:?}"
        );
    }

    #[test]
    fn scan_detects_violation_sample_end_to_end() {
        let dir = std::env::temp_dir().join(format!("xtask_port_e2e_{}", std::process::id()));
        let crate_dir = dir.join("crates").join("bad").join("src");
        fs::create_dir_all(&crate_dir).expect("create temp dirs");
        fs::write(
            crate_dir.join("lib.rs"),
            "use winapi::um::winsock2;\n#[cfg(windows)]\nfn f() { let p = \"C:\\\\data\"; }\n", // portability:allow
        )
        .expect("write violation sample");
        let v = scan(&dir).expect("scan must succeed");
        fs::remove_dir_all(&dir).ok();
        assert!(v
            .iter()
            .any(|x| matches!(x, Violation::WindowsOnly(_, _, _))));
        assert!(v
            .iter()
            .any(|x| matches!(x, Violation::BackslashPath(_, _, _))));
    }
}
