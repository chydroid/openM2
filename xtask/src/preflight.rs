//! 黄金回放前置清理（P0-T05/T07）：在重放有状态服务前执行确定性清理步骤。
//!
//! 由会话 meta 的 `preflight` 字段声明（可选），`xtask replay --preflight` 启用：
//! - `tcp`: 向目标发一组固定字节帧（用于顶掉服务端内存在线会话）；
//! - `exec`: 运行仓库内辅助脚本（如用标准库 sqlite3 删除测试 DB 行）。
//!
//! 净室纪律：仅操作本地测试库与回环地址；不修改原始 EXE/真实用户数据。

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::replay::{Result, hex_decode};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreflightStep {
    /// 连接 `target` 并依次发送 `frames`（hex），每帧之间等待 `pause_ms`。
    Tcp {
        #[serde(default)]
        target: Option<String>,
        frames: Vec<String>,
        #[serde(default)]
        pause_ms: u64,
        #[serde(default)]
        settle_ms: u64,
    },
    /// 在 workspace 根执行外部命令（参数逐项传入，不经过 shell）。
    Exec {
        program: String,
        #[serde(default)]
        args: Vec<String>,
    },
}

/// 执行会话声明的全部前置步骤；`target` 为回放目标地址（供 Tcp 步骤默认使用）。
pub fn run(steps: &[PreflightStep], target: &str, workspace_root: &Path) -> Result<()> {
    for step in steps {
        match step {
            PreflightStep::Tcp {
                target: override_target,
                frames,
                pause_ms,
                settle_ms,
            } => {
                let addr = override_target.as_deref().unwrap_or(target);
                let mut stream = TcpStream::connect(addr)?;
                stream.set_nodelay(true).ok();
                stream
                    .set_read_timeout(Some(Duration::from_millis(200)))
                    .ok();
                for hex in frames {
                    stream.write_all(&hex_decode(hex)?)?;
                    stream.flush()?;
                    if *pause_ms > 0 {
                        std::thread::sleep(Duration::from_millis(*pause_ms));
                    }
                    // 尽量读掉服务端回包，避免残留影响后续连接
                    let mut buf = [0u8; 4096];
                    let _ = stream.read(&mut buf);
                }
                let _ = stream.shutdown(std::net::Shutdown::Write);
                drop(stream);
                if *settle_ms > 0 {
                    std::thread::sleep(Duration::from_millis(*settle_ms));
                }
            }
            PreflightStep::Exec { program, args } => {
                let status = Command::new(program)
                    .args(args)
                    .current_dir(workspace_root)
                    .status()
                    .map_err(|e| format!("preflight exec {program} 启动失败: {e}"))?;
                if !status.success() {
                    return Err(format!("preflight exec {program} 退出码 {status}").into());
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preflight_steps_serialize_roundtrip() {
        let steps = vec![
            PreflightStep::Exec {
                program: "python".into(),
                args: vec!["tests/replay/tools/preflight_sql_delete.py".into()],
            },
            PreflightStep::Tcp {
                target: None,
                frames: vec!["256f".into()],
                pause_ms: 100,
                settle_ms: 500,
            },
        ];
        let json = serde_json::to_string(&steps).unwrap();
        let back: Vec<PreflightStep> = serde_json::from_str(&json).unwrap();
        assert_eq!(back.len(), 2);
        assert!(matches!(back[0], PreflightStep::Exec { .. }));
        assert!(matches!(back[1], PreflightStep::Tcp { settle_ms: 500, .. }));
    }
}
