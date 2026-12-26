//! Rhai 宿主（F9.11/F9.12，P4-T07）。
//!
//! 设计：Rhai 脚本不直接持有 `ScriptHost`（&mut 借用无法跨闭包），而是把
//! 副作用记录为 [`Effect`] 日志，由 m2 在脚本结束后统一应用到真实宿主；
//! 查询走共享属性快照。资源限额（操作数/调用深度/容器尺寸）由 Engine 强制，
//! 死循环/深递归必然被杀（验收：限额测试）。
//!
//! 扩展命令 SDK：[`RhaiHost::register_command`] 注册 `name(["arg", ...])`
//! 形式的自定义命令，handler 拿到 `&mut HostState` 与字符串参数。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use rhai::{Dynamic, Engine, EvalAltResult, Scope};

/// 资源限额（超限即终止脚本）。
#[derive(Debug, Clone)]
pub struct RhaiLimits {
    pub max_operations: u64,
    pub max_call_levels: usize,
    pub max_string_size: usize,
    pub max_array_size: usize,
    pub max_map_size: usize,
}

impl Default for RhaiLimits {
    fn default() -> Self {
        Self {
            max_operations: 100_000,
            max_call_levels: 32,
            max_string_size: 64 * 1024,
            max_array_size: 1024,
            max_map_size: 256,
        }
    }
}

/// 脚本副作用（m2 应用到 ScriptHost）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    GiveItem {
        name: String,
        count: u32,
    },
    TakeItem {
        name: String,
        count: u32,
    },
    AddGold(i64),
    MapMove {
        map: String,
        x: u32,
        y: u32,
    },
    SendMsg {
        channel: u8,
        text: String,
    },
    SetAttr {
        key: String,
        value: i64,
    },
    ListAdd {
        file: String,
        entry: String,
    },
    ListDel {
        file: String,
        entry: String,
    },
    ListClear {
        file: String,
    },
    /// 扩展命令的自定义副作用。
    Custom {
        name: String,
        args: Vec<String>,
        result: String,
    },
}

/// 宿主共享状态：属性快照 + 副作用日志 + 确定性 RNG + 内存列表。
#[derive(Debug, Default)]
pub struct HostState {
    pub attrs: BTreeMap<String, i64>,
    pub str_attrs: BTreeMap<String, String>,
    pub effects: Vec<Effect>,
    pub lists: BTreeMap<String, Vec<String>>,
    rng: u32,
}

impl HostState {
    pub fn rand(&mut self, n: u32) -> u32 {
        self.rng = self.rng.wrapping_mul(1103515245).wrapping_add(12345);
        (self.rng >> 16) % n.max(1)
    }
}

/// 脚本执行结果。
#[derive(Debug, Clone)]
pub struct RhaiOutcome {
    /// 脚本返回值（字符串化）。
    pub value: String,
    pub effects: Vec<Effect>,
}

/// Rhai 宿主错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RhaiError {
    Compile(String),
    Runtime(String),
    /// 资源限额触发（死循环/深递归/超大容器）。
    LimitExceeded(String),
}

impl std::fmt::Display for RhaiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RhaiError::Compile(s) => write!(f, "编译错误: {s}"),
            RhaiError::Runtime(s) => write!(f, "运行错误: {s}"),
            RhaiError::LimitExceeded(s) => write!(f, "资源限额: {s}"),
        }
    }
}

impl std::error::Error for RhaiError {}

type CmdHandler = Arc<dyn Fn(&mut HostState, &[String]) -> Result<String, String> + Send + Sync>;

/// Rhai 宿主：一次构建，多次 run（每次 run 独立副作用日志）。
pub struct RhaiHost {
    engine: Engine,
    state: Arc<Mutex<HostState>>,
}

impl RhaiHost {
    pub fn new(limits: RhaiLimits) -> Self {
        let mut engine = Engine::new();
        engine.set_max_operations(limits.max_operations);
        engine.set_max_call_levels(limits.max_call_levels);
        engine.set_max_string_size(limits.max_string_size);
        engine.set_max_array_size(limits.max_array_size);
        engine.set_max_map_size(limits.max_map_size);
        // 沙箱：禁模块解析/文件 IO（Rhai 默认无 IO，这里显式不启用任何包）。
        let state = Arc::new(Mutex::new(HostState::default()));
        Self::register_builtins(&mut engine, &state);
        Self { engine, state }
    }

    /// 属性快照（run 前由 m2 从 ScriptHost 填充）。
    pub fn state(&self) -> Arc<Mutex<HostState>> {
        Arc::clone(&self.state)
    }

    fn register_builtins(engine: &mut Engine, state: &Arc<Mutex<HostState>>) {
        macro_rules! st {
            () => {
                Arc::clone(state)
            };
        }
        // 查询
        let s = st!();
        engine.register_fn("query", move |key: &str| -> i64 {
            s.lock().unwrap().attrs.get(key).copied().unwrap_or(0)
        });
        let s = st!();
        engine.register_fn("query_str", move |key: &str| -> String {
            s.lock()
                .unwrap()
                .str_attrs
                .get(key)
                .cloned()
                .unwrap_or_default()
        });
        // 副作用
        let s = st!();
        engine.register_fn("give", move |name: &str, count: i64| -> bool {
            if count <= 0 {
                return false;
            }
            s.lock().unwrap().effects.push(Effect::GiveItem {
                name: name.into(),
                count: count as u32,
            });
            true
        });
        let s = st!();
        engine.register_fn("take", move |name: &str, count: i64| -> bool {
            if count <= 0 {
                return false;
            }
            s.lock().unwrap().effects.push(Effect::TakeItem {
                name: name.into(),
                count: count as u32,
            });
            true
        });
        let s = st!();
        engine.register_fn("addgold", move |n: i64| {
            s.lock().unwrap().effects.push(Effect::AddGold(n));
        });
        let s = st!();
        engine.register_fn("mapmove", move |map: &str, x: i64, y: i64| -> bool {
            if x < 0 || y < 0 {
                return false;
            }
            s.lock().unwrap().effects.push(Effect::MapMove {
                map: map.into(),
                x: x as u32,
                y: y as u32,
            });
            true
        });
        let s = st!();
        engine.register_fn("sendmsg", move |channel: i64, text: &str| {
            s.lock().unwrap().effects.push(Effect::SendMsg {
                channel: channel.clamp(0, 255) as u8,
                text: text.into(),
            });
        });
        let s = st!();
        engine.register_fn("setattr", move |key: &str, v: i64| {
            let mut st = s.lock().unwrap();
            st.attrs.insert(key.into(), v);
            st.effects.push(Effect::SetAttr {
                key: key.into(),
                value: v,
            });
        });
        let s = st!();
        engine.register_fn("rand", move |n: i64| -> i64 {
            s.lock().unwrap().rand(n.max(0) as u32) as i64
        });
        // 列表
        let s = st!();
        engine.register_fn("listcontains", move |file: &str, entry: &str| -> bool {
            s.lock()
                .unwrap()
                .lists
                .get(file)
                .is_some_and(|l| l.iter().any(|e| e == entry))
        });
        let s = st!();
        engine.register_fn("listadd", move |file: &str, entry: &str| {
            let mut st = s.lock().unwrap();
            st.lists.entry(file.into()).or_default().push(entry.into());
            st.effects.push(Effect::ListAdd {
                file: file.into(),
                entry: entry.into(),
            });
        });
        let s = st!();
        engine.register_fn("listdel", move |file: &str, entry: &str| {
            let mut st = s.lock().unwrap();
            if let Some(l) = st.lists.get_mut(file) {
                l.retain(|e| e != entry);
            }
            st.effects.push(Effect::ListDel {
                file: file.into(),
                entry: entry.into(),
            });
        });
        let s = st!();
        engine.register_fn("listclear", move |file: &str| {
            let mut st = s.lock().unwrap();
            st.lists.remove(file);
            st.effects.push(Effect::ListClear { file: file.into() });
        });
        let s = st!();
        engine.register_fn("listcount", move |file: &str| -> i64 {
            s.lock()
                .unwrap()
                .lists
                .get(file)
                .map(|l| l.len() as i64)
                .unwrap_or(0)
        });
    }

    /// 扩展命令 SDK：注册 `name(["arg1", "arg2", ...])`。
    /// handler 返回 Ok(字符串) 作为命令返回值；Err(原因) 使脚本运行时报错。
    pub fn register_command<F>(&mut self, name: &str, handler: F)
    where
        F: Fn(&mut HostState, &[String]) -> Result<String, String> + Send + Sync + 'static,
    {
        let handler: CmdHandler = Arc::new(handler);
        let state = Arc::clone(&self.state);
        let cmd_name = name.to_string();
        self.engine.register_fn(
            name,
            move |args: rhai::Array| -> Result<String, Box<EvalAltResult>> {
                let strs: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                let mut st = state.lock().unwrap();
                match handler(&mut st, &strs) {
                    Ok(result) => {
                        st.effects.push(Effect::Custom {
                            name: cmd_name.clone(),
                            args: strs,
                            result: result.clone(),
                        });
                        Ok(result)
                    }
                    Err(why) => Err(format!("{cmd_name}: {why}").into()),
                }
            },
        );
    }

    /// 执行脚本；每次 run 清空副作用日志（属性快照保留）。
    pub fn run(&self, script: &str) -> Result<RhaiOutcome, RhaiError> {
        self.state.lock().unwrap().effects.clear();
        let ast = self
            .engine
            .compile(script)
            .map_err(|e| RhaiError::Compile(e.to_string()))?;
        let mut scope = Scope::new();
        let value: Dynamic = self
            .engine
            .eval_ast_with_scope(&mut scope, &ast)
            .map_err(|e| classify(&e))?;
        let effects = self.state.lock().unwrap().effects.clone();
        Ok(RhaiOutcome {
            value: value.to_string(),
            effects,
        })
    }
}

fn classify(e: &EvalAltResult) -> RhaiError {
    match e {
        EvalAltResult::ErrorTooManyOperations(_) => {
            RhaiError::LimitExceeded("操作数超限（疑似死循环）".into())
        }
        EvalAltResult::ErrorStackOverflow(_) => {
            RhaiError::LimitExceeded("调用深度超限（疑似无限递归）".into())
        }
        EvalAltResult::ErrorDataTooLarge(_, _) => RhaiError::LimitExceeded("数据尺寸超限".into()),
        other => RhaiError::Runtime(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> RhaiHost {
        RhaiHost::new(RhaiLimits::default())
    }

    #[test]
    fn eval_value_and_effects() {
        let h = host();
        let out = h
            .run(r#"addgold(500); give("金创药", 3); sendmsg(0, "你好"); "done""#)
            .unwrap();
        assert_eq!(out.value, "done");
        assert_eq!(
            out.effects,
            vec![
                Effect::AddGold(500),
                Effect::GiveItem {
                    name: "金创药".into(),
                    count: 3
                },
                Effect::SendMsg {
                    channel: 0,
                    text: "你好".into()
                },
            ]
        );
        // 第二次 run 副作用独立
        let out2 = h.run("addgold(1); 42").unwrap();
        assert_eq!(out2.value, "42");
        assert_eq!(out2.effects, vec![Effect::AddGold(1)]);
    }

    #[test]
    fn query_attrs_snapshot() {
        let h = host();
        {
            let st = h.state();
            let mut st = st.lock().unwrap();
            st.attrs.insert("level".into(), 35);
            st.str_attrs.insert("username".into(), "测试员".into());
        }
        let out = h
            .run(r#"if query("level") >= 30 { query_str("username") } else { "no" }"#)
            .unwrap();
        assert_eq!(out.value, "测试员");
    }

    #[test]
    fn infinite_loop_killed_by_operation_limit() {
        let h = RhaiHost::new(RhaiLimits {
            max_operations: 5_000,
            ..Default::default()
        });
        let err = h.run("let x = 0; loop { x += 1; }").unwrap_err();
        assert!(matches!(err, RhaiError::LimitExceeded(_)), "got {err:?}");
    }

    #[test]
    fn deep_recursion_killed() {
        let h = RhaiHost::new(RhaiLimits {
            max_call_levels: 8,
            ..Default::default()
        });
        let err = h
            .run("fn f(n) { if n <= 0 { 0 } else { f(n - 1) + 1 } } f(1000)")
            .unwrap_err();
        assert!(matches!(err, RhaiError::LimitExceeded(_)), "got {err:?}");
    }

    #[test]
    fn oversized_string_killed() {
        let h = RhaiHost::new(RhaiLimits {
            max_string_size: 64,
            ..Default::default()
        });
        let err = h
            .run(r#"let s = ""; let i = 0; while i < 100 { s += "aaaaaaaaaa"; i += 1; } s"#)
            .unwrap_err();
        assert!(matches!(err, RhaiError::LimitExceeded(_)), "got {err:?}");
    }

    #[test]
    fn oversized_array_killed() {
        let h = RhaiHost::new(RhaiLimits {
            max_array_size: 16,
            ..Default::default()
        });
        let err = h
            .run("let a = []; let i = 0; while i < 100 { a.push(i); i += 1; } a")
            .unwrap_err();
        assert!(matches!(err, RhaiError::LimitExceeded(_)), "got {err:?}");
    }

    #[test]
    fn extension_command_sdk() {
        let mut h = host();
        // 自定义命令：把参数里的金币翻倍发放
        h.register_command("double_gold", |st, args| {
            let n: i64 = args
                .first()
                .ok_or("缺少金额参数")?
                .parse()
                .map_err(|_| "金额必须是整数")?;
            st.effects.push(Effect::AddGold(n * 2));
            Ok(format!("{}", n * 2))
        });
        let out = h.run(r#"double_gold(["100"])"#).unwrap();
        assert_eq!(out.value, "200");
        assert_eq!(
            out.effects,
            vec![
                Effect::AddGold(200),
                Effect::Custom {
                    name: "double_gold".into(),
                    args: vec!["100".into()],
                    result: "200".into(),
                },
            ]
        );
        // handler 报错 → 运行时错误
        let err = h.run(r#"double_gold(["abc"])"#).unwrap_err();
        assert!(matches!(err, RhaiError::Runtime(_)), "got {err:?}");
    }

    #[test]
    fn deterministic_rand() {
        let run = || {
            let h = host();
            h.run("let a = []; let i = 0; while i < 10 { a.push(rand(100)); i += 1; } a")
                .unwrap()
                .value
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn list_ops_roundtrip() {
        let h = host();
        let out = h
            .run(
                r#"listadd("黑名单", "张三"); listadd("黑名单", "李四");
                   let c = listcount("黑名单");
                   let has = listcontains("黑名单", "张三");
                   listdel("黑名单", "张三");
                   [c, has, listcount("黑名单")]"#,
            )
            .unwrap();
        assert_eq!(out.value, "[2, true, 1]");
        assert_eq!(out.effects.len(), 3);
    }

    #[test]
    fn compile_error_reported() {
        let h = host();
        let err = h.run("let x = ;").unwrap_err();
        assert!(matches!(err, RhaiError::Compile(_)), "got {err:?}");
    }

    #[test]
    fn setattr_updates_snapshot_and_effect() {
        let h = host();
        let out = h.run(r#"setattr("pkpoint", 7); query("pkpoint")"#).unwrap();
        assert_eq!(out.value, "7");
        assert_eq!(
            out.effects,
            vec![Effect::SetAttr {
                key: "pkpoint".into(),
                value: 7
            }]
        );
    }

    #[test]
    fn invalid_args_rejected_without_effect() {
        let h = host();
        let out = h
            .run(r#"let a = give("药", 0); let b = take("药", -1); let c = mapmove("0", -1, 5); [a, b, c]"#)
            .unwrap();
        assert_eq!(out.value, "[false, false, false]");
        assert!(out.effects.is_empty());
    }
}
