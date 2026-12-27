//! 插件注册表：热重载/卸载运行时（BK-06，契约见 docs/script/plugins.md §3）。
//!
//! 语义：
//! - `load`：首次加载（同名已存在返回 Err，避免误覆盖）；
//! - `reload`：原子替换——新实例完整加载并校验（含 ABI 门禁）通过后才替换，
//!   失败保留旧实例；单线程顺序调用保证「排空」语义（在途 dispatch 结束后才替换）；
//! - `unload`：移除实例并返回，已记录未应用的 Effect 由调用方（m2）统一应用；
//! - `dispatch`：按名字分发；未注册返回 Ok(None)。

use std::collections::HashMap;
use std::path::Path;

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

    /// 向所有已注册插件广播同一事件（按名字排序，确定性收集 Effect）。
    /// 单个插件错误（fuel 耗尽/运行错误）跳过并继续，不中断其他插件。
    pub fn dispatch_all(&mut self, kind: i32, payload: &str) -> Vec<Effect> {
        let mut names: Vec<String> = self.plugins.keys().cloned().collect();
        names.sort_unstable();
        let mut out = Vec::new();
        for name in names {
            if let Ok(Some(effects)) = self.dispatch(&name, kind, payload) {
                out.extend(effects);
            }
        }
        out
    }

    /// 目录同步（契约 §3「重载触发」的目录侧）：扫描 `dir/*.wasm`，
    /// 文件名为插件名（去扩展名）；未注册 → load，已注册 → reload（原子替换，
    /// 失败保留旧实例并记入 failed）。不自动卸载已消失文件的插件
    /// （卸载需显式 `unload`，避免误删在途副作用）。目录不存在返回 Err。
    pub fn sync_dir(&mut self, dir: &Path) -> Result<SyncReport, PluginError> {
        let entries = std::fs::read_dir(dir)
            .map_err(|e| PluginError::Load(format!("插件目录不可读 {}: {e}", dir.display())))?;
        let mut report = SyncReport::default();
        let mut files: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("wasm"))
            })
            .collect();
        files.sort();
        for path in files {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let wasm = match std::fs::read(&path) {
                Ok(b) => b,
                Err(e) => {
                    report.failed.push((name, format!("读取失败: {e}")));
                    continue;
                }
            };
            let existed = self.plugins.contains_key(&name);
            match self.reload(&name, &wasm) {
                Ok(()) => {
                    if existed {
                        report.reloaded.push(name);
                    } else {
                        report.loaded.push(name);
                    }
                }
                Err(e) => report.failed.push((name, e.to_string())),
            }
        }
        Ok(report)
    }
}

/// `sync_dir` 结果报告（名字均已排序，确定性输出）。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub loaded: Vec<String>,
    pub reloaded: Vec<String>,
    /// (插件名, 失败原因)；失败不替换旧实例。
    pub failed: Vec<(String, String)>,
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

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("openm2_plugin_sync_{tag}_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn sync_dir_load_reload_and_failure_keeps_old() {
        let dir = temp_dir("basic");
        std::fs::write(dir.join("bonus.wasm"), wasm(100)).unwrap();
        std::fs::write(dir.join("note.txt"), b"ignored").unwrap();
        let mut r = registry();
        let rep = r.sync_dir(&dir).unwrap();
        assert_eq!(rep.loaded, vec!["bonus".to_string()]);
        assert!(rep.reloaded.is_empty() && rep.failed.is_empty());
        // 更新文件 → 重载生效
        std::fs::write(dir.join("bonus.wasm"), wasm(300)).unwrap();
        let rep = r.sync_dir(&dir).unwrap();
        assert_eq!(rep.reloaded, vec!["bonus".to_string()]);
        let e = r.dispatch("bonus", EVENT_LEVELUP, "x").unwrap().unwrap();
        assert_eq!(e, vec![Effect::AddGold(300)]);
        // 坏文件 → failed 且旧实例保留
        std::fs::write(dir.join("bonus.wasm"), b"broken").unwrap();
        let rep = r.sync_dir(&dir).unwrap();
        assert_eq!(rep.failed.len(), 1);
        assert_eq!(rep.failed[0].0, "bonus");
        let e = r.dispatch("bonus", EVENT_LEVELUP, "x").unwrap().unwrap();
        assert_eq!(e, vec![Effect::AddGold(300)], "坏文件不替换旧实例");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sync_dir_missing_dir_errors() {
        let mut r = registry();
        let err = r
            .sync_dir(Path::new("Z:/definitely/not/exist/plugins"))
            .unwrap_err();
        assert!(matches!(err, PluginError::Load(_)));
    }
}
