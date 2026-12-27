//! features-check：解析 FEATURES.md（详细规划 §10.1 格式），校验：
//! 1. 子项行格式 `- [ ] F<n>.<m> 描述 | tests: <列表或—> | <任务ID>`；
//! 2. `[x]`（已验收）项必须有非空 tests（非 `—`/`-`）；
//! 3. 子项编号必须落在当前 `## F<n>` 域内且域内不重复；
//! 4. 输出统计：总数 / 已验收 / 覆盖率（含按 F 域分列）。

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;

#[derive(Debug)]
pub struct Item {
    pub domain: u32,
    pub checked: bool,
}

#[derive(Debug)]
pub enum Error {
    /// (行号, 行内容, 原因)
    BadLine(usize, String, String),
    /// 已验收但无测试：(行号, 子项 ID)
    AcceptedWithoutTests(usize, String),
    DuplicateId(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadLine(n, line, why) => write!(f, "第 {n} 行格式非法（{why}）: {line}"),
            Error::AcceptedWithoutTests(n, id) => {
                write!(f, "第 {n} 行 {id} 已验收但 tests 为空/—（违规）")
            }
            Error::DuplicateId(id) => write!(f, "子项 ID 重复: {id}"),
        }
    }
}

/// 解析并校验 FEATURES.md 文本，返回全部子项。
pub fn validate(text: &str) -> Result<Vec<Item>, Vec<Error>> {
    let mut items = Vec::new();
    let mut errors = Vec::new();
    let mut current_domain: Option<u32> = None;
    let mut seen = BTreeMap::new();

    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.trim_end();
        let t = line.trim_start();
        if t.is_empty() || t.starts_with('>') || t.starts_with("```") {
            continue;
        }
        if let Some(rest) = t.strip_prefix("## ") {
            // 域标题：## F5 游戏网关/反外挂
            let num: String = rest
                .chars()
                .skip(1)
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if rest.starts_with('F') && !num.is_empty() {
                current_domain = num.parse().ok();
            }
            continue;
        }
        if t.starts_with('#') {
            continue; // 其他标题
        }
        if !t.starts_with("- ") {
            // 非列表的普通说明文字允许存在
            continue;
        }
        // 子项行
        let bad = |why: &str| Error::BadLine(line_no, line.to_string(), why.to_string());
        let body = &t[2..];
        let (checked, rest) = if let Some(r) = body.strip_prefix("[ ] ") {
            (false, r)
        } else if let Some(r) = body.strip_prefix("[x] ") {
            (true, r)
        } else if let Some(r) = body.strip_prefix("[X] ") {
            (true, r)
        } else {
            errors.push(bad("缺少 [ ]/[x] 状态标记"));
            continue;
        };
        let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
        if parts.len() != 3 {
            errors.push(bad("必须为三段：ID+描述 | tests: … | 任务ID"));
            continue;
        }
        let (id, desc) = match parts[0].split_once(char::is_whitespace) {
            Some((id, desc)) if !desc.trim().is_empty() => (id, desc.trim()),
            _ => {
                errors.push(bad("缺少子项 ID 或描述"));
                continue;
            }
        };
        let (dom, sub) = match id.strip_prefix('F').and_then(|r| r.split_once('.')) {
            Some((d, s))
                if !d.is_empty()
                    && !s.is_empty()
                    && d.chars().all(|c| c.is_ascii_digit())
                    && s.chars().all(|c| c.is_ascii_digit()) =>
            {
                (d, s)
            }
            _ => {
                errors.push(bad("子项 ID 必须形如 F<n>.<m>"));
                continue;
            }
        };
        let domain: u32 = match dom.parse() {
            Ok(d) => d,
            Err(_) => {
                errors.push(bad("域编号非法"));
                continue;
            }
        };
        let _ = (sub, desc);
        if current_domain != Some(domain) {
            errors.push(bad(&format!(
                "子项 {id} 不在当前 ## F{} 域内",
                current_domain
                    .map(|d| d.to_string())
                    .unwrap_or_else(|| "?".into())
            )));
            continue;
        }
        let tests = match parts[1].strip_prefix("tests:") {
            Some(v) => v.trim().to_string(),
            None => {
                errors.push(bad("第二段必须以 tests: 开头"));
                continue;
            }
        };
        let task = parts[2];
        let task_ok = task.split(',').map(str::trim).all(valid_task_id);
        if !task_ok || task.is_empty() {
            errors.push(bad(
                "任务 ID 必须形如 P<n>-T<nn>/C-T<nn>/INF-T<nn>（可逗号分隔）",
            ));
            continue;
        }
        if seen.insert(id.to_string(), line_no).is_some() {
            errors.push(Error::DuplicateId(id.to_string()));
            continue;
        }
        if checked && tests_empty(&tests) {
            errors.push(Error::AcceptedWithoutTests(line_no, id.to_string()));
        }
        items.push(Item { domain, checked });
    }
    if errors.is_empty() {
        Ok(items)
    } else {
        Err(errors)
    }
}

fn tests_empty(tests: &str) -> bool {
    let t = tests.trim();
    t.is_empty() || t == "—" || t == "-" || t == "–"
}

fn valid_task_id(t: &str) -> bool {
    if let Some(rest) = t.strip_prefix("C-T") {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
    }
    if let Some(rest) = t.strip_prefix("INF-T") {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
    }
    if let Some(rest) = t.strip_prefix('P')
        && let Some((phase, task)) = rest.split_once("-T")
    {
        return !phase.is_empty()
            && !task.is_empty()
            && phase.chars().all(|c| c.is_ascii_digit())
            && task.chars().all(|c| c.is_ascii_digit());
    }
    false
}

/// 校验文件并打印统计。
pub fn run(path: &Path) -> Result<(), String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
    let items = match validate(&text) {
        Ok(items) => items,
        Err(errs) => {
            for e in &errs {
                eprintln!("  {e}");
            }
            return Err(format!("FEATURES 校验失败：{} 处违规", errs.len()));
        }
    };
    let total = items.len();
    let accepted = items.iter().filter(|i| i.checked).count();
    let mut by_domain: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    for i in &items {
        let e = by_domain.entry(i.domain).or_default();
        e.0 += 1;
        if i.checked {
            e.1 += 1;
        }
    }
    println!("features-check: {}", path.display());
    for (d, (n, a)) in &by_domain {
        println!("  F{d}: {n} 项（已验收 {a}）");
    }
    let pct = if total == 0 {
        0.0
    } else {
        accepted as f64 * 100.0 / total as f64
    };
    println!("总计: {total} 项 | 已验收: {accepted} | 覆盖率: {pct:.1}%");
    if total == 0 {
        return Err("FEATURES.md 没有任何子项".into());
    }
    println!("features-check: OK");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "## F5 游戏网关/反外挂\n\
- [x] F5.1 双向版本握手（Lfm2Compat） | tests: replay/run/handshake_*, proto::compat_tests | P2-T02\n\
- [ ] F5.2 速度检测 | tests: — | P2-T03\n";

    #[test]
    fn accepts_valid_matrix() {
        let items = validate(GOOD).expect("valid matrix must pass");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].domain, 5);
        assert!(items[0].checked);
        assert!(!items[1].checked);
    }

    #[test]
    fn detects_accepted_without_tests() {
        // P0-T02 验收核心：构造「已验收无测试」违规样本，必须报错。
        let bad = "## F5 游戏网关/反外挂\n\
- [x] F5.3 聊天过滤 | tests: — | P2-T07\n";
        let errs = validate(bad).expect_err("accepted item without tests must fail");
        assert!(
            errs.iter()
                .any(|e| matches!(e, Error::AcceptedWithoutTests(_, id) if id == "F5.3"))
        );
    }

    #[test]
    fn detects_accepted_with_empty_tests() {
        let bad = "## F1 总控\n- [x] F1.1 拉活 | tests:  | P3-T05\n";
        let errs = validate(bad).expect_err("empty tests must fail");
        assert!(
            errs.iter()
                .any(|e| matches!(e, Error::AcceptedWithoutTests(_, _)))
        );
    }

    #[test]
    fn detects_malformed_lines() {
        let bad = "## F2 账号\n\
- [ ] F2.1 注册登录（缺分隔符）\n\
- [?] F2.2 改密 | tests: — | P1-T05\n\
- [ ] F2.3 二级密码 | tests: — | 无任务ID\n";
        let errs = validate(bad).expect_err("malformed lines must fail");
        assert_eq!(errs.len(), 3);
        assert!(errs.iter().all(|e| matches!(e, Error::BadLine(_, _, _))));
    }

    #[test]
    fn detects_domain_mismatch_and_duplicate() {
        let bad = "## F1 总控\n\
- [ ] F2.1 域不匹配 | tests: — | P1-T05\n\
- [ ] F1.1 重复 | tests: — | P3-T05\n\
- [ ] F1.1 重复 | tests: — | P3-T05\n";
        let errs = validate(bad).expect_err("must fail");
        assert!(errs.iter().any(|e| matches!(e, Error::BadLine(_, _, _))));
        assert!(
            errs.iter()
                .any(|e| matches!(e, Error::DuplicateId(id) if id == "F1.1"))
        );
    }

    #[test]
    fn run_on_temp_file_with_violation_returns_err() {
        // 端到端：临时文件含 [x] + tests: — ，run 必须返回 Err。
        let dir = std::env::temp_dir().join(format!("xtask_feat_test_{}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        let file = dir.join("FEATURES.md");
        fs::write(
            &file,
            "## F9 脚本\n- [x] F9.1 DSL 解析 | tests: — | P4-T02\n",
        )
        .expect("write temp features");
        let result = run(&file);
        fs::remove_dir_all(&dir).ok();
        assert!(
            result.is_err(),
            "run must reject accepted-without-tests file"
        );
    }

    #[test]
    fn task_id_forms() {
        assert!(valid_task_id("P0-T01"));
        assert!(valid_task_id("C-T14"));
        assert!(valid_task_id("INF-T01"));
        assert!(!valid_task_id("P0"));
        assert!(!valid_task_id("T01"));
        assert!(!valid_task_id(""));
    }
}
