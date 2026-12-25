//! openm2-assets：净室资源格式骨架。C-T04/P6-T07 实现 WZL/PAK 解析（不含版权素材）。

/// 资源文件名大小写规范化（§2.5：Linux/macOS 大小写敏感，统一小写索引）。
pub fn normalize_asset_name(name: &str) -> String {
    name.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_asset_name_lowercases_ascii() {
        assert_eq!(normalize_asset_name("NewopUI.Pak"), "newopui.pak");
        assert_eq!(normalize_asset_name("DATA/Hum.wzl"), "data/hum.wzl");
        assert_eq!(normalize_asset_name("已经小写.wzl"), "已经小写.wzl");
    }
}
