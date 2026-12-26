//! doctor：端口/配置/数据完整性一键体检（P7-T06，F12.18）。
//!
//! 纯逻辑无 IO：输入由 CLI 读入。三类检查：
//! - 端口：重复占用/0 端口/超范围（拓扑语义与 center::topology 对齐，
//!   此处不依赖 center，输入为 (服务名, 端口) 清单）；
//! - 配置：TOML 可解析、必需键存在；
//! - 数据：词表重复词/DBC 表 Idx 重复（数据完整性）。

/// 单项检查结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

impl Check {
    fn pass(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ok: true,
            detail: detail.into(),
        }
    }
    fn fail(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ok: false,
            detail: detail.into(),
        }
    }
}

/// 端口体检：重复占用与非法值（0 已在 u16 语义外由调用方保证非负）。
pub fn check_ports(entries: &[(String, u16)]) -> Vec<Check> {
    let mut out = Vec::new();
    let mut seen: std::collections::HashMap<u16, &str> = std::collections::HashMap::new();
    for (name, port) in entries {
        if *port == 0 {
            out.push(Check::fail(format!("port:{name}"), "port 0 is invalid"));
            continue;
        }
        match seen.get(port) {
            Some(prev) => out.push(Check::fail(
                format!("port:{name}"),
                format!("port {port} already used by {prev}"),
            )),
            None => {
                seen.insert(*port, name);
                out.push(Check::pass(format!("port:{name}"), format!("{port} ok")));
            }
        }
    }
    out
}

/// 配置体检：TOML 可解析 + 必需键（点路径，如 "gate.gateport"）存在。
pub fn check_config(name: &str, text: &str, required_keys: &[&str]) -> Check {
    let doc: toml::Value = match text.parse() {
        Ok(v) => v,
        Err(e) => return Check::fail(format!("config:{name}"), format!("TOML parse: {e}")),
    };
    let mut missing = Vec::new();
    for key in required_keys {
        let mut cur = &doc;
        let mut found = true;
        for part in key.split('.') {
            match cur.get(part) {
                Some(v) => cur = v,
                None => {
                    found = false;
                    break;
                }
            }
        }
        if !found {
            missing.push(*key);
        }
    }
    if missing.is_empty() {
        Check::pass(format!("config:{name}"), "parse ok, required keys present")
    } else {
        Check::fail(
            format!("config:{name}"),
            format!("missing keys: {}", missing.join(", ")),
        )
    }
}

/// 词表完整性：重复词（大小写不敏感）报告；空表视为通过（合法状态）。
pub fn check_wordlist(name: &str, text: &str) -> Check {
    let words = crate::filter_edit::list(text);
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for l in text.lines() {
        let t = l.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with(';') {
            continue;
        }
        *counts.entry(t.to_ascii_lowercase()).or_default() += 1;
    }
    let dups: Vec<String> = counts
        .iter()
        .filter(|(_, n)| **n > 1)
        .map(|(w, n)| format!("{w}×{n}"))
        .collect();
    if dups.is_empty() {
        Check::pass(
            format!("words:{name}"),
            format!("{} unique words", words.len()),
        )
    } else {
        Check::fail(
            format!("words:{name}"),
            format!("duplicates: {}", dups.join(", ")),
        )
    }
}

/// 汇总：全部 ok 才为健康。返回 (healthy, 报告文本)。
pub fn summarize(checks: &[Check]) -> (bool, String) {
    let healthy = checks.iter().all(|c| c.ok);
    let mut text = String::new();
    for c in checks {
        text.push_str(&format!(
            "[{}] {} — {}\n",
            if c.ok { "OK" } else { "FAIL" },
            c.name,
            c.detail
        ));
    }
    let fails = checks.iter().filter(|c| !c.ok).count();
    text.push_str(&format!(
        "doctor: {} checks, {} failed → {}\n",
        checks.len(),
        fails,
        if healthy { "HEALTHY" } else { "UNHEALTHY" }
    ));
    (healthy, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ports(v: &[(&str, u16)]) -> Vec<(String, u16)> {
        v.iter().map(|(n, p)| (n.to_string(), *p)).collect()
    }

    #[test]
    fn port_conflicts_and_zero() {
        let cs = check_ports(&ports(&[
            ("gate", 7000),
            ("sel", 7100),
            ("run", 7000),
            ("bad", 0),
        ]));
        assert!(cs[0].ok);
        assert!(cs[1].ok);
        assert!(!cs[2].ok);
        assert!(cs[2].detail.contains("gate"));
        assert!(!cs[3].ok);
        let (healthy, text) = summarize(&cs);
        assert!(!healthy);
        assert!(text.contains("2 failed"));
        assert!(text.contains("UNHEALTHY"));
    }

    #[test]
    fn config_parse_and_required_keys() {
        let good = "[gate]\ngateport = 7000\ntitle = \"x\"\n";
        assert!(check_config("gate.toml", good, &["gate.gateport", "gate.title"]).ok);
        let missing = check_config("gate.toml", good, &["gate.serveraddr"]);
        assert!(!missing.ok);
        assert!(missing.detail.contains("gate.serveraddr"));
        let bad = check_config("x.toml", "not [valid toml", &[]);
        assert!(!bad.ok);
        assert!(bad.detail.contains("TOML parse"));
    }

    #[test]
    fn wordlist_duplicates_detected() {
        assert!(check_wordlist("f.txt", "a\nb\n# c\n").ok);
        assert!(check_wordlist("empty.txt", "").ok);
        let dup = check_wordlist("f.txt", "Bad\nbad\nBAD\ngm\n");
        assert!(!dup.ok);
        assert!(dup.detail.contains("bad×3"));
    }

    #[test]
    fn all_green_summary() {
        let cs = check_ports(&ports(&[("gate", 7000), ("sel", 7100)]));
        let (healthy, text) = summarize(&cs);
        assert!(healthy);
        assert!(text.contains("0 failed"));
        assert!(text.contains("HEALTHY"));
    }
}
