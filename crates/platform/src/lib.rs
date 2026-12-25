//! openm2-platform：OS 差异薄层。OS/架构判定用 `std::env::consts`（跨平台，
//! 不需要 cfg 系统调用）；后续 OS 特定 API 一律 cfg 隔离在本 crate 内（§2.5）。

/// 当前 OS 名（"windows"/"macos"/"linux"）。
pub fn os_name() -> &'static str {
    std::env::consts::OS
}

/// 当前 CPU 架构（"x86_64"/"aarch64"）。
pub fn arch_name() -> &'static str {
    std::env::consts::ARCH
}

/// 是否为受支持的桌面平台（§12.4 矩阵）。
pub fn is_supported_desktop() -> bool {
    matches!(os_name(), "windows" | "macos" | "linux")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_host_is_supported_desktop() {
        assert!(is_supported_desktop());
        assert!(!os_name().is_empty());
        assert!(!arch_name().is_empty());
    }
}
