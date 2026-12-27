//! WASM 插件运行时（F9.14/F9.15/F9.16，P4-T08）。
//!
//! wasmi 纯 Rust 解释器（三平台无 JIT 依赖）；fuel 限额保证死循环插件被杀。
//! ABI v1 见 openm2-plugin-sdk：插件导出 abi_version/subscriptions/alloc/on_event，
//! 宿主导入 query/add_gold/give_item/send_msg/log（模块名 `openm2`）。
//! 副作用与 Rhai 宿主同构：记录 [`Effect`] 日志，由 m2 统一应用。

use openm2_plugin_sdk::{ABI_VERSION, is_compatible, sub_bit};
use wasmi::{Caller, Config, Engine, Extern, Linker, Memory, Module, Store, TypedFunc};

use crate::rhai_host::{Effect, HostState};

/// 插件资源限额。
#[derive(Debug, Clone)]
pub struct PluginLimits {
    /// 每次事件分发的 fuel（指令预算）。
    pub fuel_per_event: u64,
    /// payload 最大字节数。
    pub max_payload: usize,
}

impl Default for PluginLimits {
    fn default() -> Self {
        Self {
            fuel_per_event: 1_000_000,
            max_payload: 64 * 1024,
        }
    }
}

/// 插件错误。
#[derive(Debug)]
pub enum PluginError {
    Load(String),
    AbiMismatch {
        found: i32,
    },
    MissingExport(&'static str),
    Runtime(String),
    /// fuel 耗尽（死循环插件）或 payload 超限。
    LimitExceeded(String),
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PluginError::Load(s) => write!(f, "插件加载失败: {s}"),
            PluginError::AbiMismatch { found } => {
                write!(f, "ABI 版本不匹配: 插件={found} 宿主={ABI_VERSION}")
            }
            PluginError::MissingExport(n) => write!(f, "缺少导出: {n}"),
            PluginError::Runtime(s) => write!(f, "插件运行错误: {s}"),
            PluginError::LimitExceeded(s) => write!(f, "插件限额: {s}"),
        }
    }
}

impl std::error::Error for PluginError {}

/// 已加载的 WASM 插件实例。
pub struct WasmPlugin {
    store: Store<HostState>,
    on_event: TypedFunc<(i32, i32, i32), i32>,
    alloc: TypedFunc<i32, i32>,
    memory: Memory,
    subscriptions: i32,
    limits: PluginLimits,
}

impl std::fmt::Debug for WasmPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WasmPlugin")
            .field("subscriptions", &self.subscriptions)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

/// 从插件线性内存读 UTF-8（越界/非法返回 None，导入侧按失败处理）。
fn read_str<T>(caller: &Caller<'_, T>, ptr: i32, len: i32) -> Option<String> {
    if ptr < 0 || !(0..=64 * 1024).contains(&len) {
        return None;
    }
    let mem = caller.get_export("memory").and_then(Extern::into_memory)?;
    let data = mem.data(caller);
    let start = ptr as usize;
    let end = start.checked_add(len as usize)?;
    let bytes = data.get(start..end)?;
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

impl WasmPlugin {
    /// 加载并校验 ABI；导入函数绑定到内部 HostState。
    pub fn new(wasm: &[u8], limits: PluginLimits) -> Result<Self, PluginError> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, wasm).map_err(|e| PluginError::Load(e.to_string()))?;
        let mut store = Store::new(&engine, HostState::default());
        // 启用 fuel 后初始为 0：加载期 ABI 校验调用也需预算。
        store
            .set_fuel(limits.fuel_per_event)
            .map_err(|e| PluginError::Load(e.to_string()))?;
        let mut linker = Linker::<HostState>::new(&engine);
        linker
            .func_wrap(
                "openm2",
                "query",
                |caller: Caller<'_, HostState>, ptr: i32, len: i32| -> i64 {
                    read_str(&caller, ptr, len)
                        .and_then(|k| caller.data().attrs.get(&k).copied())
                        .unwrap_or(0)
                },
            )
            .map_err(|e| PluginError::Load(e.to_string()))?;
        linker
            .func_wrap(
                "openm2",
                "add_gold",
                |mut caller: Caller<'_, HostState>, n: i64| {
                    caller.data_mut().effects.push(Effect::AddGold(n));
                },
            )
            .map_err(|e| PluginError::Load(e.to_string()))?;
        linker
            .func_wrap(
                "openm2",
                "give_item",
                |mut caller: Caller<'_, HostState>, ptr: i32, len: i32, count: i32| -> i32 {
                    match read_str(&caller, ptr, len) {
                        Some(name) if count > 0 => {
                            caller.data_mut().effects.push(Effect::GiveItem {
                                name,
                                count: count as u32,
                            });
                            1
                        }
                        _ => 0,
                    }
                },
            )
            .map_err(|e| PluginError::Load(e.to_string()))?;
        linker
            .func_wrap(
                "openm2",
                "send_msg",
                |mut caller: Caller<'_, HostState>, channel: i32, ptr: i32, len: i32| {
                    if let Some(text) = read_str(&caller, ptr, len) {
                        caller.data_mut().effects.push(Effect::SendMsg {
                            channel: channel.clamp(0, 255) as u8,
                            text,
                        });
                    }
                },
            )
            .map_err(|e| PluginError::Load(e.to_string()))?;
        linker
            .func_wrap(
                "openm2",
                "log",
                |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| {
                    if let Some(text) = read_str(&caller, ptr, len) {
                        caller.data_mut().effects.push(Effect::Custom {
                            name: "log".into(),
                            args: vec![text],
                            result: String::new(),
                        });
                    }
                },
            )
            .map_err(|e| PluginError::Load(e.to_string()))?;
        let instance = linker
            .instantiate(&mut store, &module)
            .map_err(|e| PluginError::Load(e.to_string()))?
            .start(&mut store)
            .map_err(|e| PluginError::Load(e.to_string()))?;
        // ABI 校验
        let ver: TypedFunc<(), i32> = instance
            .get_typed_func(&store, "openm2_abi_version")
            .map_err(|_| PluginError::MissingExport("openm2_abi_version"))?;
        let found = ver
            .call(&mut store, ())
            .map_err(|e| PluginError::Runtime(e.to_string()))?;
        if !is_compatible(found) {
            return Err(PluginError::AbiMismatch { found });
        }
        let subs: TypedFunc<(), i32> = instance
            .get_typed_func(&store, "openm2_subscriptions")
            .map_err(|_| PluginError::MissingExport("openm2_subscriptions"))?;
        let subscriptions = subs
            .call(&mut store, ())
            .map_err(|e| PluginError::Runtime(e.to_string()))?;
        let on_event = instance
            .get_typed_func(&store, "openm2_on_event")
            .map_err(|_| PluginError::MissingExport("openm2_on_event"))?;
        let alloc = instance
            .get_typed_func(&store, "openm2_alloc")
            .map_err(|_| PluginError::MissingExport("openm2_alloc"))?;
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or(PluginError::MissingExport("memory"))?;
        Ok(Self {
            store,
            on_event,
            alloc,
            memory,
            subscriptions,
            limits,
        })
    }

    pub fn subscriptions(&self) -> i32 {
        self.subscriptions
    }

    /// 属性快照（分发前由 m2 填充）。
    pub fn state_mut(&mut self) -> &mut HostState {
        self.store.data_mut()
    }

    pub fn state(&self) -> &HostState {
        self.store.data()
    }

    /// 分发事件；未订阅返回 Ok(None)。副作用日志每次分发独立。
    pub fn dispatch(
        &mut self,
        kind: i32,
        payload: &str,
    ) -> Result<Option<Vec<Effect>>, PluginError> {
        if self.subscriptions & sub_bit(kind) == 0 {
            return Ok(None);
        }
        if payload.len() > self.limits.max_payload {
            return Err(PluginError::LimitExceeded("payload 超限".into()));
        }
        self.store.data_mut().effects.clear();
        self.store
            .set_fuel(self.limits.fuel_per_event)
            .map_err(|e| PluginError::Runtime(e.to_string()))?;
        let ptr = self
            .alloc
            .call(&mut self.store, payload.len() as i32)
            .map_err(classify)?;
        let data = self.memory.data_mut(&mut self.store);
        let start = ptr as usize;
        let end = start
            .checked_add(payload.len())
            .filter(|e| *e <= data.len())
            .ok_or_else(|| PluginError::Runtime("alloc 返回越界指针".into()))?;
        data[start..end].copy_from_slice(payload.as_bytes());
        let handled = self
            .on_event
            .call(&mut self.store, (kind, ptr, payload.len() as i32))
            .map_err(classify)?;
        if handled != 1 {
            return Ok(Some(Vec::new()));
        }
        Ok(Some(std::mem::take(&mut self.store.data_mut().effects)))
    }
}

fn classify(e: wasmi::Error) -> PluginError {
    let s = e.to_string();
    if s.contains("fuel") {
        PluginError::LimitExceeded("fuel 耗尽（疑似死循环插件）".into())
    } else {
        PluginError::Runtime(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_plugin_sdk::{EVENT_KILL, EVENT_LEVELUP, EVENT_LOGIN, SUB_LEVELUP, encode_payload};

    /// 示例插件（等价 API 插件 Demo）：升级事件且 level>=30 时发 100 金币 + 日志。
    const DEMO_WAT: &str = r#"
        (module
          (import "openm2" "add_gold" (func $add_gold (param i64)))
          (import "openm2" "log" (func $log (param i32 i32)))
          (import "openm2" "query" (func $query (param i32 i32) (result i64)))
          (memory (export "memory") 2)
          (data (i32.const 16) "level")
          (data (i32.const 32) "levelup bonus")
          (global $bump (mut i32) (i32.const 65536))
          (func (export "openm2_abi_version") (result i32) i32.const 1)
          (func (export "openm2_subscriptions") (result i32) i32.const 2)
          (func (export "openm2_alloc") (param i32) (result i32)
            (local $p i32)
            global.get $bump local.set $p
            global.get $bump local.get 0 i32.add global.set $bump
            local.get $p)
          (func (export "openm2_on_event") (param i32 i32 i32) (result i32)
            i32.const 16 i32.const 5 call $query
            i64.const 30 i64.ge_s
            if
              i64.const 100 call $add_gold
              i32.const 32 i32.const 13 call $log
            end
            i32.const 1))
    "#;

    fn demo() -> WasmPlugin {
        let wasm = wat::parse_str(DEMO_WAT).unwrap();
        WasmPlugin::new(&wasm, PluginLimits::default()).unwrap()
    }

    #[test]
    fn abi_and_subscriptions() {
        let p = demo();
        assert_eq!(p.subscriptions(), SUB_LEVELUP);
    }

    #[test]
    fn demo_levelup_bonus_equiv() {
        let mut p = demo();
        p.state_mut().attrs.insert("level".into(), 35);
        let payload = encode_payload(&["张三", "35"]);
        let effects = p.dispatch(EVENT_LEVELUP, &payload).unwrap().unwrap();
        assert_eq!(effects.len(), 2);
        assert_eq!(effects[0], Effect::AddGold(100));
        assert!(
            matches!(&effects[1], Effect::Custom { name, args, .. } if name == "log" && args[0] == "levelup bonus")
        );
        // 低等级不发
        p.state_mut().attrs.insert("level".into(), 10);
        let effects = p.dispatch(EVENT_LEVELUP, &payload).unwrap().unwrap();
        assert!(effects.is_empty());
    }

    #[test]
    fn unsubscribed_event_skipped() {
        let mut p = demo();
        assert!(p.dispatch(EVENT_LOGIN, "张三").unwrap().is_none());
        assert!(p.dispatch(EVENT_KILL, "张三\t稻草人").unwrap().is_none());
    }

    #[test]
    fn repeated_dispatch_isolated_effects() {
        let mut p = demo();
        p.state_mut().attrs.insert("level".into(), 40);
        for _ in 0..3 {
            let e = p.dispatch(EVENT_LEVELUP, "x").unwrap().unwrap();
            assert_eq!(e.len(), 2, "每次分发副作用独立");
        }
    }

    #[test]
    fn infinite_loop_plugin_killed_by_fuel() {
        let wat = r#"
            (module
              (memory (export "memory") 1)
              (func (export "openm2_abi_version") (result i32) i32.const 1)
              (func (export "openm2_subscriptions") (result i32) i32.const 15)
              (func (export "openm2_alloc") (param i32) (result i32) i32.const 0)
              (func (export "openm2_on_event") (param i32 i32 i32) (result i32)
                loop br 0 end
                i32.const 1))
        "#;
        let wasm = wat::parse_str(wat).unwrap();
        let mut p = WasmPlugin::new(
            &wasm,
            PluginLimits {
                fuel_per_event: 50_000,
                ..Default::default()
            },
        )
        .unwrap();
        let err = p.dispatch(EVENT_LOGIN, "x").unwrap_err();
        assert!(matches!(err, PluginError::LimitExceeded(_)), "got {err:?}");
    }

    #[test]
    fn abi_mismatch_rejected() {
        let wat = r#"
            (module
              (memory (export "memory") 1)
              (func (export "openm2_abi_version") (result i32) i32.const 99)
              (func (export "openm2_subscriptions") (result i32) i32.const 0)
              (func (export "openm2_alloc") (param i32) (result i32) i32.const 0)
              (func (export "openm2_on_event") (param i32 i32 i32) (result i32) i32.const 1))
        "#;
        let wasm = wat::parse_str(wat).unwrap();
        let err = WasmPlugin::new(&wasm, PluginLimits::default()).unwrap_err();
        assert!(
            matches!(err, PluginError::AbiMismatch { found: 99 }),
            "got {err:?}"
        );
    }

    #[test]
    fn missing_export_rejected() {
        let wat = r#"(module (memory (export "memory") 1))"#;
        let wasm = wat::parse_str(wat).unwrap();
        let err = WasmPlugin::new(&wasm, PluginLimits::default()).unwrap_err();
        assert!(matches!(err, PluginError::MissingExport(_)), "got {err:?}");
    }

    #[test]
    fn invalid_wasm_rejected() {
        let err = WasmPlugin::new(b"not wasm", PluginLimits::default()).unwrap_err();
        assert!(matches!(err, PluginError::Load(_)), "got {err:?}");
    }

    #[test]
    fn oversized_payload_rejected() {
        let mut p = demo();
        let big = "x".repeat(PluginLimits::default().max_payload + 1);
        let err = p.dispatch(EVENT_LEVELUP, &big).unwrap_err();
        assert!(matches!(err, PluginError::LimitExceeded(_)), "got {err:?}");
    }

    #[test]
    fn give_item_and_send_msg_imports() {
        let wat = r#"
            (module
              (import "openm2" "give_item" (func $give (param i32 i32 i32) (result i32)))
              (import "openm2" "send_msg" (func $msg (param i32 i32 i32)))
              (memory (export "memory") 2)
              (data (i32.const 16) "金创药")
              (data (i32.const 64) "欢迎")
              (global $bump (mut i32) (i32.const 65536))
              (func (export "openm2_abi_version") (result i32) i32.const 1)
              (func (export "openm2_subscriptions") (result i32) i32.const 1)
              (func (export "openm2_alloc") (param i32) (result i32)
                (local $p i32)
                global.get $bump local.set $p
                global.get $bump local.get 0 i32.add global.set $bump
                local.get $p)
              (func (export "openm2_on_event") (param i32 i32 i32) (result i32)
                i32.const 16 i32.const 9 i32.const 3 call $give drop
                i32.const 0 i32.const 64 i32.const 6 call $msg
                i32.const 1))
        "#;
        let wasm = wat::parse_str(wat).unwrap();
        let mut p = WasmPlugin::new(&wasm, PluginLimits::default()).unwrap();
        let effects = p.dispatch(EVENT_LOGIN, "张三").unwrap().unwrap();
        assert_eq!(
            effects,
            vec![
                Effect::GiveItem {
                    name: "金创药".into(),
                    count: 3
                },
                Effect::SendMsg {
                    channel: 0,
                    text: "欢迎".into()
                },
            ]
        );
    }
}
