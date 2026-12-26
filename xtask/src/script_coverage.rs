//! script-coverage：命令长尾覆盖率报告（F9.6，P4-T06）。
//! 权威断言在 openm2-script 的 full_registry_coverage_95 测试中（运行时注册表实测）；
//! 本子命令串行调用该测试并回显覆盖率行，供 CI 报告与人工查看。

use std::path::Path;
use std::process::Command;

pub fn run(root: &Path) -> Result<(), String> {
    let out = Command::new("cargo")
        .args([
            "test",
            "-p",
            "openm2-script",
            "--lib",
            "full_registry_coverage_95",
            "--",
            "--nocapture",
            "--exact",
            "commands::tests::full_registry_coverage_95",
        ])
        .current_dir(root)
        .output()
        .map_err(|e| format!("无法启动 cargo: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    for line in stdout.lines().chain(stderr.lines()) {
        if line.contains("script-coverage:") || line.contains("test result:") {
            println!("{line}");
        }
    }
    if !out.status.success() {
        return Err(format!(
            "覆盖率测试未通过（退出码 {:?}）",
            out.status.code()
        ));
    }
    if !stdout.contains("script-coverage:") {
        return Err("未捕获覆盖率输出行，测试可能未运行".to_string());
    }
    println!("script-coverage: OK（≥95%）");
    Ok(())
}
