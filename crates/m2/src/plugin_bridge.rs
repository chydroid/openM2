//! 引擎事件 → 插件事件桥接（BK-06，契约见 docs/script/plugins.md §1.3）。
//!
//! 当前映射：`EngineEvent::Mob(MobEvent::Died)` → `EVENT_KILL`
//! （payload：击杀者 / 目标 / 地图，`\t` 分隔）。login/levelup/trade 由 IO 层
//! 携带角色名/等级/金币调用 `PluginRegistry::dispatch_all`。

use openm2_core::EntityId;
use openm2_plugin_sdk::{EVENT_KILL, encode_payload};
use openm2_script::{Effect, PluginRegistry};

use crate::engine::EngineEvent;
use crate::mob::{MobEvent, MobId};

/// 构造 kill 事件 payload：击杀者 / 目标 / 地图。
/// 击杀者为 None（怪物互殴/环境死亡）时用 `"mob"` 占位。
pub fn kill_payload(killer: Option<EntityId>, mob: MobId, map: &str) -> String {
    let killer_s = killer
        .map(|k| k.0.to_string())
        .unwrap_or_else(|| "mob".to_string());
    encode_payload(&[&killer_s, &mob.0.to_string(), map])
}

/// 分发 kill 事件到所有插件，返回收集到的 Effect。
pub fn dispatch_kill(
    registry: &mut PluginRegistry,
    killer: Option<EntityId>,
    mob: MobId,
    map: &str,
) -> Vec<Effect> {
    let payload = kill_payload(killer, mob, map);
    registry.dispatch_all(EVENT_KILL, &payload)
}

/// 从引擎事件列表提取 kill 事件并分发（`map_of` 由调用方提供，避免借用冲突）。
pub fn dispatch_engine_events(
    registry: &mut PluginRegistry,
    events: &[EngineEvent],
    map_of: impl Fn(MobId) -> Option<String>,
) -> Vec<Effect> {
    let mut out = Vec::new();
    for ev in events {
        if let EngineEvent::Mob(MobEvent::Died { mob, killer }) = ev {
            let map = map_of(*mob).unwrap_or_default();
            out.extend(dispatch_kill(registry, *killer, *mob, &map));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_plugin_sdk::{EVENT_LOGIN, SUB_KILL};
    use openm2_script::PluginLimits;

    /// 击杀事件发 50 金币的示例插件。
    fn kill_bonus_wat() -> String {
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
                i64.const 50 call $add_gold
                i32.const 1))
        "#,
            sub = SUB_KILL
        )
    }

    fn registry_with_kill_plugin() -> PluginRegistry {
        let wasm = wat::parse_str(kill_bonus_wat()).unwrap();
        let mut r = PluginRegistry::new(PluginLimits::default());
        r.load("kill-bonus", &wasm).unwrap();
        r
    }

    #[test]
    fn kill_payload_fields() {
        let p = kill_payload(Some(EntityId(7)), MobId(3), "0");
        assert_eq!(p, "7\t3\t0");
        let p = kill_payload(None, MobId(3), "0");
        assert_eq!(p, "mob\t3\t0");
    }

    #[test]
    fn dispatch_kill_collects_effects() {
        let mut r = registry_with_kill_plugin();
        let effects = dispatch_kill(&mut r, Some(EntityId(7)), MobId(3), "0");
        assert_eq!(effects, vec![Effect::AddGold(50)]);
    }

    #[test]
    fn dispatch_engine_events_only_kill() {
        let mut r = registry_with_kill_plugin();
        let events = vec![
            EngineEvent::Ticked { seq: 1 },
            EngineEvent::Mob(MobEvent::Died {
                mob: MobId(3),
                killer: Some(EntityId(7)),
            }),
        ];
        let effects = dispatch_engine_events(&mut r, &events, |_| Some("0".to_string()));
        assert_eq!(effects, vec![Effect::AddGold(50)]);
        // 非 kill 事件不分发
        let effects = dispatch_engine_events(&mut r, &[EngineEvent::Ticked { seq: 2 }], |_| None);
        assert!(effects.is_empty());
    }

    #[test]
    fn dispatch_all_skips_unsubscribed_and_errors() {
        let mut r = registry_with_kill_plugin();
        // 未订阅的 login 事件不产生 Effect
        assert!(r.dispatch_all(EVENT_LOGIN, "x").is_empty());
        // 未注册任何插件时为空
        let mut empty = PluginRegistry::new(PluginLimits::default());
        assert!(empty.dispatch_all(EVENT_KILL, "1\t2\t0").is_empty());
    }
}
