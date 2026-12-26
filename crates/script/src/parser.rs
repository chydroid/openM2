//! Mir DSL 解析器（F9.2，P4-T02）。
//! 语法依据 docs/script/commands.md §2（证据：M2Server 解析指令区 0x6a5ac4–0x6a5c08）：
//! - `[@标签]` 段入口（@main/@HOME）；`[goods]` 商品段；
//! - `#IF` 条件段（`#OR` 分组为「或」，组间为「与」）→ `#ACT` 动作段 → `#SAY` 对话段；
//!   条件不满足走 `#ELSEACT`/`#ELSESAY`；`#RAND n` 随机分支；
//! - `;` 开头为注释；命令行 = 命令名 + 空白分隔参数。
//!
//! 净室：按规格自研实现，不翻译反编译代码。

use crate::error::ScriptError;

/// 一条命令（条件或动作）。name 统一大写。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cmd {
    pub name: String,
    pub args: Vec<String>,
    pub line: usize,
}

/// 一个执行流：条件（AND of OR-groups）→ 动作/对话，失败走 else 分支。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flow {
    /// 外层 AND，内层 OR（无 #OR 时每组一条）。
    pub conditions: Vec<Vec<Cmd>>,
    pub actions: Vec<Cmd>,
    pub say: Vec<String>,
    pub else_actions: Vec<Cmd>,
    pub else_say: Vec<String>,
    /// `#RAND n`：n 选 1 随机分支（None=非随机流）。
    pub rand: Option<u32>,
}

/// `[@标签]` 段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub label: String,
    pub flows: Vec<Flow>,
    /// `[goods]` 商品行（物品名 价格 数量）。
    pub goods: Vec<Cmd>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
    pub sections: Vec<Section>,
}

impl Script {
    pub fn section(&self, label: &str) -> Option<&Section> {
        self.sections
            .iter()
            .find(|s| s.label.eq_ignore_ascii_case(label))
    }
}

#[derive(PartialEq)]
enum Mode {
    None,
    Cond,
    Act,
    Say,
    ElseAct,
    ElseSay,
    Goods,
}

/// 解析脚本文本。行号从 1 起。
pub fn parse(text: &str) -> Result<Script, ScriptError> {
    let mut script = Script::default();
    let mut mode = Mode::None;
    let err = |line: usize, why: &str| ScriptError::Parse {
        line,
        why: why.to_string(),
    };

    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let t = raw.trim();
        if t.is_empty() || t.starts_with(';') {
            continue;
        }
        // 段入口 [@label]
        if let Some(inner) = t.strip_prefix("[@") {
            let label = inner
                .strip_suffix(']')
                .ok_or_else(|| err(line_no, "[@标签] 缺少右括号"))?;
            if label.is_empty() {
                return Err(err(line_no, "标签名为空"));
            }
            if script.section(label).is_some() {
                return Err(err(line_no, &format!("标签重复: {label}")));
            }
            script.sections.push(Section {
                label: label.to_string(),
                flows: Vec::new(),
                goods: Vec::new(),
            });
            mode = Mode::None;
            continue;
        }
        if t.eq_ignore_ascii_case("[goods]") {
            if script.sections.is_empty() {
                return Err(err(line_no, "[goods] 必须位于某个 [@标签] 段内"));
            }
            mode = Mode::Goods;
            continue;
        }
        // 指令
        if t.starts_with('#') {
            let upper = t.to_ascii_uppercase();
            let (head, rest) = upper
                .split_once(char::is_whitespace)
                .unwrap_or((upper.as_str(), ""));
            if script.sections.is_empty() {
                return Err(err(line_no, "指令必须位于某个 [@标签] 段内"));
            }
            let sec = script.sections.last_mut().unwrap();
            match head {
                "#IF" => {
                    sec.flows.push(Flow::default());
                    mode = Mode::Cond;
                }
                "#OR" => {
                    if mode != Mode::Cond || sec.flows.is_empty() {
                        return Err(err(line_no, "#OR 必须位于 #IF 条件段内"));
                    }
                    sec.flows.last_mut().unwrap().conditions.push(Vec::new());
                }
                "#ACT" => {
                    ensure_flow(sec);
                    mode = Mode::Act;
                }
                "#ELSEACT" => {
                    ensure_flow(sec);
                    mode = Mode::ElseAct;
                }
                "#SAY" => {
                    ensure_flow(sec);
                    mode = Mode::Say;
                }
                "#ELSESAY" => {
                    ensure_flow(sec);
                    mode = Mode::ElseSay;
                }
                "#RAND" => {
                    let n: u32 = rest
                        .trim()
                        .parse()
                        .map_err(|_| err(line_no, "#RAND 需要正整数参数"))?;
                    if n == 0 {
                        return Err(err(line_no, "#RAND 参数必须 > 0"));
                    }
                    sec.flows.push(Flow {
                        rand: Some(n),
                        ..Flow::default()
                    });
                    mode = Mode::Act;
                }
                _ => return Err(err(line_no, &format!("未知指令: {head}"))),
            }
            continue;
        }
        // 普通行
        if script.sections.is_empty() {
            return Err(err(line_no, "内容必须位于某个 [@标签] 段内"));
        }
        let sec = script.sections.last_mut().unwrap();
        match mode {
            Mode::Say => sec.flows.last_mut().unwrap().say.push(t.to_string()),
            Mode::ElseSay => sec.flows.last_mut().unwrap().else_say.push(t.to_string()),
            Mode::Goods => {
                let cmd = parse_cmd(t, line_no)?;
                sec.goods.push(cmd);
            }
            Mode::Cond | Mode::Act | Mode::ElseAct => {
                let cmd = parse_cmd(t, line_no)?;
                let flow = sec.flows.last_mut().unwrap();
                match mode {
                    Mode::Cond => {
                        if flow.conditions.is_empty() {
                            flow.conditions.push(Vec::new());
                        }
                        flow.conditions.last_mut().unwrap().push(cmd);
                    }
                    Mode::Act => flow.actions.push(cmd),
                    _ => flow.else_actions.push(cmd),
                }
            }
            Mode::None => {
                return Err(err(line_no, "命令行必须位于 #IF/#ACT/#SAY 等段内"));
            }
        }
    }
    Ok(script)
}

/// #ACT/#SAY 等可无 #IF 直接出现（无条件流）。
fn ensure_flow(sec: &mut Section) {
    if sec.flows.is_empty() {
        sec.flows.push(Flow::default());
    }
}

fn parse_cmd(t: &str, line_no: usize) -> Result<Cmd, ScriptError> {
    let mut it = t.split_whitespace();
    let name = it
        .next()
        .ok_or_else(|| ScriptError::Parse {
            line: line_no,
            why: "空命令".to_string(),
        })?
        .to_ascii_uppercase();
    Ok(Cmd {
        name,
        args: it.map(str::to_string).collect(),
        line: line_no,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
; 测试脚本（净室自建）
[@main]
#IF
CHECKLEVEL 10
#ACT
GIVE 金币 100
#SAY
你好 <$USERNAME>，等级达标。
#ELSESAY
等级不足。

[@buy]
#IF
CHECKGOLD 500
#OR
CHECKITEM 金创药 1
#ACT
TAKE 金币 500
GIVE 屠龙 1
#ELSEACT
SENDMSG 5 金币不足
#SAY
交易完成
[goods]
屠龙 5000 1
";

    #[test]
    fn parses_sections_and_flows() {
        let s = parse(SAMPLE).unwrap();
        assert_eq!(s.sections.len(), 2);
        let main = s.section("main").unwrap();
        assert_eq!(main.flows.len(), 1);
        let f = &main.flows[0];
        assert_eq!(f.conditions.len(), 1);
        assert_eq!(f.conditions[0][0].name, "CHECKLEVEL");
        assert_eq!(f.conditions[0][0].args, vec!["10"]);
        assert_eq!(f.actions[0].name, "GIVE");
        assert_eq!(f.say.len(), 1);
        assert_eq!(f.else_say, vec!["等级不足。"]);
    }

    #[test]
    fn or_groups_are_and_of_ors() {
        let s = parse(SAMPLE).unwrap();
        let buy = s.section("buy").unwrap();
        let f = &buy.flows[0];
        assert_eq!(f.conditions.len(), 2); // CHECKGOLD AND (CHECKITEM)
        assert_eq!(f.conditions[1][0].name, "CHECKITEM");
        assert_eq!(f.else_actions[0].name, "SENDMSG");
        assert_eq!(buy.goods.len(), 1);
        assert_eq!(buy.goods[0].name, "屠龙");
    }

    #[test]
    fn case_insensitive_labels_and_commands() {
        let s = parse("[@Main]\n#if\nchecklevel 5\n#act\ngive 金币 1\n").unwrap();
        assert!(s.section("MAIN").is_some());
        assert_eq!(s.sections[0].flows[0].actions[0].name, "GIVE");
    }

    #[test]
    fn unconditional_act_flow() {
        let s = parse("[@main]\n#ACT\nGOTO @next\n").unwrap();
        let f = &s.sections[0].flows[0];
        assert!(f.conditions.is_empty());
        assert_eq!(f.actions[0].name, "GOTO");
    }

    #[test]
    fn rand_flow() {
        let s = parse("[@main]\n#RAND 3\n#ACT\nGIVE 金币 1\n").unwrap();
        assert_eq!(s.sections[0].flows[0].rand, Some(3));
    }

    #[test]
    fn errors_are_reported_with_line() {
        assert!(matches!(
            parse("[@main]\n#FOO\n"),
            Err(ScriptError::Parse { line: 2, .. })
        ));
        assert!(matches!(
            parse("#IF\n"),
            Err(ScriptError::Parse { line: 1, .. })
        ));
        assert!(matches!(
            parse("[@main]\n[@main]\n"),
            Err(ScriptError::Parse { line: 2, .. })
        ));
        assert!(matches!(
            parse("[@main]\n#RAND 0\n"),
            Err(ScriptError::Parse { line: 2, .. })
        ));
        assert!(matches!(
            parse("[@main]\n#OR\n"),
            Err(ScriptError::Parse { line: 2, .. })
        ));
        assert!(matches!(
            parse("[@main]\nCHECKLEVEL 1\n"),
            Err(ScriptError::Parse { line: 2, .. })
        ));
    }

    #[test]
    fn comments_and_blank_lines_skipped() {
        let s = parse("; c\n\n[@main]\n; c2\n#SAY\nhi\n").unwrap();
        assert_eq!(s.sections[0].flows[0].say, vec!["hi"]);
    }
}
