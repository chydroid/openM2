//! openm2-ui：Rune 管理应用。界面清单见详细规划 §7.2，UI 只经 admin-api 取数（§7.3）。
//! P0-T04：服务状态面板最小 Demo（静态演示数据，P2 起经 admin-api 接真实数据）。
//! Rune pre-release：本 crate 即薄封装隔离层，rev 升级走独立 PR（§7.1）。

pub mod account_admin;
pub mod control_panel;
pub mod engine_monitor;
pub mod gate_monitor;
pub mod launchgen_wizard;
pub mod log_query;
pub mod micro_admin;
pub mod script_errors;
pub mod status_panel;
pub mod tool_panel;

/// 界面清单骨架（§7.2 对标 LFM2 各控制台）。
pub const PANELS: &[&str] = &[
    "总控面板",
    "网关监控",
    "账号管理",
    "日志查询",
    "引擎监控",
    "登录器生成向导",
    "微端管理",
    "工具面板",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_cover_plan_section_7_2() {
        assert_eq!(PANELS.len(), 8);
        assert!(PANELS.contains(&"总控面板"));
        assert!(PANELS.contains(&"工具面板"));
    }
}
