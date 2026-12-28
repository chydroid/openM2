//! openm2-center：进程编排/健康监控（P1-T08 + P3-T05，F1）。
//!
//! supervisor：spawn → wait → 退避重启（kill 自动拉活）；TCP 健康探测。
//! topology：多区配置（GateDBPortN 语义）/端口拓扑自检/启动占用探测（F1.4/5/6）。
//! metrics：健康汇总 + Prometheus 文本指标（F1.2/F1.9，admin-api /metrics 接线）。

pub mod metrics;
pub mod supervisor;
pub mod topology;

pub use metrics::{HealthReport, prometheus_exposition};
pub use supervisor::{
    ServiceSpec, ServiceStatus, backoff_delay, supervise, supervise_with_shutdown, tcp_healthy,
};
pub use topology::{SharedConfig, Topology, TopologyError, ZoneConfig, parse_gate_list};
