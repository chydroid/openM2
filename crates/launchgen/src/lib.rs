//! openm2-launchgen：登录器配置生成骨架（F10）。P5-T08 实现三步配置→Config.txt/ini。

/// 生成配置文本的骨架：键值行渲染（LFM2 Config 为 GBK，导出边界转码，内部 UTF-8）。
pub fn render_kv(key: &str, value: &str) -> String {
    format!("{key}={value}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_kv_joins_with_equals() {
        assert_eq!(render_kv("ServerName", "OpenM2"), "ServerName=OpenM2");
        assert_eq!(render_kv("GatePort", "7000"), "GatePort=7000");
    }
}
