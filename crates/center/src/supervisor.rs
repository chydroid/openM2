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
    /// 服务待处理队列积压（BK-04：Prometheus gauge 数据源；0=无积压）。
    #[serde(default)]
    pub queue_backlog: u64,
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
    let (_tx, rx) = tokio::sync::watch::channel(false);
    // 将 sender 存入任务内保活，保证 `_tx` 不在此处 drop 导致 receiver 立即看到关闭。
    supervise_inner(spec, rx, Some(_tx))
}

/// 带停机信号监督：收到 `shutdown=true` 后停止自动拉活，并给子进程最多 5 秒自行退出
/// （各服务监听 Ctrl-C/SIGINT 自行收尾），超时后再终止子进程，避免 `kill_on_drop` 立即强杀。
pub fn supervise_with_shutdown(
    spec: ServiceSpec,
    shutdown: tokio::sync::watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    supervise_inner(spec, shutdown, None)
}

fn supervise_inner(
    spec: ServiceSpec,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
    keepalive_tx: Option<tokio::sync::watch::Sender<bool>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // 必须移入 async 块内持有，否则 sender 在 spawn 返回前 drop 会让 changed() 立即就绪并空转重启。
        let _keepalive_tx = keepalive_tx;
        let mut failures: u64 = 0;
        loop {
            if *shutdown.borrow() {
                break;
            }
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
                    tokio::select! {
                        _ = tokio::time::sleep(backoff_delay(
                            spec.restart_backoff_ms,
                            spec.max_backoff_ms,
                            failures,
                        )) => {}
                        _ = shutdown.changed() => {
                            if *shutdown.borrow() || shutdown.is_closed() { break; }
                        }
                    }
                    continue;
                }
            };
            let pid = child.id();
            println!("center[{}]: started pid={pid:?}", spec.name);
            tokio::select! {
                status = child.wait() => {
                    eprintln!("center[{}]: exited: {status:?}", spec.name);
                    if *shutdown.borrow() {
                        break;
                    }
                    if started.elapsed() >= Duration::from_secs(10) {
                        failures = 0; // 稳定运行过，重置退避
                    }
                    failures += 1;
                    tokio::select! {
                        _ = tokio::time::sleep(backoff_delay(
                            spec.restart_backoff_ms,
                            spec.max_backoff_ms,
                            failures,
                        )) => {}
                        _ = shutdown.changed() => {
                            if *shutdown.borrow() || shutdown.is_closed() { break; }
                        }
                    }
                }
                _ = shutdown.changed() => {
                    if *shutdown.borrow() || shutdown.is_closed() {
                        // 子进程与 center 同处控制台/进程组时会收到同一 Ctrl-C/SIGINT；
                        // 给它最多 5 秒自行退出，超时再兜底终止。
                        match tokio::time::timeout(Duration::from_secs(5), child.wait()).await {
                            Ok(st) => eprintln!("center[{}]: graceful exit: {st:?}", spec.name),
                            Err(_) => {
                                eprintln!("center[{}]: graceful shutdown timeout, killing", spec.name);
                                let _ = child.start_kill();
                                let _ = child.wait().await;
                            }
                        }
                        break;
                    }
                }
            }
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
        // Windows 关闭监听后 backlog 清理/端口短暂残留可能导致首次探测仍连通，短窗口重试。
        let mut down = false;
        for _ in 0..20 {
            if !tcp_healthy(&addr).await {
                down = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(down, "dropped listener should become unhealthy: {addr}");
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
        // 等首次拉活：子进程接受连接后先报自身 PID（8 字节 ASCII）。
        // 用 PID 变化判定拉活，不依赖端口 DOWN 窗口（退避 100ms 可能短于轮询间隔）。
        let addr = format!("127.0.0.1:{port}");
        let pid1 = wait_child_pid(&addr, None)
            .await
            .expect("child never came up");
        // kill 模拟：向子进程发 DIE，子进程收到后自行退出；
        // 监督 task 拉活的新进程 PID 必不同（预算 60s，容忍全 workspace 并发变慢）
        let pid2 = wait_child_pid(&addr, Some(pid1)).await;
        assert!(
            pid2.is_some(),
            "child not restarted after exit (pid {pid1})"
        );
        handle.abort();
        // 清理：让残留子进程退出
        if let Ok(mut s) = tokio::net::TcpStream::connect(&addr).await {
            use tokio::io::AsyncWriteExt;
            let _ = s.write_all(b"DIE").await;
        }
    }

    /// 连接子进程读 PID；读到后发 DIE 让其退出。
    /// exclude：排除的旧 PID（等到不同 PID 才返回，即新进程已拉活）。
    async fn wait_child_pid(addr: &str, exclude: Option<u32>) -> Option<u32> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for _ in 0..600 {
            if let Ok(Ok(mut s)) = tokio::time::timeout(
                Duration::from_millis(500),
                tokio::net::TcpStream::connect(addr),
            )
            .await
            {
                let mut buf = [0u8; 8];
                if tokio::time::timeout(Duration::from_secs(2), s.read_exact(&mut buf))
                    .await
                    .is_ok()
                    && let Ok(pid) = std::str::from_utf8(&buf)
                        .unwrap_or("")
                        .trim()
                        .parse::<u32>()
                {
                    let _ = s.write_all(b"DIE").await;
                    if exclude != Some(pid) {
                        return Some(pid);
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        None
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
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut s, _) = lis.accept().await.unwrap();
        // 先报自身 PID（8 字节 ASCII，左对齐补空格），供测试判别新旧进程
        let pid = format!("{:8}", std::process::id());
        let _ = s.write_all(pid.as_bytes()).await;
        let mut buf = [0u8; 8];
        let _ = s.read(&mut buf).await;
        // 收到任何数据即退出（DIE 语义）
    }
}
