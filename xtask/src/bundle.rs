//! bundle：客户端三平台打包（C-T14 / F13.20）。
//!
//! 用法：cargo run -p xtask -- bundle [--out <dir>] [--skip-build]
//! 产物：dist/openm2-client-<os>/（macOS 为 .app 结构，Win/Linux 为平铺目录）；
//! manifest.json 记录名称/版本/OS/架构/文件清单（确定性，无时间戳）。
//! 素材已内嵌 exe（assets include_bytes），bundle 无需附带资源文件。
//! 实机游玩冒烟：CI 三 OS 矩阵跑 bundle + headless world 冒烟；本地 Windows 已验。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 入口：构建 release 客户端并按宿主 OS 打包。
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let mut out = root.join("dist");
    let mut skip_build = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out = PathBuf::from(args.get(i).ok_or("--out 缺少参数")?);
            }
            "--skip-build" => skip_build = true,
            other => return Err(format!("未知参数: {other}")),
        }
        i += 1;
    }
    if !skip_build {
        let status = Command::new(env!("CARGO"))
            .args([
                "build",
                "--release",
                "-p",
                "openm2-client",
                "--bin",
                "openm2-client",
            ])
            .current_dir(root)
            .status()
            .map_err(|e| format!("cargo build 启动失败: {e}"))?;
        if !status.success() {
            return Err("cargo build --release 失败".into());
        }
    }
    let exe_suffix = if std::env::consts::OS == "windows" {
        ".exe"
    } else {
        ""
    };
    let bin = root
        .join("target")
        .join("release")
        .join(format!("openm2-client{exe_suffix}"));
    let dir = package(&bin, &out, std::env::consts::OS, std::env::consts::ARCH)?;
    println!("bundle: {}", dir.display());
    Ok(())
}

/// 打包（纯函数，可测）：复制二进制到平台布局 + 写 manifest.json/README。
fn package(bin: &Path, out: &Path, os: &str, arch: &str) -> Result<PathBuf, String> {
    if !bin.is_file() {
        return Err(format!(
            "二进制不存在: {}（先 cargo build --release）",
            bin.display()
        ));
    }
    let exe_name = format!("openm2-client{}", if os == "windows" { ".exe" } else { "" });
    let dir = out.join(format!("openm2-client-{os}"));
    let (bin_dir, files) = match os {
        "macos" => {
            // .app 结构：Contents/MacOS + Info.plist（rune 窗口应用惯例）
            let contents = dir.join("OpenM2Client.app").join("Contents");
            let macos = contents.join("MacOS");
            fs::create_dir_all(&macos).map_err(|e| e.to_string())?;
            fs::copy(bin, macos.join(&exe_name)).map_err(|e| e.to_string())?;
            fs::write(contents.join("Info.plist"), INFO_PLIST).map_err(|e| e.to_string())?;
            (
                contents,
                vec![
                    format!("OpenM2Client.app/Contents/MacOS/{exe_name}"),
                    "OpenM2Client.app/Contents/Info.plist".to_string(),
                ],
            )
        }
        "windows" | "linux" => {
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            fs::copy(bin, dir.join(&exe_name)).map_err(|e| e.to_string())?;
            (dir.clone(), vec![exe_name.clone()])
        }
        other => return Err(format!("不支持的 OS: {other}")),
    };
    let manifest = serde_json::json!({
        "name": "openm2-client",
        "version": env!("CARGO_PKG_VERSION"),
        "os": os,
        "arch": arch,
        "entry": match os {
            "macos" => format!("OpenM2Client.app/Contents/MacOS/{exe_name}"),
            _ => exe_name.clone(),
        },
        "files": files,
        "assets": "embedded (sample-v1, CC0)",
    });
    fs::write(
        bin_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::write(bin_dir.join("README.txt"), README).map_err(|e| e.to_string())?;
    Ok(dir)
}

const INFO_PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>OpenM2Client</string>
    <key>CFBundleIdentifier</key><string>org.openm2.client</string>
    <key>CFBundleExecutable</key><string>openm2-client</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>0.0.1</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"#;

const README: &str = "OpenM2 Client (rune UI, AGPL-3.0)
运行: 直接执行本目录二进制（macOS 打开 OpenM2Client.app）。
headless 冒烟: openm2-client --tree world_tree.json --scene world
素材: 内嵌 sample-v1（自制 CC0）；设置文件 client-settings.json 位于用户目录。
";

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_bin(dir: &Path) -> PathBuf {
        let bin = dir.join("openm2-client-dummy");
        fs::write(&bin, b"dummy-binary").unwrap();
        bin
    }

    /// F13.20 验收：Windows/Linux 平铺布局 + manifest 确定性。
    #[test]
    fn package_flat_layout_windows_linux() {
        let tmp = std::env::temp_dir().join(format!("openm2-bundle-test-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let bin = dummy_bin(&tmp);
        for os in ["windows", "linux"] {
            let dir = package(&bin, &tmp.join("out"), os, "x86_64").unwrap();
            let exe = format!("openm2-client{}", if os == "windows" { ".exe" } else { "" });
            assert!(dir.join(&exe).is_file());
            let m: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(dir.join("manifest.json")).unwrap())
                    .unwrap();
            assert_eq!(m["os"], os);
            assert_eq!(m["entry"], exe);
            assert_eq!(m["files"][0], exe);
            assert!(dir.join("README.txt").is_file());
            // 确定性：重复打包 manifest 逐字节一致
            let first = fs::read(dir.join("manifest.json")).unwrap();
            package(&bin, &tmp.join("out"), os, "x86_64").unwrap();
            assert_eq!(first, fs::read(dir.join("manifest.json")).unwrap());
        }
        fs::remove_dir_all(&tmp).ok();
    }

    /// macOS .app 结构：Contents/MacOS + Info.plist + manifest entry 指向 app 内。
    #[test]
    fn package_macos_app_layout() {
        let tmp = std::env::temp_dir().join(format!("openm2-bundle-mac-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let bin = dummy_bin(&tmp);
        let dir = package(&bin, &tmp.join("out"), "macos", "aarch64").unwrap();
        let contents = dir.join("OpenM2Client.app").join("Contents");
        assert!(contents.join("MacOS").join("openm2-client").is_file());
        let plist = fs::read_to_string(contents.join("Info.plist")).unwrap();
        assert!(plist.contains("org.openm2.client"));
        assert!(plist.contains("NSHighResolutionCapable"));
        let m: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(contents.join("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(m["entry"], "OpenM2Client.app/Contents/MacOS/openm2-client");
        fs::remove_dir_all(&tmp).ok();
    }

    /// 二进制缺失/未知 OS 报错（不产生半成品目录）。
    #[test]
    fn package_errors() {
        let tmp = std::env::temp_dir().join(format!("openm2-bundle-err-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        assert!(package(&tmp.join("missing"), &tmp, "linux", "x86_64").is_err());
        let bin = dummy_bin(&tmp);
        assert!(package(&bin, &tmp, "plan9", "x86_64").is_err());
        fs::remove_dir_all(&tmp).ok();
    }
}
