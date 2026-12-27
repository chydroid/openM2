//! 插件注册表：热重载/卸载运行时（BK-06，契约见 docs/script/plugins.md §3）。
//!
//! 语义：
//! - `load`：首次加载（同名已存在返回 Err，避免误覆盖）；
//! - `reload`：原子替换——新实例完整加载并校验（含 ABI 门禁）通过后才替换，
//!   失败保留旧实例；单线程顺序调用保证「排空」语义（在途 dispatch 结束后才替换）；
//! - `unload`：移除实例并返回，已记录未应用的 Effect 由调用方（m2）统一应用；
//! - `dispatch`：按名字分发；未注册返回 Ok(None)。

use std::collections::HashMap;

use crate::rhai_host::Effect;
use crate::wasm_host::{PluginError, PluginLimits, WasmPlugin};

/// 进程内插件注册表（名字 → 实例）。非线程安全：由宿主单线程事件循环持有，
/// 与 wasmi `Store` 不得并发调用的约束一致。
#[derive(Default)]
pub struct PluginRegistry {
    plugins: HashMap<String, WasmPlugin>,
    limits: PluginLimits,
}

impl std::fmt::Debug for PluginRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginRegistry")
            .field("names", &self.plugins.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl PluginRegistry {
    pub fn new(limits: PluginLimits) -> Self {
        Self {
            plugins: HashMap::new(),
            limits,
        }
    }

    pub fn contains(&self, name: &str) -> bool {
        self.plugins.contains_key(name)
    }

    pub fn names(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.plugins.keys().map(String::as_str).collect();
        v.sort_unstable();
        v
    }

    /// 首次加载；同名已存在拒绝（用 `reload` 做替换）。
    pub fn load(&mut self, name: &str, wasm: &[u8]) -> Result<(), PluginError> {
        if self.plugins.contains_key(name) {
            return Err(PluginError::Load(format!("插件已存在: {name}")));
        }
        let plugin = WasmPlugin::new(wasm, self.limits.clone())?;
        self.plugins.insert(name.to_string(), plugin);
        Ok(())
    }

    /// 原子重载：新实例加载+ABI 校验通过才替换；失败保留旧实例。
    /// 未注册的名字等价首次加载。
    pub fn reload(&mut self, name: &str, wasm: &[u8]) -> Result<(), PluginError> {
        let plugin = WasmPlugin::new(wasm, self.limits.clone())?;
        self.plugins.insert(name.to_string(), plugin);
        Ok(())
    }

    /// 卸载：返回旧实例（调用方可取走未应用 Effect）；不存在返回 None。
    pub fn unload(&mut self, name: &str) -> Option<WasmPlugin> {
        self.plugins.remove(name)
    }

    /// 按名字分发；未注册或插件未订阅返回 Ok(None)。
    pub fn dispatch(
        &mut self,
        name: &str,
        kind: i32,
        payload: &str,
    ) -> Result<Option<Vec<Effect>>, PluginError> {
        match self.plugins.get_mut(name) {
            Some(p) => p.dispatch(kind, payload),
            None => Ok(None),
        }
    }

    /// 直接访问实例（填充 HostState 属性快照等）。
    pub fn get_mut(&mut self, name: &str) -> Option<&mut WasmPlugin> {
        self.plugins.get_mut(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_plugin_sdk::{EVENT_LEVELUP, SUB_LEVELUP};

    /// 生成一个「升级发 N 金币」的示例插件（N 由参数决定，用于区分版本）。
    fn bonus_wat(gold: i64) -> String {
        format!(
            r#"
            (module
              (import "openm2" "add_gold" (func $add_gold (param i64)))
              (memory (export "memory") 1)
              (global $bump (mut i32) (i32.const 4096))
              (func (export "openm2_abi_version") (result i32) i32.const 1)
              (func (export "openm2_subscriptions") (result i32) i32.const {sub})
              (func (export "openm2_alloc") (param i32) (result i32)
                (local $p i32)
                global.get $bump local.set $p
                global.get $bump local.get 0 i32.add global.set $bump
                local.get $p)
              (func (export "openm2_on_event") (param i32 i32 i32) (result i32)
                i64.const {gold} call $add_gold
                i32.const 1))
        "#,
            sub = SUB_LEVELUP,
            gold = gold
        )
    }

    fn wasm(gold: i64) -> Vec<u8> {
        wat::parse_str(bonus_wat(gold)).unwrap()
    }

    fn registry() -> PluginRegistry {
        PluginRegistry::new(PluginLimits::default())
    }

    #[test]
    fn load_dispatch_unload() {
        let mut r = registry();
        r.load("bonus", &wasm(100)).unwrap();
        assert!(r.contains("bonus"));
        assert_eq!(r.names(), vec!["bonus"]);
        let e = r.dispatch("bonus", EVENT_LEVELUP, "x").unwrap().unwrap();
        assert_eq!(e, vec![Effect::AddGold(100)]);
        // 未注册名字 → None
        assert!(r.dispatch("missing", EVENT_LEVELUP, "x").unwrap().is_none());
        // 卸载后不再分发
        let old = r.unload("bonus").unwrap();
        assert_eq!(old.subscriptions(), SUB_LEVELUP);
        assert!(!r.contains("bonus"));
        assert!(r.dispatch("bonus", EVENT_LEVELUP, "x").unwrap().is_none());
        assert!(r.unload("bonus").is_none());
    }

    #[test]
    fn duplicate_load_rejected() {
        let mut r = registry();
        r.load("bonus", &wasm(100)).unwrap();
        let err = r.load("bonus", &wasm(200)).unwrap_err();
        assert!(matches!(err, PluginError::Load(_)));
        // 旧实例未被覆盖
        let e = r.dispatch("bonus", EVENT_LEVELUP, "x").unwrap().unwrap();
        assert_eq!(e, vec![Effect::AddGold(100)]);
    }

    #[test]
    fn reload_new_version_takes_effect() {
        let mut r = registry();
        r.load("bonus", &wasm(100)).unwrap();
        r.reload("bonus", &wasm(250)).unwrap();
        let e = r.dispatch("bonus", EVENT_LEVELUP, "x").unwrap().unwrap();
        assert_eq!(e, vec![Effect::AddGold(250)], "重载后新版本生效");
    }

    #[test]
    fn reload_bad_plugin_keeps_old() {
        let mut r = registry();
        r.load("bonus", &wasm(100)).unwrap();
        // 非法 wasm → 回退保留旧实例
        let err = r.reload("bonus", b"not wasm").unwrap_err();
        assert!(matches!(err, PluginError::Load(_)));
        let e = r.dispatch("bonus", EVENT_LEVELUP, "x").unwrap().unwrap();
        assert_eq!(e, vec![Effect::AddGold(100)], "坏插件回退后旧实例仍在");
    }

    #[test]
    fn reload_abi_mismatch_rejected_keeps_old() {
        let mut r = registry();
        r.load("bonus", &wasm(100)).unwrap();
        let bad_abi = wat::parse_str(
            r#"
            (module
              (memory (export "memory") 1)
              (func (export "openm2_abi_version") (result i32) i32.const 99)
              (func (export "openm2_subscriptions") (result i32) i32.const 0)
              (func (export "openm2_alloc") (param i32) (result i32) i32.const 0)
              (func (export "openm2_on_event") (param i32 i32 i32) (result i32) i32.const 1))
        "#,
        )
        .unwrap();
        let err = r.reload("bonus", &bad_abi).unwrap_err();
        assert!(matches!(err, PluginError::AbiMismatch { found: 99 }));
        let e = r.dispatch("bonus", EVENT_LEVELUP, "x").unwrap().unwrap();
        assert_eq!(e, vec![Effect::AddGold(100)], "ABI 门禁拒绝后旧实例仍在");
    }

    #[test]
    fn reload_unregistered_name_loads() {
        let mut r = registry();
        r.reload("fresh", &wasm(7)).unwrap();
        let e = r.dispatch("fresh", EVENT_LEVELUP, "x").unwrap().unwrap();
        assert_eq!(e, vec![Effect::AddGold(7)]);
    }
}
