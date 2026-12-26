//! C-T10：聊天频道 + 过滤行为一致（F13.15，文本级）。
//!
//! 客户端不做过滤裁决：敏感词替换以服务端 m2::WordFilter 输出为准（对拍测试
//! 验证逐字上屏、等长不跳变）。频道语义与 m2 一致：Say=视野内、Whisper=定向、
//! Shout=全图（OpenM2 自有设计）。本模块维护频道选择与聊天日志展示。

use std::collections::VecDeque;

/// 聊天频道（与 m2::chat::ChatChannel 对拍验证）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ChatChannel {
    #[default]
    Say,
    Whisper,
    Shout,
}

impl ChatChannel {
    /// 显示标签（ASCII）。
    pub fn tag(self) -> &'static str {
        match self {
            ChatChannel::Say => "say",
            ChatChannel::Whisper => "whisper",
            ChatChannel::Shout => "shout",
        }
    }

    /// 循环切换（聊天打开时 Tab 键）。
    pub fn cycle(self) -> Self {
        match self {
            ChatChannel::Say => ChatChannel::Whisper,
            ChatChannel::Whisper => ChatChannel::Shout,
            ChatChannel::Shout => ChatChannel::Say,
        }
    }
}

/// 一条聊天记录（服务端推送，文本已过滤）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatEntry {
    pub from: String,
    pub channel: ChatChannel,
    pub text: String,
}

/// 聊天日志（环形缓冲，容量固定）。
#[derive(Clone, Debug)]
pub struct ChatLog {
    entries: VecDeque<ChatEntry>,
    capacity: usize,
}

impl Default for ChatLog {
    fn default() -> Self {
        Self::new(50)
    }
}

impl ChatLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            capacity: capacity.max(1),
        }
    }

    /// 服务端聊天推送：逐字入日志（不重过滤、不改写）。
    pub fn on_server_msg(&mut self, from: &str, channel: ChatChannel, text: &str) {
        if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(ChatEntry {
            from: from.to_string(),
            channel,
            text: text.to_string(),
        });
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 最近 n 条显示行（"[频道] 名字: 文本"）。
    pub fn recent_lines(&self, n: usize) -> Vec<String> {
        self.entries
            .iter()
            .rev()
            .take(n)
            .rev()
            .map(|e| format!("[{}] {}: {}", e.channel.tag(), e.from, e.text))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F13.15 验收：频道标签/循环切换与 m2 枚举一一对应。
    #[test]
    fn channel_tags_and_cycle_match_server() {
        use openm2_m2::chat::ChatChannel as ServerChannel;
        // 枚举变体一一对应（对拍）
        let pairs = [
            (ChatChannel::Say, ServerChannel::Say),
            (ChatChannel::Whisper, ServerChannel::Whisper),
            (ChatChannel::Shout, ServerChannel::Shout),
        ];
        for (c, s) in pairs {
            assert_eq!(c.tag(), format!("{s:?}").to_ascii_lowercase());
        }
        assert_eq!(ChatChannel::default(), ChatChannel::Say);
        assert_eq!(ChatChannel::Say.cycle(), ChatChannel::Whisper);
        assert_eq!(ChatChannel::Whisper.cycle(), ChatChannel::Shout);
        assert_eq!(ChatChannel::Shout.cycle(), ChatChannel::Say);
    }

    /// F13.15 验收：日志环形缓冲 + 逐字上屏（服务端过滤文本不改写）。
    #[test]
    fn log_ring_buffer_and_verbatim_display() {
        let mut log = ChatLog::new(3);
        assert!(log.is_empty());
        for i in 0..5 {
            log.on_server_msg("alice", ChatChannel::Say, &format!("msg{i}"));
        }
        assert_eq!(log.len(), 3);
        let lines = log.recent_lines(3);
        assert_eq!(lines[0], "[say] alice: msg2");
        assert_eq!(lines[2], "[say] alice: msg4");
        assert_eq!(log.recent_lines(1), vec!["[say] alice: msg4"]);
        // 过滤文本逐字保留（等长 * 不跳变）
        log.on_server_msg("bob", ChatChannel::Shout, "say ******* now");
        assert_eq!(log.recent_lines(1), vec!["[shout] bob: say ******* now"]);
    }

    /// F13.15 验收（对拍）：服务端 WordFilter 输出逐字上屏，长度不变。
    #[test]
    fn filtered_text_display_matches_server_filter() {
        use openm2_m2::chat::WordFilter;
        let f = WordFilter::from_list("# comment\nbadword\nspam\n\n");
        let mut log = ChatLog::new(10);
        for raw in ["say BadWord and SPAM now", "clean text", "你好x世界"] {
            let filtered = f.filter(raw);
            assert_eq!(filtered.len(), raw.len()); // 等长（ASCII 词表）
            log.on_server_msg("alice", ChatChannel::Say, &filtered);
            let last = log.recent_lines(1).remove(0);
            assert!(last.ends_with(&filtered), "{last} vs {filtered}");
        }
        // 重叠词与多字节安全（服务端口径）
        let f2 = WordFilter::from_list("aa\naaa");
        assert_eq!(f2.filter("aaaa"), "****");
        let f3 = WordFilter::from_list("x");
        log.on_server_msg("alice", ChatChannel::Whisper, &f3.filter("你好x世界"));
        assert_eq!(log.recent_lines(1), vec!["[whisper] alice: 你好*世界"]);
    }
}
