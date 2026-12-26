//! 字节码 VM + 命令注册表（F9.4，P4-T03）。
//! 将 parser::Script 编译为指令流（Test/Act/Say/Jump/RandPick/End），
//! 由注册表中的条件/动作处理器执行；宿主状态经 ScriptHost trait 注入（m2 提供）。
//! 净室：按 docs/script/commands.md 规格自研，不翻译反编译代码。

use std::collections::BTreeMap;

use crate::error::ScriptError;
use crate::parser::{Cmd, Flow, Script};
use crate::timer::TimerWheel;
use crate::vars::{parse_var, Series, VarStore};

/// 宿主接口：玩家/世界状态查询与副作用。m2 在 P4 后续接线真实实现。
pub trait ScriptHost {
    /// 数值属性查询（level/gold/pkpoint/hp/mp/exp/dc/mc/sc/creditpoint/…）。
    fn query(&self, key: &str) -> i64;
    /// 字符串属性查询（job/gender/mapname/username/guildname/…）。
    fn query_str(&self, key: &str) -> String;
    fn item_count(&self, name: &str) -> u32;
    fn bag_free(&self) -> u32;
    fn give_item(&mut self, name: &str, count: u32) -> bool;
    fn take_item(&mut self, name: &str, count: u32) -> bool;
    fn add_gold(&mut self, n: i64);
    fn map_move(&mut self, map: &str, x: u32, y: u32) -> bool;
    fn send_msg(&mut self, channel: u8, text: &str);
    fn set_attr(&mut self, key: &str, v: i64);
    /// 返回 [0, n) 的随机数（宿主可注入确定性 RNG 以便测试）。
    fn rand(&mut self, n: u32) -> u32;
    fn list_contains(&self, file: &str, entry: &str) -> bool;
    fn list_add(&mut self, file: &str, entry: &str);
    fn list_del(&mut self, file: &str, entry: &str);
    fn list_clear(&mut self, file: &str);
    fn list_count(&self, file: &str) -> u32;
    /// 取名单文件第 idx 行（越界返回空串；GETRANDOMLINETEXT 用）。
    fn list_get(&self, _file: &str, _idx: u32) -> String {
        String::new()
    }
    /// 长尾命令的通用副作用钩子（默认无操作）。
    fn effect(&mut self, _name: &str, _args: &[String]) {}
}

/// 动作执行后的控制流。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    Continue,
    Break,
    Close,
    Goto(String),
}

/// 执行上下文：变量存储 + 作用域信息 + 定时器 + 当前 tick。
pub struct ExecCtx<'a> {
    pub vars: &'a mut VarStore,
    pub builtin: BTreeMap<String, String>,
    pub timers: &'a mut TimerWheel,
    pub tick: u64,
    /// 当前 NPC 名（用于 P/S/N 变量隔离）。
    pub npc: String,
}

impl ExecCtx<'_> {
    pub fn username(&self) -> String {
        self.builtin.get("USERNAME").cloned().unwrap_or_default()
    }
    pub fn mapname(&self) -> String {
        self.builtin.get("MAPNAME").cloned().unwrap_or_default()
    }
    /// 按变量系列计算隔离 scope。
    pub fn scope_for(&self, name: &str) -> Result<String, ScriptError> {
        let (series, _) = parse_var(name)?;
        Ok(match series {
            Series::P | Series::S => format!("npc:{}:{}", self.npc, self.username()),
            Series::D => format!("day:{}", self.username()),
            Series::M => format!("map:{}", self.mapname()),
            Series::N => format!("npc:{}", self.npc),
            Series::A | Series::G => String::new(),
        })
    }
    pub fn expand(&self, text: &str) -> String {
        // 全局 scope 用于内建展开；带 scope 的变量引用由命令处理器自行展开。
        self.vars.expand(text, "", &self.builtin)
    }
}

pub type CondFn = std::sync::Arc<
    dyn Fn(&mut dyn ScriptHost, &mut ExecCtx, &[String]) -> Result<bool, ScriptError> + Send + Sync,
>;
pub type ActFn = std::sync::Arc<
    dyn Fn(&mut dyn ScriptHost, &mut ExecCtx, &[String]) -> Result<Control, ScriptError>
        + Send
        + Sync,
>;

/// 命令注册表。
#[derive(Default)]
pub struct Registry {
    pub conds: BTreeMap<String, CondFn>,
    pub acts: BTreeMap<String, ActFn>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cond(
        &mut self,
        name: &str,
        f: impl Fn(&mut dyn ScriptHost, &mut ExecCtx, &[String]) -> Result<bool, ScriptError>
            + Send
            + Sync
            + 'static,
    ) {
        self.conds
            .insert(name.to_ascii_uppercase(), std::sync::Arc::new(f));
    }
    pub fn act(
        &mut self,
        name: &str,
        f: impl Fn(&mut dyn ScriptHost, &mut ExecCtx, &[String]) -> Result<Control, ScriptError>
            + Send
            + Sync
            + 'static,
    ) {
        self.acts
            .insert(name.to_ascii_uppercase(), std::sync::Arc::new(f));
    }
    pub fn len(&self) -> usize {
        self.conds.len() + self.acts.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// ---- 字节码 ----

#[derive(Debug, Clone)]
enum Instr {
    /// 评估一个条件组（组内 AND）；成功跳 success（跳过其余 OR 组），失败跳 fail（下一 OR 组或 else）。
    Test {
        group: Vec<usize>,
        fail: usize,
        success: usize,
    },
    Act(usize),
    Say(usize),
    ElseAct(usize),
    ElseSay(usize),
    Jump(usize),
    /// #RAND n：在 targets 中随机选一个流起点。
    RandPick {
        n: u32,
        targets: Vec<usize>,
    },
    End,
}

#[derive(Debug, Clone)]
struct ProgSection {
    label: String,
    code: Vec<Instr>,
    pool: Vec<Cmd>,
    says: Vec<String>,
    else_says: Vec<String>,
}

/// 编译后的程序。
#[derive(Debug, Clone)]
pub struct Program {
    sections: Vec<ProgSection>,
}

impl Program {
    pub fn compile(script: &Script) -> Program {
        let mut sections = Vec::new();
        for sec in &script.sections {
            let mut code = Vec::new();
            let mut pool = Vec::new();
            let mut says = Vec::new();
            let mut else_says = Vec::new();
            let mut i = 0;
            while i < sec.flows.len() {
                // 收集连续 #RAND 流为一组
                if let Some(n) = sec.flows[i].rand {
                    let mut targets = Vec::new();
                    let pick_at = code.len();
                    code.push(Instr::RandPick {
                        n,
                        targets: Vec::new(),
                    });
                    let mut j = i;
                    let mut exits = Vec::new();
                    while j < sec.flows.len() && sec.flows[j].rand == Some(n) {
                        targets.push(code.len());
                        emit_flow(
                            &sec.flows[j],
                            &mut code,
                            &mut pool,
                            &mut says,
                            &mut else_says,
                        );
                        // 分支（含 else 路径）结束后必须跳出随机组，不得串入下一分支
                        exits.push(code.len());
                        code.push(Instr::Jump(0));
                        j += 1;
                    }
                    let end_at = code.len();
                    code.push(Instr::End);
                    for e in exits {
                        if let Instr::Jump(t) = &mut code[e] {
                            *t = end_at;
                        }
                    }
                    if let Instr::RandPick { targets: t, .. } = &mut code[pick_at] {
                        *t = targets;
                    }
                    i = j;
                } else {
                    emit_flow(
                        &sec.flows[i],
                        &mut code,
                        &mut pool,
                        &mut says,
                        &mut else_says,
                    );
                    i += 1;
                }
            }
            code.push(Instr::End);
            sections.push(ProgSection {
                label: sec.label.clone(),
                code,
                pool,
                says,
                else_says,
            });
        }
        Program { sections }
    }

    pub fn section_labels(&self) -> Vec<&str> {
        self.sections.iter().map(|s| s.label.as_str()).collect()
    }
}

fn emit_flow(
    flow: &Flow,
    code: &mut Vec<Instr>,
    pool: &mut Vec<Cmd>,
    says: &mut Vec<String>,
    else_says: &mut Vec<String>,
) {
    let mut tests = Vec::new();
    for group in &flow.conditions {
        let idxs: Vec<usize> = group
            .iter()
            .map(|c| {
                pool.push(c.clone());
                pool.len() - 1
            })
            .collect();
        tests.push(code.len());
        code.push(Instr::Test {
            group: idxs,
            fail: 0,
            success: 0,
        });
    }
    let action_start = code.len();
    for c in &flow.actions {
        pool.push(c.clone());
        code.push(Instr::Act(pool.len() - 1));
    }
    for s in &flow.say {
        says.push(s.clone());
        code.push(Instr::Say(says.len() - 1));
    }
    let skip_else = code.len();
    code.push(Instr::Jump(0)); // 占位，跳过 else 块
    let else_start = code.len();
    for c in &flow.else_actions {
        pool.push(c.clone());
        code.push(Instr::ElseAct(pool.len() - 1));
    }
    for s in &flow.else_say {
        else_says.push(s.clone());
        code.push(Instr::ElseSay(else_says.len() - 1));
    }
    let end = code.len();
    // 组内 AND、#OR 组间 OR：第 i 组失败跳第 i+1 组，末组失败跳 else；任一组成功跳动作起点。
    for (i, t) in tests.iter().enumerate() {
        let fail = if i + 1 < tests.len() {
            tests[i + 1]
        } else {
            else_start
        };
        if let Instr::Test {
            fail: f, success, ..
        } = &mut code[*t]
        {
            *f = fail;
            *success = action_start;
        }
    }
    if let Instr::Jump(target) = &mut code[skip_else] {
        *target = end;
    }
}

/// 执行结果。
#[derive(Debug, Default)]
pub struct RunOutcome {
    pub say: Vec<String>,
    pub closed: bool,
    pub steps: usize,
    pub errors: Vec<String>,
}

/// 执行入口：从 label 段开始，GOTO 可跨段；fuel 防死循环。
pub fn run(
    prog: &Program,
    reg: &Registry,
    host: &mut dyn ScriptHost,
    ctx: &mut ExecCtx,
    label: &str,
    fuel: usize,
) -> Result<RunOutcome, ScriptError> {
    let mut out = RunOutcome::default();
    let mut cur = prog
        .sections
        .iter()
        .position(|s| s.label.eq_ignore_ascii_case(label))
        .ok_or_else(|| ScriptError::Parse {
            line: 0,
            why: format!("未知标签: {label}"),
        })?;
    let mut pc = 0usize;
    while out.steps < fuel {
        let sec = &prog.sections[cur];
        let instr = match sec.code.get(pc) {
            Some(i) => i.clone(),
            None => break,
        };
        out.steps += 1;
        match instr {
            Instr::End => break,
            Instr::Jump(t) => pc = t,
            Instr::Test {
                group,
                fail,
                success,
            } => {
                // 组内 AND：全部条件通过才算命中；未知条件记错并视为失败。
                let mut ok = true;
                for idx in group {
                    let cmd = &sec.pool[idx];
                    match reg.conds.get(&cmd.name) {
                        Some(f) => {
                            if !f(host, ctx, &cmd.args)? {
                                ok = false;
                                break;
                            }
                        }
                        None => {
                            out.errors
                                .push(format!("第 {} 行未知条件命令: {}", cmd.line, cmd.name));
                            ok = false;
                            break;
                        }
                    }
                }
                pc = if ok { success } else { fail };
            }
            Instr::Act(idx) | Instr::ElseAct(idx) => {
                let cmd = &sec.pool[idx];
                match reg.acts.get(&cmd.name) {
                    Some(f) => match f(host, ctx, &cmd.args)? {
                        Control::Continue => pc += 1,
                        Control::Break => break,
                        Control::Close => {
                            out.closed = true;
                            break;
                        }
                        Control::Goto(target) => {
                            match prog
                                .sections
                                .iter()
                                .position(|s| s.label.eq_ignore_ascii_case(&target))
                            {
                                Some(n) => {
                                    cur = n;
                                    pc = 0;
                                }
                                None => {
                                    out.errors.push(format!(
                                        "第 {} 行 GOTO 未知标签: {}",
                                        cmd.line, target
                                    ));
                                    pc += 1;
                                }
                            }
                        }
                    },
                    None => {
                        out.errors
                            .push(format!("第 {} 行未知动作命令: {}", cmd.line, cmd.name));
                        pc += 1;
                    }
                }
            }
            Instr::Say(idx) => {
                out.say.push(ctx.expand(&sec.says[idx]));
                pc += 1;
            }
            Instr::ElseSay(idx) => {
                out.say.push(ctx.expand(&sec.else_says[idx]));
                pc += 1;
            }
            Instr::RandPick { n, targets } => {
                if targets.is_empty() {
                    pc += 1;
                } else {
                    let pick = host.rand(n) as usize % targets.len();
                    pc = targets[pick];
                }
            }
        }
    }
    if out.steps >= fuel {
        out.errors.push("执行步数超限（疑似死循环）".to_string());
    }
    Ok(out)
}

#[cfg(any(test, feature = "test-support"))]
pub mod tests_support {
    use super::*;

    /// 测试宿主：内存玩家状态。
    pub struct TestHost {
        pub level: i64,
        pub gold: i64,
        pub job: String,
        pub items: BTreeMap<String, u32>,
        pub msgs: Vec<(u8, String)>,
        pub moves: Vec<(String, u32, u32)>,
        pub lists: BTreeMap<String, Vec<String>>,
        pub rng_state: u32,
        pub effects: Vec<(String, Vec<String>)>,
        /// 任意属性键（mapquest:地图名 等）。
        pub attrs: BTreeMap<String, i64>,
    }
    impl Default for TestHost {
        fn default() -> Self {
            Self {
                level: 1,
                gold: 0,
                job: "warrior".into(),
                items: BTreeMap::new(),
                msgs: Vec::new(),
                moves: Vec::new(),
                lists: BTreeMap::new(),
                rng_state: 0,
                effects: Vec::new(),
                attrs: BTreeMap::new(),
            }
        }
    }
    impl ScriptHost for TestHost {
        fn query(&self, key: &str) -> i64 {
            match key {
                "level" => self.level,
                "gold" => self.gold,
                _ => self.attrs.get(key).copied().unwrap_or(0),
            }
        }
        fn query_str(&self, key: &str) -> String {
            match key {
                "job" => self.job.clone(),
                "username" => "alice".into(),
                "mapname" => "0".into(),
                _ => String::new(),
            }
        }
        fn item_count(&self, name: &str) -> u32 {
            self.items.get(name).copied().unwrap_or(0)
        }
        fn bag_free(&self) -> u32 {
            40
        }
        fn give_item(&mut self, name: &str, count: u32) -> bool {
            *self.items.entry(name.to_string()).or_insert(0) += count;
            true
        }
        fn take_item(&mut self, name: &str, count: u32) -> bool {
            let e = self.items.entry(name.to_string()).or_insert(0);
            if *e >= count {
                *e -= count;
                true
            } else {
                false
            }
        }
        fn add_gold(&mut self, n: i64) {
            self.gold += n;
        }
        fn map_move(&mut self, map: &str, x: u32, y: u32) -> bool {
            self.moves.push((map.to_string(), x, y));
            true
        }
        fn send_msg(&mut self, channel: u8, text: &str) {
            self.msgs.push((channel, text.to_string()));
        }
        fn set_attr(&mut self, key: &str, v: i64) {
            match key {
                "level" => self.level = v,
                "gold" => self.gold = v,
                _ => {
                    self.attrs.insert(key.to_string(), v);
                }
            }
        }
        fn rand(&mut self, n: u32) -> u32 {
            // 简单 LCG，确定性
            self.rng_state = self.rng_state.wrapping_mul(1103515245).wrapping_add(12345);
            (self.rng_state >> 16) % n.max(1)
        }
        fn list_contains(&self, file: &str, entry: &str) -> bool {
            self.lists
                .get(file)
                .map(|v| v.iter().any(|e| e == entry))
                .unwrap_or(false)
        }
        fn list_add(&mut self, file: &str, entry: &str) {
            self.lists
                .entry(file.to_string())
                .or_default()
                .push(entry.to_string());
        }
        fn list_del(&mut self, file: &str, entry: &str) {
            if let Some(v) = self.lists.get_mut(file) {
                v.retain(|e| e != entry);
            }
        }
        fn list_clear(&mut self, file: &str) {
            self.lists.remove(file);
        }
        fn list_count(&self, file: &str) -> u32 {
            self.lists.get(file).map(|v| v.len() as u32).unwrap_or(0)
        }
        fn list_get(&self, file: &str, idx: u32) -> String {
            self.lists
                .get(file)
                .and_then(|v| v.get(idx as usize))
                .cloned()
                .unwrap_or_default()
        }
        fn effect(&mut self, name: &str, args: &[String]) {
            self.effects.push((name.to_string(), args.to_vec()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::TestHost;
    use super::*;
    use crate::commands::register_batch1;
    use crate::parser::parse;

    fn ctx<'a>(vars: &'a mut VarStore, timers: &'a mut TimerWheel) -> ExecCtx<'a> {
        let mut builtin = BTreeMap::new();
        builtin.insert("USERNAME".to_string(), "alice".to_string());
        builtin.insert("MAPNAME".to_string(), "0".to_string());
        ExecCtx {
            vars,
            builtin,
            timers,
            tick: 0,
            npc: "测试NPC".into(),
        }
    }

    #[test]
    fn cond_act_say_flow() {
        let s = parse("[@main]\n#IF\nCHECKLEVEL 10\n#ACT\nGIVE 金币 100\n#SAY\n你好 <$USERNAME>\n#ELSESAY\n等级不足\n").unwrap();
        let prog = Program::compile(&s);
        let mut reg = Registry::new();
        register_batch1(&mut reg);
        let mut host = TestHost {
            level: 10,
            ..Default::default()
        };
        let mut vars = VarStore::new();
        let mut timers = TimerWheel::new();
        let mut c = ctx(&mut vars, &mut timers);
        let out = run(&prog, &reg, &mut host, &mut c, "main", 1000).unwrap();
        assert_eq!(out.say, vec!["你好 alice"]);
        assert_eq!(host.items.get("金币"), Some(&100));
        assert!(out.errors.is_empty());
    }

    #[test]
    fn else_branch_on_fail() {
        let s = parse(
            "[@main]\n#IF\nCHECKLEVEL 10\n#ACT\nGIVE 金币 100\n#SAY\nok\n#ELSESAY\n等级不足\n",
        )
        .unwrap();
        let prog = Program::compile(&s);
        let mut reg = Registry::new();
        register_batch1(&mut reg);
        let mut host = TestHost {
            level: 1,
            ..Default::default()
        };
        let mut vars = VarStore::new();
        let mut timers = TimerWheel::new();
        let mut c = ctx(&mut vars, &mut timers);
        let out = run(&prog, &reg, &mut host, &mut c, "main", 1000).unwrap();
        assert_eq!(out.say, vec!["等级不足"]);
        assert!(host.items.is_empty());
    }

    #[test]
    fn goto_and_break() {
        let s = parse("[@main]\n#ACT\nGOTO @next\n#SAY\n不应出现\n[@next]\n#ACT\nSENDMSG 5 到了\nBREAK\n#SAY\n也不应出现\n").unwrap();
        let prog = Program::compile(&s);
        let mut reg = Registry::new();
        register_batch1(&mut reg);
        let mut host = TestHost::default();
        let mut vars = VarStore::new();
        let mut timers = TimerWheel::new();
        let mut c = ctx(&mut vars, &mut timers);
        let out = run(&prog, &reg, &mut host, &mut c, "main", 1000).unwrap();
        assert!(out.say.is_empty());
        assert_eq!(host.msgs, vec![(5, "到了".to_string())]);
    }

    #[test]
    fn fuel_limits_infinite_loop() {
        let s = parse("[@main]\n#ACT\nGOTO @main\n").unwrap();
        let prog = Program::compile(&s);
        let mut reg = Registry::new();
        register_batch1(&mut reg);
        let mut host = TestHost::default();
        let mut vars = VarStore::new();
        let mut timers = TimerWheel::new();
        let mut c = ctx(&mut vars, &mut timers);
        let out = run(&prog, &reg, &mut host, &mut c, "main", 50).unwrap();
        assert!(out.errors.iter().any(|e| e.contains("死循环")));
    }

    #[test]
    fn unknown_command_recorded_not_panic() {
        let s = parse("[@main]\n#IF\nNOSUCHCOND 1\n#ELSEACT\nGOTO @next\n[@next]\n#ACT\nNOSUCHACT 1\n#SAY\nhi\n").unwrap();
        let prog = Program::compile(&s);
        let mut reg = Registry::new();
        register_batch1(&mut reg);
        let mut host = TestHost::default();
        let mut vars = VarStore::new();
        let mut timers = TimerWheel::new();
        let mut c = ctx(&mut vars, &mut timers);
        let out = run(&prog, &reg, &mut host, &mut c, "main", 1000).unwrap();
        assert_eq!(out.errors.len(), 2);
    }

    #[test]
    fn or_group_semantics() {
        // #OR 组间 OR：第一组失败、第二组命中 → 执行动作
        let s =
            parse("[@main]\n#IF\nCHECKLEVEL 99\n#OR\nCHECKGOLD 5\n#ACT\nSENDMSG 1 命中\n").unwrap();
        let prog = Program::compile(&s);
        let mut reg = Registry::new();
        register_batch1(&mut reg);
        let mut host = TestHost {
            level: 1,
            gold: 5,
            ..Default::default()
        };
        let mut vars = VarStore::new();
        let mut timers = TimerWheel::new();
        let mut c = ctx(&mut vars, &mut timers);
        let out = run(&prog, &reg, &mut host, &mut c, "main", 1000).unwrap();
        assert_eq!(host.msgs.len(), 1);
        assert!(out.errors.is_empty());
    }
}
