//! 聊天频道 + 敏感词过滤（P2-T07，F5.3）。
//!
//! WordFilter：词表按行加载（ASCII 测试词表；正式 GBK 词表由 import 边界转 UTF-8），
//! 大小写不敏感，命中替换为等长 `*`。频道语义为 OpenM2 自有设计：
//! Say=AOI 视野内广播；Whisper=定向；Shout=全图广播。

use std::collections::HashSet;

use openm2_core::EntityId;

/// 聊天频道。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatChannel {
    /// 普通说话：视野内可见。
    Say,
    /// 私聊：仅目标可见。
    Whisper,
    /// 喊话：全图可见。
    Shout,
}

/// 敏感词过滤器（大小写不敏感的子串替换）。
#[derive(Debug, Clone, Default)]
pub struct WordFilter {
    words: Vec<String>,
}

impl WordFilter {
    /// 从词表文本构建（每行一词，忽略空行与 `#` 注释）。
    pub fn from_list(text: &str) -> Self {
        let words: Vec<String> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| l.to_ascii_lowercase())
            .collect();
        Self { words }
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// 过滤：命中词替换为等长 `*`（保留原文长度，客户端排版不跳变）。
    pub fn filter(&self, text: &str) -> String {
        if self.words.is_empty() {
            return text.to_string();
        }
        let lower = text.to_ascii_lowercase();
        let mut mask = vec![false; text.len()];
        for w in &self.words {
            let mut start = 0;
            while let Some(pos) = lower[start..].find(w.as_str()) {
                let at = start + pos;
                for m in &mut mask[at..at + w.len()] {
                    *m = true;
                }
                start = at + w.len();
            }
        }
        // ASCII 词表只命中 ASCII 字节；多字节字符按 char 边界保留
        let mut out = String::with_capacity(text.len());
        for (i, c) in text.char_indices() {
            if mask[i] {
                out.push('*');
            } else {
                out.push(c);
            }
        }
        out
    }
}

/// 聊天投递结果（引擎产出，网关按 recipients 扇出）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatDelivery {
    pub from: EntityId,
    pub channel: ChatChannel,
    pub text: String,
    pub recipients: HashSet<EntityId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_masks_case_insensitive_and_keeps_length() {
        let f = WordFilter::from_list("# comment\nbadword\nspam\n\n");
        assert_eq!(f.len(), 2);
        let out = f.filter("say BadWord and SPAM now");
        assert_eq!(out, "say ******* and **** now");
        assert_eq!(out.len(), "say BadWord and SPAM now".len());
        assert_eq!(f.filter("clean text"), "clean text");
    }

    #[test]
    fn filter_overlapping_and_multibyte_safe() {
        let f = WordFilter::from_list("aa\naaa");
        assert_eq!(f.filter("aaaa"), "****");
        // 中文不受 ASCII 词表影响
        let f2 = WordFilter::from_list("x");
        assert_eq!(f2.filter("你好x世界"), "你好*世界");
        assert!(WordFilter::default().is_empty());
        assert_eq!(WordFilter::default().filter("abc"), "abc");
    }
}
