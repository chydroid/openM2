//! openm2-script：脚本引擎骨架（F9）。P4-T02/T03 实现 lexer/parser/VM。

/// 识别 `[@标签]` 行（Mir DSL 最小骨架，§6.1）。
pub fn parse_label(line: &str) -> Option<&str> {
    let t = line.trim();
    let inner = t.strip_prefix("[@")?.strip_suffix(']')?;
    if inner.is_empty() {
        None
    } else {
        Some(inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_label_accepts_mir_labels() {
        assert_eq!(parse_label("[@main]"), Some("main"));
        assert_eq!(parse_label("  [@购买物品]  "), Some("购买物品"));
        assert_eq!(parse_label("[@]"), None);
        assert_eq!(parse_label("#IF"), None);
        assert_eq!(parse_label("[main]"), None);
    }
}
