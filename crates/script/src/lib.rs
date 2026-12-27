//! openm2-script：Mir DSL 解析器 + 变量系统（F9.2/F9.3，P4-T02）。
//! P4-T03 字节码 VM + 命令注册表；P4-T07 Rhai 宿主（rhai_host）；WASM 宿主在 P4-T08。

pub mod command_names;
pub mod commands;
pub mod error;
pub mod parser;
pub mod plugin_registry;
pub mod remote;
pub mod rhai_host;
pub mod timer;
pub mod vars;
pub mod vm;
pub mod wasm_host;

#[cfg(test)]
mod scenarios;

pub use commands::{register_batch1, register_full};
pub use error::ScriptError;
pub use parser::{Cmd, Flow, Script, Section, parse};
pub use plugin_registry::{PluginRegistry, SyncReport};
pub use remote::{RemoteClient, RemoteConfig, RemoteScriptServer, parse_switch_ini};
pub use rhai_host::{Effect, HostState, RhaiError, RhaiHost, RhaiLimits, RhaiOutcome};
pub use timer::TimerWheel;
pub use vars::{Series, VarStore, parse_var};
pub use vm::{Control, ExecCtx, Program, Registry, RunOutcome, ScriptHost};
pub use wasm_host::{PluginError, PluginLimits, WasmPlugin};

/// 识别 `[@标签]` 行（Mir DSL 最小骨架，§6.1）。
pub fn parse_label(line: &str) -> Option<&str> {
    let t = line.trim();
    let inner = t.strip_prefix("[@")?.strip_suffix(']')?;
    if inner.is_empty() { None } else { Some(inner) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn parse_label_accepts_mir_labels() {
        assert_eq!(parse_label("[@main]"), Some("main"));
        assert_eq!(parse_label("  [@购买物品]  "), Some("购买物品"));
        assert_eq!(parse_label("[@]"), None);
        assert_eq!(parse_label("#IF"), None);
        assert_eq!(parse_label("[main]"), None);
    }

    proptest! {
        /// 任意文本不得 panic；解析成功的脚本其标签均可回查。
        #[test]
        fn parse_never_panics(text in "\\PC{0,200}") {
            if let Ok(s) = parse(&text) {
                for sec in &s.sections {
                    prop_assert!(s.section(&sec.label).is_some());
                }
            }
        }

        /// 生成的合法脚本必可解析且结构守恒。
        #[test]
        fn generated_scripts_roundtrip(
            labels in proptest::collection::vec("[a-z]{1,8}", 1..5),
            level in 1u32..100,
            gold in 1u32..10000,
        ) {
            let mut uniq = std::collections::BTreeSet::new();
            let labels: Vec<String> = labels.into_iter().filter(|l| uniq.insert(l.clone())).collect();
            prop_assume!(!labels.is_empty());
            let mut text = String::new();
            for l in &labels {
                text.push_str(&format!(
                    "[@{l}]\n#IF\nCHECKLEVEL {level}\n#ACT\nGIVE 金币 {gold}\n#SAY\nok <$USERNAME>\n#ELSESAY\nno\n"
                ));
            }
            let s = parse(&text).unwrap();
            prop_assert_eq!(s.sections.len(), labels.len());
            for sec in &s.sections {
                let f = &sec.flows[0];
                prop_assert_eq!(&f.conditions[0][0].args[0], &level.to_string());
                prop_assert_eq!(&f.actions[0].args[1], &gold.to_string());
                prop_assert_eq!(f.say.len(), 1);
                prop_assert_eq!(f.else_say.len(), 1);
            }
        }

        /// 变量展开幂等：无变量引用的文本原样返回。
        #[test]
        fn expand_plain_text_identity(text in "[^<>]{0,100}") {
            let store = VarStore::new();
            let b = std::collections::BTreeMap::new();
            prop_assert_eq!(store.expand(&text, "", &b), text);
        }

        /// 任意 int 存取往返一致。
        #[test]
        fn int_roundtrip(slot in 0u32..100, v in any::<i64>()) {
            let mut store = VarStore::new();
            let name = format!("G{slot}");
            store.set_int(&name, "", v).unwrap();
            prop_assert_eq!(store.get_int(&name, "").unwrap(), v);
        }
    }
}
