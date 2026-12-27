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

/// 当前进程常驻内存（RSS，KiB）；不支持的平台返回 None。
/// P7-T02 soak 内存平稳性采样用（OS 特定 API 仅在本 crate 内 cfg 隔离）。
pub fn memory_rss_kb() -> Option<u64> {
    imp::memory_rss_kb()
}

#[cfg(target_os = "linux")]
mod imp {
    pub fn memory_rss_kb() -> Option<u64> {
        let text = std::fs::read_to_string("/proc/self/status").ok()?;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                return rest.split_whitespace().next()?.parse().ok();
            }
        }
        None
    }
}

#[cfg(target_os = "macos")]
mod imp {
    pub fn memory_rss_kb() -> Option<u64> {
        let out = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stdout).trim().parse().ok()
    }
}

#[cfg(windows)]
mod imp {
    pub fn memory_rss_kb() -> Option<u64> {
        use windows_sys::Win32::System::ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut pmc = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        // SAFETY: GetCurrentProcess 返回伪句柄；pmc 已按 cb 初始化。
        let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) };
        if ok != 0 {
            Some((pmc.WorkingSetSize / 1024) as u64)
        } else {
            None
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod imp {
    pub fn memory_rss_kb() -> Option<u64> {
        None
    }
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
