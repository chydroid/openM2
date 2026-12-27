//! C-T09：NPC 对话/商店/任务 UI（F13.14，文本级）。
//!
//! 客户端不执行脚本：对话文本与选项以服务端 SAY 输出为准（等价场景测试用
//! openm2-script 驱动 tavern/personal_shop/quest 三个净室脚本，逐字对拍显示）。
//! 本模块只维护展示状态与选项选择意图（外部驱动消费后发 run 线并清零）。

/// 一个对话选项（SAY 文本中的 @label 引用）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NpcOption {
    /// 目标段标签（不含 @）。
    pub label: String,
    /// 显示文本（@label 原样；中文说明在 SAY 行内）。
    pub text: String,
}

/// NPC 对话 UI 状态。
#[derive(Clone, Debug, Default)]
pub struct NpcUiState {
    /// 对话框打开。
    pub open: bool,
    /// NPC 名（ASCII 投影）。
    pub npc: String,
    /// 服务端 SAY 行（逐字显示，不重排）。
    pub lines: Vec<String>,
    /// 从 SAY 行提取的选项（@label，去重保序）。
    pub options: Vec<NpcOption>,
    /// 选项选择意图（label；外部驱动消费后清零）。
    pub select_requested: Option<String>,
    /// 关闭意图（外部驱动消费后清零）。
    pub close_requested: bool,
}

/// 从一行文本提取 @label 引用（字母/数字/下划线；去重由调用方保证）。
fn extract_labels(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j > start {
                out.push(line[start..j].to_string());
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

impl NpcUiState {
    /// 服务端 SAY 推送：打开对话框并刷新文本/选项（外部驱动调用）。
    pub fn on_server_say(&mut self, npc: &str, lines: Vec<String>) {
        self.open = true;
        self.npc = npc.to_string();
        let mut options = Vec::new();
        for line in &lines {
            for label in extract_labels(line) {
                if !options.iter().any(|o: &NpcOption| o.label == label) {
                    options.push(NpcOption {
                        text: format!("@{label}"),
                        label,
                    });
                }
            }
        }
        self.lines = lines;
        self.options = options;
        self.select_requested = None;
    }

    /// 选择选项（序号 1-based；越界忽略）。
    pub fn select(&mut self, index_1based: usize) -> bool {
        if index_1based == 0 || index_1based > self.options.len() {
            return false;
        }
        self.select_requested = Some(self.options[index_1based - 1].label.clone());
        true
    }

    /// 关闭对话框（置意图；外部驱动发 close 后清状态）。
    pub fn close(&mut self) {
        self.open = false;
        self.close_requested = true;
        self.lines.clear();
        self.options.clear();
    }

    /// 面板文本行（NPC 名 + SAY 行 + 编号选项；逐字保留服务端文本）。
    pub fn panel_lines(&self) -> Vec<String> {
        let mut out = vec![format!("[NPC {}]", self.npc)];
        out.extend(self.lines.iter().cloned());
        for (i, o) in self.options.iter().enumerate() {
            out.push(format!("{}. {}", i + 1, o.text));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F13.14 验收：SAY 行逐字显示 + @label 选项提取（去重保序）。
    #[test]
    fn say_lines_and_option_extraction() {
        let mut ui = NpcUiState::default();
        ui.on_server_say(
            "tavern",
            vec![
                "Welcome, alice!".into(),
                "Buy @buy or gossip @gossip, again @buy.".into(),
            ],
        );
        assert!(ui.open);
        assert_eq!(ui.lines[0], "Welcome, alice!");
        assert_eq!(
            ui.options
                .iter()
                .map(|o| o.label.as_str())
                .collect::<Vec<_>>(),
            vec!["buy", "gossip"]
        );
        assert!(ui.select(1));
        assert_eq!(ui.select_requested.as_deref(), Some("buy"));
        assert!(ui.select(2));
        assert_eq!(ui.select_requested.as_deref(), Some("gossip"));
        assert!(!ui.select(0));
        assert!(!ui.select(3));
        let panel = ui.panel_lines();
        assert_eq!(panel[0], "[NPC tavern]");
        assert_eq!(panel[1], "Welcome, alice!");
        assert_eq!(panel[3], "1. @buy");
        ui.close();
        assert!(!ui.open);
        assert!(ui.close_requested);
        assert!(ui.lines.is_empty());
    }

    // ---- 等价脚本场景对拍（openm2-script dev-dep 驱动净室脚本） ----

    use openm2_script::commands::register_batch1;
    use openm2_script::parser::parse;
    use openm2_script::timer::TimerWheel;
    use openm2_script::vars::VarStore;
    use openm2_script::vm::tests_support::TestHost;
    use openm2_script::vm::{ExecCtx, Program, Registry, run};
    use std::collections::BTreeMap;

    const TAVERN: &str = include_str!("../../../tests/scripts/tavern.txt");
    const SHOP: &str = include_str!("../../../tests/scripts/personal_shop.txt");
    const QUEST: &str = include_str!("../../../tests/scripts/quest.txt");

    struct Rig {
        prog: Program,
        reg: Registry,
        host: TestHost,
        vars: VarStore,
        timers: TimerWheel,
    }

    impl Rig {
        fn new(text: &str) -> Rig {
            let s = parse(text).unwrap();
            let mut reg = Registry::new();
            register_batch1(&mut reg);
            Rig {
                prog: Program::compile(&s),
                reg,
                host: TestHost::default(),
                vars: VarStore::new(),
                timers: TimerWheel::new(),
            }
        }

        fn run(&mut self, label: &str, tick: u64) -> openm2_script::vm::RunOutcome {
            let mut builtin = BTreeMap::new();
            builtin.insert("USERNAME".to_string(), "alice".to_string());
            builtin.insert("MAPNAME".to_string(), "0".to_string());
            let mut ctx = ExecCtx {
                vars: &mut self.vars,
                builtin,
                timers: &mut self.timers,
                tick,
                npc: "场景NPC".into(),
            };
            run(&self.prog, &self.reg, &mut self.host, &mut ctx, label, 2000).unwrap()
        }
    }

    /// F13.14 验收（等价场景）：酒馆买酒成功/失败 SAY 逐字上屏，选项可点。
    #[test]
    fn tavern_scenario_display_matches_script() {
        let mut r = Rig::new(TAVERN);
        let mut ui = NpcUiState::default();
        // main：欢迎 + @buy/@gossip 选项
        let out = r.run("main", 0);
        ui.on_server_say("tavern", out.say.clone());
        assert_eq!(ui.lines, out.say);
        assert_eq!(
            ui.options
                .iter()
                .map(|o| o.label.as_str())
                .collect::<Vec<_>>(),
            vec!["buy", "gossip"]
        );
        // 买酒成功：金币 100 → 烧酒 1
        r.host.items.insert("金币".into(), 100);
        let out = r.run("buy", 1);
        ui.on_server_say("tavern", out.say.clone());
        assert_eq!(ui.lines, vec!["好酒一坛，请慢用。"]);
        assert_eq!(r.host.items.get("烧酒"), Some(&1));
        // 再买失败：金币不足 SAY 逐字上屏
        let out = r.run("buy", 2);
        ui.on_server_say("tavern", out.say.clone());
        assert_eq!(ui.lines, vec!["金币不足，一坛烧酒 100 金币。"]);
        assert!(ui.options.is_empty()); // 失败行无选项
    }

    /// F13.14 验收（等价场景）：个人商店开店/购买 SAY 与选项上屏。
    #[test]
    fn personal_shop_scenario_display_matches_script() {
        let mut r = Rig::new(SHOP);
        let mut ui = NpcUiState::default();
        let out = r.run("main", 0);
        ui.on_server_say("shop", out.say.clone());
        assert_eq!(
            ui.options
                .iter()
                .map(|o| o.label.as_str())
                .collect::<Vec<_>>(),
            vec!["open", "buy", "status"]
        );
        // 无货开店失败
        let out = r.run("open", 1);
        ui.on_server_say("shop", out.say.clone());
        assert_eq!(ui.lines, vec!["背包里没有金创药可卖。"]);
        // 有货开店成功
        r.host.items.insert("金创药".into(), 1);
        let out = r.run("open", 2);
        ui.on_server_say("shop", out.say.clone());
        assert_eq!(ui.lines, vec!["挂单成功：金创药 ×1，单价 500 金币。"]);
        // 买家购买成功
        r.host.items.insert("金币".into(), 500);
        let out = r.run("buy", 3);
        ui.on_server_say("shop", out.say.clone());
        assert_eq!(ui.lines, vec!["购买成功，欢迎再来。"]);
        assert!(r.host.msgs.iter().any(|(_, m)| m == "交易完成。"));
        assert_eq!(r.host.items.get("金创药"), Some(&1));
    }

    /// F13.14 验收（等价场景）：任务等级门槛/接取 SAY 上屏（GOQUEST 传送由服务端驱动）。
    #[test]
    fn quest_scenario_display_matches_script() {
        let mut r = Rig::new(QUEST);
        let mut ui = NpcUiState::default();
        r.host.level = 10;
        let out = r.run("main", 0);
        ui.on_server_say("quest", out.say.clone());
        assert_eq!(ui.lines, vec!["需要等级 20 才能接取任务。"]);
        assert!(r.host.moves.is_empty());
        // 25 级接取：GOQUEST 传送 + 任务开始消息
        r.host.level = 25;
        r.host.lists.insert(
            "quest_mobs.txt".into(),
            vec!["任务小怪".into(), "任务精英".into()],
        );
        let out = r.run("main", 1);
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert_eq!(r.host.moves, vec![("q001".into(), 50, 60)]);
        assert!(r.host.msgs.iter().any(|(_, m)| m.contains("任务开始")));
        // 每日一次：重复接取提示
        let out = r.run("main", 2);
        ui.on_server_say("quest", out.say.clone());
        assert_eq!(ui.lines, vec!["今日任务已完成，明日再来。"]);
    }
}
