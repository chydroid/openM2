//! 进程监督（P1-T08；F1：kill 进程自动拉活）。
//!
//! 每个受管服务一个监督 task：spawn → wait → 退出后按退避间隔重启。
//! 健康探测：TCP connect 目标端口（P1 判活标准；HTTP /healthz 待 admin-api）。
//! 跨平台：仅用 tokio::process（std::process 语义），无 OS 特定 API（§2.5）。

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::{Child, Command};

/// 受管服务定义（center.json 配置项）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceSpec {
    pub name: String,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// 注入子进程的环境变量（测试子进程模式/配置传递用）。
    #[serde(default)]
    pub envs: Vec<(String, String)>,
    /// 健康探测地址（如 127.0.0.1:7000；空=不探测，仅监督退出）。
    #[serde(default)]
    pub health_addr: String,
    /// 重启退避基数毫秒（第 n 次连续失败等待 base*n，封顶 max）。
    #[serde(default = "default_backoff_ms")]
    pub restart_backoff_ms: u64,
    #[serde(default = "default_max_backoff_ms")]
    pub max_backoff_ms: u64,
}

fn default_backoff_ms() -> u64 {
    500
}
fn default_max_backoff_ms() -> u64 {
    10_000
}

/// 服务运行状态快照（admin-api/UI 用）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServiceStatus {
    pub name: String,
    pub pid: Option<u32>,
    pub restarts: u64,
    pub healthy: bool,
}

/// TCP 健康探测：connect 成功即健康（超时 2s）。
pub async fn tcp_healthy(addr: &str) -> bool {
    if addr.is_empty() {
        return true; // 未配置探测视为健康（仅退出监督）
    }
    matches!(
        tokio::time::timeout(Duration::from_secs(2), tokio::net::TcpStream::connect(addr)).await,
        Ok(Ok(_))
    )
}

/// 退避序列：base*n 封顶 max（确定性，可单测）。
pub fn backoff_delay(base_ms: u64, max_ms: u64, consecutive_failures: u64) -> Duration {
    let ms = base_ms
        .saturating_mul(consecutive_failures.max(1))
        .min(max_ms);
    Duration::from_millis(ms)
}

/// 监督一个服务：spawn → wait → 重启循环。返回停止句柄。
/// 存活超过 stable_after 视为一次稳定运行，失败计数清零。
pub fn supervise(spec: ServiceSpec) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut failures: u64 = 0;
        loop {
            let started = std::time::Instant::now();
            let child = Command::new(&spec.program)
                .args(&spec.args)
                .envs(spec.envs.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .kill_on_drop(true)
                .spawn();
            let mut child: Child = match child {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("center[{}]: spawn failed: {e}", spec.name);
                    failures += 1;
                    tokio::time::sleep(backoff_delay(
                        spec.restart_backoff_ms,
                        spec.max_backoff_ms,
                        failures,
                    ))
                    .await;
                    continue;
                }
            };
            let pid = child.id();
            println!("center[{}]: started pid={pid:?}", spec.name);
            let status = child.wait().await;
            eprintln!("center[{}]: exited: {status:?}", spec.name);
            if started.elapsed() >= Duration::from_secs(10) {
                failures = 0; // 稳定运行过，重置退避
            }
            failures += 1;
            tokio::time::sleep(backoff_delay(
                spec.restart_backoff_ms,
                spec.max_backoff_ms,
                failures,
            ))
            .await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_caps() {
        assert_eq!(backoff_delay(500, 10_000, 1), Duration::from_millis(500));
        assert_eq!(backoff_delay(500, 10_000, 4), Duration::from_secs(2));
        assert_eq!(backoff_delay(500, 10_000, 100), Duration::from_secs(10));
        assert_eq!(backoff_delay(500, 10_000, 0), Duration::from_millis(500));
    }

    #[test]
    fn spec_json_roundtrip_defaults() {
        let json = r#"{"name":"gate","program":"openm2-gate","args":["--mode","login"]}"#;
        let spec: ServiceSpec = serde_json::from_str(json).unwrap();
        assert_eq!(spec.restart_backoff_ms, 500);
        assert_eq!(spec.max_backoff_ms, 10_000);
        assert!(spec.health_addr.is_empty());
        let back: ServiceSpec =
            serde_json::from_str(&serde_json::to_string(&spec).unwrap()).unwrap();
        assert_eq!(back.name, "gate");
    }

    #[tokio::test]
    async fn tcp_health_probe() {
        let lis = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = lis.local_addr().unwrap().to_string();
        assert!(tcp_healthy(&addr).await);
        drop(lis);
        assert!(!tcp_healthy(&addr).await);
        assert!(tcp_healthy("").await); // 未配置=健康
    }

    /// P1-T08 验收：kill 进程自动拉活。
    /// 用当前测试 exe 作子进程（跨平台，无外部依赖）：环境变量
    /// OPENM2_CENTER_CHILD_PORT 注入端口，子进程监听后收 DIE 自行退出（模拟 kill），
    /// 监督 task 应在退避后重新拉起并恢复监听。
    #[tokio::test]
    async fn killed_process_is_restarted() {
        let exe = std::env::current_exe().unwrap();
        let lis = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = lis.local_addr().unwrap().port();
        drop(lis); // 释放端口给子进程
        let spec = ServiceSpec {
            name: "test-child".into(),
            program: exe.to_string_lossy().into_owned(),
            args: vec![
                "--exact".into(),
                "supervisor::tests::child_mode_listener".into(),
                "--nocapture".into(),
            ],
            envs: vec![("OPENM2_CENTER_CHILD_PORT".into(), port.to_string())],
            health_addr: format!("127.0.0.1:{port}"),
            restart_backoff_ms: 100,
            max_backoff_ms: 500,
        };
        let handle = supervise(spec);
        // 等首次拉活
        let addr = format!("127.0.0.1:{port}");
        let mut up = false;
        for _ in 0..100 {
            if tcp_healthy(&addr).await {
                up = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(up, "child never came up");
        // kill 模拟：向子进程发 DIE，子进程收到后自行退出
        let mut s = tokio::net::TcpStream::connect(&addr).await.unwrap();
        use tokio::io::AsyncWriteExt;
        s.write_all(b"DIE").await.unwrap();
        drop(s);
        // 等退出 + 自动拉活恢复
        let mut revived = false;
        for _ in 0..150 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if tcp_healthy(&addr).await {
                // 确认是新进程：再次可发 DIE 且能再恢复由循环保证；一次恢复即验收
                revived = true;
                break;
            }
        }
        assert!(revived, "child not restarted after exit");
        handle.abort();
        // 清理：让残留子进程退出
        if let Ok(mut s) = tokio::net::TcpStream::connect(&addr).await {
            let _ = s.write_all(b"DIE").await;
        }
    }

    /// 子进程模式入口（被 killed_process_is_restarted 以测试 exe 拉起）：
    /// 仅当环境变量 OPENM2_CENTER_CHILD_PORT 存在时监听；收数据即退出（DIE 语义）。
    #[tokio::test]
    async fn child_mode_listener() {
        let Ok(port) = std::env::var("OPENM2_CENTER_CHILD_PORT") else {
            return; // 普通测试运行：跳过
        };
        let port: u16 = port.parse().unwrap();
        let lis = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}"))
            .await
            .unwrap();
        use tokio::io::AsyncReadExt;
        let (mut s, _) = lis.accept().await.unwrap();
        let mut buf = [0u8; 8];
        let _ = s.read(&mut buf).await;
        // 收到任何数据即退出（DIE 语义）
    }
}
