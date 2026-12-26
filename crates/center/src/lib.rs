//! openm2-center：进程编排/健康监控（P1-T08，F1）。
//!
//! supervisor：spawn → wait → 退避重启（kill 自动拉活）；TCP 健康探测。
//! P2 扩展：服务拓扑/选服列表下发；admin-api 暴露状态。

pub mod supervisor;

pub use supervisor::{backoff_delay, supervise, tcp_healthy, ServiceSpec, ServiceStatus};
