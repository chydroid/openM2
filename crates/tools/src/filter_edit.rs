//! filter-edit：名字/聊天过滤词表编辑（P6-T08，F12.17）。
//!
//! 词表格式与 db::moderation 一致：每行一条，`#`/`;` 注释，空行忽略。
//! 纯逻辑无 IO：文本由调用方读入/写回（GBK→UTF-8 在 import 边界，§2.5）。
//! 编辑语义：add 幂等（已存在不重复）、remove 大小写不敏感、
//! 注释与空行原样保留（运维手工备注不丢）。

/// 解析有效词（trim + 小写；忽略空行与注释）。
fn words(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with(';'))
        .map(|l| l.to_ascii_lowercase())
        .collect()
}

/// 列出有效词（去重保序，小写）。
pub fn list(text: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    words(text)
        .into_iter()
        .filter(|w| seen.insert(w.clone()))
        .collect()
}

/// 添加词：已存在（大小写不敏感）返回原文本；否则追加一行（保证末尾换行）。
pub fn add(text: &str, word: &str) -> String {
    let w = word.trim().to_ascii_lowercase();
    if w.is_empty() || w.starts_with('#') || w.starts_with(';') {
        return text.to_string(); // 空词/注释样式拒绝
    }
    if words(text).iter().any(|x| x == &w) {
        return text.to_string();
    }
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&w);
    out.push('\n');
    out
}

/// 删除词（大小写不敏感，全部匹配行）；注释/空行保留。
pub fn remove(text: &str, word: &str) -> String {
    let w = word.trim().to_ascii_lowercase();
    let mut out: String = text
        .lines()
        .filter(|l| {
            let t = l.trim();
            let is_comment = t.is_empty() || t.starts_with('#') || t.starts_with(';');
            is_comment || t.to_ascii_lowercase() != w
        })
        .collect::<Vec<_>>()
        .join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# 名字过滤词表\nBadWord\n; 备注\ngm\n\nAdmin\n";

    #[test]
    fn list_dedup_and_comments_ignored() {
        assert_eq!(list(SAMPLE), vec!["badword", "gm", "admin"]);
        assert_eq!(list("a\nA\na\n"), vec!["a"]);
        assert!(list("# only comments\n;\n\n").is_empty());
    }

    #[test]
    fn add_idempotent_and_appends() {
        // 已存在（大小写不敏感）：原样返回
        assert_eq!(add(SAMPLE, "BADWORD"), SAMPLE);
        // 新词：追加且末尾换行
        let out = add(SAMPLE, "NewBad");
        assert!(out.ends_with("newbad\n"));
        assert_eq!(list(&out).len(), 4);
        // 注释/空行保留
        assert!(out.contains("# 名字过滤词表"));
        assert!(out.contains("; 备注"));
        // 无末尾换行的输入也能正确追加
        let out2 = add("word1", "word2");
        assert_eq!(out2, "word1\nword2\n");
        // 空词/注释样式拒绝
        assert_eq!(add(SAMPLE, "  "), SAMPLE);
        assert_eq!(add(SAMPLE, "#x"), SAMPLE);
    }

    #[test]
    fn remove_case_insensitive_keeps_comments() {
        let out = remove(SAMPLE, "GM");
        assert_eq!(list(&out), vec!["badword", "admin"]);
        assert!(out.contains("# 名字过滤词表"));
        assert!(out.contains("; 备注"));
        // 不存在：词表不变（有效词集合）
        assert_eq!(list(&remove(SAMPLE, "nosuch")), list(SAMPLE));
        // 全删后只剩注释
        let out2 = remove(&remove(&remove(SAMPLE, "badword"), "gm"), "admin");
        assert!(list(&out2).is_empty());
        assert!(out2.contains("# 名字过滤词表"));
    }

    #[test]
    fn add_remove_roundtrip() {
        let t = add("", "alpha");
        let t = add(&t, "beta");
        assert_eq!(list(&t), vec!["alpha", "beta"]);
        let t = remove(&t, "ALPHA");
        assert_eq!(list(&t), vec!["beta"]);
    }
}
